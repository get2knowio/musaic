//! The `automation` operations (spec 020): the status, the preview, and
//! consent given, paused, resumed, withdrawn and lapsed. Invented albums as
//! rows; nothing goes to the network.

mod common;
#[path = "../../musaic-services/tests/common/batch.rs"]
mod fixture;
#[path = "common/dispatch_world.rs"]
mod world;

#[path = "common/rule_world.rs"]
mod rule;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use common::{FakeClock, Scratch, app_with, hold_restore};
use musaic_app::App;
use musaic_app::ops::automation::{
    Excluded, LapsedReason, Preview, RuleStatus, RunOutcome, RunState, Status, UnavailableReason,
};
use musaic_app::ops::{Details, OpError};
use musaic_events::{Event, EventKind, Subscriber, Topic};
use musaic_secrets::MemoryStore;
use musaic_services::production::Network;
use rusqlite::{Connection, params};

const FILE: &str = "automation.json";

struct World {
    app: App,
    scratch: Scratch,
    lib: String,
}

impl World {
    /// A library folder and no album, in Assisted.
    fn empty() -> World {
        let clock = FakeClock::new();
        let (app, scratch) = app_with(move |b| b.clock(clock.wall()));
        let lib = scratch.tmp.path().join("music");
        std::fs::create_dir_all(&lib).unwrap();
        app.ops()
            .library()
            .set_library_dir(lib.to_str().unwrap())
            .unwrap();
        let lib = app.library_dir().unwrap();
        World { app, scratch, lib }
    }

    /// `n` albums `a000..` in Intelligent automation.
    fn intelligent(n: usize) -> World {
        let w = World::empty();
        for i in 0..n {
            w.album(&format!("a{i:03}"));
        }
        w.mode("intelligent");
        w
    }

    /// The same, with the rule activated.
    fn active(n: usize) -> World {
        let w = World::intelligent(n);
        w.activate();
        w
    }

    fn mode(&self, mode: &str) {
        self.app.ops().settings().set_cleanup_mode(mode).unwrap();
    }

    fn activate(&self) -> Status {
        let ops = self.app.ops();
        let digest = ops.automation().preview().unwrap().digest;
        ops.automation().activate(&digest).unwrap()
    }

    fn status(&self) -> RuleStatus {
        self.app.ops().automation().status().unwrap().status
    }

    fn preview(&self) -> Preview {
        self.app.ops().automation().preview().unwrap()
    }

    fn conn(&self) -> Connection {
        musaic_db::open_connection(self.app.db_path()).unwrap()
    }

    fn sql(&self, sql: &str) {
        self.conn().execute_batch(sql).unwrap();
    }

    fn folder(&self, id: &str) -> PathBuf {
        PathBuf::from(&self.lib).join(id)
    }

    fn album(&self, id: &str) {
        let dir = self.folder(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("01 One.flac"), b"not audio").unwrap();
        self.conn()
            .execute(
                "INSERT OR IGNORE INTO libraries (path) VALUES (?1)",
                [&self.lib],
            )
            .unwrap();
        self.conn()
            .execute(
                "INSERT INTO albums (id, library_path, path, dir_name, artist, title, \
                     track_count) VALUES (?1, ?2, ?3, ?1, 'Artist', ?4, 1)",
                params![id, self.lib, dir.to_str().unwrap(), format!("Title {id}")],
            )
            .unwrap();
    }

    fn file(&self) -> PathBuf {
        self.scratch.config.join(FILE)
    }

