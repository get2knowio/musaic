//! `POST /api/scan/start`: start the library scan without subscribing to it.
//! The UI starts scans only through it (and through rescan) and watches them
//! through `/api/scan/follow`, which starts none. Not a route of the Python
//! app (`EXTRA_ROUTES`), so nothing is recorded.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::Request;
use common::{Got, Sandbox, call, get, send};
use musaic_api::{AppState, Fingerprinting, Network, router};
use musaic_events::{Event, Subscriber, Topic};
use musaic_services::fingerprint::{CancelToken, Fingerprinter};
use musaic_services::fingerprint_pool::PoolSleeper;
use serde_json::{Value, json};
use tower::ServiceExt;

struct Fixed;

impl Fingerprinter for Fixed {
    fn fingerprint(&self, _path: &std::path::Path) -> Result<(String, u64), String> {
        Ok(("AQAAstub".into(), 3))
    }
    fn implementation(&self) -> &str {
        musaic_db::FINGERPRINT_IMPL_RUST
    }
}

struct NoSleep;

impl PoolSleeper for NoSleep {
    fn sleep(&self, _d: Duration, cancel: &CancelToken) -> bool {
        !cancel.is_cancelled()
    }
}

/// A state whose scans park in each album while `park` is set, and the count of
/// completed scans.
struct Rig {
    st: AppState,
    app: axum::Router,
    park: Arc<AtomicBool>,
    completed: Arc<AtomicUsize>,
}

fn rig(sb: &Sandbox) -> Rig {
    let park = Arc::new(AtomicBool::new(false));
    let p2 = Arc::clone(&park);
    let st = AppState::builder(&sb.cfg)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .frontend_dir(None)
        .subscribers(false)
        .auto_snapshot(false)
        .fingerprinting(Fingerprinting::Local(Arc::new(Fixed)))
        .pool_sleeper(Arc::new(NoSleep))
        .on_scan_album(Arc::new(move |_album, _fresh| {
            let deadline = Instant::now() + Duration::from_secs(30);
            while p2.load(Ordering::SeqCst) {
                assert!(Instant::now() < deadline, "the scan was never released");
                std::thread::sleep(Duration::from_millis(2));
            }
        }))
        .build()
        .unwrap();
    let completed = Arc::new(AtomicUsize::new(0));
    let c2 = Arc::clone(&completed);
    st.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |ev| {
            if let Event::LibraryScanCompleted { .. } = ev {
                c2.fetch_add(1, Ordering::SeqCst);
            }
            Ok(())
        }),
    );
    let app = router(st.clone());
    Rig {
        st,
        app,
        park,
        completed,
    }
}

async fn configure(app: &axum::Router, sb: &Sandbox) {
    let r = call(
        app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&sb.lib)})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
}

async fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out waiting for {what}");
}

async fn start(app: &axum::Router) -> Got {
    call(app, "POST", "/api/scan/start", None).await
}

