//! The research after a scan (spec 019): what is owed is sent once, or is
//! accounted for. Real scans of copies of generated albums, a stub catalog
//! service and a stub fingerprinter; nothing goes to the network.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use musaic_app::App;
use musaic_app::app::{DispatchPoint, DispatchTiming};
use musaic_app::ops::scan::{CheckState, ScanFollow};
use musaic_checks::{Resolution, ResolutionSource};
use musaic_commands::PermissionKind;
use musaic_db::scan_dispatches::{self, Dispatch, SkipReason, State, Waiting};
use musaic_events::Event;
use musaic_net::{Request, Response, Transport, TransportError};
use musaic_secrets::MemoryStore;
use musaic_services::production::{Fingerprinting, Network};
use rusqlite::Connection;

const ONE: &str = "Aurora Fields - First Light [FLAC]";
const TWO: &str = "Aurora Fields - Second Light [FLAC]";
const THREE: &str = "The Lanterns - Porchlight [FLAC]";
const OLD: &str = "Mono Harbor - Sorted [FLAC]";

/// The catalog services: answering with nothing found, unreachable, or
/// failing.
#[derive(Default)]
struct Service(AtomicU8, AtomicUsize);

const ANSWERS: u8 = 0;
const OFFLINE: u8 = 1;
const BROKEN: u8 = 2;

impl Transport for Service {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        self.1.fetch_add(1, Ordering::SeqCst);
        let status = match self.0.load(Ordering::SeqCst) {
            OFFLINE => {
                return Err(TransportError::Dns {
                    host: request.host().to_string(),
                });
            }
            BROKEN => 503,
            _ if request.host().contains("coverart") => 404,
            _ => 200,
        };
        Ok(Response {
            status,
            headers: Vec::new(),
            body: br#"{"release-groups":[],"releases":[],"count":0}"#.to_vec(),
        })
    }
}

/// The checks' resolver: nothing to say, and records no lookup, so every
/// lookup these tests see is the dispatcher's.
struct Checks;

impl ResolutionSource for Checks {
    fn resolve(&self, _: &Connection, _: &str) -> Result<Resolution, String> {
        Ok(Resolution::default())
    }
}

type Act = Box<dyn FnMut(&DispatchPoint) -> bool + Send>;

/// What the dispatcher's hook does, set by the test.
#[derive(Default)]
struct Steps {
    seen: Mutex<Vec<DispatchPoint>>,
    looks: AtomicUsize,
    /// Holds the dispatcher at its next look.
    hold: AtomicBool,
    held: AtomicBool,
    act: Mutex<Option<Act>>,
}

impl Steps {
    fn reach(&self, point: &DispatchPoint) -> bool {
        while *point == DispatchPoint::Look && self.hold.load(Ordering::SeqCst) {
            self.held.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(5));
        }
        if *point == DispatchPoint::Look {
            self.looks.fetch_add(1, Ordering::SeqCst);
        } else {
            self.seen.lock().unwrap().push(point.clone());
        }
        self.act
            .lock()
            .unwrap()
            .as_mut()
            .is_none_or(|act| act(point))
    }

    fn then(&self, act: impl FnMut(&DispatchPoint) -> bool + Send + 'static) {
        *self.act.lock().unwrap() = Some(Box::new(act));
    }

    fn lookups(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter_map(|p| match p {
                DispatchPoint::Lookup(album) => Some(album.clone()),
                _ => None,
            })
            .collect()
    }
}

struct World {
    app: App,
    scratch: common::Scratch,
    lib: PathBuf,
    store: Arc<MemoryStore>,
    service: Arc<Service>,
    steps: Arc<Steps>,
    wakes: bool,
    online: bool,
}

fn build(
    config: &Path,
    store: Arc<MemoryStore>,
    service: Arc<Service>,
    steps: Arc<Steps>,
    wakes: bool,
    online: bool,
) -> App {
    App::builder(config)
        .secrets(Arc::new(MemoryStore::new()))
        .agent_secrets(store)
        .network(Network::Live(service))
        .checks_resolution(Arc::new(Checks))
        .fingerprinting(Fingerprinting::Local(Arc::new(common::Fixed)))
        .pool_sleeper(Arc::new(common::NoSleep))
        .auto_snapshot(false)
        .check_sweep(true)
        .sweep_network(online)
        .sweep_settle(Duration::from_millis(20))
        .dispatch_timing(DispatchTiming {
            recheck: Duration::from_millis(20),
            tick: Duration::from_millis(100),
            retry: Duration::from_millis(50),
        })
        .dispatch_wakes(wakes)
        .dispatch_hook(Arc::new(move |p| steps.reach(p)))
        .build()
        .expect("app builds")
}

fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(out) = ready() {
            return out;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), &to).unwrap();
        }
    }
}

/// Every file under `dir`: its bytes and modification time.
fn files(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            let modified = path.metadata().unwrap().modified().unwrap();
            out.insert(path.clone(), (std::fs::read(&path).unwrap(), modified));
        }
    }
    out
}

