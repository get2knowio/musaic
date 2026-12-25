//! The wire form of the research-after-scan preference (spec 019,
//! contracts/research-after-scan.md): three routes, their shapes and their
//! refusals.

mod common;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use common::{Got, call, send_raw};
use musaic_api::{AppState, LaunchGate, Network, RouterOptions, router, router_with};
use musaic_commands::PermissionKind as K;
use serde_json::{Value, json};

const STATUS: &str = "/api/research/after-scan";
const ENABLE: &str = "/api/research/after-scan/enable";
const DISABLE: &str = "/api/research/after-scan/disable";

struct World {
    tmp: tempfile::TempDir,
    st: AppState,
    app: Router,
}

fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let st = AppState::builder(tmp.path().join("config"))
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false)
        .build()
        .unwrap();
    let app = router(st.clone());
    World { tmp, st, app }
}

impl World {
    async fn choose_library(&self) {
        let lib = self.tmp.path().join("library");
        std::fs::create_dir(&lib).unwrap();
        let body = json!({"library_dir": lib.to_str().unwrap()});
        let r = call(&self.app, "POST", "/api/config", Some(&body)).await;
        assert_eq!(r.status, 200, "{}", r.text());
    }

    fn pair(&self, name: &str) -> String {
        self.st
            .ops()
            .agent()
            .create_pairing(name, &[K::LibraryRead, K::ProposalSubmit])
            .unwrap()
            .pairing
            .id
    }

    async fn status(&self) -> Value {
        let r = call(&self.app, "GET", STATUS, None).await;
        assert_eq!(r.status, 200, "{}", r.text());
        assert!(!r.text().contains(self.tmp.path().to_str().unwrap()));
        r.json()
    }

    async fn enable(&self, fingerprint: &Value) -> Got {
        let body = json!({"assistantsFingerprint": fingerprint});
        call(&self.app, "POST", ENABLE, Some(&body)).await
    }
}

fn keys(v: &Value) -> Vec<&str> {
    let mut k: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    k.sort_unstable();
    k
}

const ALWAYS: [&str; 7] = [
    "assistants",
    "assistantsFingerprint",
    "canEnable",
    "neverScanned",
    "state",
    "unreadable",
    "consentedAt",
];

fn without(names: &[&str]) -> Vec<&'static str> {
    let mut k: Vec<&str> = ALWAYS
        .iter()
        .copied()
        .filter(|k| !names.contains(k))
        .collect();
    k.sort_unstable();
    k
}

#[tokio::test]
async fn the_shapes_are_the_contracts() {
    let w = world();
    let off = w.status().await;
    assert_eq!(keys(&off), without(&["consentedAt"]));
    assert_eq!(
        (&off["state"], &off["assistants"]),
        (&json!("off"), &json!([]))
    );
    assert_eq!(off["canEnable"], false);
    assert_eq!(off["neverScanned"], true);
    assert_eq!(off["unreadable"], false);

    w.choose_library().await;
    let id = w.pair("Helper");
    let ready = w.status().await;
    assert_eq!(ready["assistants"], json!([{"id": id, "name": "Helper"}]));
    assert_eq!(ready["canEnable"], true);

    let on = w.enable(&ready["assistantsFingerprint"]).await;
    assert_eq!(on.status, 200, "{}", on.text());
    let on = on.json();
    assert_eq!(keys(&on), without(&[]));
    assert_eq!(on["state"], "on");
    assert_eq!(on, w.status().await);

    w.pair("Second");
    let paused = w.status().await;
    assert_eq!(paused["state"], "paused");
    assert_eq!(paused["pausedReason"], "assistants_changed");
    assert_eq!(paused["consentedAt"], on["consentedAt"]);

    let off = call(&w.app, "POST", DISABLE, None).await;
    assert_eq!(off.status, 200, "{}", off.text());
    assert_eq!(off.json()["state"], "off");
}

