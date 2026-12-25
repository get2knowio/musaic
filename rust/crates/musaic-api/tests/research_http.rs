//! `POST /api/research/preview` and `/confirm` (spec 015): the wire names,
//! statuses and refusal bodies of the contract, behind the same guards as
//! every other route.

mod common;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use common::{HOST, call, send_raw};
use musaic_api::launch::LaunchGate;
use musaic_api::{AppState, Network, RouterOptions, router, router_with};
use musaic_db::local_attempts::{self, Attempt, Outcome};
use rusqlite::params;
use serde_json::{Value, json};

struct World {
    tmp: tempfile::TempDir,
    st: AppState,
    app: Router,
}

/// `n` unidentified albums, looked up with no match, and no assistant.
async fn world(n: usize) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("music");
    std::fs::create_dir_all(&lib).unwrap();
    let st = AppState::builder(tmp.path().join("config"))
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false)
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
    let lib = st.app().library_dir().unwrap();
    let c = musaic_db::open_connection(st.app().db_path()).unwrap();
    c.execute("INSERT OR IGNORE INTO libraries (path) VALUES (?1)", [&lib])
        .unwrap();
    for i in 1..=n {
        let id = format!("a{i}");
        let dir = std::path::Path::new(&lib).join(&id);
        std::fs::create_dir_all(&dir).unwrap();
        c.execute(
            "INSERT INTO albums (id, library_path, path, artist, title, track_count) \
             VALUES (?1, ?2, ?3, 'Artist', ?4, 1)",
            params![id, lib, dir.to_str().unwrap(), format!("Title {i}")],
        )
        .unwrap();
        let inputs_digest = musaic_services::attempt::attempt_digest(&c, &id)
            .unwrap()
            .unwrap();
        local_attempts::record(
            &c,
            &Attempt {
                album_id: id,
                inputs_digest,
                outcome: Outcome::NoMatch,
                reason: None,
                cover_found: None,
                unmatched_tracks: None,
                at: 1,
            },
        )
        .unwrap();
    }
    World { tmp, st, app }
}

fn assistant(w: &World, name: &str) {
    w.st.ops()
        .agent()
        .create_pairing(
            name,
            &[
                musaic_commands::PermissionKind::LibraryRead,
                musaic_commands::PermissionKind::ProposalSubmit,
            ],
        )
        .unwrap();
}

fn keys(v: &Value) -> Vec<&str> {
    let mut k: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    k.sort_unstable();
    k
}

async fn preview(w: &World) -> Value {
    let got = call(
        &w.app,
        "POST",
        "/api/research/preview",
        Some(&json!({"scope": {"kind": "all"}})),
    )
    .await;
    assert_eq!(got.status, 200, "{}", got.text());
    let dir = w.tmp.path().to_str().unwrap();
    assert!(!got.text().contains(dir), "a path: {}", got.text());
    got.json()
}

