//! The scan record operations with no HTTP in scope (spec 018): the summary,
//! the list and one record; when the checks on the new albums are final,
//! running or incomplete; and the retry. Offline, with a stub fingerprinter.

mod common;
#[path = "common/cover_world.rs"]
mod cover;
#[path = "common/dispatch_world.rs"]
mod world;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use musaic_app::app::DispatchPoint;
use musaic_app::ops::OpError;
use musaic_app::ops::scan::{
    CheckReason, CheckState, LeftOut, ResearchState, ScanChecks, ScanSummary, SkipReason, Waiting,
};
use musaic_app::{App, AppBuilder};
use musaic_events::{Event, Subscriber, Topic};
use musaic_services::gate::Busy;
use musaic_services::production::{Fingerprinting, Network};
use rusqlite::Connection;

const OLD: [&str; 2] = [
    "Aurora Fields - First Light [FLAC]",
    "Aurora Fields - Second Light [FLAC]",
];
const NEW: [&str; 2] = [
    "The Lanterns - Porchlight [FLAC]",
    "Mono Harbor - Sorted [FLAC]",
];

fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

fn add(lib: &Path, name: &str) {
    let to = lib.join(name);
    std::fs::create_dir_all(&to).unwrap();
    for e in std::fs::read_dir(musaic_testdata::synthetic_library().join(name)).unwrap() {
        let e = e.unwrap();
        std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
    }
}

fn make_lib(root: &Path, dir: &str) -> PathBuf {
    let lib = root.join(dir);
    for name in OLD {
        add(&lib, name);
    }
    lib
}

fn scan(app: &App) {
    assert!(common::scan(app, false).count() > 0);
    eventually("the work guard released", || {
        app.gate().snapshot() == (0, false)
    });
}

/// An app, its library of two old albums scanned once.
fn first_scanned(more: impl FnOnce(AppBuilder) -> AppBuilder) -> (App, common::Scratch, PathBuf) {
    let (app, s) = common::app_quiet_pool(more);
    let lib = make_lib(s.tmp.path(), "lib");
    app.ops()
        .library()
        .set_library_dir(lib.to_str().unwrap())
        .unwrap();
    scan(&app);
    (app, s, lib)
}

/// [`first_scanned`], then two new albums and the scan that finds them.
fn with_new() -> (App, common::Scratch, PathBuf) {
    let (app, s, lib) = first_scanned(|b| b);
    add_new(&app, &lib);
    (app, s, lib)
}

fn add_new(app: &App, lib: &Path) {
    for name in NEW {
        add(lib, name);
    }
    scan(app);
    common::wait_for_fingerprints(app);
}

fn check_ids(app: &App) -> Vec<String> {
    let list = app.ops().checks().list().unwrap();
    list.iter().map(|c| c.check_id().to_string()).collect()
}

fn run(app: &App, check: &str) {
    app.ops().checks().run(check, "all", None).unwrap();
}

fn run_all(app: &App) {
    for c in check_ids(app) {
        run(app, &c);
    }
}

fn summary(app: &App) -> ScanSummary {
    app.ops().scan().summary().unwrap().expect("a record")
}

fn checks(app: &App) -> ScanChecks {
    summary(app).checks
}

fn incomplete(app: &App) -> Vec<(String, CheckReason)> {
    checks(app)
        .incomplete
        .into_iter()
        .map(|i| (i.check, i.reason))
        .collect()
}

fn conn(app: &App) -> Connection {
    musaic_db::open_connection(app.db_path()).unwrap()
}

fn new_ids(app: &App) -> Vec<String> {
    let id = summary(app).record.id;
    app.ops().scan().record(&id).unwrap().new
}

fn id_of(app: &App, dir_name: &str) -> String {
    conn(app)
        .query_row(
            "SELECT id FROM albums WHERE dir_name = ?1",
            [dir_name],
            |r| r.get(0),
        )
        .unwrap()
}