#[tokio::test]
async fn the_refusals() {
    let w = world();
    w.choose_library().await;
    let none = w.status().await;
    let r = w.enable(&none["assistantsFingerprint"]).await;
    assert_eq!(
        (r.status, &r.json()["reason"]),
        (409, &json!("no_assistant")),
        "{}",
        r.text()
    );

    w.pair("Helper");
    let r = w.enable(&none["assistantsFingerprint"]).await;
    assert_eq!(
        (r.status, &r.json()["reason"]),
        (409, &json!("assistants_changed")),
        "{}",
        r.text()
    );

    for body in [
        None,
        Some(json!({})),
        Some(json!({"assistantsFingerprint": 3})),
        Some(json!({"assistantsFingerprint": "x", "more": true})),
    ] {
        let r = call(&w.app, "POST", ENABLE, body.as_ref()).await;
        assert_eq!(r.status, 422, "{body:?}: {}", r.text());
    }
    assert_eq!(w.status().await["state"], "off");
}

#[tokio::test]
async fn the_launch_gate_and_the_host_check_cover_the_three_routes() {
    let w = world();
    w.choose_library().await;
    w.pair("Helper");
    let gated = router_with(
        w.st.clone(),
        RouterOptions {
            launch: Some(Arc::new(LaunchGate::new(41999, "aa11".repeat(16)))),
        },
    );
    for (method, path) in [("GET", STATUS), ("POST", ENABLE), ("POST", DISABLE)] {
        let request = |host: &str, origin: Option<&str>| {
            let mut b = Request::builder()
                .method(method)
                .uri(path)
                .header("host", host);
            if let Some(origin) = origin {
                b = b.header("origin", origin);
            }
            b.body(Body::empty()).unwrap()
        };
        // No cookie.
        let r = send_raw(&gated, request("127.0.0.1:41999", None)).await;
        assert_eq!(r.status, 403, "{path}: {}", r.text());
        assert!(r.text().contains("launch cookie"), "{}", r.text());
        // Another host, and another origin.
        let r = send_raw(&w.app, request("musaic.example", None)).await;
        assert_eq!(r.status, 403, "{path}: {}", r.text());
        let r = send_raw(
            &w.app,
            request("127.0.0.1:41999", Some("https://musaic.example")),
        )
        .await;
        assert_eq!(r.status, 403, "{path}: {}", r.text());
    }
    assert_eq!(w.status().await["state"], "off");
}

#[tokio::test]
async fn cancel_waiting_answers_how_many_it_cancelled() {
    const CANCEL: &str = "/api/research/after-scan/cancel-waiting";
    let w = world();
    let conn = musaic_db::open_connection(w.st.db_path()).unwrap();
    let epoch = musaic_db::delegated_work::epoch(&conn).unwrap();
    for (n, scan) in ["s1", "s2", "s3"].iter().enumerate() {
        let id = format!("request-{n}");
        let batch = musaic_db::delegated_work::NewBatch {
            id: scan,
            origin: musaic_db::delegated_work::BatchOrigin::AfterScan,
            check_id: None,
            scan_id: Some(scan),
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
        musaic_db::delegated_work::enqueue_new(&conn, &work, &batch, &epoch, None, None, 1)
            .unwrap();
    }
    let cancel = |body: Option<Value>| {
        let app = w.app.clone();
        async move {
            let r = call(&app, "POST", CANCEL, body.as_ref()).await;
            (r.status, r.json())
        }
    };
    assert_eq!(
        cancel(Some(json!({"scanId": "s2"}))).await,
        (200, json!({"cancelled": 1}))
    );
    assert_eq!(
        cancel(Some(json!({}))).await,
        (200, json!({"cancelled": 2}))
    );
    assert_eq!(cancel(None).await, (200, json!({"cancelled": 0})));
    assert_eq!(cancel(Some(json!({"scanId": 3}))).await.0, 422);
}