    fn consent(&self) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(self.file()).unwrap()).unwrap()
    }

    fn refused(&self, result: Result<Status, OpError>, want: &str) {
        match result {
            Err(OpError::Conflict {
                details: Some(Details::Automation { reason }),
                ..
            }) => assert_eq!(reason, want),
            other => panic!("expected {want}: {other:?}"),
        }
    }

    /// Every row of every table.
    fn tables(&self) -> Vec<String> {
        let c = self.conn();
        let names: Vec<String> = c
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let mut out = Vec::new();
        for name in names {
            let mut stmt = c.prepare(&format!("SELECT * FROM \"{name}\"")).unwrap();
            let n = stmt.column_count();
            let mut rows: Vec<String> = stmt
                .query_map([], |r| {
                    (0..n)
                        .map(|i| r.get::<_, rusqlite::types::Value>(i))
                        .collect::<rusqlite::Result<Vec<_>>>()
                        .map(|v| format!("{name}: {v:?}"))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            rows.sort();
            out.extend(rows);
        }
        out
    }
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while !ready() {
        assert!(std::time::Instant::now() < deadline, "{what}: never");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Reruns in the background can take the work gate after it was seen free.
fn when_free<T>(mut op: impl FnMut() -> Result<T, OpError>) -> T {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        match op() {
            Ok(v) => return v,
            Err(OpError::Busy { .. }) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => panic!("the operation failed: {e:?}"),
        }
    }
}

/// The files under `dir`, but for the database's own.
fn files(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.metadata().unwrap().is_dir() {
                stack.push(e.path());
            } else if !name.starts_with("library.db") && !name.ends_with(".log") {
                out.insert(
                    e.path(),
                    (
                        std::fs::read(e.path()).unwrap(),
                        e.metadata().unwrap().modified().unwrap(),
                    ),
                );
            }
        }
    }
    out
}

fn settings_events(app: &App) -> Arc<Mutex<Vec<Vec<String>>>> {
    let seen: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let s = Arc::clone(&seen);
    app.bus().register(
        Topic::Kind(EventKind::SettingsChanged),
        Subscriber::from_fn(move |e| {
            if let Event::SettingsChanged { keys } = e {
                s.lock().unwrap().push(keys.clone());
            }
            Ok(())
        }),
    );
    seen
}

// ---------- status ----------

#[test]
fn status_off() {
    let w = World::empty();
    let status = w.app.ops().automation().status().unwrap();
    assert_eq!(status.status, RuleStatus::Off);
    assert_eq!(status.rule.id, "confirm-unique-release");
    assert_eq!(status.rule.version, 1);
    assert!(!status.research_after_scan);
    assert_eq!(status.activated_at, None);
    w.mode("manual");
    assert_eq!(w.status(), RuleStatus::Off);
}

#[test]
fn status_not_activated() {
    let w = World::intelligent(1);
    assert_eq!(w.status(), RuleStatus::NotActivated);
    assert!(!w.file().exists());
}

#[test]
fn status_active() {
    let w = World::intelligent(1);
    let status = w.activate();
    assert_eq!(status.status, RuleStatus::Active);
    assert!(status.activated_at.is_some());
    assert_eq!(w.status(), RuleStatus::Active);
    let file = w.consent();
    assert_eq!(file["state"], "active");
    assert_eq!(file["rule"]["id"], "confirm-unique-release");
}

#[test]
fn status_paused() {
    let w = World::active(1);
    let status = w.app.ops().automation().pause().unwrap();
    assert_eq!(status.status, RuleStatus::Paused);
    assert_eq!(w.status(), RuleStatus::Paused);
}

#[test]
fn status_lapsed_restored() {
    let w = World::active(1);
    let ops = w.app.ops();
    let made = ops.database().create_snapshot().unwrap();
    ops.database().restore_snapshot(&made.filename).unwrap();
    assert_eq!(w.status(), RuleStatus::Lapsed(LapsedReason::Restored));
    assert_eq!(w.consent()["lapsed_reason"], "restored");
}

#[test]
fn status_lapsed_library_changed() {
    let w = World::active(1);
    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    w.app
        .ops()
        .library()
        .set_library_dir(other.to_str().unwrap())
        .unwrap();
    assert_eq!(w.status(), RuleStatus::Lapsed(LapsedReason::LibraryChanged));
    assert_eq!(w.consent()["lapsed_reason"], "library_changed");
}