impl World {
    /// An empty library folder and an assistant; consent not yet given.
    fn off_with(wakes: bool) -> World {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config");
        let lib = tmp.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let store = Arc::new(MemoryStore::new());
        let service = Arc::new(Service::default());
        let steps = Arc::new(Steps::default());
        let app = build(
            &config,
            store.clone(),
            service.clone(),
            steps.clone(),
            wakes,
            true,
        );
        app.ops()
            .library()
            .set_library_dir(lib.to_str().unwrap())
            .unwrap();
        app.ops()
            .agent()
            .create_pairing(
                "Helper",
                &[PermissionKind::LibraryRead, PermissionKind::ProposalSubmit],
            )
            .unwrap();
        World {
            app,
            scratch: common::Scratch { tmp, config },
            lib,
            store,
            service,
            steps,
            wakes,
            online: true,
        }
    }

    /// The app started again as if it had been told to stay off the network.
    fn go_offline(&mut self) {
        self.online = false;
        self.restart();
    }

    /// Record a completed lookup of the album as it is now.
    fn looked_up(&self, album: &str) {
        let id = self.id(album);
        let conn = self.conn();
        let digest = musaic_services::attempt::attempt_digest(&conn, &id)
            .unwrap()
            .unwrap();
        conn.execute(
            "INSERT INTO local_attempts(album_id, inputs_digest, outcome, cover, at)
             VALUES (?1, ?2, 'no_match', NULL, 1)",
            [&id, &digest],
        )
        .unwrap();
    }

    /// [`World::off_with`], consent given.
    fn on() -> World {
        let w = World::off_with(true);
        w.enable();
        w
    }

    fn enable(&self) {
        let status = self.app.ops().research().after_scan_status().unwrap();
        self.app
            .ops()
            .research()
            .after_scan_enable(&status.assistants_fingerprint)
            .unwrap();
    }

    fn disable(&self) {
        self.app.ops().research().after_scan_disable().unwrap();
    }

    /// The app closed and started again, with no hook left acting.
    fn restart(&mut self) {
        self.app.shutdown();
        self.steps = Arc::new(Steps::default());
        self.app = build(
            &self.scratch.config,
            self.store.clone(),
            self.service.clone(),
            self.steps.clone(),
            self.wakes,
            self.online,
        );
    }

    fn add(&self, albums: &[&str]) {
        for album in albums {
            copy_dir(
                &musaic_testdata::synthetic_library().join(album),
                &self.lib.join(album),
            );
        }
    }

    fn conn(&self) -> Connection {
        musaic_db::open_connection(self.app.db_path()).unwrap()
    }

    fn sql(&self, sql: &str) {
        self.conn().execute_batch(sql).unwrap();
    }