async fn status(app: &axum::Router) -> Value {
    call(app, "GET", "/api/scan/status", None).await.json()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn start_answers_the_scan_state_and_a_second_start_is_the_same_scan() {
    let sb = Sandbox::new();
    let r = rig(&sb);
    configure(&r.app, &sb).await;
    r.park.store(true, Ordering::SeqCst);

    let got = start(&r.app).await;
    assert_eq!(got.status, 200, "{}", got.text());
    let first = got.json();
    assert_eq!(first["status"], "running", "{first}");
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    let st = r.st.clone();
    eventually("the first album", || st.scan().state().scanned >= 1).await;
    let now = status(&r.app).await;
    assert_eq!(keys(&first), keys(&now), "the body of GET /api/scan/status");

    let got = start(&r.app).await;
    assert_eq!(got.status, 200, "{}", got.text());
    let second = got.json();
    assert_eq!(second["status"], "running", "{second}");
    assert_eq!(second["started_at"], first["started_at"], "no new scan");

    r.park.store(false, Ordering::SeqCst);
    let completed = Arc::clone(&r.completed);
    eventually("completion published", || {
        completed.load(Ordering::SeqCst) >= 1
    })
    .await;
    let st = r.st.clone();
    eventually("guard released", || st.gate().snapshot() == (0, false)).await;
    assert_eq!(r.completed.load(Ordering::SeqCst), 1);

    // Following afterwards replays the scan and starts none.
    let text = call(&r.app, "GET", "/api/scan/follow", None).await.text();
    assert!(text.contains("event: done\n"), "{text}");
    let after = status(&r.app).await;
    assert_eq!(after["status"], "done");
    assert_eq!(after["started_at"], first["started_at"]);
    assert_eq!(r.completed.load(Ordering::SeqCst), 1);
}

async fn refusal(app: &axum::Router) -> Value {
    let got = start(app).await;
    assert_eq!(got.status, 409, "{}", got.text());
    got.json()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn start_is_refused_during_a_restore_then_without_a_library() {
    let sb = Sandbox::new();
    let r = rig(&sb);
    // A restore holds the gate: said before the library is looked at.
    let restore = r.st.gate().begin_restore().unwrap();
    let busy = refusal(&r.app).await;
    drop(restore);
    // No folder configured.
    let none = refusal(&r.app).await;
    assert_eq!(none, json!({"detail": "No library directory configured"}));
    assert_ne!(busy, none);
    // A configured folder that is gone.
    configure(&r.app, &sb).await;
    std::fs::remove_dir_all(&sb.lib).unwrap();
    let gone = refusal(&r.app).await;
    let detail = gone["detail"].as_str().unwrap();
    assert!(
        detail.starts_with("Configured library directory does not exist: "),
        "{detail}"
    );
    assert_eq!(status(&r.app).await["status"], "idle", "nothing started");
}

/// A path of the route table with every parameter filled in.
fn concrete(path: &str) -> String {
    let filled = |seg: &str| if seg.starts_with('{') { "1" } else { seg }.to_string();
    path.split('/').map(filled).collect::<Vec<_>>().join("/")
}

/// Connecting starts nothing: with a library configured and no scan run, every
/// GET the router serves, and the retired `/api/scan/stream`, leaves the scan
/// idle. A reader that reconnects on its own can therefore never start one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_get_starts_a_scan() {
    let sb = Sandbox::new();
    let r = rig(&sb);
    configure(&r.app, &sb).await;
    let mut paths: Vec<String> = musaic_api::route_table()
        .iter()
        .filter(|row| row.method == "GET")
        .map(|row| concrete(row.path))
        .collect();
    assert!(paths.iter().any(|p| p == "/api/scan/follow"), "{paths:?}");
    paths.push("/api/scan/stream".into());
    paths.push("/api/scan/stream?force=true".into());
    for path in paths {
        // The response only, not its body: the feeds never end. A scan would
        // have been started before the response exists.
        let resp = r.app.clone().oneshot(get(&path)).await.unwrap();
        let state = r.st.scan().state();
        assert_eq!(state.status.as_str(), "idle", "GET {path} started a scan");
        if path.starts_with("/api/scan/stream") {
            assert_eq!(resp.status().as_u16(), 404, "GET {path}");
        }
    }
    assert_eq!(r.completed.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn start_is_a_post_behind_the_origin_check() {
    let sb = Sandbox::new();
    let r = rig(&sb);
    configure(&r.app, &sb).await;
    // As every POST-only route here, a GET falls through to the `/api` JSON
    // 404 (the Python app's catch-all routing), not a 405.
    let got = call(&r.app, "GET", "/api/scan/start", None).await;
    assert_eq!(got.status, 404, "{}", got.text());
    let req = Request::builder()
        .method("POST")
        .uri("/api/scan/start")
        .header("origin", "http://evil.example")
        .body(Body::empty())
        .unwrap();
    let got = send(&r.app, req).await;
    assert_eq!(got.status, 403, "{}", got.text());
    assert_eq!(status(&r.app).await["status"], "idle", "nothing started");
}