#[test]
fn status_lapsed_mode_changed() {
    let w = World::active(1);
    w.mode("assisted");
    assert_eq!(w.status(), RuleStatus::Off);
    w.mode("intelligent");
    assert_eq!(w.status(), RuleStatus::Lapsed(LapsedReason::ModeChanged));
}

#[test]
fn status_lapsed_rule_changed() {
    let w = World::active(1);
    let mut file = w.consent();
    file["rule"]["version"] = serde_json::json!(0);
    std::fs::write(w.file(), serde_json::to_vec(&file).unwrap()).unwrap();
    assert_eq!(w.status(), RuleStatus::Lapsed(LapsedReason::RuleChanged));
}

#[test]
fn status_unreadable() {
    let w = World::intelligent(1);
    std::fs::write(w.file(), b"not json").unwrap();
    assert_eq!(w.status(), RuleStatus::Unreadable);
}

#[test]
fn status_unavailable_when_identity_cannot_be_told_apart() {
    let w = World::active(1);
    // A rule's record that disagrees with the album's mark.
    w.sql(
        "INSERT INTO release_confirmations (album_id, release_mbid, confirmed_by, rule_id) \
         VALUES ('a000', 'r', 'rule', 'confirm-unique-release@1')",
    );
    let unavailable = RuleStatus::Unavailable(UnavailableReason::IdentityUnclear);
    assert_eq!(w.status(), unavailable);
    let digest = w.preview().digest;
    w.refused(w.app.ops().automation().activate(&digest), "unavailable");
    w.sql("DROP TABLE release_confirmations");
    assert_eq!(w.status(), unavailable);
}

#[test]
fn status_writes_nothing() {
    let w = World::active(2);
    // A consent that no longer holds is reported, not written.
    let mut file = w.consent();
    file["library_epoch"] = serde_json::json!("another");
    std::fs::write(w.file(), serde_json::to_vec(&file).unwrap()).unwrap();
    let before = (files(&w.scratch.config), w.tables());
    assert_eq!(w.status(), RuleStatus::Lapsed(LapsedReason::Restored));
    w.preview();
    assert_eq!((files(&w.scratch.config), w.tables()), before);
}

// ---------- preview and activation ----------

fn conversion(w: &World, album: &str) {
    let logs = musaic_services::multi_disc_convert::log_dir(&w.scratch.config);
    std::fs::create_dir_all(&logs).unwrap();
    musaic_fsops::conversion_log::Record {
        path: logs.join("invented.json"),
        kind: "folder".into(),
        started_at: "2030-01-01T00:00:00Z".into(),
        finished_at: None,
        library_path: w.lib.clone(),
        album_id_before: album.into(),
        album_id_expected: album.into(),
        album_id_after: None,
        folder_before: w.folder(album).to_string_lossy().into_owned(),
        folder_name_before: "x".into(),
        folder_name_after: "x".into(),
        template: String::new(),
        dir_template: String::new(),
        track_total: 0,
        files: Vec::new(),
        attempts: Vec::new(),
        members: Vec::new(),
        folders: Vec::new(),
        orphan_rows: Vec::new(),
        abandoned_at: None,
    }
    .save()
    .unwrap();
}

fn request(w: &World, album: &str, state: &str) {
    w.sql(&format!(
        "INSERT INTO delegated_work (id, group_id, kind, album_id, library_epoch, \
             base_revision, state, input_json, input_digest, created_at, updated_at, \
             available_at, attempts, max_attempts) \
         SELECT 'w-{album}', 'g-{album}', 'metadata.identify', '{album}', epoch, 'r', \
             '{state}', '{{}}', 'd', 1, 1, 1, 0, 3 FROM library_epoch"
    ));
}

#[test]
fn preview_counts_the_library_without_a_lookup() {
    let w = World::intelligent(4);
    // The network is off and the preview does not notice.
    let p = w.preview();
    assert_eq!(p.eligible, 4);
    assert_eq!(p.excluded, Excluded::default());
    assert_eq!(p.lookups, ["musicbrainz"]);
    for list in [&p.timing, &p.effects, &p.never, &p.stops] {
        assert!(!list.is_empty());
    }
    assert_eq!(p.digest, w.preview().digest);
}