/// Mark the newest run of `check` failed.
fn fail_newest_run(app: &App, check: &str) {
    let n = conn(app)
        .execute(
            "UPDATE check_runs SET status = 'failed' WHERE id = \
             (SELECT MAX(id) FROM check_runs WHERE check_id = ?1)",
            [check],
        )
        .unwrap();
    assert_eq!(n, 1);
}

fn assert_gone(r: Result<impl std::fmt::Debug, OpError>) {
    match r {
        Err(OpError::Gone { code, .. }) => assert_eq!(code, Some("scan_gone")),
        other => panic!("not gone: {other:?}"),
    }
}

#[test]
fn the_summary_is_the_latest_record_of_the_current_library() {
    let (app, s) = common::app_quiet_pool(|b| b);
    assert!(app.ops().scan().summary().unwrap().is_none());
    assert!(app.ops().scan().records().unwrap().is_empty());
    let lib = make_lib(s.tmp.path(), "lib");
    app.ops()
        .library()
        .set_library_dir(lib.to_str().unwrap())
        .unwrap();
    assert!(app.ops().scan().summary().unwrap().is_none());

    scan(&app);
    let first = summary(&app);
    assert!(first.record.first_scan);
    assert_eq!(first.record.counts.new, 2);

    add_new(&app, &lib);
    let second = summary(&app);
    assert!(!second.record.first_scan);
    assert_eq!(second.record.album_count, 4);
    assert_eq!(second.record.counts.new, 2);

    let listed = app.ops().scan().records().unwrap();
    let ids: Vec<&str> = listed.iter().map(|l| l.record.id.as_str()).collect();
    assert_eq!(ids, [second.record.id.as_str(), first.record.id.as_str()]);
    assert!(listed.iter().all(|l| l.current));

    let detail = app.ops().scan().record(&second.record.id).unwrap();
    assert_eq!(detail.record, second.record);
    assert!(!detail.record.committed_at.is_empty());
    assert!(!detail.record.library_path.is_empty());
    let mut new = detail.new.clone();
    new.sort();
    let mut want = NEW.map(|n| id_of(&app, n)).to_vec();
    want.sort();
    assert_eq!(new, want);
    assert!(detail.changed.is_empty() && detail.returned.is_empty());
    assert!(detail.missing.is_empty());
    assert_gone(app.ops().scan().record("no-such-scan"));

    // Rebuilt on the same config dir, without scanning.
    app.shutdown();
    drop(app);
    let app = musaic_app::App::builder(&s.config)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false)
        .build()
        .unwrap();
    assert_eq!(summary(&app).record, second.record);

    // Another library: no summary until it is scanned, and the old records
    // are gone though still listed.
    let other = make_lib(s.tmp.path(), "other");
    app.ops()
        .library()
        .set_library_dir(other.to_str().unwrap())
        .unwrap();
    assert!(app.ops().scan().summary().unwrap().is_none());
    assert_gone(app.ops().scan().record(&second.record.id));
    assert!(
        app.ops()
            .scan()
            .records()
            .unwrap()
            .iter()
            .all(|l| !l.current)
    );
}

#[test]
fn a_restored_library_has_no_summary_until_the_next_scan() {
    let (app, _s, _lib) = with_new();
    let before = summary(&app).record;
    let snap = app.ops().database().create_snapshot().unwrap();
    eventually("the restore", || {
        match app.ops().database().restore_snapshot(&snap.filename) {
            Ok(_) => true,
            Err(OpError::Busy { .. }) => false,
            Err(e) => panic!("{e:?}"),
        }
    });
    assert!(app.ops().scan().summary().unwrap().is_none());
    assert_gone(app.ops().scan().record(&before.id));
    assert_gone(app.ops().scan().retry_checks(&before.id));
    scan(&app);
    assert_ne!(summary(&app).record.id, before.id);
}

