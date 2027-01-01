//! Shared helpers for the operations surface's tests: an app on a scratch config
//! dir (in-memory secrets, no network), a copy of the synthetic library to point
//! it at, and a held restore guard.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use musaic_app::ops::checks::FindingsQuery;
use musaic_app::ops::fixes::BulkRun;
use musaic_app::ops::scan::{ScanFollow, ScanSubscription};
use musaic_app::{App, AppBuilder};
use musaic_services::gate::RestoreGuard;
use musaic_services::production::Network;

/// A scratch directory holding the config dir and library copies; removed on drop.
pub struct Scratch {
    pub tmp: tempfile::TempDir,
    pub config: PathBuf,
}

/// An app on a fresh config dir under the system temp dir: no lifespan work
/// (no subscribers, no auto-snapshot), in-memory secrets, no network.
pub fn app() -> (App, Scratch) {
    app_with(|b| b)
}

/// [`app`] with more of the builder set by `more` (a scan hook, a fingerprinter).
pub fn app_with(more: impl FnOnce(AppBuilder) -> AppBuilder) -> (App, Scratch) {
    let tmp = tempfile::tempdir().expect("scratch dir");
    let config = tmp.path().join("config");
    let builder = App::builder(&config)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false);
    let app = more(builder).build().expect("app builds");
    (app, Scratch { tmp, config })
}

/// A fingerprinter that answers at once, so the pool pass a finished scan starts
/// does no real work.
pub struct Fixed;

impl musaic_services::fingerprint::Fingerprinter for Fixed {
    fn fingerprint(&self, _path: &Path) -> Result<(String, u64), String> {
        Ok(("AQAAstub".into(), 3))
    }
    fn implementation(&self) -> &str {
        musaic_db::FINGERPRINT_IMPL_RUST
    }
}

/// A pool that never sleeps.
pub struct NoSleep;

impl musaic_services::fingerprint_pool::PoolSleeper for NoSleep {
    fn sleep(
        &self,
        _d: std::time::Duration,
        cancel: &musaic_services::fingerprint::CancelToken,
    ) -> bool {
        !cancel.is_cancelled()
    }
}

/// An app whose fingerprinting and pool pacing are stubbed.
pub fn app_quiet_pool(more: impl FnOnce(AppBuilder) -> AppBuilder) -> (App, Scratch) {
    app_with(|b| {
        more(
            b.fingerprinting(musaic_services::production::Fingerprinting::Local(
                Arc::new(Fixed),
            ))
            .pool_sleeper(Arc::new(NoSleep)),
        )
    })
}

/// Points the app at a copy of the synthetic library, through the operation.
pub fn configure(app: &App, scratch: &Scratch) -> PathBuf {
    let lib = library_copy(scratch);
    app.ops()
        .library()
        .set_library_dir(lib.to_str().unwrap())
        .expect("library folder accepted");
    lib
}

/// Copies the synthetic library into the scratch dir and returns the copy (the
/// original is never written to).
pub fn library_copy(scratch: &Scratch) -> PathBuf {
    let dst = scratch.tmp.path().join("library");
    copy_dir(&musaic_testdata::synthetic_library(), &dst);
    dst
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).expect("create dir");
    for entry in std::fs::read_dir(src).expect("read dir") {
        let entry = entry.expect("entry");
        let to = dst.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), &to).expect("copy file");
        }
    }
}

/// Holds the restore gate: while it lives, work that writes is refused as busy.
/// Background work a scan started (the fingerprint pass, a check rerun) is
/// waited out first.
pub fn hold_restore(app: &App) -> RestoreGuard {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        match app.gate().begin_restore() {
            Ok(g) => return g,
            Err(_) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(e) => panic!("no work is running: {e}"),
        }
    }
}

