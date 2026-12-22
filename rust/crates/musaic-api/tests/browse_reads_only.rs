//! Looking at albums changes nothing (spec 009): over every album of the
//! synthetic library, the reads the album panel makes send no request, write
//! none of the stored tables and leave the files as they were.

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use common::{Sandbox, call};
use musaic_api::{AppState, Network, router};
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

/// Every row of the tables a look must not write: albums (with the stored
/// match), rejected matches, fingerprints, tags and research.
fn tables(db: &Path) -> BTreeMap<String, Vec<String>> {
    let conn = rusqlite::Connection::open(db).unwrap();
    let names: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .filter(|n: &String| {
            [
                "albums",
                "album_blocked_mb_release_groups",
                "track_fingerprints",
                "track_tags",
                "tag_vocabulary",
            ]
            .contains(&n.as_str())
                || n.starts_with("delegated_")
                || n.starts_with("research_")
                || n == "work_batches"
        })
        .collect();
    assert!(names.len() > 6, "{names:?}");
    names
        .into_iter()
        .map(|table| {
            let mut stmt = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let width = stmt.column_count();
            let mut rows: Vec<String> = stmt
                .query_map([], |r| {
                    (0..width)
                        .map(|i| {
                            r.get::<_, rusqlite::types::Value>(i)
                                .map(|v| format!("{v:?}"))
                        })
                        .collect::<Result<Vec<_>, _>>()
                        .map(|v| v.join("|"))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            rows.sort();
            (table, rows)
        })
        .collect()
}

/// Each file's bytes and modification time.
fn files(dir: &Path, out: &mut BTreeMap<std::path::PathBuf, (Vec<u8>, SystemTime)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, out);
        } else {
            let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
            out.insert(path.clone(), (std::fs::read(&path).unwrap(), modified));
        }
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
    assert_eq!(
        call(&app, "GET", "/api/scan/stream", None).await.status,
        200
    );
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