#[test]
fn each_exclusion_is_counted_once() {
    let w = World::intelligent(9);
    // a000 chosen (and missing: counted once, as chosen).
    w.sql(
        "UPDATE albums SET mb_anchor_chosen = 1, missing_since = 't' WHERE id = 'a000';
         INSERT INTO album_blocked_mb_release_groups VALUES ('a001', 'g', 't');
         UPDATE albums SET missing_since = 't' WHERE id = 'a001';
         INSERT INTO check_findings (check_id, album_id, summary, detail_json, first_seen_at, \
             last_seen_at, ignored_at) \
             VALUES ('unidentified-album', 'a002', 's', '{}', 't', 't', 't');
         UPDATE albums SET missing_since = 't' WHERE id = 'a005';",
    );
    request(&w, "a003", "discarded");
    request(&w, "a004", "queued");
    conversion(&w, "a006");
    let p = w.preview();
    assert_eq!(
        p.excluded,
        Excluded {
            confirmed: 1,
            rejected: 1,
            prior_decision: 2,
            open_request: 1,
            missing: 1,
            held: 1,
        }
    );
    assert_eq!(p.eligible, 2);
}

#[test]
fn activate_needs_the_previewed_digest() {
    let w = World::intelligent(1);
    let ops = w.app.ops();
    w.refused(ops.automation().activate("another"), "preview_changed");
    assert!(!w.file().exists());
}

#[test]
fn activate_needs_the_mode() {
    let w = World::empty();
    let digest = w.preview().digest;
    let ops = w.app.ops();
    w.refused(ops.automation().activate(&digest), "not_intelligent_mode");
    assert!(!w.file().exists());
}

#[test]
fn activate_needs_a_library() {
    let (app, _s) = common::app();
    app.ops()
        .settings()
        .set_cleanup_mode("intelligent")
        .unwrap();
    match app.ops().automation().activate("any") {
        Err(OpError::Conflict {
            details: Some(Details::Automation { reason }),
            ..
        }) => assert_eq!(reason, "no_library"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        app.ops().automation().preview(),
        Err(OpError::NoLibrary { .. })
    ));
}

#[test]
fn activate_is_refused_during_a_restore() {
    let w = World::intelligent(1);
    let digest = w.preview().digest;
    let held = hold_restore(&w.app);
    w.refused(
        w.app.ops().automation().activate(&digest),
        "restore_running",
    );
    drop(held);
    assert!(!w.file().exists());
}

#[test]
fn a_library_change_that_moves_only_counts_does_not_refuse_activation() {
    let w = World::intelligent(1);
    let digest = w.preview().digest;
    w.album("a900");
    w.sql("UPDATE albums SET missing_since = 't' WHERE id = 'a000'");
    let status = w.app.ops().automation().activate(&digest).unwrap();
    assert_eq!(status.status, RuleStatus::Active);
}

#[test]
fn activating_changes_no_album_and_looks_nothing_up() {
    let w = World::intelligent(3);
    let lib = files(Path::new(&w.lib));
    let before = w.tables();
    w.activate();
    assert!(w.app.bus().wait_background_idle(Duration::from_secs(30)));
    assert_eq!(files(Path::new(&w.lib)), lib);
    let changed: Vec<String> = w
        .tables()
        .into_iter()
        .filter(|row| !before.contains(row))
        .collect();
    assert!(changed.is_empty(), "{changed:?}");
}

// ---------- pause, resume, deactivate ----------

#[test]
fn pause_needs_active() {
    let w = World::intelligent(1);
    let ops = w.app.ops();
    w.refused(ops.automation().pause(), "not_active");
    w.activate();
    ops.automation().pause().unwrap();
    w.refused(ops.automation().pause(), "not_active");
}

