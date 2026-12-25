//! `research.after_scan_status`, `after_scan_enable` and `after_scan_disable`
//! (spec 019): the collector's choice, given, withdrawn and paused by itself.

mod common;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use musaic_app::App;
use musaic_app::ops::OpError;
use musaic_app::ops::error::Details;
use musaic_app::ops::research::{AfterScanState, AfterScanStatus, PausedReason};
use musaic_commands::{Decision, PermissionKind};
use musaic_db::delegated_work::BatchOrigin;
use musaic_events::{AgentWhat, Event, EventKind, Subscriber, Topic};
use musaic_secrets::MemoryStore;
use serde_json::Value;

const RESEARCH: &[PermissionKind] = &[PermissionKind::LibraryRead, PermissionKind::ProposalSubmit];

struct World {
    app: App,
    scratch: common::Scratch,
    store: Arc<MemoryStore>,
    lib: PathBuf,
}

fn build(config: &std::path::Path, store: Arc<MemoryStore>) -> App {
    App::builder(config)
        .secrets(Arc::new(MemoryStore::new()))
        .agent_secrets(store)
        .network(musaic_services::production::Network::Offline)
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false)
        .build()
        .expect("app builds")
}

/// An app with no library configured.
fn bare() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config");
    let store = Arc::new(MemoryStore::new());
    let app = build(&config, store.clone());
    let scratch = common::Scratch { tmp, config };
    let lib = scratch.tmp.path().join("library");
    World {
        app,
        scratch,
        store,
        lib,
    }
}

/// An app whose library folder is a small one of its own.
fn world() -> World {
    let w = bare();
    std::fs::create_dir_all(&w.lib).unwrap();
    w.choose(&w.lib);
    w
}

impl World {
    fn choose(&self, dir: &std::path::Path) {
        self.app
            .ops()
            .library()
            .set_library_dir(dir.to_str().unwrap())
            .unwrap();
    }

    fn pair(&self, name: &str, scopes: &[PermissionKind]) -> String {
        self.app
            .ops()
            .agent()
            .create_pairing(name, scopes)
            .unwrap()
            .pairing
            .id
    }

    fn status(&self) -> AfterScanStatus {
        self.app.ops().research().after_scan_status().unwrap()
    }

    fn enable(&self) -> AfterScanStatus {
        let fingerprint = self.status().assistants_fingerprint;
        self.app
            .ops()
            .research()
            .after_scan_enable(&fingerprint)
            .unwrap()
    }

    fn disable(&self) -> AfterScanStatus {
        self.app.ops().research().after_scan_disable().unwrap()
    }

    fn restart(&mut self) {
        self.app.shutdown();
        self.app = build(&self.scratch.config, self.store.clone());
    }

    fn file(&self) -> PathBuf {
        self.scratch.config.join("research-after-scan.json")
    }

    fn stored(&self) -> Option<Value> {
        let text = std::fs::read(self.file()).ok()?;
        Some(serde_json::from_slice(&text).unwrap())
    }

    fn stored_state(&self) -> Option<String> {
        Some(self.stored()?["state"].as_str().unwrap().to_owned())
    }

    fn conn(&self) -> rusqlite::Connection {
        musaic_db::open_connection(self.app.db_path()).unwrap()
    }

    fn count(&self, table: &str) -> i64 {
        self.conn()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    /// The preference is paused for `reason`, in the answer and in the file,
    /// and stays so after a restart.
    fn assert_paused(&mut self, reason: PausedReason) {
        let s = self.status();
        assert_eq!(
            (s.state, s.paused_reason),
            (AfterScanState::Paused, Some(reason))
        );
        assert_eq!(self.stored_state().as_deref(), Some("paused"));
        self.restart();
        let s = self.status();
        assert_eq!(
            (s.state, s.paused_reason),
            (AfterScanState::Paused, Some(reason))
        );
    }

    fn assert_on(&self) {
        let s = self.status();
        assert_eq!((s.state, s.paused_reason), (AfterScanState::On, None));
    }
}

/// The names published with `SettingsChanged`.
fn settings_changes(app: &App) -> Arc<Mutex<Vec<String>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let into = seen.clone();
    app.bus().register(
        Topic::Kind(EventKind::SettingsChanged),
        Subscriber::from_fn(move |event| {
            if let Event::SettingsChanged { keys } = event {
                into.lock().unwrap().extend(keys.clone());
            }
            Ok(())
        }),
    );
    seen
}

