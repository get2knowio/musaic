//! Looking at albums changes nothing (spec 009): over every album of the
//! synthetic library, the reads the album panel makes send no request, write
//! none of the stored tables and leave the files as they were.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::{Sandbox, call, files, tables};
use musaic_api::{AppState, Network, router};
use musaic_events::{Subscriber, Topic};
use musaic_net::{Request, Response, Transport, TransportError};
use serde_json::{Value, json};

/// Counts what would have gone out, and answers nothing.
#[derive(Default)]
struct Counting(AtomicUsize);

impl Transport for Counting {
    fn send(&self, _request: &Request) -> Result<Response, TransportError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Response {
            status: 503,
            headers: Vec::new(),
            body: Vec::new(),
        })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn looking_at_every_album_changes_nothing() {
    let sb = Sandbox::new();
    let out = Arc::new(Counting::default());
    let st = AppState::builder(&sb.cfg)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Live(out.clone()))
        .fingerprinting(common::no_key_fingerprinting())
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false)
        .build()
        .unwrap();
    let db = st.db_path().to_path_buf();
    let gate = st.gate().clone();
    let published = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&published);
    st.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }),
    );
    let app = router(st);
    let stored = "/api/albums/0000000000000000/resolution/stored";
    assert_eq!(call(&app, "GET", stored, None).await.status, 409);
    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&sb.lib)})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(common::scan(&app).await.status, 200);
    let deadline = Instant::now() + Duration::from_secs(30);
    while gate.snapshot() != (0, false) {
        assert!(Instant::now() < deadline, "the scan did not let go");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(call(&app, "GET", stored, None).await.status, 404);
    let albums = call(&app, "GET", "/api/albums", None).await.json();
    let ids: Vec<String> = albums["albums"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap().to_owned())
        .collect();
    assert!(ids.len() > 2);

    let summary = call(&app, "GET", "/api/scan/summary", None).await.json();
    let scan_id = summary["scan"]["id"].as_str().unwrap().to_owned();
    let published_before = published.load(Ordering::SeqCst);
    let tables_before = tables(&db);
    let mut files_before = BTreeMap::new();
    files(&sb.lib, &mut files_before);
    let sent_before = out.0.load(Ordering::SeqCst);

    for id in &ids {
        // The reads the panel already made (these pass without the stored
        // route: a guard that they stay reads).
        for path in [
            format!("/api/albums/{id}"),
            format!("/api/albums/{id}/tracks"),
            "/api/checks/findings".to_owned(),
        ] {
            let r = call(&app, "GET", &path, None).await;
            assert_eq!(r.status, 200, "{path}: {}", r.text());
        }
        let cover = call(&app, "GET", &format!("/api/albums/{id}/cover"), None).await;
        assert!([200, 404].contains(&cover.status), "{}", cover.status);
        let held = call(
            &app,
            "GET",
            &format!("/api/albums/{id}/resolution/stored"),
            None,
        )
        .await;
        assert_eq!(held.status, 200, "{}", held.text());
        assert_eq!(held.json(), Value::Null);
    }

    // The scan record's reads.
    for path in [
        "/api/scan/summary".to_owned(),
        "/api/scan/records".to_owned(),
        // The automation rule's status and preview (spec 020).
        "/api/automation".to_owned(),
        "/api/automation/preview".to_owned(),
        "/api/automation/runs".to_owned(),
        // The cover rule's status and preview (spec 021).
        "/api/cover-rule".to_owned(),
        "/api/cover-rule/preview".to_owned(),
        "/api/cover-rule/runs".to_owned(),
        format!("/api/scan/records/{scan_id}/albums?kind=new"),
        // Spec 019: the research preference's status.
        "/api/research/after-scan".to_owned(),
    ] {
        let r = call(&app, "GET", &path, None).await;
        assert_eq!(r.status, 200, "{path}: {}", r.text());
    }
    // One run's read; no run exists here.
    let r = call(&app, "GET", "/api/automation/runs/none", None).await;
    assert_eq!(r.status, 404, "{}", r.text());
    assert_eq!(
        published.load(Ordering::SeqCst),
        published_before,
        "an event was published"
    );
    assert_eq!(gate.snapshot(), (0, false), "something was started");

    assert_eq!(
        out.0.load(Ordering::SeqCst),
        sent_before,
        "a request went out"
    );
    assert!(tables(&db) == tables_before, "a stored table changed");
    let mut files_after = BTreeMap::new();
    files(&sb.lib, &mut files_after);
    assert!(files_after == files_before, "a library file changed");
}
