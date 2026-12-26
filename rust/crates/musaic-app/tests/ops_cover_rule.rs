//! The `cover_rule` operations (spec 021): the status, the preview, and
//! consent given, paused, resumed, withdrawn and lapsed. Invented albums as
//! rows; nothing goes to the network.

mod common;
#[path = "../../musaic-services/tests/common/batch.rs"]
mod fixture;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use common::{FakeClock, Scratch, app_with, hold_restore};
use musaic_app::App;
use musaic_app::ops::cover_rule::{Preview, RuleState, Status};
use musaic_app::ops::{Details, OpError};
use musaic_db::cover_runs::Reason;
use musaic_events::{Event, EventKind, Subscriber, Topic};
use rusqlite::params;

const FILE: &str = "cover-rule.json";

struct World {
    app: App,
    scratch: Scratch,
    lib: String,
}

impl World {
    fn bare() -> World {
        let clock = FakeClock::new();
        let (app, scratch) = app_with(move |b| b.clock(clock.wall()));
        World {
            app,
            scratch,
            lib: String::new(),
        }
    }

    /// A library folder with one album, in Assisted.
    fn new() -> World {
        let mut w = World::bare();
        let lib = w.scratch.tmp.path().join("music");
        std::fs::create_dir_all(&lib).unwrap();
        w.app
            .ops()
            .library()
            .set_library_dir(lib.to_str().unwrap())
            .unwrap();
        w.lib = w.app.library_dir().unwrap();
        let dir = Path::new(&w.lib).join("a000");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("01 One.flac"), b"not audio").unwrap();
        let conn = musaic_db::open_connection(w.app.db_path()).unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO libraries (path) VALUES (?1)",
            [&w.lib],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO albums (id, library_path, path, dir_name, artist, title, track_count) \
             VALUES ('a000', ?1, ?2, 'a000', 'Artist', 'Title', 1)",
            params![w.lib, dir.to_str().unwrap()],
        )
        .unwrap();
        w
    }

    fn active() -> World {
        let w = World::new();
        w.activate();
        w
    }

    fn mode(&self, mode: &str) {
        self.app.ops().settings().set_cleanup_mode(mode).unwrap();
    }

    fn preview(&self) -> Preview {
        self.app.ops().cover_rule().preview().unwrap()
    }

    fn activate(&self) -> Status {
        let digest = self.preview().digest;
        self.app.ops().cover_rule().activate(&digest).unwrap()
    }

    fn status(&self) -> Status {
        self.app.ops().cover_rule().status().unwrap()
    }

    fn state(&self) -> (RuleState, Option<&'static str>) {
        let s = self.status();
        (s.state, s.reason)
    }

    fn file(&self) -> PathBuf {
        self.scratch.config.join(FILE)
    }

    fn consent(&self) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(self.file()).unwrap()).unwrap()
    }

    /// Every library file's bytes and time, and each folder's time.
    fn library(&self) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
        let mut out = BTreeMap::new();
        let mut dirs = vec![PathBuf::from(&self.lib)];
        while let Some(dir) = dirs.pop() {
            let time = std::fs::metadata(&dir).unwrap().modified().unwrap();
            out.insert(dir.clone(), (Vec::new(), time));
            for e in std::fs::read_dir(&dir).unwrap() {
                let e = e.unwrap();
                if e.file_type().unwrap().is_dir() {
                    dirs.push(e.path());
                } else {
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

    /// Every row of the albums table and of the runs.
    fn rows(&self) -> Vec<String> {
        let c = musaic_db::open_connection(self.app.db_path()).unwrap();
        let mut out = Vec::new();
        for table in ["albums", "cover_runs", "cover_run_albums", "check_findings"] {
            let mut stmt = c.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let n = stmt.column_count();
            let rows = stmt
                .query_map([], |r| {
                    let mut row = String::from(table);
                    for i in 0..n {
                        row.push_str(&format!("|{:?}", r.get::<_, rusqlite::types::Value>(i)?));
                    }
                    Ok(row)
                })
                .unwrap();
            out.extend(rows.map(Result::unwrap));
        }
        out
    }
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

fn refused(result: Result<Status, OpError>, want: &str) {
    match result {
        Err(OpError::Conflict {
            details: Some(Details::CoverRule { reason }),
            ..
        }) => assert_eq!(reason, want),
        other => panic!("expected {want}: {other:?}"),
    }
}

// ---------- status ----------

#[test]
fn status_off() {
    let w = World::new();
    let s = w.status();
    assert_eq!((s.state, s.reason), (RuleState::Off, None));
    assert_eq!(s.rule.id, "add-missing-front-cover");
    assert_eq!(s.rule.version, 1);
    assert_eq!(s.activated_at, None);
    assert_eq!((s.recovery.bytes, s.recovery.runs), (0, 0));
    assert!(s.lists.is_empty());
    assert!(!w.file().exists());
}

#[test]
fn status_active() {
    let w = World::new();
    let s = w.activate();
    assert_eq!(s.state, RuleState::Active);
    assert!(s.activated_at.is_some());
    assert_eq!(w.consent()["state"], "active");
    assert_eq!(w.consent()["rule"]["id"], "add-missing-front-cover");
}

#[test]
fn status_paused() {
    let w = World::active();
    let s = w.app.ops().cover_rule().pause().unwrap();
    assert_eq!(s.state, RuleState::Paused);
    assert_eq!(w.state(), (RuleState::Paused, None));
}

#[test]
fn status_lapsed_restored() {
    let w = World::active();
    let ops = w.app.ops();
    let made = ops.database().create_snapshot().unwrap();
    ops.database().restore_snapshot(&made.filename).unwrap();
    assert_eq!(w.state(), (RuleState::Lapsed, Some("restored")));
    assert_eq!(w.consent()["lapsed_reason"], "restored");
}

#[test]
fn status_lapsed_library_changed() {
    let w = World::active();
    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    w.app
        .ops()
        .library()
        .set_library_dir(other.to_str().unwrap())
        .unwrap();
    assert_eq!(w.state(), (RuleState::Lapsed, Some("library_changed")));
    assert_eq!(w.consent()["lapsed_reason"], "library_changed");
}

#[test]
fn status_lapsed_mode_changed() {
    let w = World::active();
    w.mode("manual");
    w.mode("assisted");
    assert_eq!(w.state(), (RuleState::Lapsed, Some("mode_changed")));
}

#[test]
fn status_lapsed_rule_changed() {
    let w = World::active();
    let mut file = w.consent();
    file["rule"]["version"] = serde_json::json!(0);
    std::fs::write(w.file(), serde_json::to_vec(&file).unwrap()).unwrap();
    assert_eq!(w.state(), (RuleState::Lapsed, Some("rule_changed")));
}

#[test]
fn status_unavailable_in_manual_with_the_reason() {
    let w = World::new();
    w.mode("manual");
    assert_eq!(w.state(), (RuleState::Unavailable, Some("manual")));
}

#[test]
fn status_unreadable() {
    let w = World::new();
    std::fs::write(w.file(), b"not json").unwrap();
    assert_eq!(w.state(), (RuleState::Unreadable, None));
}

#[test]
fn status_and_preview_write_nothing() {
    let w = World::new();
    let events = settings_events(&w.app);
    let (files, rows) = (w.library(), w.rows());
    w.status();
    w.preview();
    assert_eq!(w.library(), files);
    assert_eq!(w.rows(), rows);
    assert!(!w.file().exists());
    assert!(!w.scratch.config.join("cover-runs").exists());
    assert!(events.lock().unwrap().is_empty());
}

// ---------- preview ----------

#[test]
fn preview_names_eligibility_evidence_embedding_sidecar_recovery_timing_and_every_left_out_reason()
{
    let w = World::new();
    let p = w.preview();
    for (list, term) in [
        (&p.eligibility, "chosen_release"),
        (&p.eligibility, "no_art"),
        (&p.eligibility, "no_cover_file"),
        (&p.evidence, "front_image_of_exact_release"),
        (&p.effects, "embeds_front_picture_in_every_track"),
        (&p.effects, "writes_cover_jpg_in_album_folder"),
        (&p.recovery, "stored_before_first_write"),
        (&p.recovery, "kept_in_config_folder"),
        (&p.recovery, "bounded_by_free_space"),
        (&p.timing, "after_scan"),
        (&p.timing, "prepare_now"),
    ] {
        assert!(list.contains(&term), "{term}: {list:?}");
    }
    assert!(!p.limits.is_empty() && !p.stops.is_empty());
    assert_eq!(p.reasons.len(), Reason::ALL.len());
    for reason in Reason::ALL {
        let words = p
            .reasons
            .iter()
            .find(|(code, _)| *code == reason.as_str())
            .map(|(_, words)| *words);
        assert!(words.is_some_and(|w| !w.is_empty()), "{reason:?}");
    }
    assert!(Path::new(&p.recovery_location).ends_with("cover-runs"));
    assert!(!p.digest.is_empty());
}

#[test]
fn preview_says_nothing_is_written_before_an_approval() {
    let p = World::new().preview();
    assert!(p.never.contains(&"writes_before_approval"));
    assert!(p.timing.contains(&"writes_only_after_approval"));
}

#[test]
fn no_text_claims_every_change_can_be_undone() {
    let p = World::new().preview();
    assert!(p.limits.contains(&"not_every_change_can_be_restored"));
    for (_, words) in &p.reasons {
        let words = words.to_lowercase();
        for claim in ["undone", "undo", "reversible", "always be restored"] {
            assert!(!words.contains(claim), "{words}");
        }
    }
}

// ---------- consent ----------

#[test]
fn activate_needs_the_previewed_digest() {
    let w = World::new();
    refused(w.app.ops().cover_rule().activate("stale"), "rule_changed");
    assert!(!w.file().exists());
}

#[test]
fn activate_is_refused_in_manual() {
    let w = World::new();
    let digest = w.preview().digest;
    w.mode("manual");
    refused(w.app.ops().cover_rule().activate(&digest), "mode_manual");
    assert!(!w.file().exists());
}

#[test]
fn activate_needs_a_library() {
    let w = World::bare();
    refused(w.app.ops().cover_rule().activate("x"), "no_library");
    assert!(w.app.ops().cover_rule().preview().is_err());
}

#[test]
fn activate_is_refused_during_a_restore() {
    let w = World::new();
    let digest = w.preview().digest;
    let held = hold_restore(&w.app);
    refused(
        w.app.ops().cover_rule().activate(&digest),
        "restore_running",
    );
    drop(held);
    assert!(!w.file().exists());
}

#[test]
fn activating_writes_no_library_file_and_no_catalog_row() {
    let w = World::new();
    let (files, rows) = (w.library(), w.rows());
    w.activate();
    assert_eq!(w.library(), files);
    assert_eq!(w.rows(), rows);
}

#[test]
fn activating_one_rule_leaves_the_other_as_it_is() {
    let w = World::new();
    w.mode("intelligent");
    let ops = w.app.ops();
    let digest = ops.automation().preview().unwrap().digest;
    ops.automation().activate(&digest).unwrap();
    let release = w.scratch.config.join("automation.json");
    let before = std::fs::read(&release).unwrap();
    w.activate();
    ops.cover_rule().pause().unwrap();
    ops.cover_rule().deactivate().unwrap();
    assert_eq!(std::fs::read(&release).unwrap(), before);

    w.activate();
    let cover = std::fs::read(w.file()).unwrap();
    ops.automation().deactivate().unwrap();
    assert_eq!(std::fs::read(w.file()).unwrap(), cover);
}

#[test]
fn pause_needs_active() {
    let w = World::new();
    refused(w.app.ops().cover_rule().pause(), "not_active");
    w.activate();
    w.app.ops().cover_rule().pause().unwrap();
    refused(w.app.ops().cover_rule().pause(), "not_active");
}

#[test]
fn resume_needs_paused() {
    let w = World::active();
    refused(w.app.ops().cover_rule().resume(), "not_paused");
    w.app.ops().cover_rule().pause().unwrap();
    let s = w.app.ops().cover_rule().resume().unwrap();
    assert_eq!(s.state, RuleState::Active);
}

#[test]
fn deactivate_removes_consent() {
    let w = World::active();
    let s = w.app.ops().cover_rule().deactivate().unwrap();
    assert_eq!(s.state, RuleState::Off);
    assert!(!w.file().exists());
}

#[test]
fn each_change_publishes_settings_changed_cover_rule() {
    let w = World::new();
    let events = settings_events(&w.app);
    w.activate();
    let ops = w.app.ops();
    ops.cover_rule().pause().unwrap();
    ops.cover_rule().resume().unwrap();
    ops.cover_rule().deactivate().unwrap();
    assert_eq!(
        *events.lock().unwrap(),
        vec![vec!["cover_rule".to_owned()]; 4]
    );
}

// ---------- lapses ----------

#[test]
fn a_restore_lapses_the_cover_consent() {
    let w = World::active();
    let ops = w.app.ops();
    let made = ops.database().create_snapshot().unwrap();
    ops.database().restore_snapshot(&made.filename).unwrap();
    assert_eq!(w.consent()["state"], "lapsed");
}

#[test]
fn another_library_folder_lapses_it() {
    let w = World::active();
    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    w.app
        .ops()
        .library()
        .set_library_dir(other.to_str().unwrap())
        .unwrap();
    assert_eq!(w.consent()["state"], "lapsed");
}

#[test]
fn the_same_folder_respelled_does_not() {
    let w = World::active();
    let respelled = format!("{}/./", w.lib);
    w.app.ops().library().set_library_dir(&respelled).unwrap();
    assert_eq!(w.state(), (RuleState::Active, None));
}

#[test]
fn changing_to_manual_lapses_it_before_the_mode_is_stored() {
    let w = World::active();
    let conn = musaic_db::open_connection(w.app.db_path()).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER refuse_mode BEFORE INSERT ON settings WHEN NEW.key = 'cleanup_mode' \
         BEGIN SELECT RAISE(ABORT, 'no'); END;",
    )
    .unwrap();
    assert!(w.app.ops().settings().set_cleanup_mode("manual").is_err());
    assert_eq!(w.consent()["state"], "lapsed");
    assert_eq!(w.consent()["lapsed_reason"], "mode_changed");
}

#[test]
fn returning_from_manual_does_not_revive_it() {
    let w = World::active();
    w.mode("manual");
    assert_eq!(w.consent()["state"], "lapsed");
    w.mode("assisted");
    assert_eq!(w.state(), (RuleState::Lapsed, Some("mode_changed")));
    refused(w.app.ops().cover_rule().resume(), "not_paused");
}

#[test]
fn leaving_intelligent_for_assisted_lapses_only_the_release_rule() {
    let w = World::new();
    w.mode("intelligent");
    let ops = w.app.ops();
    let digest = ops.automation().preview().unwrap().digest;
    ops.automation().activate(&digest).unwrap();
    w.activate();
    w.mode("assisted");
    assert_eq!(w.state(), (RuleState::Active, None));
    let release: serde_json::Value =
        serde_json::from_slice(&std::fs::read(w.scratch.config.join("automation.json")).unwrap())
            .unwrap();
    assert_eq!(release["state"], "lapsed");
}

#[test]
fn no_assistant_tool_reaches_the_rule() {
    let tools = &musaic_commands::REGISTRY;
    assert_eq!(tools.len(), 23);
    for tool in tools {
        let name = tool.id.to_lowercase();
        assert!(
            !name.contains("cover_rule") && !name.contains("coverrule"),
            "{name}"
        );
    }
}

// ---------- what holds an album, and unfinished checks ----------

mod holds {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use musaic_app::ops::OpError;
    use musaic_app::ops::album_saves::Approve;
    use musaic_app::ops::batches::{ApproveBatch, PrepareBatch};
    use musaic_app::ops::cover_rule::Assessment;
    use musaic_app::ops::editions::PreviewRequest;
    use musaic_app::{App, AppBuilder};
    use musaic_db::cover_runs::Reason;
    use musaic_net::{Request, Response, Transport, TransportError};
    use musaic_services::album_save::StopAt;
    use musaic_services::production::Network;

    use crate::common;
    use crate::fixture::*;

    /// The stub, whose full-size covers can be kept waiting.
    struct Gated(Arc<Stub>, Arc<AtomicBool>);

    impl Transport for Gated {
        fn send(&self, request: &Request) -> Result<Response, TransportError> {
            let deadline = Instant::now() + Duration::from_secs(60);
            while request.url().contains("coverartarchive")
                && self.1.load(Ordering::SeqCst)
                && Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.0.send(request)
        }
    }

    struct World {
        app: App,
        _scratch: common::Scratch,
        lib: PathBuf,
        hold: Arc<AtomicBool>,
    }

    fn until(what: &str, mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !ready() {
            assert!(Instant::now() < deadline, "{what}: never");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn when_free<T>(mut op: impl FnMut() -> Result<T, OpError>) -> T {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            match op() {
                Ok(v) => return v,
                Err(OpError::Busy { .. }) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => panic!("the operation failed: {e:?}"),
            }
        }
    }

    impl World {
        fn new(more: impl FnOnce(AppBuilder) -> AppBuilder) -> World {
            let hold = Arc::new(AtomicBool::new(false));
            let transport: Arc<dyn Transport + Send + Sync> =
                Arc::new(Gated(Arc::new(stub()), hold.clone()));
            let (app, scratch) =
                common::app_quiet_pool(|b| more(b.network(Network::Live(transport))));
            let lib = musaic_scan::py_resolve(scratch.tmp.path()).join("lib");
            std::fs::create_dir_all(&lib).unwrap();
            build_library(&lib);
            app.ops()
                .library()
                .set_library_dir(lib.to_str().unwrap())
                .unwrap();
            assert!(common::scan(&app, false).count() > 0);
            common::wait_for_fingerprints(&app);
            store_matches(&musaic_db::open_connection(app.db_path()).unwrap(), &lib);
            let w = World {
                app,
                _scratch: scratch,
                lib,
                hold,
            };
            w.settle();
            w
        }

        fn settle(&self) {
            until("the work", || self.app.gate().snapshot() == (0, false));
        }

        fn id(&self, title: &str) -> String {
            musaic_core::album_id(&album_dir(&self.lib, title).to_string_lossy())
        }

        /// A release chosen for the album, as a collector's.
        fn choose(&self, id: &str) {
            musaic_db::open_connection(self.app.db_path())
                .unwrap()
                .execute(
                    "UPDATE albums SET mb_anchor_chosen = 1, \
                         mb_release_mbid = '11111111-2222-4333-8444-555555555555' \
                     WHERE id = ?1",
                    [id],
                )
                .unwrap();
        }

        fn left(&self, id: &str) -> Reason {
            match self.app.ops().cover_rule().assess(id).unwrap() {
                Assessment::Left(reason) => reason,
                other => panic!("{other:?}"),
            }
        }

        fn run_checks(&self) {
            for c in self.app.ops().checks().list().unwrap() {
                when_free(|| self.app.ops().checks().run(c.check_id(), "all", None));
            }
            self.settle();
        }

        /// Approve a batch of everything that has something to save; with
        /// `hold`, its run waits at its first cover.
        fn batch(&self, hold: bool) -> Vec<String> {
            for title in [NIGHT, SUNDAY, TIDES] {
                self.app
                    .ops()
                    .editions()
                    .look_up(&self.id(title), "")
                    .unwrap();
            }
            self.settle();
            self.run_checks();
            let page = when_free(|| {
                self.app.ops().batches().prepare(&PrepareBatch {
                    scope: "all".into(),
                    ..PrepareBatch::default()
                })
            });
            let members: Vec<String> = page.members.iter().map(|m| m.album_id.clone()).collect();
            self.hold.store(hold, Ordering::SeqCst);
            when_free(|| {
                self.app.ops().batches().approve(
                    &page.id,
                    &ApproveBatch {
                        request_key: "batch-key-0001".into(),
                        totals_digest: page.totals.digest.clone(),
                    },
                )
            });
            members
        }
    }

    #[test]
    fn held_by_a_save() {
        let w = World::new(|b| b.save_stop_at(StopAt::BeforeFirstWrite));
        let album = w.id(NIGHT);
        let ops = w.app.ops();
        let editions = ops.editions();
        editions.look_up(&album, "").unwrap();
        w.settle();
        let request = PreviewRequest {
            release_id: release_id(NIGHT),
            ..PreviewRequest::default()
        };
        let approval = editions
            .preview(&album, &request)
            .unwrap()
            .approval
            .expect("an approval");
        let approve = Approve {
            request_key: "request-0001".into(),
            preview: request,
            approval,
        };
        when_free(|| w.app.ops().album_saves().approve(&album, &approve));
        // The stopped save stays open.
        until("the save to stop", || w.app.gate().snapshot() == (0, false));
        w.choose(&album);
        assert_eq!(w.left(&album), Reason::Held);
    }

    #[test]
    fn held_by_a_conversion() {
        let w = World::new(|b| b);
        let album = w.id(NIGHT);
        w.choose(&album);
        let logs = musaic_services::multi_disc_convert::log_dir(w._scratch.config.as_path());
        std::fs::create_dir_all(&logs).unwrap();
        musaic_fsops::conversion_log::Record {
            path: logs.join("invented.json"),
            kind: "folder".into(),
            started_at: "2030-01-01T00:00:00Z".into(),
            finished_at: None,
            library_path: w.lib.to_string_lossy().into_owned(),
            album_id_before: album.clone(),
            album_id_expected: album.clone(),
            album_id_after: None,
            folder_before: album_dir(&w.lib, NIGHT).to_string_lossy().into_owned(),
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
        assert_eq!(w.left(&album), Reason::Held);
    }

    #[test]
    fn held_by_a_running_batch() {
        let w = World::new(|b| b);
        let members = w.batch(true);
        assert!(members.len() > 1, "{members:?}");
        let last = members.last().unwrap();
        w.choose(last);
        let got = w.left(last);
        w.hold.store(false, Ordering::SeqCst);
        assert_eq!(got, Reason::Held);
        w.settle();
    }

    #[test]
    fn checks_unfinished() {
        let w = World::new(|b| b);
        let album = w.id(NIGHT);
        w.choose(&album);
        // No check has run.
        assert_eq!(w.left(&album), Reason::ChecksUnfinished);
        w.run_checks();
        let got = w.app.ops().cover_rule().assess(&album).unwrap();
        assert_ne!(got, Assessment::Left(Reason::ChecksUnfinished));
    }

    #[test]
    fn a_check_that_could_not_look_at_it() {
        let w = World::new(|b| b);
        let album = w.id(NIGHT);
        w.choose(&album);
        w.run_checks();
        // A run that could not look at the album records nothing for it.
        musaic_db::open_connection(w.app.db_path())
            .unwrap()
            .execute("DELETE FROM check_inputs WHERE album_id = ?1", [&album])
            .unwrap();
        assert_eq!(w.left(&album), Reason::ChecksUnfinished);
    }
}
