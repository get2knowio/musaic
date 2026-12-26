//! The harness of the tests of what runs after a scan (specs 019 and 020):
//! an app over real scans with the dispatcher hooked, a stub catalog service
//! and a stub fingerprinter. Included with `#[path]`; nothing goes to the
//! network.
#![allow(dead_code, unused_imports)]

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use musaic_app::App;
use musaic_app::app::{AppBuilder, DispatchPoint, DispatchTiming};
use musaic_app::ops::scan::{CheckState, ScanFollow};
use musaic_checks::{Resolution, ResolutionSource};
use musaic_commands::PermissionKind;
use musaic_db::scan_dispatches::{self, Dispatch, State, Waiting};
use musaic_events::Event;
use musaic_net::{Request, Response, Transport, TransportError};
use musaic_secrets::MemoryStore;
use musaic_services::production::{Fingerprinting, Network};
use rusqlite::Connection;

use crate::common;

pub const ONE: &str = "Aurora Fields - First Light [FLAC]";
pub const TWO: &str = "Aurora Fields - Second Light [FLAC]";
pub const THREE: &str = "The Lanterns - Porchlight [FLAC]";
pub const OLD: &str = "Mono Harbor - Sorted [FLAC]";

/// The catalog services: answering with nothing found, unreachable, or
/// failing.
#[derive(Default)]
pub struct Service(pub AtomicU8, pub AtomicUsize, pub Catalog);

/// What the service holds besides nothing: answers by replay key, URL parts it
/// fails for, and every URL it was asked for.
#[derive(Default)]
pub struct Catalog {
    pub answers: Mutex<HashMap<String, Response>>,
    pub failing: Mutex<Vec<String>>,
    pub sent: Mutex<Vec<String>>,
    /// Images answered for URLs that hold the key (spec 021).
    pub images: Mutex<HashMap<String, Vec<u8>>>,
    /// URL parts that get no answer at all.
    pub silent: Mutex<Vec<String>>,
}

/// A scan waits at its next album while the first is set; the second says one
/// does.
#[derive(Default)]
pub struct ScanGate(pub AtomicBool, pub AtomicBool);

pub const ANSWERS: u8 = 0;
pub const OFFLINE: u8 = 1;
pub const BROKEN: u8 = 2;

impl Transport for Service {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        self.1.fetch_add(1, Ordering::SeqCst);
        let url = request.url();
        self.2.sent.lock().unwrap().push(url.clone());
        if self
            .2
            .silent
            .lock()
            .unwrap()
            .iter()
            .any(|p| url.contains(p))
        {
            return Err(TransportError::Dns {
                host: request.host().to_string(),
            });
        }
        if self.0.load(Ordering::SeqCst) == ANSWERS {
            if self
                .2
                .failing
                .lock()
                .unwrap()
                .iter()
                .any(|p| url.contains(p))
            {
                return Ok(Response {
                    status: 503,
                    headers: Vec::new(),
                    body: Vec::new(),
                });
            }
            if request.host().contains("coverart")
                && let Some((_, png)) = self
                    .2
                    .images
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(part, _)| url.contains(part.as_str()))
            {
                return Ok(Response {
                    status: 200,
                    headers: vec![("content-type".into(), "image/png".into())],
                    body: png.clone(),
                });
            }
            if let Some(found) = self.2.answers.lock().unwrap().get(&request.replay_key()) {
                return Ok(found.clone());
            }
        }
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
pub struct Checks;

impl ResolutionSource for Checks {
    fn resolve(&self, _: &Connection, _: &str) -> Result<Resolution, String> {
        Ok(Resolution::default())
    }
}

pub type Act = Box<dyn FnMut(&DispatchPoint) -> bool + Send>;

/// What the dispatcher's hook does, set by the test.
#[derive(Default)]
pub struct Steps {
    pub seen: Mutex<Vec<DispatchPoint>>,
    pub looks: AtomicUsize,
    /// Holds the dispatcher at its next look.
    pub hold: AtomicBool,
    pub held: AtomicBool,
    pub act: Mutex<Option<Act>>,
}