#[test]
fn checks_are_running_until_each_has_covered_the_new_albums() {
    let (app, _s, _lib) = with_new();
    assert_eq!(checks(&app).state, CheckState::Running);
    let ids = check_ids(&app);
    for c in &ids[1..] {
        run(&app, c);
    }
    assert_eq!(checks(&app).state, CheckState::Running, "one has not run");
    run(&app, &ids[0]);
    assert_eq!(
        checks(&app),
        ScanChecks {
            state: CheckState::Final,
            incomplete: Vec::new()
        }
    );
    // An edit of a new album afterwards does not reopen it.
    let id = new_ids(&app)[0].clone();
    conn(&app)
        .execute("UPDATE albums SET genre = 'Edited' WHERE id = ?1", [&id])
        .unwrap();
    assert_eq!(checks(&app).state, CheckState::Final);
}

#[test]
fn a_scan_with_no_new_albums_is_final() {
    let (app, _s, lib) = first_scanned(|b| b);
    // One folder gone: the scan lists an album, none of them new.
    let folder = std::fs::read_dir(&lib).unwrap().next().unwrap().unwrap();
    std::fs::remove_dir_all(folder.path()).unwrap();
    scan(&app);
    let counts = summary(&app).record.counts;
    assert_eq!((counts.new, counts.missing), (0, 1));
    assert_eq!(checks(&app).state, CheckState::Final);
}

#[test]
fn a_failed_check_is_incomplete_and_stays_so_after_a_restart() {
    let (app, s, _lib) = with_new();
    run_all(&app);
    fail_newest_run(&app, "no-cover-art");
    let want = vec![("no-cover-art".to_string(), CheckReason::Failed)];
    assert_eq!(checks(&app).state, CheckState::Incomplete);
    assert_eq!(incomplete(&app), want);
    app.shutdown();
    drop(app);
    let app = musaic_app::App::builder(&s.config)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false)
        .build()
        .unwrap();
    assert_eq!(incomplete(&app), want);
}

/// A run somebody stopped says nothing about the albums: what a run before it
/// established stands, and a check only ever stopped has still to run.
#[test]
fn a_cancelled_run_decides_nothing() {
    let (app, _s, _lib) = with_new();
    run_all(&app);
    assert_eq!(checks(&app).state, CheckState::Final);
    let stopped = |app: &App| {
        run(app, "no-cover-art");
        fail_newest_run(app, "no-cover-art");
        conn(app)
            .execute(
                "UPDATE check_runs SET error = ?1 WHERE id = (SELECT MAX(id) FROM check_runs)",
                [musaic_checks::CheckError::Cancelled.to_string()],
            )
            .unwrap();
    };
    stopped(&app);
    assert_eq!(checks(&app).state, CheckState::Final, "{:?}", checks(&app));
    conn(&app)
        .execute(
            "DELETE FROM check_runs WHERE check_id = 'no-cover-art' AND status = 'completed'",
            [],
        )
        .unwrap();
    assert_eq!(checks(&app).state, CheckState::Running);
}

#[test]
fn a_new_album_a_check_could_not_look_at_is_incomplete_an_old_one_is_not() {
    let (app, _s, lib) = with_new();
    std::fs::rename(lib.join(OLD[0]), lib.join("elsewhere")).unwrap();
    run_all(&app);
    assert_eq!(checks(&app).state, CheckState::Final, "{:?}", checks(&app));

    std::fs::remove_dir_all(lib.join(NEW[0])).unwrap();
    run(&app, "filename-mismatch");
    assert_eq!(checks(&app).state, CheckState::Incomplete);
    assert_eq!(
        incomplete(&app),
        [("filename-mismatch".to_string(), CheckReason::NotEvaluated)]
    );
}

/// A stored match, which the tag check compares with MusicBrainz.
fn matched(app: &App, dir_name: &str) {
    conn(app)
        .execute(
            "UPDATE albums SET mb_release_group_mbid = '11111111-1111-4111-8111-111111111111' \
             WHERE dir_name = ?1",
            [dir_name],
        )
        .unwrap();
}