#[test]
fn resume_needs_paused() {
    let w = World::active(1);
    let ops = w.app.ops();
    w.refused(ops.automation().resume(), "not_paused");
    ops.automation().pause().unwrap();
    assert_eq!(
        ops.automation().resume().unwrap().status,
        RuleStatus::Active
    );
}

#[test]
fn resume_after_a_lapse_is_refused() {
    let w = World::active(1);
    let ops = w.app.ops();
    ops.automation().pause().unwrap();
    w.mode("assisted");
    w.mode("intelligent");
    w.refused(ops.automation().resume(), "not_paused");
    assert_eq!(w.status(), RuleStatus::Lapsed(LapsedReason::ModeChanged));
    // Activating again is what brings it back.
    assert_eq!(w.activate().status, RuleStatus::Active);
}

// The database of a restore under way can say anything (here that the rule is
// not available): pausing goes by the consent alone, at once.
#[test]
fn pausing_during_a_restore_goes_by_the_consent_alone() {
    let w = World::active(1);
    let replacing = w.app.0.db_gate.write().unwrap();
    w.sql("UPDATE settings SET value = 'assisted' WHERE key = 'cleanup_mode'");
    let rule = w.app.ops();
    rule.automation().pause().unwrap();
    assert_eq!(w.consent()["state"], "paused");
    w.refused(rule.automation().pause(), "not_active");
    rule.automation().deactivate().unwrap();
    assert!(!w.file().exists());
    drop(replacing);
}

#[test]
fn deactivate_removes_consent() {
    let w = World::active(1);
    let ops = w.app.ops();
    assert_eq!(
        ops.automation().deactivate().unwrap().status,
        RuleStatus::NotActivated
    );
    assert!(!w.file().exists());
    ops.automation().deactivate().unwrap();
}

#[test]
fn each_change_publishes_settings_changed_automation() {
    let w = World::intelligent(1);
    let seen = settings_events(&w.app);
    let taken = || {
        assert!(w.app.bus().wait_background_idle(Duration::from_secs(30)));
        std::mem::take(&mut *seen.lock().unwrap())
    };
    let ops = w.app.ops();
    let one = vec![vec!["automation".to_string()]];
    w.activate();
    assert_eq!(taken(), one);
    ops.automation().pause().unwrap();
    assert_eq!(taken(), one);
    ops.automation().resume().unwrap();
    assert_eq!(taken(), one);
    ops.automation().deactivate().unwrap();
    assert_eq!(taken(), one);
    ops.automation().deactivate().unwrap();
    assert!(taken().is_empty());
    w.activate();
    taken();
    w.mode("manual");
    assert_eq!(
        taken(),
        [
            vec!["automation".to_string()],
            vec!["cleanup_mode".to_string()]
        ]
    );
}

// ---------- lapses ----------

#[test]
fn a_restore_lapses_consent() {
    let w = World::active(1);
    let ops = w.app.ops();
    let made = ops.database().create_snapshot().unwrap();
    let seen = settings_events(&w.app);
    ops.database().restore_snapshot(&made.filename).unwrap();
    assert!(w.app.bus().wait_background_idle(Duration::from_secs(30)));
    assert_eq!(w.consent()["state"], "lapsed");
    assert!(
        seen.lock()
            .unwrap()
            .contains(&vec!["automation".to_string()])
    );
    w.refused(ops.automation().resume(), "not_paused");
}

#[test]
fn a_restored_database_with_the_mode_on_does_not_bring_consent_back() {
    let w = World::active(1);
    let ops = w.app.ops();
    // The snapshot holds the mode; consent is not in it.
    let made = ops.database().create_snapshot().unwrap();
    ops.automation().deactivate().unwrap();
    ops.database().restore_snapshot(&made.filename).unwrap();
    assert_eq!(w.status(), RuleStatus::NotActivated);
    w.activate();
    ops.database().restore_snapshot(&made.filename).unwrap();
    assert_eq!(w.status(), RuleStatus::Lapsed(LapsedReason::Restored));
}

