//! The acceptance story of spec 020 over HTTP (`quickstart.md`, steps 1 to
//! 8), with invented albums and a stub catalog service: choose the mode,
//! preview, activate, one of six albums confirmed, pause and resume, a
//! completion reported twice and a restart, the three lapses, and Run now.
//! Every library file has the same bytes and time throughout.

mod common;
#[path = "../../musaic-app/tests/common/rule_catalog.rs"]
mod invented;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use axum::Router;
use common::{Got, Sandbox, call, files};
use invented::*;
use musaic_api::{AppState, Network, router};
use musaic_events::Event;
use musaic_net::{Request, Response, Transport, TransportError};
use serde_json::{Value, json};

/// The catalog service: the invented albums' answers, nothing for the rest.
/// While it is parked, the rule's searches wait; the checks' requests do not.
#[derive(Default)]
struct Stub {
    answers: Mutex<HashMap<String, Response>>,
    sent: Mutex<Vec<String>>,
    parked: AtomicBool,
    waiting: AtomicBool,
}

impl Transport for Stub {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        let deadline = Instant::now() + Duration::from_secs(60);
        // A check's listing of releases has this limit too, but no query.
        let url = request.url();
        let of_the_rule = url.contains("query=") && url.contains("limit=25");
        while of_the_rule && self.parked.load(Ordering::SeqCst) && Instant::now() < deadline {
            self.waiting.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.sent.lock().unwrap().push(request.url());
        if let Some(found) = self.answers.lock().unwrap().get(&request.replay_key()) {
            return Ok(found.clone());
        }
        Ok(Response {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: br#"{"count":0,"release-groups":[],"release-count":0,"releases":[],"results":[],"status":"ok"}"#
                .to_vec(),
        })
    }
}

type Files = BTreeMap<PathBuf, (Vec<u8>, SystemTime)>;

struct World {
    sb: Sandbox,
    lib: PathBuf,
    stub: Arc<Stub>,
    state: Option<AppState>,
    router: Router,
}

fn open(sb: &Sandbox, stub: &Arc<Stub>) -> (AppState, Router) {
    let state = AppState::builder(&sb.cfg)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Live(stub.clone()))
        .fingerprinting(common::no_key_fingerprinting())
        .frontend_dir(None)
        .auto_snapshot(false)
        .check_sweep(true)
        .sweep_network(true)
        .sweep_settle(Duration::from_millis(20))
        .build()
        .unwrap();
    let router = router(state.clone());
    (state, router)
}