fn refusal(e: OpError) -> Details {
    match e {
        OpError::Conflict {
            details: Some(details),
            ..
        } => details,
        other => panic!("expected a conflict, got {other:?}"),
    }
}

#[test]
fn it_is_off_until_the_collector_turns_it_on() {
    let w = world();
    let s = w.status();
    assert_eq!(s.state, AfterScanState::Off);
    assert!(s.assistants.is_empty() && !s.can_enable && !s.unreadable);
    assert_eq!(s.consented_at, None);
    let e = w
        .app
        .ops()
        .research()
        .after_scan_enable(&s.assistants_fingerprint)
        .unwrap_err();
    assert_eq!(refusal(e), Details::NoAssistant);
    assert_eq!(w.stored(), None);

    // Pairing and granting the research rights turn nothing on.
    let id = w.pair("Helper", &[PermissionKind::LibraryRead]);
    assert!(!w.status().can_enable);
    w.app.ops().agent().grant_research_rights(&id).unwrap();
    let s = w.status();
    assert!(s.can_enable);
    assert_eq!(s.state, AfterScanState::Off);
    assert_eq!(s.assistants, [(id, "Helper".to_string())]);
    assert_eq!(w.stored(), None);
}

/// An upgraded database has no consent file, whatever it holds.
#[test]
fn an_upgraded_library_is_off() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config");
    std::fs::create_dir(&config).unwrap();
    std::fs::copy(
        musaic_testdata::public("db/v28-research.db"),
        config.join("library.db"),
    )
    .unwrap();
    let app = build(&config, Arc::new(MemoryStore::new()));
    let s = app.ops().research().after_scan_status().unwrap();
    assert_eq!(s.state, AfterScanState::Off);
    assert!(!config.join("research-after-scan.json").exists());
}

#[test]
fn enabling_records_what_was_agreed_and_queues_nothing() {
    let w = world();
    let id = w.pair("Helper", RESEARCH);
    assert!(w.status().never_scanned);
    let seen = settings_changes(&w.app);
    let s = w.enable();
    assert_eq!(s.state, AfterScanState::On);
    assert_eq!(*seen.lock().unwrap(), ["research_after_scan"]);
    let file = w.stored().unwrap();
    assert_eq!(file["state"], "on");
    assert_eq!(s.consented_at.as_deref(), file["consented_at"].as_str());
    let configured = w.app.ops().library().config().library_dir.unwrap();
    assert_eq!(file["library_path"], configured.as_str());
    assert_eq!(
        file["epoch"],
        musaic_db::delegated_work::epoch(&w.conn()).unwrap()
    );
    assert_eq!(file["assistants"][0]["pairing_id"], id.as_str());
    assert_eq!(
        file["assistants"][0]["rights"],
        serde_json::json!(["library.read", "proposal.submit"])
    );
    assert_eq!(w.count("delegated_work") + w.count("work_batches"), 0);

    // Agreeing again while it is on keeps the consent it has.
    w.enable();
    assert_eq!(w.stored().unwrap(), file);
}

#[test]
fn a_stale_fingerprint_is_refused_and_writes_nothing() {
    let w = world();
    w.pair("Helper", RESEARCH);
    let seen_by_collector = w.status().assistants_fingerprint;
    w.pair("Second", RESEARCH);
    let e = w
        .app
        .ops()
        .research()
        .after_scan_enable(&seen_by_collector)
        .unwrap_err();
    assert_eq!(refusal(e), Details::AssistantsChanged);
    assert_eq!(w.stored(), None);
}

#[test]
fn there_is_no_consent_without_a_library_folder() {
    let w = bare();
    w.pair("Helper", RESEARCH);
    let s = w.status();
    assert!(!s.can_enable && s.never_scanned);
    let e = w
        .app
        .ops()
        .research()
        .after_scan_enable(&s.assistants_fingerprint)
        .unwrap_err();
    assert!(matches!(e, OpError::NoLibrary { .. }), "{e:?}");
    assert_eq!(w.stored(), None);
}