#[test]
fn another_library_folder_lapses_consent() {
    let w = World::active(1);
    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let ops = w.app.ops();
    ops.library()
        .set_library_dir(other.to_str().unwrap())
        .unwrap();
    ops.library().set_library_dir(&w.lib).unwrap();
    // Coming back does not revive it.
    assert_eq!(w.status(), RuleStatus::Lapsed(LapsedReason::LibraryChanged));
}

#[test]
fn the_same_folder_respelled_does_not() {
    let w = World::active(1);
    let respelled = format!("{}/./", w.lib);
    w.app.ops().library().set_library_dir(&respelled).unwrap();
    assert_eq!(w.status(), RuleStatus::Active);
}

#[test]
fn leaving_the_mode_lapses_and_returning_does_not_revive() {
    for other in ["assisted", "manual"] {
        let w = World::active(1);
        w.mode(other);
        assert_eq!(w.consent()["state"], "lapsed");
        assert_eq!(w.consent()["lapsed_reason"], "mode_changed");
        w.mode("intelligent");
        assert_eq!(w.status(), RuleStatus::Lapsed(LapsedReason::ModeChanged));
    }
}

#[test]
fn a_crash_between_the_lapse_and_the_mode_leaves_consent_lapsed() {
    let w = World::active(1);
    // The mode cannot be stored: what was written before it stays.
    w.sql(
        "CREATE TRIGGER stop BEFORE UPDATE ON settings WHEN new.key = 'cleanup_mode'
         BEGIN SELECT RAISE(ABORT, 'stopped'); END",
    );
    assert!(w.app.ops().settings().set_cleanup_mode("manual").is_err());
    w.sql("DROP TRIGGER stop");
    assert_eq!(w.status(), RuleStatus::Lapsed(LapsedReason::ModeChanged));
}

#[test]
fn a_change_made_while_closed_is_found_at_start() {
    let w = World::active(1);
    let mut file = w.consent();
    file["library_epoch"] = serde_json::json!("another");
    std::fs::write(w.file(), serde_json::to_vec(&file).unwrap()).unwrap();
    let World { app, scratch, lib } = w;
    drop(app);
    let app = App::builder(&scratch.config)
        .secrets(Arc::new(MemoryStore::new()))
        .network(Network::Offline)
        .build()
        .unwrap();
    let w = World { app, scratch, lib };
    assert_eq!(w.consent()["state"], "lapsed");
}

// ---------- the mode alone, and what assistants get ----------