async fn until<T>(what: &str, mut ready: impl AsyncFnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(found) = ready().await {
            return found;
        }
        assert!(Instant::now() < deadline, "waited for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

impl World {
    fn new() -> World {
        let sb = Sandbox::new();
        let lib = sb.work.join("ruled");
        std::fs::create_dir_all(&lib).unwrap();
        let stub = Arc::new(Stub::default());
        let (state, router) = open(&sb, &stub);
        World {
            sb,
            lib,
            stub,
            state: Some(state),
            router,
        }
    }

    fn restart(&mut self) {
        let old = self.state.take().unwrap();
        self.router = Router::new();
        old.app().shutdown();
        drop(old);
        let (state, router) = open(&self.sb, &self.stub);
        self.state = Some(state);
        self.router = router;
    }

    fn state(&self) -> &AppState {
        self.state.as_ref().unwrap()
    }

    fn invent(&self, title: &str, kind: Kind) {
        build(&self.lib, title);
        let mut answers = self.stub.answers.lock().unwrap();
        for (request, response) in catalog(title, kind) {
            answers.insert(request.replay_key(), response);
        }
    }

    fn listed(&self, title: &str) -> usize {
        let url = search_url(title);
        let sent = self.stub.sent.lock().unwrap();
        sent.iter().filter(|u| **u == url).count()
    }

    /// How often the releases of the album's own group were asked for, which
    /// comes after its search.
    fn listings(&self, title: &str) -> usize {
        let group = group_id(title);
        let sent = self.stub.sent.lock().unwrap();
        sent.iter()
            .filter(|u| u.contains("inc=") && u.contains(&group))
            .count()
    }

    fn files(&self) -> Files {
        let mut out = Files::new();
        files(&self.lib, &mut out);
        out
    }

    fn conn(&self) -> rusqlite::Connection {
        musaic_db::open_connection(self.state().app().db_path()).unwrap()
    }

    fn sql(&self, sql: &str) {
        self.conn().execute_batch(sql).unwrap();
    }

    fn confirmed_by_rule(&self) -> i64 {
        self.conn()
            .query_row(
                "SELECT COUNT(*) FROM release_confirmations WHERE confirmed_by = 'rule'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// Ask again while the work gate refuses.
    async fn ask(&self, method: &str, path: &str, body: Option<Value>) -> Got {
        until("the work gate", async || {
            let r = call(&self.router, method, path, body.as_ref()).await;
            let busy = r.status == 409 && r.json().get("reason").is_none();
            (!busy).then_some(r)
        })
        .await
    }

    async fn ok(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let r = self.ask(method, path, body).await;
        assert!(r.status < 300, "{method} {path}: {}", r.text());
        if r.text().is_empty() {
            return Value::Null;
        }
        r.json()
    }

    async fn status(&self) -> Value {
        self.ok("GET", "/api/automation", None).await
    }

    async fn mode(&self, mode: &str) {
        let body = json!({"mode": mode});
        self.ok("PUT", "/api/settings/cleanup-mode", Some(body))
            .await;
    }

    async fn activate(&self) {
        let preview = self.ok("GET", "/api/automation/preview", None).await;
        let body = json!({"digest": preview["digest"]});
        let r = self
            .ok("POST", "/api/automation/activate", Some(body))
            .await;
        assert_eq!(r["status"], "active");
    }

    async fn choose(&self, lib: &std::path::Path) {
        let body = json!({"library_dir": Sandbox::s(lib)});
        self.ok("POST", "/api/config", Some(body)).await;
    }

    /// Scan and return the id of the run it was owed, if any.
    async fn scan(&self) -> Option<String> {
        self.ok("POST", "/api/scan/start", None).await;
        call(&self.router, "GET", "/api/scan/follow", None).await;
        let summary = self.ok("GET", "/api/scan/summary", None).await;
        summary["automation"]["runId"].as_str().map(str::to_owned)
    }

    async fn run(&self, id: &str) -> Value {
        self.ok("GET", &format!("/api/automation/runs/{id}"), None)
            .await
    }

    async fn run_in(&self, id: &str, state: &str) -> Value {
        until(state, async || {
            Some(self.run(id).await).filter(|r| r["state"] == state)
        })
        .await
    }

    async fn parked(&self) {
        until("a lookup to be parked", async || {
            self.stub.waiting.load(Ordering::SeqCst).then_some(())
        })
        .await;
    }

    fn park(&self) {
        self.stub.waiting.store(false, Ordering::SeqCst);
        self.stub.parked.store(true, Ordering::SeqCst);
    }

    fn unpark(&self) {
        self.stub.parked.store(false, Ordering::SeqCst);
    }
}

/// Each album's outcome and reason, by title.
fn decided(run: &Value) -> BTreeMap<String, (String, String)> {
    run["albums"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
            (text(&a["title"]), (text(&a["outcome"]), text(&a["reason"])))
        })
        .collect()
}

fn said(outcome: &str, reason: &str) -> (String, String) {
    (outcome.to_owned(), reason.to_owned())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn from_choosing_the_mode_to_run_now() {
    let mut w = World::new();
    w.choose(&w.lib.clone()).await;

    // 1 and 2: three modes, Assisted first; choosing the third activates
    // nothing, and a scan then makes no lookup of the rule's.
    let first = w.status().await;
    assert_eq!(first["mode"], "assisted");
    assert_eq!(first["status"], "off");
    w.mode("intelligent").await;
    assert_eq!(w.status().await["status"], "not_activated");
    w.invent("Old", Kind::Unique);
    assert_eq!(w.scan().await, None);
    assert_eq!(w.listed("Old"), 0);

    // 3: the preview says what would be; activating changes nothing at once.
    let preview = w.ok("GET", "/api/automation/preview", None).await;
    assert_eq!(preview["eligible"], 1);
    for key in ["timing", "effects", "never", "lookups", "stops"] {
        assert!(!preview[key].as_array().unwrap().is_empty(), "{key}");
    }
    w.activate().await;
    assert_eq!(w.confirmed_by_rule(), 0);
    assert_eq!(w.listed("Old"), 0);

    // 4: six albums, one confirmed.
    for (title, kind) in [
        ("Unique", Kind::Unique),
        ("Twins", Kind::Twins),
        ("Unknown", Kind::NoDurations),
        ("Rejected", Kind::Unique),
        ("Grouped", Kind::NoFit),
        ("Vanishes", Kind::Unique),
    ] {
        w.invent(title, kind);
    }
    w.park();
    let run = w.scan().await.unwrap();
    w.parked().await;
    w.sql(&format!(
        "INSERT INTO album_blocked_mb_release_groups
             SELECT id, '{}', 't' FROM albums WHERE dir_name = '{}';
         UPDATE albums SET mb_release_group_mbid = '{}', mb_match_score = 100
             WHERE dir_name = '{}';",
        group_id("Rejected"),
        dir("Rejected"),
        group_id("Grouped"),
        dir("Grouped"),
    ));
    std::fs::remove_dir_all(w.lib.join(dir("Vanishes"))).unwrap();
    // The next scan marks it Missing before the rule reaches it.
    w.ok("POST", "/api/scan/start", None).await;
    call(&w.router, "GET", "/api/scan/follow", None).await;
    let before = w.files();
    w.unpark();
    let done = w.run_in(&run, "done").await;
    let got = decided(&done);
    assert_eq!(got.len(), 6, "{done}");
    assert_eq!(got["Unique"], said("confirmed", ""));
    assert_eq!(got["Twins"], said("not_unique", ""));
    assert_eq!(got["Unknown"], said("incomplete", "release_unclear"));
    assert_eq!(got["Rejected"], said("excluded", "rejected"));
    assert_eq!(got["Grouped"], said("no_fit", ""));
    assert_eq!(got["Vanishes"], said("excluded", "missing"));
    let unique = done["albums"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["title"] == "Unique")
        .unwrap();
    assert_eq!(unique["release"]["id"], release_id("Unique", 2));
    assert_eq!(w.confirmed_by_rule(), 1);
    assert_eq!(w.files(), before);

    // 5: a pause while an album is looked up confirms nothing further; resume
    // does the rest once.
    for title in ["Delta", "Echo", "Foxtrot"] {
        w.invent(title, Kind::Unique);
    }
    w.park();
    let run = w.scan().await.unwrap();
    w.parked().await;
    w.ok("POST", "/api/automation/pause", None).await;
    let before = w.files();
    w.unpark();
    // Until its lookup is answered whole there is nothing to confirm.
    until("the lookup to end", async || {
        let read = |title: &&str| w.listings(title) > 0;
        ["Delta", "Echo", "Foxtrot"].iter().any(read).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(w.confirmed_by_rule(), 1);
    w.ok("POST", "/api/automation/resume", None).await;
    let done = w.run_in(&run, "done").await;
    assert_eq!(done["counts"]["confirmed"], 3);
    assert_eq!(w.confirmed_by_rule(), 4);

    // 6: the completion again, and a restart: nothing twice.
    let asked = w.listed("Delta");
    w.state().app().bus().publish(&Event::LibraryScanCompleted {
        album_count: 1,
        scan_id: done["scanId"].as_str().unwrap().to_owned(),
    });
    w.restart();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.run(&run).await["counts"]["confirmed"], 3);
    assert_eq!((w.confirmed_by_rule(), w.listed("Delta")), (4, asked));
    assert_eq!(w.files(), before);

    // 7: each of a restore, another folder and another mode lapses it.
    let lapsed = |status: Value, reason: &str| {
        assert_eq!(status["status"], "lapsed", "{status}");
        assert_eq!(status["lapsedReason"], reason, "{status}");
    };
    let snapshot = w.ok("POST", "/api/db/snapshots", None).await;
    let name = snapshot["filename"].as_str().unwrap();
    w.ok("POST", &format!("/api/db/snapshots/{name}/restore"), None)
        .await;
    lapsed(w.status().await, "restored");
    w.activate().await;
    let other = w.sb.work.join("other");
    std::fs::create_dir_all(&other).unwrap();
    w.choose(&other).await;
    lapsed(w.status().await, "library_changed");
    w.choose(&w.lib.clone()).await;
    w.activate().await;
    w.mode("assisted").await;
    assert_eq!(w.status().await["status"], "off");
    w.mode("intelligent").await;
    lapsed(w.status().await, "mode_changed");

    // 8: Run now over an album no scan's run saw.
    w.invent("Golf", Kind::Unique);
    assert_eq!(w.scan().await, None);
    w.activate().await;
    let before = w.files();
    let library = json!({"scope": "library"});
    let prepared = w
        .ok("POST", "/api/automation/run-now", Some(library.clone()))
        .await;
    let id = prepared["runId"].as_str().unwrap().to_owned();
    let list = w.run_in(&id, "awaiting_approval").await;
    assert_eq!(decided(&list)["Golf"], said("would_confirm", ""));
    w.ok("POST", &format!("/api/automation/runs/{id}/cancel"), None)
        .await;
    assert_eq!(w.confirmed_by_rule(), 4);

    let prepared = w.ok("POST", "/api/automation/run-now", Some(library)).await;
    let id = prepared["runId"].as_str().unwrap().to_owned();
    let list = w.run_in(&id, "awaiting_approval").await;
    let would = list["counts"]["wouldConfirm"].as_i64().unwrap();
    let body = json!({"digest": list["digest"]});
    w.ok(
        "POST",
        &format!("/api/automation/runs/{id}/approve"),
        Some(body),
    )
    .await;
    let done = w.run_in(&id, "done").await;
    assert_eq!(decided(&done)["Golf"], said("confirmed", ""));
    assert_eq!(done["counts"]["confirmed"].as_i64().unwrap(), would);
    assert_eq!(w.confirmed_by_rule(), 4 + would);
    assert_eq!(w.files(), before);
}

/// Writes the folder a real-app pass runs on: `library/` with invented albums
/// and `replay/` with the catalog's answers for `musaic-api --network replay`.
/// `later/` holds albums to copy into the library between scans.
///
/// ```sh
/// MUSAIC_RULE_REPLAY_OUT=$(mktemp -d) cargo test -p musaic-api \
///     --test automation_acceptance write_replay_folder -- --ignored
/// ```
#[test]
#[ignore = "writes a folder for a hand-run pass of the real app"]
fn write_replay_folder() {
    use base64::Engine as _;
    let out =
        PathBuf::from(std::env::var("MUSAIC_RULE_REPLAY_OUT").expect("set MUSAIC_RULE_REPLAY_OUT"));
    let replay = out.join("replay");
    std::fs::create_dir_all(&replay).unwrap();
    for (folder, title, kind) in [
        ("library", "Before", Kind::Unique),
        ("later", "Unique", Kind::Unique),
        ("later", "Twins", Kind::Twins),
        ("later", "Unknown", Kind::NoDurations),
        ("later", "Rejected", Kind::Unique),
        ("later", "Grouped", Kind::NoFit),
        ("later", "Vanishes", Kind::Unique),
    ] {
        build(&out.join(folder), title);
        for (request, response) in catalog(title, kind) {
            let record = json!({
                "status": response.status,
                "headers": {"content-type": "application/json"},
                "content_b64": base64::engine::general_purpose::STANDARD.encode(&response.body),
            });
            let path = replay.join(format!("{}.json", request.replay_key()));
            std::fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();
        }
    }
}
