//! Comparing editions and previewing changes writes nothing (spec 013): over a
//! whole session, with every subscriber on, an anchored and an unanchored
//! album, a waiting permission request, a waiting research proposal and a
//! stored key, the library files, the config folder's files, every row of every
//! table, the keyring and the bus are the same before and after. One real apply then shows that the
//! comparison sees a write.

mod common;
#[path = "../../musaic-services/tests/common/editions.rs"]
mod fixture;
#[path = "../../musaic-services/tests/common/mod.rs"]
mod svc;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use common::{HOST, Sandbox, call, send, tables};
use fixture::*;
use musaic_api::{AppState, Network, router};
use musaic_db::agent;
use musaic_events::{Event, Subscriber, Topic};
use musaic_scan::py_resolve;
use musaic_secrets::{SecretStore, StoreError};
use serde_json::{Value, json};

/// A keyring whose whole contents can be compared.
#[derive(Default)]
struct Keys(Mutex<BTreeMap<String, String>>);

impl SecretStore for Keys {
    fn get(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), StoreError> {
        self.0.lock().unwrap().insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), StoreError> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

fn id_of(dir: &Path) -> String {
    musaic_core::album_id(&py_resolve(dir).to_string_lossy())
}

type Files = BTreeMap<PathBuf, (Vec<u8>, SystemTime)>;
type State = (
    BTreeMap<String, Vec<String>>,
    Files,
    BTreeMap<String, String>,
);

fn state(db: &Path, library: &Path, keys: &Keys) -> State {
    let mut files = Files::new();
    common::files(library, &mut files);
    // Thumbnails, records, `config.json`. Not the database, whose file a
    // reader's WAL changes (its rows are compared), nor the log.
    let mut config = Files::new();
    common::files(db.parent().unwrap(), &mut config);
    config.retain(|p, _| {
        let name = p.file_name().unwrap().to_string_lossy();
        !name.starts_with("library.db") && !name.starts_with("server.log")
    });
    files.extend(config);
    (tables(db), files, keys.0.lock().unwrap().clone())
}

/// Wait until the background work the setup started has stopped writing.
fn settle(st: &AppState, library: &Path, keys: &Keys) {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut last = state(st.db_path(), library, keys);
    let mut quiet = 0;
    while quiet < 10 {
        assert!(Instant::now() < deadline, "the library did not settle");
        std::thread::sleep(Duration::from_millis(100));
        let now = state(st.db_path(), library, keys);
        quiet = if now == last && st.gate().snapshot() == (0, false) {
            quiet + 1
        } else {
            0
        };
        last = now;
    }
}

fn upload(path: &str, bytes: &[u8]) -> Request<Body> {
    let mut body = Vec::new();
    body.extend_from_slice(
        b"--XX\r\ncontent-disposition: form-data; name=\"cover\"; filename=\"c.jpg\"\r\n\
          content-type: image/jpeg\r\n\r\n",
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n--XX--\r\n");
    Request::builder()
        .method("POST")
        .uri(path)
        .header("host", HOST)
        .header("content-type", "multipart/form-data; boundary=XX")
        .body(Body::from(body))
        .unwrap()
}

async fn ok(app: &Router, method: &str, path: &str, body: Option<Value>) -> Value {
    let r = call(app, method, path, body.as_ref()).await;
    assert_eq!(r.status, 200, "{method} {path}: {}", r.text());
    r.json()
}

/// Preview one edition with every combination of up to eight ticks.
async fn every_tick(app: &Router, album: &str, release: &str, staged: &str) {
    let path = format!("/api/albums/{album}/editions/preview");
    let full = ok(app, "POST", &path, Some(json!({"release_id": release}))).await;
    let ids: BTreeSet<String> = full["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["group"] == "verified")
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect();
    assert!(!ids.is_empty(), "{release}");
    let ids: Vec<String> = ids.into_iter().take(8).collect();
    for mask in 0..(1u32 << ids.len()) {
        let unticked: Vec<&String> = ids
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, id)| id)
            .collect();
        let body = json!({"release_id": release, "unticked": unticked});
        ok(app, "POST", &path, Some(body)).await;
    }
    for body in [
        json!({"release_id": release, "staged_art": staged}),
        json!({"release_id": release, "kinds": ["tags"]}),
    ] {
        ok(app, "POST", &path, Some(body)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_of_comparing_and_previewing_writes_nothing() {
    let sb = Sandbox::new();
    let stub = Arc::new(Stub::new());
    let keys = Arc::new(Keys::default());
    let st = AppState::builder(&sb.cfg)
        .secrets(keys.clone())
        .network(Network::Live(stub.clone()))
        .fingerprinting(common::no_key_fingerprinting())
        .auto_snapshot(false)
        .check_sweep(false)
        .build()
        .unwrap();
    let app = router(st.clone());
    let lib = py_resolve(&sb.lib).join("editions");
    std::fs::create_dir_all(&lib).unwrap();
    svc::build_album(&lib, &night_drive());
    svc::build_album(&lib, &tides());
    write_tides_cover(&lib);
    ok(
        &app,
        "POST",
        "/api/config",
        Some(json!({"library_dir": Sandbox::s(&lib)})),
    )
    .await;
    assert_eq!(common::scan(&app).await.status, 200);
    let night = id_of(&lib.join(NIGHT_DIR));
    let tides_id = id_of(&lib.join(TIDES_DIR));

    // What must still be there afterwards.
    keys.set("acoustid_api_key", "invented-key").unwrap();
    ok(
        &app,
        "POST",
        "/api/ai/jobs",
        Some(json!({"album_id": night, "job_type": "metadata", "hint": "which edition?"})),
    )
    .await;
    {
        let conn = rusqlite::Connection::open(st.db_path()).unwrap();
        musaic_db::mb_anchor::set_album_mb_anchor(
            &conn,
            &tides_id,
            TIDES_GROUP,
            None,
            100,
            "2026-01-01T00:00:00Z",
        )
        .unwrap();
        conn.execute("UPDATE delegated_work SET state = 'awaiting_review'", [])
            .unwrap();
        conn.execute(
            "INSERT INTO agent_pairings (id, name, scopes, secret_fingerprint, created_at) \
             VALUES ('p1', 'Helper', '', 'x', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        agent::insert_approval(
            &conn,
            &agent::ApprovalRow {
                id: "ap1".into(),
                pairing_id: "p1".into(),
                action: "scan_start".into(),
                proposal_id: None,
                request: None,
                request_digest: "x".into(),
                album_revision: None,
                kinds: "scan.start".into(),
                state: "pending".into(),
                reason: None,
                created_at: "2026-01-01T00:00:00Z".into(),
                expires_at: "2999-01-01T00:00:00Z".into(),
                decided_at: None,
                operation_id: None,
            },
        )
        .unwrap();
    }
    settle(&st, &lib, &keys);

    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let log = events.clone();
    st.app().bus().register(
        Topic::Event,
        Subscriber::from_fn(move |e| {
            log.lock().unwrap().push(e.clone());
            Ok(())
        })
        .priority(500)
        .name("editions_reads_only_recorder"),
    );
    let before = state(st.db_path(), &lib, &keys);
    for table in [
        "agent_approvals",
        "delegated_work",
        "delegation_events",
        "albums",
    ] {
        assert!(
            before.0.get(table).is_some_and(|rows| !rows.is_empty()),
            "{table}: {:?}",
            before.0.keys()
        );
    }

    // The session.
    let linked = musaic_net::preview::preview_request("https://images.example.org/ok.jpg").unwrap();
    stub.answer(&linked, image_response(ART_GREEN));
    for (album, hint) in [(&night, NIGHT_CATALOG), (&tides_id, "HLT-5")] {
        let base = format!("/api/albums/{album}/editions");
        ok(&app, "GET", &base, None).await;
        let held = ok(
            &app,
            "POST",
            &format!("{base}/look-up"),
            Some(json!({"hint": hint})),
        )
        .await;
        let art = format!("{base}/art");
        let r = send(&app, upload(&art, ART_BLUE)).await;
        assert_eq!(r.status, 200, "{}", r.text());
        let file = r.json()["token"].as_str().unwrap().to_string();
        ok_image(&app, &format!("{art}/{file}")).await;
        // One image is held per album: the fetched one replaces the upload.
        let fetched = ok(
            &app,
            "POST",
            &art,
            Some(json!({"url": "https://images.example.org/ok.jpg"})),
        )
        .await["token"]
            .as_str()
            .unwrap()
            .to_string();
        ok_image(&app, &format!("{art}/{fetched}")).await;
        for edition in held["editions"].as_array().unwrap() {
            let release = edition["release_id"].as_str().unwrap();
            every_tick(&app, album, release, &fetched).await;
            if edition["art"]["state"] == "held" {
                ok_image(&app, &format!("{art}/{release}")).await;
            }
        }

        // Refused.
        for (path, body, status) in [
            (
                format!("{base}/preview"),
                json!({"release_id": "gone"}),
                410,
            ),
            (format!("{base}/preview"), json!({}), 422),
            (
                art.clone(),
                json!({"url": "http://images.example.org/a.jpg"}),
                422,
            ),
            (
                art.clone(),
                json!({"url": "https://images.example.org/no.jpg"}),
                502,
            ),
        ] {
            let r = call(&app, "POST", &path, Some(&body)).await;
            assert_eq!(r.status, status, "{path}: {}", r.text());
        }
        // Offline, then a refresh and leaving.
        stub.set_offline(true);
        let r = call(&app, "POST", &format!("{base}/look-up"), Some(&json!({}))).await;
        assert_eq!(r.status, 503, "{}", r.text());
        stub.set_offline(false);
        ok(&app, "GET", &base, None).await;
    }
    assert!(!stub.sent().is_empty());

    settle(&st, &lib, &keys);
    let after = state(st.db_path(), &lib, &keys);
    for (table, rows) in &before.0 {
        assert_eq!(after.0.get(table), Some(rows), "table {table} changed");
    }
    assert_eq!(after.0.len(), before.0.len());
    assert!(after.1 == before.1, "a library or config file changed");
    assert_eq!(after.2, before.2, "the keyring changed");
    assert_eq!(*events.lock().unwrap(), Vec::<Event>::new());

    // The same comparison does see a write.
    let r = call(
        &app,
        "POST",
        &format!("/api/albums/{night}/apply/stream"),
        Some(&json!({"suggestions": {"title": "Changed"}, "track_suggestions": {}})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    settle(&st, &lib, &keys);
    let applied = state(st.db_path(), &lib, &keys);
    assert!(applied.0 != before.0, "the apply wrote no row");
    assert!(applied.1 != before.1, "the apply wrote no file");
    assert!(!events.lock().unwrap().is_empty());
}

async fn ok_image(app: &Router, path: &str) {
    let r = call(app, "GET", path, None).await;
    assert_eq!(r.status, 200, "{path}");
}