/// `(name, data)` of each frame.
fn frames(text: &str) -> Vec<(String, Value)> {
    text.split("\n\n")
        .filter(|f| f.starts_with("event: "))
        .map(|f| {
            let (name, data) = f.split_once('\n').unwrap();
            let data = data.strip_prefix("data: ").unwrap();
            (
                name.strip_prefix("event: ").unwrap().to_string(),
                serde_json::from_str(data).unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn the_preview_has_the_contracts_names() {
    let w = world(2).await;
    let none = preview(&w).await;
    assert_eq!(none["confirmable"], false);
    assert_eq!(none["not_confirmable_reason"], "no_assistant");
    assistant(&w, "Helper");
    musaic_db::open_connection(w.st.app().db_path())
        .unwrap()
        .execute("UPDATE albums SET missing_since = 't' WHERE id = 'a2'", [])
        .unwrap();
    let body = preview(&w).await;
    assert_eq!(
        keys(&body),
        [
            "albums",
            "already_requested",
            "assistants",
            "confirmable",
            "exclusions",
            "hint_limit",
            "not_confirmable_reason",
            "preview_id",
            "questions",
            "rows",
            "shared"
        ]
    );
    assert_eq!(body["albums"], 1);
    assert_eq!(body["confirmable"], true);
    assert_eq!(body["not_confirmable_reason"], Value::Null);
    assert_eq!(
        body["questions"],
        json!({"identification": 1, "metadata": 0, "artwork": 0})
    );
    assert_eq!(
        body["rows"][0],
        json!({"album_id": "a1", "title": "Title 1", "artist": "Artist", "questions": [
            {"kind": "identification", "edition": false, "already_requested": false}]})
    );
    assert_eq!(
        body["exclusions"],
        json!([{"reason": "missing", "albums": 1,
                "sample": [{"album_id": "a2", "title": "Title 2"}]}])
    );
    assert_eq!(
        body["shared"],
        json!([
            "album_title",
            "artist",
            "track_titles",
            "file_names",
            "hint"
        ])
    );
    let helper = &body["assistants"][0];
    assert_eq!(
        keys(helper),
        [
            "listening",
            "may_take_work",
            "name",
            "pairing_id",
            "permissions"
        ]
    );
    assert_eq!(keys(&helper["permissions"][0]), ["decision", "kind"]);
    assert!(
        helper["permissions"]
            .as_array()
            .unwrap()
            .contains(&json!({"kind": "library.read", "decision": "allow"}))
    );
    assert_eq!(body["hint_limit"], 1000);
}

#[tokio::test]
async fn unknown_fields_and_scopes_are_refused() {
    let w = world(1).await;
    let all = json!({"kind": "all"});
    for (body, why) in [
        (json!({}), "no scope"),
        (json!({"scope": all, "hint": "x"}), "a hint in a preview"),
        (json!({"scope": {"kind": "everything"}}), "an unknown scope"),
        (
            json!({"scope": {"kind": "all", "extra": 1}}),
            "an unknown key",
        ),
        (json!({"scope": {"kind": "matching"}}), "no filter"),
        (
            json!({"scope": {"kind": "matching", "filter": {"kind": "approvals"}}}),
            "a filter with no albums",
        ),
        (
            json!({"scope": {"kind": "matching", "filter": {"kind": "all", "x": 1}}}),
            "an unknown filter key",
        ),
        (json!({"scope": {"kind": "selected"}}), "no ids"),
        (
            json!({"scope": {"kind": "album", "album_id": "gone"}}),
            "an unknown album",
        ),
        (json!({"scope": all, "limit": -1}), "a negative limit"),
    ] {
        let got = call(&w.app, "POST", "/api/research/preview", Some(&body)).await;
        assert_eq!(got.status, 422, "{why}: {}", got.text());
    }
    for body in [
        json!({"preview_id": "x", "removed": [], "other": 1}),
        json!({"removed": []}),
        json!({"preview_id": "x", "removed": "a1"}),
    ] {
        let got = call(&w.app, "POST", "/api/research/confirm", Some(&body)).await;
        assert_eq!(got.status, 422, "{body}: {}", got.text());
    }
}

#[tokio::test]
async fn a_preview_without_a_library_is_409() {
    let tmp = tempfile::tempdir().unwrap();
    let st = AppState::builder(tmp.path().join("config"))
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false)
        .build()
        .unwrap();
    let got = call(
        &router(st),
        "POST",
        "/api/research/preview",
        Some(&json!({"scope": {"kind": "all"}})),
    )
    .await;
    assert_eq!(got.status, 409, "{}", got.text());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_confirmation_is_streamed_and_a_refusal_is_a_status() {
    let w = world(2).await;
    assistant(&w, "Helper");
    let body = preview(&w).await;
    let confirm = |body: Value| {
        let app = w.app.clone();
        async move { call(&app, "POST", "/api/research/confirm", Some(&body)).await }
    };
    let id = body["preview_id"].clone();

    let gone = confirm(json!({"preview_id": "nothing", "removed": []})).await;
    assert_eq!(gone.status, 410, "{}", gone.text());
    let long = confirm(json!({"preview_id": id, "hint": "x".repeat(1001)})).await;
    assert_eq!(long.status, 422, "{}", long.text());

    assistant(&w, "Second");
    let changed = confirm(json!({"preview_id": id})).await;
    assert_eq!(changed.status, 409, "{}", changed.text());
    assert_eq!(changed.json()["reason"], "assistants_changed");
    let body = preview(&w).await;
    let id = body["preview_id"].clone();

    let got = confirm(json!({"preview_id": id, "removed": ["a2"], "hint": null})).await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert!(
        got.ctype().starts_with("text/event-stream"),
        "{}",
        got.ctype()
    );
    let got = frames(&got.text());
    let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["start", "progress", "done"]);
    let batch = got[0].1["batch_id"].as_str().unwrap().to_string();
    assert_eq!(got[0].1, json!({"batch_id": batch, "total": 1}));
    assert_eq!(got[1].1, json!({"done": 1, "total": 1}));
    assert_eq!(
        got[2].1,
        json!({"batch_id": batch, "queued": 1, "already_requested": 0, "settled": 0,
               "blocked": 0, "failed": 0, "blocked_albums": [], "failed_albums": []})
    );

    let other = w.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    call(
        &w.app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": other.to_str().unwrap()})),
    )
    .await;
    let moved = confirm(json!({"preview_id": id})).await;
    assert_eq!(moved.status, 409, "{}", moved.text());
    assert_eq!(moved.json()["reason"], "library_changed");
}

#[tokio::test]
async fn a_restore_makes_a_confirmation_busy() {
    let w = world(1).await;
    assistant(&w, "Helper");
    let body = preview(&w).await;
    let _restore = w.st.app().gate().begin_restore().unwrap();
    let got = call(
        &w.app,
        "POST",
        "/api/research/confirm",
        Some(&json!({"preview_id": body["preview_id"]})),
    )
    .await;
    assert_eq!(got.status, 409, "{}", got.text());
}

#[tokio::test]
async fn both_routes_are_behind_the_host_origin_and_launch_guards() {
    let w = world(0).await;
    let gated = router_with(
        w.st.clone(),
        RouterOptions {
            launch: Some(Arc::new(LaunchGate::new(8765, "t".repeat(64)))),
        },
    );
    for path in ["/api/research/preview", "/api/research/confirm"] {
        let request = |host: &str, origin: Option<&str>| {
            let mut b = Request::builder()
                .method("POST")
                .uri(path)
                .header("host", host)
                .header("content-type", "application/json");
            if let Some(o) = origin {
                b = b.header("origin", o);
            }
            b.body(Body::from(r#"{"scope":{"kind":"all"},"preview_id":"x"}"#))
                .unwrap()
        };
        let foreign = send_raw(&w.app, request("evil.example", None)).await;
        assert_eq!(foreign.status, 403, "{path}: {}", foreign.text());
        let cross = send_raw(&w.app, request(HOST, Some("http://evil.example"))).await;
        assert_eq!(cross.status, 403, "{path}: {}", cross.text());
        let no_cookie = send_raw(&gated, request(HOST, None)).await;
        // Exactly the gate's answer: ungated, both would refuse this body with
        // a 4xx of their own.
        assert_eq!(no_cookie.status, 403, "{path}: {}", no_cookie.text());
        let ungated = send_raw(&w.app, request(HOST, None)).await;
        assert_ne!(ungated.status, 403, "{path}: {}", ungated.text());
    }
}

#[tokio::test]
async fn a_preview_compared_with_an_earlier_one_says_what_changed() {
    let w = world(2).await;
    let first = preview(&w).await;
    assert!(first.get("changes").is_none(), "{first}");
    musaic_db::open_connection(w.st.app().db_path())
        .unwrap()
        .execute("UPDATE albums SET missing_since = 't' WHERE id = 'a2'", [])
        .unwrap();
    let ask = |with: Value| {
        let app = w.app.clone();
        async move {
            call(
                &app,
                "POST",
                "/api/research/preview",
                Some(&json!({"scope": {"kind": "all"}, "compare_with": with})),
            )
            .await
        }
    };
    let got = ask(first["preview_id"].clone()).await;
    assert_eq!(got.status, 200, "{}", got.text());
    let body = got.json();
    assert_eq!(
        body["changes"],
        json!({
            "comparable": true,
            "no_longer_listed": {"count": 1, "names": ["Artist - Title 2"], "ids": ["a2"]},
            "newly_listed": {"count": 0, "names": []},
            "renamed": [],
            "rows": []
        })
    );
    // The rest is the answer a request without the field gets.
    let mut rest = body;
    rest.as_object_mut().unwrap().remove("changes");
    assert_eq!(rest, preview(&w).await);
    assert_eq!(
        ask(json!("nothing")).await.json()["changes"]["comparable"],
        false
    );
    assert_eq!(ask(json!(null)).await.json().get("changes"), None);
    assert_eq!(ask(json!(7)).await.status, 422);

    // Albums named are answered with their present questions.
    let named = call(
        &w.app,
        "POST",
        "/api/research/preview",
        Some(
            &json!({"scope": {"kind": "all"}, "compare_with": first["preview_id"],
            "rows_of": ["a1", "a2"]}),
        ),
    )
    .await;
    assert_eq!(named.status, 200, "{}", named.text());
    let rows = named.json()["changes"]["rows"].clone();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["album_id"], "a1");
}

#[tokio::test]
async fn research_can_be_limited_to_a_scan() {
    let w = world(3).await;
    assistant(&w, "Helper");
    let c = musaic_db::open_connection(w.st.app().db_path()).unwrap();
    let library = musaic_scan::py_resolve(std::path::Path::new(&w.st.app().library_dir().unwrap()))
        .to_string_lossy()
        .into_owned();
    let epoch = musaic_db::delegated_work::epoch(&c).unwrap();
    c.execute(
        "INSERT INTO scan_commits (id, library_path, library_epoch, committed_at, first_scan, \
         album_count, new_count, changed_count, returned_count, missing_count, \
         last_check_run_id) VALUES ('s1', ?1, ?2, 't', 0, 1, 1, 0, 0, 0, 0)",
        [library, epoch],
    )
    .unwrap();
    c.execute(
        "INSERT INTO scan_commit_albums (scan_id, album_id, kind) VALUES ('s1', 'a2', 'new')",
        [],
    )
    .unwrap();

    let ask = |scope: Value| {
        let app = w.app.clone();
        async move {
            let body = json!({ "scope": scope });
            call(&app, "POST", "/api/research/preview", Some(&body)).await
        }
    };
    let filter = json!({"kind": "all"});
    let got = ask(json!({"kind": "selected", "album_ids": ["a2"], "scan": "s1"})).await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.json()["albums"], 1);
    let got = ask(json!({"kind": "matching", "filter": filter, "scan": "s1"})).await;
    assert_eq!(got.status, 200, "{}", got.text());
    // Without the key the same requests answer as before.
    let got = ask(json!({"kind": "selected", "album_ids": ["a1", "a2"]})).await;
    assert_eq!(got.json()["albums"], 2, "{}", got.text());

    let got = ask(json!({"kind": "selected", "album_ids": ["a1"], "scan": "s1"})).await;
    assert_eq!(got.status, 422, "{}", got.text());
    let got = ask(json!({"kind": "selected", "album_ids": ["a2"], "scan": ""})).await;
    assert_eq!(got.status, 400, "{}", got.text());
    let got = ask(json!({"kind": "selected", "album_ids": ["a2"], "scan": "nope"})).await;
    assert_eq!(got.status, 410, "{}", got.text());
    assert_eq!(got.json()["code"], "scan_gone");
    // The whole library and one album take no scan.
    for scope in [
        json!({"kind": "all", "scan": "s1"}),
        json!({"kind": "album", "album_id": "a2", "scan": "s1"}),
    ] {
        let got = ask(scope.clone()).await;
        assert_eq!(got.status, 422, "{scope}: {}", got.text());
    }
}