/// What the several-album operations, a preview, an approved save and a scan
/// answer and leave behind in `mode`, by album title; and the requests sent.
fn observed(mode: &str) -> BTreeMap<String, Vec<String>> {
    use fixture::{ALBUMS, NIGHT, SUNDAY, TIDES, album_dir, build_library, release_id};
    let stub = Arc::new(fixture::stub());
    let transport = stub.clone();
    let (app, scratch) = common::app_quiet_pool(|b| {
        b.network(Network::Live(transport.clone())).fingerprinting(
            musaic_services::production::Fingerprinting::Local(Arc::new(common::Fixed)),
        )
    });
    let lib = musaic_scan::py_resolve(scratch.tmp.path()).join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    build_library(&lib);
    let settle = || {
        until("work to end", || app.gate().snapshot() == (0, false));
        assert!(app.bus().wait_background_idle(Duration::from_secs(60)));
    };
    let ops = app.ops();
    ops.library()
        .set_library_dir(lib.to_str().unwrap())
        .unwrap();
    assert!(common::scan(&app, false).count() > ALBUMS.len());
    settle();
    common::wait_for_fingerprints(&app);
    fixture::store_matches(&musaic_db::open_connection(app.db_path()).unwrap(), &lib);
    when_free(|| ops.settings().set_cleanup_mode(mode));
    let id = |title: &str| musaic_core::album_id(&album_dir(&lib, title).to_string_lossy());
    let mut out = BTreeMap::new();
    for title in [NIGHT, SUNDAY, TIDES] {
        when_free(|| ops.editions().look_up(&id(title), ""));
    }
    settle();
    for c in ops.checks().list().unwrap() {
        when_free(|| ops.checks().run(c.check_id(), "all", None));
    }
    settle();
    let preview = ops
        .editions()
        .preview(
            &id(TIDES),
            &musaic_app::ops::editions::PreviewRequest {
                release_id: release_id(TIDES),
                ..Default::default()
            },
        )
        .unwrap();
    out.insert(
        "preview".into(),
        preview
            .changes
            .iter()
            .map(|c| format!("{:?} {}", c.kind, c.ticked))
            .collect(),
    );
    let fix = when_free(|| {
        ops.fixes().quick_fix_all(
            "unidentified-album",
            common::bulk_run(&app, "unidentified-album", false),
            &mut |_| musaic_app::ops::events::Listening::Yes,
        )
    });
    out.insert("fix all".into(), vec![format!("{fix:?}")]);
    settle();
    let page = when_free(|| {
        ops.batches()
            .prepare(&musaic_app::ops::batches::PrepareBatch {
                scope: "all".into(),
                ..Default::default()
            })
    });
    out.insert(
        "batch".into(),
        page.members
            .iter()
            .map(|m| {
                let changes: Vec<String> =
                    m.changes.iter().map(|c| format!("{:?}", c.kind)).collect();
                format!("{} {changes:?}", m.title)
            })
            .chain([format!("{:?}", page.totals.albums)])
            .collect(),
    );
    let approved = when_free(|| {
        ops.batches().approve(
            &page.id,
            &musaic_app::ops::batches::ApproveBatch {
                request_key: "batch-key-0001".into(),
                totals_digest: page.totals.digest.clone(),
            },
        )
    });
    until("the run", || {
        ops.batches().get(&approved.batch_id).unwrap().run.state
            != musaic_app::ops::batches::BatchState::Running
    });
    settle();
    out.insert(
        "saves".into(),
        ops.batches()
            .get(&approved.batch_id)
            .unwrap()
            .members
            .iter()
            .map(|m| format!("{} {:?} {:?}", m.member.title, m.outcome, m.reason))
            .collect(),
    );
    assert!(common::scan(&app, false).count() > 0);
    settle();
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    let rows = |sql: &str| -> Vec<String> {
        conn.prepare(sql)
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    out.insert(
        "matches".into(),
        rows(
            "SELECT dir_name || ' ' || COALESCE(mb_release_group_mbid, '-') || ' ' || \
             COALESCE(mb_release_mbid, '-') || ' ' || mb_anchor_chosen FROM albums ORDER BY 1",
        ),
    );
    out.insert(
        "confirmed".into(),
        rows(
            "SELECT a.dir_name || ' ' || r.confirmed_by FROM release_confirmations r \
             JOIN albums a ON a.id = r.album_id ORDER BY 1",
        ),
    );
    out.insert(
        "runs".into(),
        rows("SELECT COUNT(*) || '' FROM automation_runs"),
    );
    let sent: BTreeSet<String> = stub.sent().into_iter().collect();
    out.insert("sent".into(), sent.into_iter().collect());
    out
}

#[test]
fn intelligent_alone_behaves_as_assisted() {
    let assisted = observed("assisted");
    let intelligent = observed("intelligent");
    assert_eq!(intelligent, assisted);
    assert!(
        assisted["confirmed"]
            .iter()
            .all(|r| r.ends_with(" collector"))
    );
    assert_eq!(assisted["runs"], ["0"]);
}

#[test]
fn no_assistant_tool_reaches_the_rule() {
    assert_eq!(musaic_commands::REGISTRY.len(), 23);
    for tool in musaic_commands::REGISTRY {
        assert!(
            !tool.id.contains("automation") && !tool.id.contains("rule"),
            "{}",
            tool.id
        );
    }
    // That what an assistant proposes still waits for approval in this mode is
    // `research_needs_approval.rs`, which runs every mode.
}

// ---------- the history ----------

/// A ruled library whose one scan confirmed Alpha and left Twins.
fn ran() -> (world::World, String) {
    let w = world::World::ruled();
    w.invent("Alpha", rule::Kind::Unique);
    w.invent("Twins", rule::Kind::Twins);
    let scan = w.scan();
    w.ran(&scan);
    (w, scan)
}

#[test]
fn runs_are_listed_newest_first_with_true_counts() {
    let (w, first) = ran();
    w.invent("Bravo", rule::Kind::NoFit);
    let second = w.scan();
    w.ran(&second);
    let runs = w.app.ops().automation().runs().unwrap();
    let of: Vec<Option<&str>> = runs.iter().map(|r| r.scan_id.as_deref()).collect();
    assert_eq!(of, [Some(second.as_str()), Some(first.as_str())]);
    let c = runs[1].counts;
    assert_eq!((c.confirmed, c.not_unique, c.pending), (1, 1, 0));
    assert_eq!((runs[0].counts.confirmed, runs[0].counts.no_fit), (0, 1));
    assert!(
        runs.iter()
            .all(|r| r.state == RunState::Done && r.ended_at.is_some())
    );
}

#[test]
fn a_run_names_each_album_reason_and_evidence() {
    let (w, scan) = ran();
    let id = w.run_of(&scan).unwrap().id;
    let detail = w.app.ops().automation().run(&id).unwrap();
    assert_eq!(detail.digest, None);
    let alpha = detail.albums.iter().find(|a| a.title == "Alpha").unwrap();
    assert_eq!(alpha.outcome, Some(RunOutcome::Confirmed));
    assert_eq!(alpha.artist, rule::ARTIST);
    assert_eq!(alpha.release_mbid, Some(rule::release_id("Alpha", 2)));
    let evidence = alpha.evidence.as_ref().unwrap();
    assert_eq!(
        (evidence.title.as_str(), evidence.releases, evidence.tracks),
        ("Alpha", 2, 3)
    );
    assert!(
        evidence.agreed.iter().any(|a| a == "durations"),
        "{evidence:?}"
    );
    let twins = detail.albums.iter().find(|a| a.title == "Twins").unwrap();
    assert_eq!(twins.outcome, Some(RunOutcome::NotUnique));
    assert_eq!(twins.evidence, None);
}

#[test]
fn the_history_survives_a_restart() {
    let (mut w, _) = ran();
    let before = w.app.ops().automation().runs().unwrap();
    w.restart();
    assert_eq!(w.app.ops().automation().runs().unwrap(), before);
}

#[test]
fn a_removed_album_keeps_its_title_in_the_history() {
    let (w, scan) = ran();
    let id = w.id(&rule::dir("Alpha"));
    musaic_db::albums::delete_album(&w.conn(), &id).unwrap();
    let run = w.run_of(&scan).unwrap().id;
    let detail = w.app.ops().automation().run(&run).unwrap();
    let alpha = detail.albums.iter().find(|a| a.title == "Alpha").unwrap();
    assert_eq!(alpha.album_id, None);
    assert_eq!(alpha.outcome, Some(RunOutcome::Confirmed));
}

#[test]
fn an_unknown_run_is_gone() {
    let w = World::active(1);
    let got = w.app.ops().automation().run("no-such-run");
    assert!(
        matches!(
            &got,
            Err(OpError::NotFound {
                details: Some(Details::Automation { reason: "run_gone" }),
                ..
            })
        ),
        "{got:?}"
    );
}

#[test]
fn the_scan_summary_and_records_name_their_run() {
    let (w, scan) = ran();
    let run = w.run_of(&scan).unwrap().id;
    let summary = w.app.ops().scan().summary().unwrap().unwrap();
    let automation = summary.automation.unwrap();
    assert_eq!(automation.run_id, run);
    assert_eq!(automation.state, RunState::Done);
    assert_eq!((automation.confirmed, automation.not_confirmed), (1, 1));
    let records = w.app.ops().scan().records().unwrap();
    assert_eq!(records[0].automation.as_ref().unwrap().run_id, run);
}