/// Offline the tag check still judges an album with no match, so it is to be
/// waited for there; on a matched one it cannot run.
#[test]
fn offline_a_network_check_is_incomplete_not_running() {
    let (app, _s, _lib) = with_new();
    for c in check_ids(&app) {
        if c != "tags-out-of-sync" {
            run(&app, &c);
        }
    }
    assert_eq!(checks(&app).state, CheckState::Running);
    assert!(incomplete(&app).is_empty());
    matched(&app, NEW[0]);
    assert_eq!(checks(&app).state, CheckState::Running, "the other album");
    run(&app, "tags-out-of-sync");
    assert_eq!(checks(&app).state, CheckState::Incomplete);
    assert_eq!(
        incomplete(&app),
        [("tags-out-of-sync".to_string(), CheckReason::NeedsNetwork)]
    );
}

/// A fingerprinter that waits while `park` is set.
struct Parked(Arc<AtomicBool>);

impl musaic_services::fingerprint::Fingerprinter for Parked {
    fn fingerprint(&self, path: &Path) -> Result<(String, u64), String> {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.0.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "never released");
            std::thread::sleep(Duration::from_millis(2));
        }
        common::Fixed.fingerprint(path)
    }
    fn implementation(&self) -> &str {
        musaic_db::FINGERPRINT_IMPL_RUST
    }
}

