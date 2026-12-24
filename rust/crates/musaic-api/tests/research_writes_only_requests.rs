//! Researching writes only requests (spec 015): over previews and
//! confirmations of every scope, with every subscriber on, unapplied local
//! suggestions, a waiting proposal, a pending permission request and a stored
//! key, the library files, the config folder's files, the keyring and every
//! row of every table but the request tables stay as they were, and nothing is
//! asked of the network. One real apply then shows that the comparison sees a
//! write.

mod common;
#[path = "../../musaic-services/tests/common/editions.rs"]
mod fixture;
#[path = "../../musaic-services/tests/common/mod.rs"]
mod svc;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use axum::Router;
use common::{Sandbox, call, tables};
use fixture::*;
use musaic_api::{AppState, Network, router};
use musaic_db::agent;
use musaic_db::local_attempts::{self, Attempt, Outcome};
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

/// The tables a confirmation writes.
const REQUEST_TABLES: [&str; 5] = [
    "delegated_work",
    "work_batches",
    "delegation_audit",
    "delegation_outbox",
    "delegation_events",
];

fn id_of(dir: &Path) -> String {
    musaic_core::album_id(&py_resolve(dir).to_string_lossy())
}

/// By path relative to its root, with `/`.
type Files = BTreeMap<String, (Vec<u8>, SystemTime)>;
type State = (
    BTreeMap<String, Vec<String>>,
    Files,
    BTreeMap<String, String>,
);

fn relative(root: &Path, files: BTreeMap<PathBuf, (Vec<u8>, SystemTime)>) -> Files {
    files
        .into_iter()
        .map(|(path, file)| {
            let name = path.strip_prefix(root).unwrap().to_string_lossy();
            (name.replace('\\', "/"), file)
        })
        .collect()
}

fn state(db: &Path, library: &Path, keys: &Keys) -> State {
    let mut files = BTreeMap::new();
    common::files(library, &mut files);
    let mut all = relative(library, files);
    // Not the database, whose file a reader's WAL changes (its rows are
    // compared) and which cannot be read on Windows while a connection holds
    // its locks, nor the log.
    let config = db.parent().unwrap();
    let mut files = BTreeMap::new();
    common::files_where(
        config,
        &|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            !name.starts_with("library.db") && !name.starts_with("server.log")
        },
        &mut files,
    );
    all.extend(
        relative(config, files)
            .into_iter()
            .map(|(name, file)| (format!("config/{name}"), file)),
    );
    (tables(db), all, keys.0.lock().unwrap().clone())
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

async fn ok(app: &Router, method: &str, path: &str, body: Option<Value>) -> Value {
    let r = call(app, method, path, body.as_ref()).await;
    assert_eq!(r.status, 200, "{method} {path}: {}", r.text());
    r.json()
}

fn looked_up(st: &AppState, album: &str, outcome: Outcome, cover: bool) {
    let c = musaic_db::open_connection(st.db_path()).unwrap();
    let digest = musaic_services::attempt::attempt_digest(&c, album)
        .unwrap()
        .unwrap();
    local_attempts::record(
        &c,
        &Attempt {
            album_id: album.into(),
            inputs_digest: digest,
            outcome,
            reason: None,
            cover_found: Some(cover),
            unmatched_tracks: Some(0),
            at: 4_000_000_000_000,
        },
    )
    .unwrap();
}

