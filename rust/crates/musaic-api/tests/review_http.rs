//! `GET /api/review` (spec 011): the snapshot's wire shape, behind the same
//! guards as every other route, and reading changes nothing.

mod common;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use common::{HOST, call, send_raw};
use musaic_api::launch::LaunchGate;
use musaic_api::{AppState, Network, RouterOptions, router, router_with};
use musaic_db::delegated_work::{self as work, NewWork};
use musaic_db::{agent, findings};
use rusqlite::params;
use serde_json::{Value, json};

const NOW: &str = "2030-01-01T00:00:00Z";

struct World {
    tmp: tempfile::TempDir,
    st: AppState,
    app: Router,
}

async fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("music");
    std::fs::create_dir_all(&lib).unwrap();
    let st = AppState::builder(tmp.path().join("config"))
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .subscribers(false)
        .auto_snapshot(false)
        .build()
        .unwrap();
    let app = router(st.clone());
    let set = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": lib.to_str().unwrap()})),
    )
    .await;
    assert_eq!(set.status, 200, "{}", set.text());
    World { tmp, st, app }
}

/// Eleven findings on five of eight albums, one cluster group, one request
/// awaiting review and one permission request.
fn seed(w: &World) {
    let conn = musaic_db::open_connection(w.st.app().db_path()).unwrap();
    let lib = w.st.app().library_dir().unwrap();
    conn.execute("INSERT OR IGNORE INTO libraries (path) VALUES (?1)", [&lib])
        .unwrap();
    for i in 1..=8 {
        conn.execute(
            "INSERT INTO albums (id, library_path, path, artist, title) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                format!("a{i}"),
                lib,
                format!("{lib}/a{i}"),
                format!("Artist {i}"),
                format!("Title {i}")
            ],
        )
        .unwrap();
    }
    let finding = |check: &str, album: &str, summary: &str, detail: Option<&str>| {
        findings::upsert_finding(&conn, check, Some(album), "warn", summary, detail, NOW).unwrap();
    };
    for i in 1..=5 {
        finding("tags-out-of-sync", &format!("a{i}"), "Tag A", None);
        finding("no-cover-art", &format!("a{i}"), "No cover", None);
    }
    finding("track-gaps", "a1", "Gap", None);
    let id = "3ef3f326-6a82-406c-a473-601562000001";
    work::enqueue(
        &conn,
        &[NewWork {
            id,
            group_id: id,
            kind: "cover.research",
            album_id: "a2",
            base_revision: "r",
            input_json: "{}",
            input_digest: "d",
            max_attempts: 3,
        }],
        0,
    )
    .unwrap();
    conn.execute("UPDATE delegated_work SET state = 'awaiting_review'", [])
        .unwrap();
    conn.execute(
        "INSERT INTO agent_pairings (id, name, scopes, secret_fingerprint, created_at) \
         VALUES ('p1', 'Helper', '', 'x', ?1)",
        [NOW],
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
            kinds: "[]".into(),
            state: "pending".into(),
            reason: None,
            created_at: NOW.into(),
            expires_at: "2999-01-01T00:00:00Z".into(),
            decided_at: None,
            operation_id: None,
        },
    )
    .unwrap();
}

fn keys(v: &Value) -> Vec<&str> {
    let mut k: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    k.sort_unstable();
    k
}