#[test]
fn disabling_stops_at_once_and_leaves_what_is_queued() {
    let w = world();
    w.pair("Helper", RESEARCH);
    w.enable();
    w.conn()
        .execute_batch(
            "INSERT INTO delegated_work (id, group_id, kind, album_id, library_epoch,
                 base_revision, state, input_json, input_digest, created_at, updated_at,
                 available_at, max_attempts)
             VALUES ('w1', 'g1', 'metadata.identify', 'a', 'e', 'r', 'queued', '{}', 'd', 0, 0,
                 0, 3)",
        )
        .unwrap();
    let seen = settings_changes(&w.app);
    assert_eq!(w.disable().state, AfterScanState::Off);
    assert_eq!(w.stored(), None);
    assert_eq!(*seen.lock().unwrap(), ["research_after_scan"]);
    let state: String = w
        .conn()
        .query_row("SELECT state FROM delegated_work", [], |r| r.get(0))
        .unwrap();
    assert_eq!(state, "queued");
    // Off already: nothing changes.
    assert_eq!(w.disable().state, AfterScanState::Off);
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn the_two_writes_take_the_work_guard_and_the_read_does_not() {
    let w = world();
    w.pair("Helper", RESEARCH);
    let fingerprint = w.status().assistants_fingerprint;
    let guard = common::hold_restore(&w.app);
    let ops = w.app.ops();
    let busy = |e: OpError| matches!(e, OpError::Busy { .. });
    assert!(busy(
        ops.research().after_scan_enable(&fingerprint).unwrap_err()
    ));
    assert!(busy(ops.research().after_scan_disable().unwrap_err()));
    assert_eq!(w.status().state, AfterScanState::Off);
    drop(guard);
}

#[test]
fn it_is_independent_of_the_cleanup_mode() {
    let w = world();
    w.pair("Helper", RESEARCH);
    let mode = || w.app.ops().settings().cleanup_mode().unwrap();
    let set_mode = |m| w.app.ops().settings().set_cleanup_mode(m).unwrap();
    let chosen = set_mode("manual");
    w.enable();
    assert_eq!(mode(), chosen);
    set_mode("assisted");
    w.assert_on();
    let chosen = set_mode("manual");
    w.assert_on();
    w.disable();
    assert_eq!(mode(), chosen);
}

#[test]
fn a_revoked_assistant_pauses_it() {
    let mut w = world();
    let first = w.pair("Helper", RESEARCH);
    w.enable();
    // An assistant without research rights changes nothing.
    w.pair("Reader", &[PermissionKind::LibraryRead]);
    w.assert_on();
    let seen = settings_changes(&w.app);
    w.app.ops().agent().revoke_pairing(&first).unwrap();
    assert_eq!(w.stored_state().as_deref(), Some("paused"));
    assert_eq!(*seen.lock().unwrap(), ["research_after_scan"]);
    w.assert_paused(PausedReason::AssistantsChanged);
}

#[test]
fn a_new_eligible_assistant_pauses_it_until_agreed_again() {
    let mut w = world();
    w.pair("Helper", RESEARCH);
    w.enable();
    let consent = w.stored().unwrap()["consent_id"].clone();
    let second = w.pair("Second", RESEARCH);
    assert_eq!(w.stored_state().as_deref(), Some("paused"));
    // The same set again does not resume it.
    w.app.ops().agent().revoke_pairing(&second).unwrap();
    w.assert_paused(PausedReason::AssistantsChanged);
    w.enable();
    w.assert_on();
    assert_ne!(w.stored().unwrap()["consent_id"], consent);
}

#[test]
fn a_research_right_refused_pauses_it() {
    let mut w = world();
    let id = w.pair("Helper", RESEARCH);
    w.enable();
    let set = |w: &World, decision| {
        w.app
            .ops()
            .agent()
            .set_policy(&id, &[(PermissionKind::ProposalSubmit, decision)])
            .unwrap();
    };
    set(&w, Decision::Refuse);
    assert_eq!(w.stored_state().as_deref(), Some("paused"));
    set(&w, Decision::Allow);
    w.assert_paused(PausedReason::AssistantsChanged);
}

