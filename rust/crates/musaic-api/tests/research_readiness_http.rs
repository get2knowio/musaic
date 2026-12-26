//! The wire form of spec 017's reads (contracts/readiness.md): the readiness
//! route, and the fields added to the work list and the batches.

mod common;

use std::sync::Arc;

use axum::Router;
use common::call;
use musaic_api::{AppState, Network, router};
use musaic_commands::PermissionKind as K;
use musaic_db::delegated_work::{self as db, BatchOrigin, NewBatch, NewWork};
use serde_json::{Value, json};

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

fn keys(v: &Value) -> Vec<&str> {
    let mut k: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    k.sort_unstable();
    k
}

#[tokio::test]
async fn readiness_has_the_contracts_names_and_nothing_private() {
    let w = world();
    let none = call(&w.app, "GET", "/api/agent/research-readiness", None).await;
    assert_eq!((none.status, none.json()), (200, json!({"assistants": []})));
    let made =
        w.st.ops()
            .agent()
            .create_pairing("Helper", &[K::LibraryRead])
            .unwrap();
    let got = call(&w.app, "GET", "/api/agent/research-readiness", None).await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(
        got.json(),
        json!({"assistants": [{
            "id": made.pairing.id, "name": "Helper", "setup": "added",
            "listening": {"state": "never"},
            "missingRights": ["proposal.submit"], "eligible": false
        }]})
    );
    assert!(!got.text().contains(w.tmp.path().to_str().unwrap()));
    // Behind the Host check like every other route.
    let foreign = common::send_raw(
        &w.app,
        axum::http::Request::builder()
            .uri("/api/agent/research-readiness")
            .header("host", "musaic.example")
            .body(axum::body::Body::empty())
            .unwrap(),
    )
    .await;
    assert_ne!(foreign.status, 200);
}

#[tokio::test]
async fn the_work_list_and_the_batches_gain_fields_and_keep_the_others() {
    let w = world();
    let conn = musaic_db::open_connection(w.st.app().db_path()).unwrap();
    db::enqueue_batched(
        &conn,
        &[NewWork {
            id: "3ef3f326-6a82-406c-a473-601562000001",
            group_id: "3ef3f326-6a82-406c-a473-601562000001",
            kind: "metadata.identify",
            album_id: "a1",
            base_revision: "revision",
            input_json: "{}",
            input_digest: "digest",
            max_attempts: 3,
        }],
        &NewBatch {
            id: "batch",
            origin: BatchOrigin::ResearchAll,
            check_id: None,
            scan_id: None,
            started_at: 1_000,
        },
        1_000,
    )
    .unwrap();
    let work = call(&w.app, "GET", "/api/research/work", None).await.json();
    let item = &work[0];
    assert_eq!(
        keys(item),
        [
            "albumId",
            "albumLabel",
            "attempts",
            "batchId",
            "batchOrigin",
            "claimedAt",
            "endReason",
            "groupId",
            "holder",
            "kind",
            "lastError",
            "lastHeartbeatAt",
            "leaseExpiresAt",
            "maxAttempts",
            "outcome",
            "revision",
            "state",
            "waitingForAgent",
            "workId"
        ]
    );
    assert_eq!(item["batchOrigin"], "research_all");
    assert_eq!(item["waitingForAgent"], true);
    for k in ["claimedAt", "outcome", "endReason", "holder"] {
        assert_eq!(item[k], Value::Null, "{k}");
    }
    let batches = call(&w.app, "GET", "/api/research/batches", None)
        .await
        .json();
    assert_eq!(
        keys(&batches[0]),
        [
            "batchId",
            "checkId",
            "counts",
            "finishedAt",
            "origin",
            "size",
            "startedAt",
            "unfinished",
            "waiting"
        ]
    );
    assert_eq!(batches[0]["waiting"], 1);
    let detail = call(&w.app, "GET", "/api/research/batches/batch", None)
        .await
        .json();
    assert_eq!(detail["waiting"], 1);
    assert_eq!(detail["items"][0]["batchOrigin"], "research_all");
}

#[tokio::test]
async fn granting_takes_no_body_and_can_be_repeated() {
    let w = world();
    let made =
        w.st.ops()
            .agent()
            .create_pairing("Helper", &[K::LibraryRead])
            .unwrap();
    let path = format!("/api/agent/pairings/{}/research-rights", made.pairing.id);
    let granted = call(&w.app, "POST", &path, None).await;
    assert_eq!(granted.status, 200, "{}", granted.text());
    let body = granted.json();
    assert_eq!(body["id"], json!(made.pairing.id));
    assert_eq!(body["scopes"], json!(["library.read", "proposal.submit"]));
    assert_eq!(body["policy"]["proposal.submit"], "allow");
    assert!(body.get("connect").is_none(), "{body}");
    let again = call(&w.app, "POST", &path, None).await;
    assert_eq!((again.status, again.json()), (200, body));
    let unknown = call(
        &w.app,
        "POST",
        "/api/agent/pairings/p_nobody/research-rights",
        None,
    )
    .await;
    assert_eq!(unknown.status, 404, "{}", unknown.text());
}