#[tokio::test]
async fn the_snapshot_is_rendered_with_camel_case_keys() {
    let w = world().await;
    seed(&w);
    findings::upsert_finding(
        &musaic_db::open_connection(w.st.app().db_path()).unwrap(),
        "inconsistent-artist-sort",
        Some("a6"),
        "info",
        "Two spellings",
        Some(r#"{"members":[{"album_id":"a6"},{"album_id":"a7"}]}"#),
        NOW,
    )
    .unwrap();
    let got = call(&w.app, "GET", "/api/review", None).await;
    assert_eq!(got.status, 200, "{}", got.text());
    let body = got.json();
    assert_eq!(
        keys(&body),
        [
            "albums",
            "checksFailed",
            "counts",
            "groups",
            "incomplete",
            "needsNetwork",
            "requests",
            "revision",
            "working"
        ]
    );
    assert_eq!(body["albums"].as_array().unwrap().len(), 5);
    assert_eq!(
        keys(&body["counts"]),
        [
            "albums",
            "byCheck",
            "failures",
            "requests",
            "suggestions",
            "waiting"
        ]
    );
    assert_eq!(body["counts"]["albums"], 6);
    assert_eq!(body["counts"]["byCheck"]["no-cover-art"], 5);
    let a2 = &body["albums"][0];
    assert_eq!(
        keys(a2),
        [
            "albumId",
            "artist",
            "inProgress",
            "items",
            "missing",
            "next",
            "rank",
            "title"
        ]
    );
    assert_eq!(a2["albumId"], "a2");
    assert_eq!(a2["next"]["kind"], "suggestion");
    assert_eq!(
        keys(&a2["items"][0]),
        ["asksQuestion", "groupId", "id", "kind", "state", "type"]
    );
    assert_eq!(
        keys(&a2["items"][1]),
        ["checkId", "id", "severity", "summary", "type"]
    );
    assert_eq!(a2["next"]["ref"], a2["items"][0]["id"]);
    let group = &body["groups"][0];
    assert_eq!(
        keys(group),
        [
            "anchorAlbumId",
            "checkId",
            "findingId",
            "members",
            "rank",
            "severity",
            "summary"
        ]
    );
    assert_eq!(group["members"][1]["albumId"], "a7");
    assert_eq!(group["members"][1]["label"], "Artist 7 - Title 7");
    assert_eq!(
        keys(&body["requests"][0]),
        ["albumId", "expiresAt", "id", "title"]
    );
    // Offline, and no album has a match: nothing waits for the network.
    assert_eq!(body["needsNetwork"], json!([]));
    musaic_db::open_connection(w.st.app().db_path())
        .unwrap()
        .execute(
            "UPDATE albums SET mb_release_group_mbid = 'rg' WHERE id IN ('a1', 'a8')",
            [],
        )
        .unwrap();
    let matched = call(&w.app, "GET", "/api/review", None).await.json();
    assert_eq!(
        matched["needsNetwork"],
        json!([{"checkId": "tags-out-of-sync", "albums": 2}])
    );
    assert_eq!(matched["counts"], body["counts"]);
    let dir = w.tmp.path().to_str().unwrap();
    assert!(!got.text().contains(dir), "a path: {}", got.text());
}

#[tokio::test]
async fn reading_twice_changes_nothing() {
    let w = world().await;
    seed(&w);
    let watch = musaic_db::open_connection(w.st.app().db_path()).unwrap();
    let version = || -> i64 {
        watch
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .unwrap()
    };
    let before = version();
    let first = call(&w.app, "GET", "/api/review", None).await.json();
    let second = call(&w.app, "GET", "/api/review", None).await.json();
    assert!(second["revision"].as_u64() > first["revision"].as_u64());
    assert_eq!(first["albums"], second["albums"]);
    assert_eq!(version(), before);
}

#[tokio::test]
async fn it_is_behind_the_host_origin_and_launch_guards() {
    let w = world().await;
    let request = |host: &str, origin: Option<&str>| {
        let mut b = Request::builder().uri("/api/review").header("host", host);
        if let Some(o) = origin {
            b = b.header("origin", o);
        }
        b.body(Body::empty()).unwrap()
    };
    assert_eq!(send_raw(&w.app, request(HOST, None)).await.status, 200);
    let foreign = send_raw(&w.app, request("evil.example", None)).await;
    assert_eq!(foreign.status, 403, "{}", foreign.text());
    let cross = send_raw(&w.app, request(HOST, Some("http://evil.example"))).await;
    assert_eq!(cross.status, 403, "{}", cross.text());
    let gated = router_with(
        w.st.clone(),
        RouterOptions {
            launch: Some(Arc::new(LaunchGate::new(8765, "t".repeat(64)))),
        },
    );
    let no_cookie = send_raw(&gated, request(HOST, None)).await;
    assert!(no_cookie.status >= 401, "{}", no_cookie.status);
}