#[test]
fn a_right_granted_to_a_second_assistant_pauses_it() {
    let mut w = world();
    w.pair("Helper", RESEARCH);
    let reader = w.pair("Reader", &[PermissionKind::LibraryRead]);
    w.enable();
    w.app.ops().agent().grant_research_rights(&reader).unwrap();
    assert_eq!(w.stored_state().as_deref(), Some("paused"));
    w.assert_paused(PausedReason::AssistantsChanged);
}

#[test]
fn another_library_folder_pauses_it_and_the_old_one_does_not_resume_it() {
    let mut w = world();
    w.pair("Helper", RESEARCH);
    w.enable();
    // The same folder, chosen again and respelled.
    w.choose(&w.lib);
    w.assert_on();
    w.choose(&w.lib.join("."));
    w.assert_on();

    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir(&other).unwrap();
    w.choose(&other);
    assert_eq!(w.stored_state().as_deref(), Some("paused"));
    w.choose(&w.lib);
    w.assert_paused(PausedReason::LibraryChanged);
}

#[test]
fn a_restore_pauses_it_and_never_turns_it_on() {
    let mut w = world();
    w.pair("Helper", RESEARCH);
    let backup = |w: &World| {
        let made = w.app.ops().database().backup().unwrap();
        let kept = w.scratch.tmp.path().join(format!(
            "kept-{}.db",
            std::fs::read_dir(w.scratch.tmp.path()).unwrap().count()
        ));
        std::fs::copy(&made.file.path, &kept).unwrap();
        kept
    };
    let restore = |w: &World, from: &PathBuf| {
        w.app.ops().database().restore_from(from).unwrap();
    };
    let while_off = backup(&w);
    w.enable();
    let while_on = backup(&w);

    restore(&w, &while_on);
    assert_eq!(w.stored_state().as_deref(), Some("paused"));
    w.assert_paused(PausedReason::Restored);
    let while_paused = backup(&w);
    for from in [&while_off, &while_on, &while_paused] {
        restore(&w, from);
        assert_eq!(w.status().state, AfterScanState::Paused);
    }
    // Turned off, no backup brings it back.
    w.disable();
    for from in [&while_off, &while_on, &while_paused] {
        restore(&w, from);
        assert_eq!(w.status().state, AfterScanState::Off);
    }
}

#[test]
fn what_changed_while_the_app_was_closed_is_found_at_start() {
    let mut w = world();
    let id = w.pair("Helper", RESEARCH);
    w.enable();

    w.app.shutdown();
    musaic_db::agent::revoke_pairing(&w.conn(), &id, "2030-01-01T00:00:00Z").unwrap();
    w.app = build(&w.scratch.config, w.store.clone());
    assert_eq!(w.stored_state().as_deref(), Some("paused"));

    // The file edited by hand: an assistant it names is not there.
    w.pair("Again", RESEARCH);
    w.enable();
    w.app.shutdown();
    let mut file = w.stored().unwrap();
    file["assistants"][0]["pairing_id"] = "somebody-else".into();
    std::fs::write(w.file(), serde_json::to_vec(&file).unwrap()).unwrap();
    w.app = build(&w.scratch.config, w.store.clone());
    assert_eq!(w.stored_state().as_deref(), Some("paused"));

    // A file that cannot be read is off, and said to be so.
    std::fs::write(w.file(), "{").unwrap();
    w.restart();
    let s = w.status();
    assert_eq!((s.state, s.unreadable), (AfterScanState::Off, true));
    assert_eq!(std::fs::read(w.file()).unwrap(), b"{");
}