    fn count(&self, sql: &str) -> i64 {
        self.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn id(&self, album: &str) -> String {
        self.conn()
            .query_row("SELECT id FROM albums WHERE dir_name = ?1", [album], |r| {
                r.get(0)
            })
            .unwrap()
    }

    /// Scan, and wait for the scan and the work it starts; the newest record.
    fn scan_as(&self, force: bool) -> String {
        until("the work gate", || {
            self.app.ops().scan().start(force).ok().map(|_| ())
        });
        if let ScanFollow::Following(sub) = self.app.ops().scan().follow() {
            let _ = sub.count();
        }
        until("the scan", || (!self.app.scan().is_running()).then_some(()));
        self.conn()
            .query_row(
                "SELECT id FROM scan_commits ORDER BY seq DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn scan(&self) -> String {
        self.scan_as(false)
    }

    fn row(&self, scan: &str) -> Option<Dispatch> {
        scan_dispatches::get(&self.conn(), scan).unwrap()
    }

    fn ended(&self, scan: &str) -> Dispatch {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let row = self.row(scan);
            if let Some(row) = row.clone().filter(|r| r.state != State::Owed) {
                return row;
            }
            assert!(
                Instant::now() < deadline,
                "not ended: {row:?}, seen {:?}, checks {:?}",
                self.steps.seen.lock().unwrap(),
                self.app.ops().scan().summary()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Wait for the checks of the newest scan.
    fn checked(&self) {
        until("the checks", || {
            let checks = self.app.ops().scan().summary().unwrap()?.checks;
            (checks.state == CheckState::Final).then_some(())
        });
    }

    fn waiting(&self, scan: &str, why: Waiting) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.row(scan).and_then(|r| r.waiting) != Some(why) {
            assert!(
                Instant::now() < deadline,
                "not {why:?}: {:?}, checks {:?}",
                self.row(scan),
                self.app.ops().scan().summary().unwrap().map(|s| s.checks)
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Every request: its album's folder, kind and state.
    fn requests(&self) -> Vec<(String, String, String)> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare(
                "SELECT ifnull(a.dir_name, w.album_id), w.kind, w.state FROM delegated_work w
                 LEFT JOIN albums a ON a.id = w.album_id ORDER BY 1, 2, w.created_at",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// The albums asked about, one entry per request.
    fn asked(&self) -> Vec<String> {
        self.requests().into_iter().map(|r| r.0).collect()
    }

    fn batches(&self) -> i64 {
        self.count("SELECT COUNT(*) FROM work_batches")
    }

    fn hold(&self) {
        self.steps.held.store(false, Ordering::SeqCst);
        self.steps.hold.store(true, Ordering::SeqCst);
        self.app.bus().publish(&Event::BulkBatchCompleted);
        until("the dispatcher to be held", || {
            self.steps.held.load(Ordering::SeqCst).then_some(())
        });
    }

    /// Wait until the dispatcher has made whole passes from now on: of the
    /// looks begun after this call, the second has ended when a third begins.
    fn passes(&self) {
        let seen = self.steps.looks.load(Ordering::SeqCst);
        self.app.bus().publish(&Event::BulkBatchCompleted);
        until("further passes", || {
            (self.steps.looks.load(Ordering::SeqCst) >= seen + 3).then_some(())
        });
    }

    fn release(&self) {
        self.steps.hold.store(false, Ordering::SeqCst);
    }

    /// Scan with the dispatcher held, change things, then let it go.
    fn scan_then(&self, change: impl FnOnce(&World)) -> String {
        self.hold();
        let scan = self.scan();
        change(self);
        self.release();
        scan
    }

    /// Nothing was written to a music file, proposed, saved or approved.
    fn untouched(&self, before: &BTreeMap<PathBuf, (Vec<u8>, SystemTime)>) {
        assert_eq!(&files(&self.lib), before);
        for table in ["agent_proposals", "work_results"] {
            assert_eq!(self.count(&format!("SELECT COUNT(*) FROM {table}")), 0);
        }
        let saves = self.app.ops().album_saves().list(None, None).unwrap();
        assert!(saves.saves.is_empty());
        for records in ["album-saves", "album-save-batches"] {
            let dir = self.scratch.config.join(records);
            assert!(!dir.exists() || files(&dir).is_empty(), "{records}");
        }
    }

    /// An unfinished conversion holds the album.
    fn convert(&self, album: &str) {
        let id = self.id(album);
        let logs = musaic_services::multi_disc_convert::log_dir(&self.scratch.config);
        std::fs::create_dir_all(&logs).unwrap();
        musaic_fsops::conversion_log::Record {
            path: logs.join("invented.json"),
            kind: "folder".into(),
            started_at: "2030-01-01T00:00:00Z".into(),
            finished_at: None,
            library_path: self.lib.to_string_lossy().into_owned(),
            album_id_before: id.clone(),
            album_id_expected: id,
            album_id_after: None,
            folder_before: self.lib.join(album).to_string_lossy().into_owned(),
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

    /// Forget the row of an album that is still on disk, so the next scan
    /// finds it new.
    fn forget(&self, album: &str) {
        self.sql(&format!("DELETE FROM albums WHERE dir_name = '{album}'"));
    }
}

#[test]
fn one_request_per_question_and_none_on_later_scans() {
    let w = World::off_with(true);
    w.add(&[OLD]);
    w.scan();
    w.enable();
    w.add(&[ONE, TWO, THREE]);
    let before = files(&w.lib);
    // The third is identified by the time of dispatch.
    let scan = w.scan_then(|w| {
        w.sql(&format!(
            "UPDATE albums SET mb_release_group_mbid='rg', mb_release_mbid='r', mb_anchor_chosen=1
             WHERE dir_name='{THREE}';
             DELETE FROM check_findings WHERE album_id='{}';",
            w.id(THREE)
        ));
    });
    let row = w.ended(&scan);
    assert_eq!((row.state, row.queued), (State::Done, 2), "{row:?}");
    assert_eq!(w.asked(), [ONE, TWO]);
    assert!(w.requests().iter().all(|r| r.1 == "metadata.identify"));
    assert_eq!(w.batches(), 1);
    let named: String = w
        .conn()
        .query_row("SELECT scan_id FROM work_batches", [], |r| r.get(0))
        .unwrap();
    assert_eq!(named, scan);

    for force in [false, true] {
        let again = w.scan_as(force);
        assert!(w.row(&again).is_none(), "no album is new");
    }
    assert_eq!(w.asked(), [ONE, TWO]);
    w.untouched(&before);
}

#[test]
fn a_new_album_is_looked_up_once_and_one_the_lookup_settles_is_not_asked() {
    let w = World::on();
    w.add(&[ONE, TWO, THREE]);
    w.hold();
    let scan = w.scan();
    // TWO is gone by the time of dispatch; THREE is settled by its lookup.
    w.sql(&format!(
        "UPDATE albums SET missing_since='2026-01-01T00:00:00Z' WHERE dir_name='{TWO}'"
    ));
    let third = w.id(THREE);
    let db = w.app.db_path().to_path_buf();
    w.steps.then({
        let third = third.clone();
        move |p| {
            if *p == DispatchPoint::Lookup(third.clone()) {
                let c = musaic_db::open_connection(&db).unwrap();
                let digest = musaic_services::attempt::attempt_digest(&c, &third)
                    .unwrap()
                    .unwrap();
                c.execute_batch(&format!(
                    "UPDATE albums SET mb_release_group_mbid='rg', mb_release_mbid='r',
                         mb_anchor_chosen=1 WHERE id='{third}';
                     DELETE FROM check_findings WHERE album_id='{third}';
                     INSERT INTO local_attempts(album_id, inputs_digest, outcome, cover, at)
                     VALUES ('{third}', '{digest}', 'matched', 'found', 1);"
                ))
                .unwrap();
            }
            true
        }
    });
    w.release();
    let row = w.ended(&scan);
    assert_eq!(w.asked(), [ONE]);
    assert_eq!((row.queued, row.left_out.missing), (1, 1), "{row:?}");
    let mut looked = w.steps.lookups();
    looked.sort();
    let mut expected = vec![w.id(ONE), third];
    expected.sort();
    assert_eq!(looked, expected, "each once, and not the Missing one");
}

#[test]
fn nothing_is_looked_up_while_it_is_off() {
    let w = World::off_with(true);
    w.add(&[ONE]);
    let scan = w.scan();
    assert_eq!(w.ended(&scan).reason, Some(SkipReason::Off));
    w.enable();
    w.add(&[TWO]);
    let scan = w.scan();
    w.ended(&scan);
    assert_eq!(w.steps.lookups(), [w.id(TWO)], "only the scan's new album");
}

#[test]
fn offline_the_scan_stays_owed_and_is_sent_when_the_network_returns() {
    let w = World::on();
    w.service.0.store(OFFLINE, Ordering::SeqCst);
    w.add(&[ONE, TWO]);
    let scan = w.scan();
    w.waiting(&scan, Waiting::LookupsIncomplete);
    // Far more than three tries: being offline is not one.
    until("further tries", || {
        (w.steps.lookups().len() > 4).then_some(())
    });
    assert!(w.asked().is_empty());
    w.service.0.store(ANSWERS, Ordering::SeqCst);
    let row = w.ended(&scan);
    assert_eq!((row.state, row.queued), (State::Done, 2), "{row:?}");
}

#[test]
fn a_failing_service_is_tried_three_times() {
    let w = World::on();
    w.service.0.store(BROKEN, Ordering::SeqCst);
    w.add(&[ONE]);
    let scan = w.scan();
    let row = w.ended(&scan);
    assert_eq!(
        (row.state, row.queued, row.left_out.not_askable),
        (State::Done, 0, 1),
        "{row:?}"
    );
    let id = w.id(ONE);
    assert_eq!(w.steps.lookups(), [id.clone(), id.clone(), id]);
    assert!(w.asked().is_empty());
}

#[test]
fn told_to_stay_offline_it_waits_without_trying() {
    let mut w = World::on();
    w.go_offline();
    w.add(&[ONE, TWO]);
    let scan = w.scan();
    w.waiting(&scan, Waiting::LookupsIncomplete);
    // Several more passes, each woken.
    w.passes();
    assert!(w.steps.lookups().is_empty(), "{:?}", w.steps.lookups());
    assert_eq!(w.service.1.load(Ordering::SeqCst), 0, "no request");
    assert_eq!(w.row(&scan).unwrap().state, State::Owed);
}

#[test]
fn told_to_stay_offline_it_sends_what_was_already_looked_up() {
    let mut w = World::on();
    w.go_offline();
    w.add(&[ONE, TWO]);
    let scan = w.scan_then(|w| {
        w.looked_up(ONE);
        w.looked_up(TWO);
    });
    let row = w.ended(&scan);
    assert_eq!((row.state, row.queued), (State::Done, 2), "{row:?}");
    assert_eq!(w.service.1.load(Ordering::SeqCst), 0, "no request");
}

#[test]
fn an_album_already_looked_up_as_it_is_is_not_looked_up_again() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let scan = w.scan_then(|w| w.looked_up(ONE));
    let row = w.ended(&scan);
    assert_eq!(row.queued, 2, "{row:?}");
    assert_eq!(w.steps.lookups(), [w.id(TWO)]);
}

#[test]
fn a_failing_service_is_not_given_new_tries_by_a_restart() {
    let mut w = World::on();
    w.service.0.store(BROKEN, Ordering::SeqCst);
    let lookups = Arc::new(AtomicUsize::new(0));
    let seen = lookups.clone();
    // The app dies as it is about to try for the third time.
    w.steps.then(move |p| {
        !matches!(p, DispatchPoint::Lookup(_)) || seen.fetch_add(1, Ordering::SeqCst) < 2
    });
    w.add(&[ONE]);
    let scan = w.scan();
    until("the third try", || {
        (lookups.load(Ordering::SeqCst) == 3).then_some(())
    });
    w.restart();
    let row = w.ended(&scan);
    assert_eq!(
        (row.state, row.left_out.not_askable),
        (State::Done, 1),
        "{row:?}"
    );
    assert_eq!(w.steps.lookups(), [w.id(ONE)], "two were used up before");
}

#[test]
fn a_restart_at_any_point_sends_each_question_once() {
    for (stop, made) in [
        (None, 0),
        (Some(DispatchPoint::BatchStored), 0),
        (Some(DispatchPoint::Queued(1)), 1),
        (Some(DispatchPoint::Finishing), 2),
    ] {
        let mut w = World::on();
        w.add(&[ONE, TWO]);
        let before = files(&w.lib);
        let stopped = Arc::new(AtomicBool::new(false));
        let (flag, at) = (stopped.clone(), stop.clone());
        w.steps.then(move |p| {
            // `None`: before the first look at all, so before any dispatch.
            let here = match &at {
                Some(at) => p == at,
                None => true,
            };
            if here {
                flag.store(true, Ordering::SeqCst);
            }
            !here
        });
        let scan = w.scan();
        until("the stop", || stopped.load(Ordering::SeqCst).then_some(()));
        assert_eq!(w.asked().len(), made, "{stop:?}");
        assert_eq!(w.row(&scan).unwrap().state, State::Owed, "{stop:?}");
        w.restart();
        let row = w.ended(&scan);
        assert_eq!(w.asked(), [ONE, TWO], "{stop:?}");
        assert_eq!(w.batches(), 1, "{stop:?}");
        assert_eq!(
            (row.state, row.queued, row.left_out.already_asked),
            (State::Done, 2, 0),
            "{stop:?}: {row:?}"
        );
        w.untouched(&before);
    }
}

#[test]
fn replayed_events_change_nothing() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let scan = w.scan();
    w.ended(&scan);
    for _ in 0..2 {
        for event in [
            Event::BulkBatchCompleted,
            Event::ChecksRerunFinished {
                checks: vec![],
                failed: vec![],
                album_ids: vec![],
            },
            Event::LibraryScanCompleted {
                album_count: 2,
                scan_id: scan.clone(),
            },
        ] {
            w.app.bus().publish(&event);
        }
    }
    let looks = w.scan();
    assert!(w.row(&looks).is_none());
    assert_eq!(w.asked(), [ONE, TWO]);
    assert_eq!(w.row(&scan).unwrap().queued, 2);
}

#[test]
fn the_timer_alone_sends_it() {
    let w = World::off_with(false);
    w.enable();
    w.add(&[ONE]);
    let scan = w.scan();
    assert_eq!(w.ended(&scan).queued, 1);
}

#[test]
fn a_question_is_not_asked_again_whatever_became_of_it() {
    let w = World::on();
    w.add(&[ONE]);
    let scan = w.scan();
    assert_eq!(w.ended(&scan).queued, 1);
    for state in [
        "queued",
        "claimed",
        "awaiting_review",
        "applied",
        "discarded",
        "failed",
        "cancelled",
    ] {
        // Only timestamps differ from when it was asked.
        let lease = if state == "claimed" {
            "principal_id=(SELECT id FROM agent_pairings), lease_token_hash='h', lease_expires_at=1"
        } else {
            "lease_token_hash=NULL, lease_expires_at=NULL"
        };
        w.sql(&format!(
            "UPDATE delegated_work SET state='{state}', created_at=created_at-1000, {lease}"
        ));
        w.forget(ONE);
        let scan = w.scan();
        let row = w.ended(&scan);
        assert_eq!(
            (row.state, row.queued),
            (State::Done, 0),
            "{state}: {row:?}"
        );
        let left = row.left_out;
        assert_eq!(
            left.already_asked + left.awaiting_approval + left.settled,
            1,
            "{state}: {row:?}"
        );
        assert_eq!(w.requests().len(), 1, "{state}");
    }
}

#[test]
fn a_changed_input_makes_it_eligible_again() {
    let w = World::on();
    w.add(&[ONE]);
    let scan = w.scan();
    assert_eq!(w.ended(&scan).queued, 1);
    let changes = [
        "UPDATE albums SET title='Another title'",
        "UPDATE albums SET mb_release_group_mbid='other-edition'",
        "UPDATE albums SET mb_release_group_mbid='other-edition';
         INSERT INTO album_blocked_mb_release_groups SELECT id, 'rejected', 't' FROM albums",
    ];
    for (i, change) in changes.iter().enumerate() {
        w.sql("UPDATE delegated_work SET state='discarded'");
        w.forget(ONE);
        let scan = w.scan_then(|w| w.sql(change));
        let row = w.ended(&scan);
        assert_eq!(row.queued, 1, "{change}: {row:?}");
        assert_eq!(w.requests().len(), i + 2, "{change}");
    }
}

#[test]
fn a_scan_committed_while_off_or_paused_is_never_sent() {
    let w = World::off_with(true);
    w.add(&[ONE]);
    let off = w.scan();
    w.enable();
    assert_eq!(w.ended(&off).reason, Some(SkipReason::Off));

    w.app
        .ops()
        .agent()
        .create_pairing(
            "Second",
            &[PermissionKind::LibraryRead, PermissionKind::ProposalSubmit],
        )
        .unwrap();
    w.add(&[TWO]);
    let paused = w.scan();
    assert_eq!(w.ended(&paused).reason, Some(SkipReason::Paused));
    w.enable();

    w.add(&[THREE]);
    let lapsed = w.scan_then(World::disable);
    assert_eq!(w.ended(&lapsed).reason, Some(SkipReason::ConsentLapsed));
    w.enable();
    w.add(&[OLD]);
    // A pause between the save and the dispatch ends it the same way.
    let interrupted = w.scan_then(|w| {
        w.app
            .ops()
            .agent()
            .create_pairing(
                "Third",
                &[PermissionKind::LibraryRead, PermissionKind::ProposalSubmit],
            )
            .unwrap();
    });
    assert_eq!(
        w.ended(&interrupted).reason,
        Some(SkipReason::ConsentLapsed)
    );
    w.enable();
    let again = w.scan();
    assert!(w.row(&again).is_none());
    assert!(w.asked().is_empty());
}

#[test]
fn turned_off_during_a_dispatch_it_stops_after_the_request_in_hand() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let app = w.app.clone();
    w.steps.then(move |p| {
        if *p == DispatchPoint::Queued(1) {
            app.ops().research().after_scan_disable().unwrap();
        }
        true
    });
    let before = files(&w.lib);
    let scan = w.scan();
    let row = w.ended(&scan);
    assert_eq!(
        (row.state, row.reason, row.queued),
        (State::Skipped, Some(SkipReason::ConsentLapsed), 1),
        "{row:?}"
    );
    assert_eq!(w.requests().len(), 1);
    assert_eq!(w.requests()[0].2, "queued", "what was queued stays");
    w.untouched(&before);
    w.steps.then(|_| true);
}

#[test]
fn a_running_writer_delays_it() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let slot = Arc::new(Mutex::new(None));
    let scan = w.scan_then(|w| {
        *slot.lock().unwrap() = w.app.gate().album_slot(&[&w.id(ONE)]);
    });
    // Looked at several times, and still owed.
    w.passes();
    assert_eq!(w.row(&scan).unwrap().state, State::Owed);
    assert!(w.asked().is_empty());
    slot.lock().unwrap().take();
    assert_eq!(w.ended(&scan).queued, 2);
}

#[test]
fn a_held_or_removed_album_gets_no_request() {
    let w = World::on();
    w.add(&[ONE, TWO, THREE]);
    let before = files(&w.lib);
    let scan = w.scan_then(|w| {
        w.convert(ONE);
        w.forget(TWO);
        w.sql(&format!(
            "UPDATE albums SET missing_since='2026-01-01T00:00:00Z' WHERE dir_name='{THREE}'"
        ));
    });
    let row = w.ended(&scan);
    assert_eq!(
        (row.queued, row.left_out.held, row.left_out.missing),
        (0, 1, 2),
        "{row:?}"
    );
    assert!(w.requests().is_empty());
    assert!(w.steps.lookups().is_empty(), "neither is looked up");
    w.untouched(&before);
}

#[test]
fn it_waits_while_the_library_folder_is_absent() {
    let w = World::on();
    w.add(&[ONE]);
    let away = w.lib.with_extension("away");
    let scan = w.scan_then(|w| {
        w.checked();
        std::fs::rename(&w.lib, &away).unwrap();
    });
    // Several more passes, each woken.
    w.passes();
    assert_eq!(w.row(&scan).unwrap().state, State::Owed);
    assert!(w.steps.lookups().is_empty() && w.asked().is_empty());
    std::fs::rename(&away, &w.lib).unwrap();
    assert_eq!(w.ended(&scan).queued, 1);
}

#[test]
fn the_app_can_be_dropped_while_the_dispatcher_sleeps() {
    let w = World::on();
    w.add(&[ONE]);
    let scan = w.scan();
    w.ended(&scan);
    let World {
        app,
        scratch,
        steps,
        ..
    } = w;
    app.shutdown();
    drop(app);
    // The hook went with the dispatcher's thread, so the thread has ended.
    assert_eq!(Arc::strong_count(&steps), 1);
    drop(scratch);
}

#[test]
fn unfinished_checks_hold_it_back_until_a_retry_makes_them_final() {
    let w = World::on();
    w.add(&[ONE]);
    // One check of the scan failed before it was looked at.
    let scan = w.scan_then(|w| {
        w.checked();
        w.sql(
            "UPDATE check_runs SET status = 'failed' WHERE id =
                 (SELECT MAX(id) FROM check_runs WHERE check_id = 'no-cover-art')",
        );
    });
    w.waiting(&scan, Waiting::ChecksIncomplete);
    assert!(w.asked().is_empty());
    until("the retry", || w.app.ops().scan().retry_checks(&scan).ok());
    assert_eq!(w.ended(&scan).queued, 1);
    assert_eq!(w.asked(), [ONE]);
}

#[test]
fn a_waiting_scan_is_passed_over_and_ready_ones_go_in_commit_order() {
    let w = World::on();
    let slot = Arc::new(Mutex::new(None));
    w.add(&[ONE]);
    let first = w.scan_then(|w| {
        *slot.lock().unwrap() = w.app.gate().album_slot(&[&w.id(ONE)]);
    });
    w.add(&[TWO]);
    let second = w.scan();
    assert_eq!(w.ended(&second).queued, 1);
    assert_eq!(w.asked(), [TWO]);
    assert_eq!(w.row(&first).unwrap().state, State::Owed);
    slot.lock().unwrap().take();
    assert_eq!(w.ended(&first).queued, 1);

    w.hold();
    w.add(&[THREE]);
    let third = w.scan();
    w.add(&[OLD]);
    let fourth = w.scan();
    // Both are ready by the time the dispatcher looks.
    for scan in [&third, &fourth] {
        until("the checks of both", || {
            let answer = w.app.ops().scan().retry_checks(scan).ok()?;
            (answer.checks.state == CheckState::Final).then_some(())
        });
    }
    w.release();
    w.ended(&third);
    w.ended(&fourth);
    let order: Vec<String> = {
        let conn = w.conn();
        let mut stmt = conn
            .prepare("SELECT scan_id FROM work_batches ORDER BY rowid")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    assert_eq!(order[2..], [third, fourth]);
}

#[test]
fn an_album_under_a_new_id_is_asked_about_once_under_it() {
    let w = World::on();
    w.add(&[ONE]);
    let scan = w.scan_then(|w| {
        let mut conn = w.conn();
        let path: String = conn
            .query_row("SELECT path FROM albums", [], |r| r.get(0))
            .unwrap();
        musaic_db::renames::rename_album_directory(&mut conn, &w.id(ONE), "renamed", &path, ONE)
            .unwrap();
    });
    assert_eq!(w.ended(&scan).queued, 1);
    let id: String = w
        .conn()
        .query_row("SELECT album_id FROM delegated_work", [], |r| r.get(0))
        .unwrap();
    assert_eq!(id, "renamed");
}

/// Move an album's row to the id `new` and say so, as a rename of its folder
/// does.
fn rename(app: &App, old: &str, new: &str) {
    let mut conn = musaic_db::open_connection(app.db_path()).unwrap();
    let (path, name): (String, String) = conn
        .query_row(
            "SELECT path, dir_name FROM albums WHERE id = ?1",
            [old],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    musaic_db::renames::rename_album_directory(&mut conn, old, new, &path, &name).unwrap();
    app.bus().publish(&Event::AlbumRenamed {
        old_album_id: old.into(),
        new_album_id: new.into(),
    });
}

/// The lookups are paced, so there is time for much else during them.
#[test]
fn an_album_renamed_during_the_lookups_is_still_asked_about() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let app = w.app.clone();
    let first = Arc::new(Mutex::new(None::<String>));
    w.steps.then(move |p| {
        if let DispatchPoint::Lookup(album) = p {
            let mut first = first.lock().unwrap();
            match first.as_deref() {
                None => *first = Some(album.clone()),
                Some("renamed") => {}
                Some(earlier) => {
                    rename(&app, earlier, "renamed");
                    *first = Some("renamed".into());
                }
            }
        }
        true
    });
    let scan = w.scan();
    let row = w.ended(&scan);
    assert_eq!((row.queued, row.left_out.missing), (2, 0), "{row:?}");
    assert_eq!(w.asked(), [ONE, TWO]);
    assert_eq!(
        w.count("SELECT COUNT(*) FROM delegated_work WHERE album_id='renamed'"),
        1
    );
    w.steps.then(|_| true);
}

#[test]
fn an_album_renamed_while_requests_are_made_is_still_asked_about() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let app = w.app.clone();
    w.steps.then(move |p| {
        if *p == DispatchPoint::Queued(1) {
            let other: Option<String> = musaic_db::open_connection(app.db_path())
                .unwrap()
                .query_row(
                    "SELECT id FROM albums WHERE id <> 'renamed'
                       AND id NOT IN (SELECT album_id FROM delegated_work)",
                    [],
                    |r| r.get(0),
                )
                .ok();
            if let Some(other) = other {
                rename(&app, &other, "renamed");
            }
        }
        true
    });
    let scan = w.scan();
    let row = w.ended(&scan);
    assert_eq!((row.queued, row.left_out.missing), (2, 0), "{row:?}");
    assert_eq!(w.asked(), [ONE, TWO]);
    assert_eq!(w.batches(), 1);
    w.steps.then(|_| true);
}

#[test]
fn a_writer_that_starts_during_the_lookups_delays_it() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let slot = Arc::new(Mutex::new(None));
    let first = Arc::new(Mutex::new(None::<String>));
    let (gate, held) = (w.app.gate().clone(), slot.clone());
    w.steps.then(move |p| {
        if let DispatchPoint::Lookup(album) = p {
            let earlier = first.lock().unwrap().replace(album.clone());
            if let Some(earlier) = earlier {
                *held.lock().unwrap() = gate.album_slot(&[&earlier]);
            }
        }
        true
    });
    let scan = w.scan();
    until("the writer", || {
        slot.lock().unwrap().is_some().then_some(())
    });
    w.passes();
    assert_eq!(w.row(&scan).unwrap().state, State::Owed);
    assert!(w.asked().is_empty());
    slot.lock().unwrap().take();
    assert_eq!(w.ended(&scan).queued, 2);
}

#[test]
fn a_lapse_found_after_a_restart_ends_the_batch_too() {
    let mut w = World::on();
    w.add(&[ONE, TWO]);
    let stopped = Arc::new(AtomicBool::new(false));
    let flag = stopped.clone();
    w.steps.then(move |p| {
        let here = *p == DispatchPoint::Queued(1);
        if here {
            flag.store(true, Ordering::SeqCst);
        }
        !here
    });
    let scan = w.scan();
    until("the stop", || stopped.load(Ordering::SeqCst).then_some(()));
    w.disable();
    w.restart();
    let row = w.ended(&scan);
    assert_eq!(
        (row.reason, row.queued),
        (Some(SkipReason::ConsentLapsed), 1)
    );
    // Else Activity would call the run unfinished for good.
    until("the end of the batch", || {
        (w.count("SELECT COUNT(*) FROM work_batches WHERE finished_at IS NOT NULL") == 1)
            .then_some(())
    });
}

/// An album that was asked about was not left out, whatever else about it
/// has to wait.
#[test]
fn an_album_asked_about_is_not_counted_as_left_out() {
    let w = World::on();
    // One has a further finding, which waits until the album is identified.
    w.add(&[ONE, TWO]);
    let scan = w.scan();
    let row = w.ended(&scan);
    assert_eq!(row.queued, 2, "{row:?}");
    assert_eq!(row.left_out, Default::default(), "{row:?}");
}

/// Nothing was asked before about an album its first lookup identified: the
/// match waits for the collector.
#[test]
fn a_match_waiting_for_approval_is_not_called_already_asked() {
    let w = World::on();
    w.add(&[ONE]);
    let scan = w.scan_then(|w| {
        w.looked_up(ONE);
        w.sql("UPDATE local_attempts SET outcome = 'matched'");
    });
    let row = w.ended(&scan);
    assert_eq!((row.state, row.queued), (State::Done, 0), "{row:?}");
    assert_eq!(row.left_out.already_asked, 0, "{row:?}");
    assert_eq!(row.left_out.awaiting_approval, 1, "{row:?}");
}

#[test]
fn a_record_gone_or_of_another_database_sends_nothing() {
    let w = World::on();
    w.add(&[ONE]);
    let pruned = w.scan_then(|w| w.sql("DELETE FROM scan_commits"));
    w.add(&[TWO]);
    let earlier = w.scan_then(|w| w.sql("UPDATE scan_commits SET library_epoch='earlier'"));
    assert_eq!(w.ended(&earlier).reason, Some(SkipReason::ScanGone));
    assert!(w.row(&pruned).is_none());
    assert!(w.asked().is_empty());
}

#[test]
fn shutdown_and_a_restore_wait_their_turn() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let inside = Arc::new(AtomicBool::new(false));
    let go = Arc::new(AtomicBool::new(false));
    let (at, leave) = (inside.clone(), go.clone());
    w.steps.then(move |p| {
        if *p == DispatchPoint::Queued(1) {
            at.store(true, Ordering::SeqCst);
            while !leave.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        true
    });
    w.scan();
    until("a dispatch under way", || {
        inside.load(Ordering::SeqCst).then_some(())
    });
    // It holds the work guard while it asks.
    assert!(w.app.gate().restore_allowed().is_err());
    let app = w.app.clone();
    let closing = std::thread::spawn(move || app.shutdown());
    until("shutdown to begin", || {
        closing.is_finished().then_some(()).or_else(|| {
            go.store(true, Ordering::SeqCst);
            None
        })
    });
    closing.join().unwrap();
}

#[test]
fn the_first_scan_of_a_library_is_sent_like_any_other() {
    let w = World::on();
    let status = || w.app.ops().research().after_scan_status().unwrap();
    assert!(status().never_scanned);
    w.add(&[ONE]);
    let scan = w.scan();
    assert_eq!(w.ended(&scan).queued, 1);
    assert!(!status().never_scanned);
}

/// For quickstart.md and the timing of SC-006, run by hand on a scratch
/// database, never a real one: records a completed lookup, "no match", for
/// every new album of the scans still owed, as they are now. Offline no lookup
/// completes, so nothing would otherwise be askable. Also times what a wake
/// with nothing owed reads.
///
/// `MUSAIC_SEED_DB=<config>/library.db cargo test -p musaic-app --test
/// research_dispatch -- --ignored --nocapture seed_recorded_lookups`
#[test]
#[ignore = "run by hand on a scratch database"]
fn seed_recorded_lookups() {
    let Some(db) = std::env::var_os("MUSAIC_SEED_DB").map(PathBuf::from) else {
        panic!("set MUSAIC_SEED_DB to the scratch database");
    };
    let conn = musaic_db::open_connection(&db).unwrap();
    let albums: Vec<String> = conn
        .prepare(
            "SELECT a.album_id FROM scan_dispatches d
             JOIN scan_commit_albums a ON a.scan_id = d.scan_id AND a.kind = 'new'
             WHERE d.state = 'owed'",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut seeded = 0;
    for album in &albums {
        let digest = musaic_services::attempt::attempt_digest(&conn, album)
            .unwrap()
            .unwrap();
        seeded += conn
            .execute(
                "INSERT OR REPLACE INTO local_attempts(album_id, inputs_digest, outcome, cover, at)
                 VALUES (?1, ?2, 'no_match', NULL, 1)",
                [album, &digest],
            )
            .unwrap();
    }
    println!("seeded {seeded} of {} new albums", albums.len());
    let started = Instant::now();
    for _ in 0..100 {
        let conn = musaic_db::open_connection(&db).unwrap();
        scan_dispatches::any_owed(&conn).unwrap();
    }
    println!("an idle wake's read: {:?}", started.elapsed() / 100);
}