fn count(st: &AppState, table: &str) -> i64 {
    musaic_db::open_connection(st.db_path())
        .unwrap()
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn researching_writes_only_requests() {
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

    // What must still be there afterwards: Tides is matched, with a proposal
    // and a permission request waiting.
    keys.set("acoustid_api_key", "invented-key").unwrap();
    {
        let conn = rusqlite::Connection::open(st.db_path()).unwrap();
        musaic_db::mb_anchor::set_album_mb_anchor(
            &conn,
            &tides_id,
            TIDES_GROUP,
            Some(TIDES_EDITION),
            100,
            "2026-01-01T00:00:00Z",
        )
        .unwrap();
    }
    ok(
        &app,
        "POST",
        "/api/ai/jobs",
        Some(json!({"album_id": tides_id, "job_type": "metadata", "hint": "which edition?"})),
    )
    .await;
    {
        let conn = rusqlite::Connection::open(st.db_path()).unwrap();
        conn.execute("UPDATE delegated_work SET state = 'awaiting_review'", [])
            .unwrap();
        conn.execute(
            "INSERT INTO agent_pairings (id, name, scopes, secret_fingerprint, created_at) \
             VALUES ('p1', 'Helper', '[\"library.read\",\"proposal.submit\"]', 'x', \
                     '2026-01-01T00:00:00Z')",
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
        // A local suggestion nobody has applied.
        musaic_db::findings::upsert_finding(
            &conn,
            "tags-out-of-sync",
            Some(&tides_id),
            "warn",
            "Tags differ from the match",
            Some(r#"{"album_diffs":[{"field":"year","current":"","suggested":"1990"}]}"#),
            "2026-01-01T00:00:00Z",
        )
        .unwrap();
    }
    settle(&st, &lib, &keys);
    // Night Drive: two plausible releases. Tides: matched, with a cover.
    looked_up(&st, &night, Outcome::Ambiguous, false);
    looked_up(&st, &tides_id, Outcome::Matched, true);

    let before = state(st.db_path(), &lib, &keys);
    let sent = stub.sent().len();
    let requests = count(&st, "delegated_work");

    let scopes = [
        json!({"kind": "all"}),
        json!({"kind": "matching", "filter": {"kind": "all"}}),
        json!({"kind": "selected", "album_ids": [night, tides_id]}),
        json!({"kind": "album", "album_id": night}),
    ];
    // Previews alone change nothing at all.
    let mut previews = Vec::new();
    for scope in &scopes {
        let body = json!({"scope": scope});
        previews.push(ok(&app, "POST", "/api/research/preview", Some(body)).await);
    }
    settle(&st, &lib, &keys);
    let looked = state(st.db_path(), &lib, &keys);
    for (table, rows) in &before.0 {
        assert_eq!(looked.0.get(table), Some(rows), "table {table} changed");
    }
    assert!(looked.1 == before.1, "a library or config file changed");
    assert_eq!(looked.2, before.2);

    let mut queued = 0;
    for preview in &previews {
        let body = json!({"preview_id": preview["preview_id"], "hint": "the 1990 pressing"});
        let r = call(&app, "POST", "/api/research/confirm", Some(&body)).await;
        assert_eq!(r.status, 200, "{}", r.text());
        let text = r.text();
        let done = text
            .split("event: done\ndata: ")
            .nth(1)
            .expect("a done frame")
            .lines()
            .next()
            .unwrap();
        queued += serde_json::from_str::<Value>(done).unwrap()["queued"]
            .as_u64()
            .unwrap();
    }
    settle(&st, &lib, &keys);

    let after = state(st.db_path(), &lib, &keys);
    for (table, rows) in &before.0 {
        if !REQUEST_TABLES.contains(&table.as_str()) {
            assert_eq!(after.0.get(table), Some(rows), "table {table} changed");
        }
    }
    assert_eq!(after.0.len(), before.0.len());
    assert!(after.1 == before.1, "a library or config file changed");
    assert_eq!(after.2, before.2);
    assert_eq!(
        stub.sent().len(),
        sent,
        "something was asked of the network"
    );
    assert_eq!(queued, 1);
    assert_eq!(count(&st, "delegated_work"), requests + 1);
    let asked: (String, String) = musaic_db::open_connection(st.db_path())
        .unwrap()
        .query_row(
            "SELECT album_id, kind FROM delegated_work WHERE state = 'queued'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(asked, (night.clone(), "metadata.identify".to_string()));

    // One real apply: the comparison sees it.
    common::apply(&st, &tides_id, common::set_fields(&[("title", "Changed")])).expect("an apply");
    settle(&st, &lib, &keys);
    let written = state(st.db_path(), &lib, &keys);
    assert_ne!(written.0["albums"], before.0["albums"]);
    assert!(written.1 != before.1, "the apply wrote no file");
}