/// Waits until the fingerprint pass a finished scan starts has finished, so a
/// check that reads fingerprints (duplicate tracks) sees every album's. The
/// pass runs on its own thread; on a slow machine a check run straight after
/// the scan can otherwise find no fingerprints at all.
#[allow(dead_code)] // not every test binary that includes this module calls it
pub fn wait_for_fingerprints(app: &App) {
    use musaic_services::fingerprint_pool::PoolStatus;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let s = app.ops().system().pool_status();
        if s.status == PoolStatus::Done && s.completed + s.errors >= s.total {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the fingerprint pass did not finish: {s:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

// ------------------------------------------------------------ agent bridge

use std::time::{Duration, SystemTime};

use musaic_app::ops::agent::{AgentError, CreatedPairing, Principal};
use musaic_commands::auth::{self, ExchangeRequest, client_proof, hex_decode, random_hex};
use musaic_commands::{PermissionKind, ToolCall, ToolError, ToolOutput, parse_call};
use musaic_secrets::MemoryStore;

/// A scripted wall clock the agent tests move by hand.
#[derive(Clone)]
pub struct FakeClock(pub Arc<Mutex<SystemTime>>);

impl FakeClock {
    pub fn new() -> Self {
        FakeClock(Arc::new(Mutex::new(
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000),
        )))
    }

    pub fn advance(&self, secs: u64) {
        *self.0.lock().unwrap() += Duration::from_secs(secs);
    }

    pub fn wall(&self) -> musaic_app::app::WallClock {
        let t = self.0.clone();
        Arc::new(move || *t.lock().unwrap())
    }
}

/// An app with a fake clock and an agent secrets store the test can read.
pub struct AgentWorld {
    pub app: App,
    pub scratch: Scratch,
    pub clock: FakeClock,
    pub store: Arc<MemoryStore>,
}

pub fn agent_world() -> AgentWorld {
    let clock = FakeClock::new();
    let store = Arc::new(MemoryStore::new());
    let (c2, s2) = (clock.clone(), store.clone());
    let (app, scratch) = app_quiet_pool(move |b| b.clock(c2.wall()).agent_secrets(s2));
    AgentWorld {
        app,
        scratch,
        clock,
        store,
    }
}

/// Start a scan and follow it from its first event.
pub fn scan(app: &App, force: bool) -> ScanSubscription {
    app.ops().scan().start(force).unwrap();
    match app.ops().scan().follow() {
        ScanFollow::Following(sub) => sub,
        ScanFollow::Idle(s) => panic!("expected a scan to follow, got idle: {s:?}"),
    }
}

/// An agent world whose library was configured and scanned.
pub fn agent_world_scanned() -> AgentWorld {
    let w = agent_world();
    configure(&w.app, &w.scratch);
    let n = scan(&w.app, false).count();
    assert!(n > 2);
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while w.app.gate().snapshot() != (0, false) {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The pass a scan starts writes fingerprints on its own thread; a test
    // that proves a read wrote nothing must not see those writes.
    wait_for_fingerprints(&w.app);
    w
}

pub fn config_id(app: &App) -> String {
    let resolved = musaic_core::config::resolve_path(app.config_dir()).unwrap();
    auth::config_dir_id(&resolved.to_string_lossy())
}

impl AgentWorld {
    pub fn pair(&self, name: &str, scopes: &[PermissionKind]) -> CreatedPairing {
        self.app
            .ops()
            .agent()
            .create_pairing(name, scopes)
            .expect("pairing created")
    }

    /// The handshake an honest client makes, then the principal of its token.
    pub fn login(&self, pairing_id: &str) -> Principal {
        let ops_agent = self.app.ops();
        let agent = ops_agent.agent();
        let hello = agent.hello();
        let secret = hex_decode(
            &musaic_secrets::agent::get_secret(
                self.store.as_ref(),
                &config_id(&self.app),
                pairing_id,
            )
            .unwrap()
            .expect("the secret is in the store"),
        )
        .unwrap();
        let client_nonce = random_hex(16);
        let proof = client_proof(
            &secret,
            pairing_id,
            &hello.instance_id,
            &hello.server_nonce,
            &client_nonce,
        );
        let resp = agent
            .exchange(&ExchangeRequest {
                pairing_id: pairing_id.to_string(),
                instance_id: hello.instance_id.clone(),
                server_nonce: hello.server_nonce.clone(),
                client_nonce: client_nonce.clone(),
                client_proof: proof,
            })
            .expect("exchange succeeds");
        assert!(auth::verify_server_proof(
            &secret,
            &resp.server_proof,
            pairing_id,
            &hello.instance_id,
            &hello.server_nonce,
            &client_nonce
        ));
        agent
            .authenticate(&resp.token)
            .expect("the token authenticates")
    }

    /// One tool call from a JSON body, as the HTTP route would parse it.
    pub fn call(
        &self,
        p: &Principal,
        tool: &str,
        body: serde_json::Value,
    ) -> Result<ToolOutput, ToolError> {
        let call: ToolCall = parse_call(tool, body.to_string().as_bytes())?;
        self.app.ops().agent().call_tool(p, call)
    }
}

pub fn tool_code(e: &Result<ToolOutput, ToolError>) -> String {
    match e {
        Ok(_) => "ok".into(),
        Err(e) => e.code.as_str().to_string(),
    }
}

pub fn agent_err_code(e: &AgentError) -> String {
    match e {
        AgentError::Tool(t) => t.code.as_str().to_string(),
        AgentError::Conflict { .. } => "CONFLICT".into(),
        AgentError::ChangedSince { .. } => "CHANGED_SINCE".into(),
        AgentError::Op(_) => "OP".into(),
    }
}

/// Makes `n` more albums with an open finding of `check`: each a copy of the
/// album of that check's first open finding (its row and its finding), in a
/// new empty folder under `library`. For bulk runs at scale without copying
/// audio. Returns the new album ids.
#[allow(dead_code)] // not every test binary that includes this module calls it
pub fn clone_finding_albums(app: &App, library: &Path, check: &str, n: usize) -> Vec<String> {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    let (finding, album): (i64, String) = conn
        .query_row(
            "SELECT id, album_id FROM check_findings WHERE check_id=?1 AND album_id IS NOT NULL
               AND resolved_at IS NULL ORDER BY id LIMIT 1",
            [check],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let columns = |table: &str| -> Vec<String> {
        let mut stmt = conn
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    let album_cols = columns("albums");
    let finding_cols: Vec<String> = columns("check_findings")
        .into_iter()
        .filter(|c| c != "id")
        .collect();
    let pick = |cols: &[String], subst: &[(&str, &str)]| -> String {
        cols.iter()
            .map(|c| {
                subst
                    .iter()
                    .find(|(name, _)| name == c)
                    .map_or(c.clone(), |(_, v)| (*v).to_string())
            })
            .collect::<Vec<_>>()
            .join(",")
    };
    let album_sql = format!(
        "INSERT INTO albums ({}) SELECT {} FROM albums WHERE id=?4",
        album_cols.join(","),
        pick(
            &album_cols,
            &[("id", "?1"), ("path", "?2"), ("dir_name", "?3")]
        )
    );
    let finding_sql = format!(
        "INSERT INTO check_findings ({}) SELECT {} FROM check_findings WHERE id=?2",
        finding_cols.join(","),
        pick(&finding_cols, &[("album_id", "?1")])
    );
    // The stored spelling of the library folder (resolved, as a scan wrote it).
    let stored: String = conn
        .query_row("SELECT path FROM albums WHERE id=?1", [&album], |r| {
            r.get(0)
        })
        .unwrap();
    let parent = Path::new(&stored).parent().unwrap().to_path_buf();
    let tx = musaic_db::immediate(&conn).unwrap();
    let mut ids = Vec::with_capacity(n);
    for i in 0..n {
        let id = format!("{:016x}", 0xb000_0000_0000_0000u64 + i as u64);
        let dir_name = format!("Bulk Artist - Album {i:04} [FLAC]");
        let dir = library.join(&dir_name);
        std::fs::create_dir_all(&dir).unwrap();
        let path = parent.join(&dir_name);
        tx.execute(
            &album_sql,
            rusqlite::params![id, path.to_str().unwrap(), dir_name, album],
        )
        .unwrap();
        tx.execute(&finding_sql, rusqlite::params![id, finding])
            .unwrap();
        ids.push(id);
    }
    tx.commit().unwrap();
    ids
}

/// How many open findings `check` has now: the number a bulk run is confirmed
/// with.
pub fn open_count(app: &App, check: &str) -> usize {
    app.ops()
        .checks()
        .list_findings(&FindingsQuery {
            check_id: Some(check.into()),
            ..FindingsQuery::default()
        })
        .unwrap()
        .len()
}

/// A bulk run confirmed for every open finding of `check`, as the dialog sends it.
pub fn bulk_run(app: &App, check: &str, research: bool) -> BulkRun {
    BulkRun {
        research,
        confirmed: open_count(app, check),
    }
}

/// The thread of the app's 30-second upkeep (`agent::start_expiry_ticker`).
const UPKEEP_THREAD: &str = "agent-expiry";

/// One `AgentStateChanged(work)` event.
#[derive(Debug, Clone)]
struct WorkEvent {
    by_upkeep: bool,
    ids: Vec<String>,
}

/// The `AgentStateChanged(work)` events published since it was made, each with
/// whether the app's upkeep published it. A bus subscriber runs on the thread
/// that publishes, so the thread's name tells.
pub struct WorkEvents(Arc<Mutex<Vec<WorkEvent>>>);

impl WorkEvents {
    /// Publishes what is pending first, so that a run's pages hold only its own
    /// requests.
    pub fn from_now(app: &App) -> WorkEvents {
        use musaic_events::{AgentWhat, Event, EventKind, Subscriber, Topic};

        app.ops().agent().sweep_delegation();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        app.bus().register(
            Topic::Kind(EventKind::AgentStateChanged),
            Subscriber::from_fn(move |event| {
                if let Event::AgentStateChanged {
                    what: AgentWhat::Work,
                    ids,
                } = event
                {
                    sink.lock().unwrap().push(WorkEvent {
                        by_upkeep: std::thread::current().name() == Some(UPKEEP_THREAD),
                        ids: ids.clone(),
                    });
                }
                Ok(())
            })
            .key("test-work-events")
            .name("test-work-events"),
        );
        WorkEvents(seen)
    }

    /// One run made every request there is, and published them by the page (128)
    /// and not one by one.
    ///
    /// The upkeep publishes what is pending too, twice each time it runs, and
    /// each time splits a page of the run: how many events there are in all
    /// depends on how long the run takes. How many the run itself publishes
    /// does not. It publishes after every 128th request and at its end, and each
    /// time leaves nothing pending, so each time it finds at most one page,
    /// less what the upkeep took. Without the upkeep that is exactly
    /// `div_ceil(128)` events, since fewer could not name every request.
    ///
    /// Everything the upkeep did not publish is counted as the run's. The two can
    /// both name a request when they read the outbox at the same moment, so
    /// only the run's own events are held to naming each once.
    pub fn assert_one_run_by_the_page(&self, app: &App) {
        const PAGE: usize = 128;
        let events = self.0.lock().unwrap().clone();
        let sizes: Vec<(bool, usize)> = events.iter().map(|e| (e.by_upkeep, e.ids.len())).collect();
        let conn = musaic_db::open_connection(app.db_path()).unwrap();
        let made: BTreeSet<String> = conn
            .prepare("SELECT id FROM delegated_work")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(
            events.iter().all(|e| (1..=PAGE).contains(&e.ids.len())),
            "(by the upkeep, requests): {sizes:?}"
        );
        let named: BTreeSet<String> = events.iter().flat_map(|e| e.ids.clone()).collect();
        assert_eq!(named, made, "every request is named, and nothing else");

        let of_run: Vec<&WorkEvent> = events.iter().filter(|e| !e.by_upkeep).collect();
        assert!(
            of_run.len() <= made.len().div_ceil(PAGE),
            "(by the upkeep, requests): {sizes:?}"
        );
        let ids: Vec<&String> = of_run.iter().flat_map(|e| &e.ids).collect();
        let once: BTreeSet<&String> = ids.iter().copied().collect();
        assert_eq!(ids.len(), once.len(), "the run named a request twice");
    }
}