impl Steps {
    pub fn reach(&self, point: &DispatchPoint) -> bool {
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

    pub fn then(&self, act: impl FnMut(&DispatchPoint) -> bool + Send + 'static) {
        *self.act.lock().unwrap() = Some(Box::new(act));
    }

    pub fn lookups(&self) -> Vec<String> {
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

pub struct World {
    pub app: App,
    pub scratch: common::Scratch,
    pub lib: PathBuf,
    pub store: Arc<MemoryStore>,
    pub service: Arc<Service>,
    pub steps: Arc<Steps>,
    pub wakes: bool,
    pub online: bool,
    pub scan_gate: Arc<ScanGate>,
    pub tweak: Tweak,
}

/// What a test adds to every app the world builds.
pub type Tweak = Arc<dyn Fn(AppBuilder) -> AppBuilder + Send + Sync>;

pub fn no_tweak() -> Tweak {
    Arc::new(|builder| builder)
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    config: &Path,
    store: Arc<MemoryStore>,
    service: Arc<Service>,
    steps: Arc<Steps>,
    wakes: bool,
    online: bool,
    gate: Arc<ScanGate>,
    tweak: &Tweak,
) -> App {
    let builder = App::builder(config)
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
        .on_scan_album(Arc::new(move |_, _| {
            while gate.0.load(Ordering::SeqCst) {
                gate.1.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(5));
            }
            gate.1.store(false, Ordering::SeqCst);
        }));
    tweak(builder).build().expect("app builds")
}

pub fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(out) = ready() {
            return out;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn copy_dir(src: &Path, dst: &Path) {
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
pub fn files(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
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
    pub fn off_with(wakes: bool) -> World {
        World::off_tweaked(wakes, no_tweak())
    }

    pub fn off_tweaked(wakes: bool, tweak: Tweak) -> World {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config");
        let lib = tmp.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let store = Arc::new(MemoryStore::new());
        let service = Arc::new(Service::default());
        let steps = Arc::new(Steps::default());
        let scan_gate = Arc::new(ScanGate::default());
        let app = build(
            &config,
            store.clone(),
            service.clone(),
            steps.clone(),
            wakes,
            true,
            scan_gate.clone(),
            &tweak,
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
            scan_gate,
            tweak,
        }
    }

    /// The app started again as if it had been told to stay off the network.
    pub fn go_offline(&mut self) {
        self.online = false;
        self.restart();
    }

    /// Record a completed lookup of the album as it is now.
    pub fn looked_up(&self, album: &str) {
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
    pub fn on() -> World {
        let w = World::off_with(true);
        w.enable();
        w
    }

    pub fn enable(&self) {
        let status = self.app.ops().research().after_scan_status().unwrap();
        self.app
            .ops()
            .research()
            .after_scan_enable(&status.assistants_fingerprint)
            .unwrap();
    }

    pub fn disable(&self) {
        self.app.ops().research().after_scan_disable().unwrap();
    }

    /// The app closed and started again, with no hook left acting.
    pub fn restart(&mut self) {
        self.app.shutdown();
        self.steps = Arc::new(Steps::default());
        self.app = build(
            &self.scratch.config,
            self.store.clone(),
            self.service.clone(),
            self.steps.clone(),
            self.wakes,
            self.online,
            self.scan_gate.clone(),
            &self.tweak,
        );
    }

    pub fn add(&self, albums: &[&str]) {
        for album in albums {
            copy_dir(
                &musaic_testdata::synthetic_library().join(album),
                &self.lib.join(album),
            );
        }
    }

    pub fn conn(&self) -> Connection {
        musaic_db::open_connection(self.app.db_path()).unwrap()
    }

    pub fn sql(&self, sql: &str) {
        self.conn().execute_batch(sql).unwrap();
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    pub fn id(&self, album: &str) -> String {
        self.conn()
            .query_row("SELECT id FROM albums WHERE dir_name = ?1", [album], |r| {
                r.get(0)
            })
            .unwrap()
    }

    /// Scan, and wait for the scan and the work it starts; the newest record.
    pub fn scan_as(&self, force: bool) -> String {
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

    pub fn scan(&self) -> String {
        self.scan_as(false)
    }

    pub fn row(&self, scan: &str) -> Option<Dispatch> {
        scan_dispatches::get(&self.conn(), scan).unwrap()
    }

    pub fn ended(&self, scan: &str) -> Dispatch {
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
    pub fn checked(&self) {
        until("the checks", || {
            let checks = self.app.ops().scan().summary().unwrap()?.checks;
            (checks.state == CheckState::Final).then_some(())
        });
    }

    /// Wait until no check runs, and none is to come by itself: what the scan
    /// started (fingerprints, the reruns they ask for, the sweep) is over.
    pub fn quiet(&self) {
        let runs = "SELECT ifnull(MAX(id), 0) FROM check_runs";
        until("the checks to be over", || {
            let before = self.count(runs);
            // Each can start the next, so in this order.
            let over = !self.app.scan().is_running()
                && !self.app.pool().is_running()
                && self.app.bus().wait_background_idle(Duration::from_secs(60))
                && !self.app.sweeper().is_busy()
                && self.app.bus().wait_background_idle(Duration::ZERO)
                && !self.app.pool().is_running();
            (over && self.count(runs) == before).then_some(())
        });
    }

    pub fn waiting(&self, scan: &str, why: Waiting) {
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
    pub fn requests(&self) -> Vec<(String, String, String)> {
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
    pub fn asked(&self) -> Vec<String> {
        self.requests().into_iter().map(|r| r.0).collect()
    }

    pub fn batches(&self) -> i64 {
        self.count("SELECT COUNT(*) FROM work_batches")
    }

    pub fn hold(&self) {
        self.steps.held.store(false, Ordering::SeqCst);
        self.steps.hold.store(true, Ordering::SeqCst);
        self.wake();
        until("the dispatcher to be held", || {
            self.steps.held.load(Ordering::SeqCst).then_some(())
        });
    }

    /// Wait until the dispatcher has made whole passes from now on: of the
    /// looks begun after this call, the second has ended when a third begins.
    pub fn passes(&self) {
        let seen = self.steps.looks.load(Ordering::SeqCst);
        self.wake();
        until("further passes", || {
            (self.steps.looks.load(Ordering::SeqCst) >= seen + 3).then_some(())
        });
    }

    /// Wake the dispatcher with an event nothing else makes anything of.
    pub fn wake(&self) {
        self.app.bus().publish(&Event::SettingsChanged {
            keys: vec!["test".into()],
        });
    }

    pub fn release(&self) {
        self.steps.hold.store(false, Ordering::SeqCst);
    }

    /// Scan with the dispatcher held, change things, then let it go.
    pub fn scan_then(&self, change: impl FnOnce(&World)) -> String {
        self.hold();
        let scan = self.scan();
        change(self);
        self.release();
        scan
    }

    /// Nothing was written to a music file, proposed, saved or approved.
    pub fn untouched(&self, before: &BTreeMap<PathBuf, (Vec<u8>, SystemTime)>) {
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
    pub fn convert(&self, album: &str) {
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
    pub fn forget(&self, album: &str) {
        self.sql(&format!("DELETE FROM albums WHERE dir_name = '{album}'"));
    }
}