#[test]
fn reading_the_status_writes_nothing() {
    let w = world();
    let id = w.pair("Helper", RESEARCH);
    w.enable();
    // A change that no event announces: only the next read can see it.
    let c = w.conn();
    musaic_db::agent::revoke_pairing(&c, &id, "2030-01-01T00:00:00Z").unwrap();
    let file = std::fs::read(w.file()).unwrap();
    let watcher = w.conn();
    let version = || -> i64 {
        watcher
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .unwrap()
    };
    let before = version();
    let s = w.status();
    assert_eq!(
        (s.state, s.paused_reason),
        (
            AfterScanState::Paused,
            Some(PausedReason::AssistantsChanged)
        )
    );
    assert_eq!(std::fs::read(w.file()).unwrap(), file);
    assert_eq!(version(), before);
}

/// Three batches: two made after scans, one by a bulk fix.
fn batches(w: &World) {
    let conn = w.conn();
    let epoch = musaic_db::delegated_work::epoch(&conn).unwrap();
    for (batch, scan) in [("first", Some("s1")), ("second", Some("s2")), ("fix", None)] {
        for (state, n) in [("queued", 1), ("claimed", 2), ("awaiting_review", 3)] {
            let id = format!("{batch}-{n}");
            let new = musaic_db::delegated_work::NewBatch {
                id: batch,
                origin: match scan {
                    Some(_) => BatchOrigin::AfterScan,
                    None => BatchOrigin::FixAll,
                },
                check_id: None,
                scan_id: scan,
                started_at: 1,
            };
            let work = musaic_db::delegated_work::NewWork {
                id: &id,
                group_id: &id,
                kind: "metadata.identify",
                album_id: &id,
                base_revision: "r",
                input_json: "{}",
                input_digest: "d",
                max_attempts: 3,
            };
            musaic_db::delegated_work::enqueue_new(&conn, &work, &new, &epoch, None, None, 1)
                .unwrap();
            let lease = match state {
                "claimed" => {
                    ", principal_id = (SELECT id FROM agent_pairings), \
                       lease_token_hash = 'h', lease_expires_at = 9999999999999"
                }
                _ => "",
            };
            conn.execute(
                &format!("UPDATE delegated_work SET state = '{state}'{lease} WHERE id = '{id}'"),
                [],
            )
            .unwrap();
        }
    }
}

fn states(w: &World) -> Vec<(String, String)> {
    let conn = w.conn();
    let mut stmt = conn
        .prepare("SELECT id, state FROM delegated_work ORDER BY id")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn cancel_waiting_takes_only_what_was_not_picked_up_after_a_scan() {
    let w = world();
    w.pair("Helper", RESEARCH);
    batches(&w);
    // Publish what making them left in the outbox, which the background tick
    // could otherwise do between two cancellations.
    let none = w
        .app
        .ops()
        .research()
        .after_scan_cancel_waiting(Some("none"));
    assert_eq!(none.unwrap(), 0);
    let events = Arc::new(Mutex::new(0));
    let into = events.clone();
    w.app.bus().register(
        Topic::Kind(EventKind::AgentStateChanged),
        Subscriber::from_fn(move |event| {
            if let Event::AgentStateChanged {
                what: AgentWhat::Work,
                ..
            } = event
            {
                *into.lock().unwrap() += 1;
            }
            Ok(())
        }),
    );
    let cancel = |scan| w.app.ops().research().after_scan_cancel_waiting(scan);
    let mut expected = states(&w);
    let mut set = |id: &str| {
        expected.iter_mut().find(|r| r.0 == id).unwrap().1 = "cancelled".into();
        expected.clone()
    };

    // One scan's group.
    assert_eq!(cancel(Some("s2")).unwrap(), 1);
    assert_eq!(states(&w), set("second-1"));
    assert_eq!(*events.lock().unwrap(), 1);
    // All of them.
    assert_eq!(cancel(None).unwrap(), 1);
    assert_eq!(states(&w), set("first-1"));
    assert_eq!(*events.lock().unwrap(), 2);
    assert_eq!(cancel(None).unwrap(), 0);
    assert_eq!(*events.lock().unwrap(), 2, "nothing changed");

    // Refused while a restore runs, as other work is.
    let restore = w.app.gate().begin_restore().expect("nothing running");
    assert!(matches!(cancel(None), Err(OpError::Busy { .. })));
    drop(restore);
}