#[test]
fn duplicate_tracks_waits_for_the_new_albums_fingerprints() {
    let park = Arc::new(AtomicBool::new(false));
    let parked = Arc::clone(&park);
    let (app, _s, lib) =
        first_scanned(|b| b.fingerprinting(Fingerprinting::Local(Arc::new(Parked(parked)))));
    common::wait_for_fingerprints(&app);
    park.store(true, Ordering::SeqCst);
    for name in NEW {
        add(&lib, name);
    }
    scan(&app);
    run_all(&app);
    assert_eq!(
        checks(&app).state,
        CheckState::Running,
        "the pool is reading"
    );
    park.store(false, Ordering::SeqCst);
    common::wait_for_fingerprints(&app);

    let stamp = |at: &str| {
        conn(&app)
            .execute("UPDATE track_fingerprints SET last_computed_at = ?1", [at])
            .unwrap();
    };
    stamp("2999-01-01T00:00:00Z");
    assert_eq!(
        checks(&app).state,
        CheckState::Running,
        "a fingerprint newer than the run"
    );
    stamp("2000-01-01T00:00:00Z");
    assert_eq!(checks(&app).state, CheckState::Final);

    // Written in the very second the run started: taken as covered, and the
    // sweep still sees the check's inputs differ, so it runs again.
    let started: String = conn(&app)
        .query_row(
            "SELECT started_at FROM check_runs WHERE check_id = 'duplicate-tracks' \
             ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    stamp(&started);
    assert_eq!(checks(&app).state, CheckState::Final);
    let env = musaic_checks::CheckEnv::new(Arc::new(musaic_checks::NoResolver));
    let library = summary(&app).record.library_path;
    let stale = musaic_checks::inputs::plan_stale(
        &conn(&app),
        &env,
        &library,
        std::time::SystemTime::now(),
    )
    .unwrap();
    assert!(stale.iter().any(|w| w.check_id == "duplicate-tracks"));
}

/// `(check_id, scope)` of the runs after run `after`.
fn runs_after(app: &App, after: i64) -> Vec<(String, String)> {
    let c = conn(app);
    let mut st = c
        .prepare("SELECT check_id, scope FROM check_runs WHERE id > ?1 ORDER BY id")
        .unwrap();
    st.query_map([after], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn last_run_id(app: &App) -> i64 {
    conn(app)
        .query_row("SELECT ifnull(MAX(id), 0) FROM check_runs", [], |r| {
            r.get(0)
        })
        .unwrap()
}

fn findings(app: &App) -> Vec<(String, Option<String>, Option<String>)> {
    let c = conn(app);
    let mut st = c
        .prepare("SELECT check_id, album_id, resolved_at FROM check_findings ORDER BY id")
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn retry_runs_only_the_incomplete_checks_for_the_new_albums() {
    let (app, _s, _lib) = with_new();
    run_all(&app);
    let id = summary(&app).record.id;
    let before = last_run_id(&app);
    let done = app.ops().scan().retry_checks(&id).unwrap();
    assert!(done.ran.is_empty());
    assert_eq!(done.checks.state, CheckState::Final);
    assert_eq!(last_run_id(&app), before);

    fail_newest_run(&app, "no-cover-art");
    let old = id_of(&app, OLD[0]);
    conn(&app)
        .execute(
            "INSERT INTO check_findings (check_id, album_id, severity, summary, first_seen_at, \
             last_seen_at) VALUES ('missing-tags', ?1, 'warning', 'left alone', 't', 't')",
            [&old],
        )
        .unwrap();
    let findings_before = findings(&app);
    let reports = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&reports);
    app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |ev| {
            if let Event::ChecksRerunFinished { checks, .. } = ev {
                seen.lock().unwrap().push(checks.clone());
            }
            Ok(())
        }),
    );
    let done = app.ops().scan().retry_checks(&id).unwrap();
    assert_eq!(done.ran, ["no-cover-art"]);
    assert_eq!(done.checks.state, CheckState::Final);
    let ran = runs_after(&app, before);
    assert_eq!(ran.len(), 1, "{ran:?}");
    let scope: Vec<String> = serde_json::from_str(&ran[0].1).unwrap();
    assert_eq!(scope, new_ids(&app));
    assert_eq!(findings(&app), findings_before);
    assert_eq!(*reports.lock().unwrap(), [vec!["no-cover-art".to_string()]]);
}

#[test]
fn retry_is_refused_during_a_restore_and_while_a_scan_runs() {
    let park = Arc::new(AtomicBool::new(false));
    let parked = Arc::clone(&park);
    let (app, _s, lib) = first_scanned(|b| {
        b.on_scan_album(Arc::new(move |_, _| {
            let deadline = Instant::now() + Duration::from_secs(30);
            while parked.load(Ordering::SeqCst) {
                assert!(Instant::now() < deadline, "never released");
                std::thread::sleep(Duration::from_millis(2));
            }
        }))
    });
    add_new(&app, &lib);
    let id = summary(&app).record.id;
    {
        let _restore = common::hold_restore(&app);
        assert!(matches!(
            app.ops().scan().retry_checks(&id),
            Err(OpError::Busy {
                reason: Busy::Restoring,
                ..
            })
        ));
    }
    park.store(true, Ordering::SeqCst);
    let sub = common::scan(&app, false);
    assert!(matches!(
        app.ops().scan().retry_checks(&id),
        Err(OpError::Conflict { .. })
    ));
    park.store(false, Ordering::SeqCst);
    assert!(sub.count() > 0);
    assert_eq!(last_run_id(&app), 0, "nothing ran");
}

fn listed_new(app: &App, id: &str) -> Vec<String> {
    let mut new = app.ops().scan().record(id).unwrap().new;
    new.sort();
    new
}

fn sorted<const N: usize>(ids: [&str; N]) -> Vec<String> {
    let mut v: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    v.sort();
    v
}

#[test]
fn an_old_scope_never_grows() {
    let (app, _s, lib) = with_new();
    let a = summary(&app).record.id;
    let was = listed_new(&app, &a);

    add(&lib, "Aurora Fields - Folder Art [FLAC]");
    scan(&app);
    common::wait_for_fingerprints(&app);
    assert_ne!(summary(&app).record.id, a);
    assert_eq!(
        listed_new(&app, &a),
        was,
        "a later scan's album is not in A"
    );

    // A rename is followed.
    let first = id_of(&app, NEW[0]);
    let second = id_of(&app, NEW[1]);
    {
        let c = conn(&app);
        let tx = musaic_db::immediate(&c).unwrap();
        musaic_db::renames::move_album_rows(
            &tx,
            &first,
            "renamed",
            "/elsewhere/renamed",
            "renamed",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(listed_new(&app, &a), sorted(["renamed", &second]));

    // A merge is followed: the second disc's row becomes the first's.
    {
        let c = conn(&app);
        for table in ["track_fingerprints", "fingerprint_rejects", "track_tags"] {
            c.execute(
                &format!("DELETE FROM {table} WHERE album_id = ?1"),
                [&second],
            )
            .unwrap();
        }
        musaic_db::merge::merge_album_rows(
            &c,
            &musaic_db::merge::MergeRequest {
                from_ids: std::slice::from_ref(&second),
                into_id: "renamed",
                emptied: &[],
                now: "2026-03-01T10:00:00Z",
            },
        )
        .unwrap();
    }
    assert_eq!(listed_new(&app, &a), ["renamed"]);

    // A removal shrinks it.
    app.ops().library().remove_album("renamed").unwrap();
    assert!(listed_new(&app, &a).is_empty());

    // A restored library: gone.
    let snap = app.ops().database().create_snapshot().unwrap();
    eventually("the restore", || {
        match app.ops().database().restore_snapshot(&snap.filename) {
            Ok(_) => true,
            Err(OpError::Busy { .. }) => false,
            Err(e) => panic!("{e:?}"),
        }
    });
    assert_gone(app.ops().scan().record(&a));
}

#[test]
fn a_change_of_folder_keeps_an_old_scope_gone_also_after_changing_back() {
    let (app, s, lib) = with_new();
    let a = summary(&app).record.id;
    let other = make_lib(s.tmp.path(), "other");
    let choose = |dir: &Path| {
        eventually("the folder change", || {
            match app.ops().library().set_library_dir(dir.to_str().unwrap()) {
                Ok(_) => true,
                Err(OpError::Busy { .. }) => false,
                Err(e) => panic!("{e:?}"),
            }
        })
    };
    choose(&other);
    assert_gone(app.ops().scan().record(&a));
    choose(&lib);
    assert_gone(app.ops().scan().record(&a));
    scan(&app);
    assert_gone(app.ops().scan().record(&a));
}

/// The same config dir, with the background check sweep running.
fn with_sweep(s: &common::Scratch) -> App {
    musaic_app::App::builder(&s.config)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .auto_snapshot(false)
        .check_sweep(true)
        .sweep_settle(Duration::from_millis(10))
        .build()
        .unwrap()
}

/// The launch scan usually finds nothing: what the last one found stays shown,
/// and the newer scan is named beside it.
#[test]
fn an_empty_scan_does_not_replace_the_summary() {
    let (app, _s, _lib) = with_new();
    let found = summary(&app);
    assert_eq!(found.latest.id, found.record.id);

    scan(&app);
    let after = summary(&app);
    assert_eq!(after.record, found.record);
    assert_eq!(after.latest, app.ops().scan().records().unwrap()[0].record);
    assert_ne!(after.latest.id, after.record.id);
}

/// An album removed and then found again is new, and what the sweep had
/// recorded about it must not stop it being checked again.
#[test]
fn a_removed_album_that_returns_as_new_is_checked_again() {
    let (app, s, lib) = with_new();
    run_all(&app);
    let gone = id_of(&app, NEW[0]);
    app.ops().library().remove_album(&gone).unwrap();
    scan(&app);
    assert_eq!(summary(&app).record.counts.new, 1);
    assert!(lib.join(NEW[0]).exists());
    matched(&app, NEW[0]);
    app.shutdown();
    drop(app);

    let app = with_sweep(&s);
    // Not running: offline, the network check is incomplete, the rest done.
    eventually("the checks on the returned album", || {
        checks(&app).state != CheckState::Running
    });
    assert_eq!(
        incomplete(&app),
        [("tags-out-of-sync".to_string(), CheckReason::NeedsNetwork)]
    );
}

/// What became of the research after each scan, as the summary and the
/// records report it (spec 019). The dispatcher is ended at its first step,
/// so that the rows stay as written here.
#[test]
fn the_summary_and_the_records_carry_the_research_after_each_scan() {
    let (app, _s, lib) = first_scanned(|b| b.dispatch_hook(Arc::new(|_: &DispatchPoint| false)));
    let first = summary(&app).record.id;
    add_new(&app, &lib);
    let second = summary(&app).record.id;
    // A scan that found nothing new owes nothing.
    scan(&app);
    let records = || app.ops().scan().records().unwrap();
    assert!(records()[0].research.is_none(), "no new album");

    // Consent was never given.
    let off = summary(&app).research.expect("recorded");
    assert_eq!(off.state, ResearchState::Skipped);
    assert_eq!(off.reason, Some(SkipReason::Off));
    let listed = records();
    let of = |id: &str| listed.iter().find(|l| l.record.id == id).unwrap();
    assert_eq!(of(&second).research, Some(off.clone()));
    assert_eq!(
        app.ops().scan().record(&second).unwrap().research,
        Some(off)
    );
    assert!(of(&first).research.is_some(), "its albums were new");

    let set = |sql: &str| {
        conn(&app)
            .execute(
                &format!("UPDATE scan_dispatches SET {sql} WHERE scan_id = ?1"),
                [&second],
            )
            .unwrap();
    };
    for reason in [
        SkipReason::Paused,
        SkipReason::AssistantScan,
        SkipReason::ScanGone,
        SkipReason::ConsentLapsed,
    ] {
        set(&format!("reason = '{}'", reason.as_str()));
        assert_eq!(summary(&app).research.unwrap().reason, Some(reason));
    }
    for waiting in [
        Waiting::ChecksRunning,
        Waiting::ChecksIncomplete,
        Waiting::LookingUp,
        Waiting::LookupsIncomplete,
    ] {
        set(&format!(
            "state = 'owed', reason = NULL, waiting_reason = '{}'",
            waiting.as_str()
        ));
        let research = summary(&app).research.unwrap();
        assert_eq!(
            (research.state, research.waiting),
            (ResearchState::Owed, Some(waiting))
        );
    }
    set(
        "state = 'done', waiting_reason = NULL, batch_id = 'b', queued = 3, \
         left_out_already_asked = 1, left_out_settled = 2, left_out_missing = 3, \
         left_out_held = 4, left_out_not_askable = 5, left_out_awaiting = 6",
    );
    let done = summary(&app).research.unwrap();
    assert_eq!(
        (done.state, done.queued, done.batch_id.as_deref()),
        (ResearchState::Done, 3, Some("b"))
    );
    assert_eq!(
        done.left_out,
        LeftOut {
            already_asked: 1,
            awaiting_approval: 6,
            settled: 2,
            missing: 3,
            held: 4,
            not_askable: 5
        }
    );

    // A record with no row, as one written before the feature.
    conn(&app)
        .execute("DELETE FROM scan_dispatches", [])
        .unwrap();
    assert!(summary(&app).research.is_none());
    assert!(records().iter().all(|l| l.research.is_none()));
}

#[test]
fn a_scan_says_how_many_are_ready_and_left_out() {
    let c = cover::Covers::on();
    c.add("Undecided");
    let scan = c.scan_of(&["Night Drive", "Day Drive"]);
    let run = c.listed(&scan);
    let of = |c: &cover::Covers| {
        let listed = c.w.app.ops().scan().records().unwrap();
        let summary = c.w.app.ops().scan().summary().unwrap().unwrap();
        assert_eq!(listed[0].cover_rule, summary.cover_rule);
        summary.cover_rule.expect("a list")
    };
    let ready = of(&c);
    assert_eq!(
        (ready.run_id, ready.eligible, ready.written, ready.left_out),
        (run.clone(), 2, 0, 1)
    );
    c.approve_only(&run, Some(&["Night Drive"])).unwrap();
    c.finished(&run);
    let done = of(&c);
    assert_eq!((done.eligible, done.written, done.left_out), (0, 1, 2));
}
