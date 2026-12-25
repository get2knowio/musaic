//! The routes of the `batches` operations (spec 016): status and body of each,
//! every refusal of the contract, no path in any answer and the gates every
//! route has. Invented albums, a stub catalog.

mod common;
#[path = "../../musaic-services/tests/common/batch.rs"]
mod fixture;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use common::{Got, HOST, Sandbox, call, read};
use fixture::*;
use musaic_api::launch::LaunchGate;
use musaic_api::{AppState, Network, RouterOptions, router, router_with};
use musaic_scan::py_resolve;
use serde_json::{Value, json};
use tower::ServiceExt;

struct World {
    sb: Sandbox,
    state: AppState,
    app: Router,
    lib: PathBuf,
}

async fn world() -> World {
    let sb = Sandbox::new();
    let state = AppState::builder(&sb.cfg)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Live(Arc::new(stub())))
        .fingerprinting(common::no_key_fingerprinting())
        .subscribers(false)
        .auto_snapshot(false)
        .build()
        .unwrap();
    let app = router(state.clone());
    let lib = py_resolve(&sb.lib).join("batches");
    std::fs::create_dir_all(&lib).unwrap();
    build_library(&lib);
    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&lib)})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(common::scan(&app).await.status, 200);
    store_matches(&musaic_db::open_connection(state.db_path()).unwrap(), &lib);
    let w = World {
        sb,
        state,
        app,
        lib,
    };
    for title in [NIGHT, SUNDAY, TIDES] {
        let path = format!("/api/albums/{}/editions/look-up", w.id(title));
        let r = w.free("POST", &path, Some(json!({}))).await;
        assert_eq!(r.status, 200, "{}", r.text());
    }
    w
}

const BATCHES: &str = "/api/review/batches";

impl World {
    fn id(&self, title: &str) -> String {
        musaic_core::album_id(&album_dir(&self.lib, title).to_string_lossy())
    }

    async fn ask(&self, method: &str, path: &str, body: Option<Value>) -> Got {
        call(&self.app, method, path, body.as_ref()).await
    }

    /// Ask again while the work gate refuses.
    async fn free(&self, method: &str, path: &str, body: Option<Value>) -> Got {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let r = self.ask(method, path, body.clone()).await;
            let busy = r.status == 409 && r.json().get("reason").is_none();
            if !busy || Instant::now() > deadline {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn prepare(&self, body: Value) -> Got {
        self.ask("POST", BATCHES, Some(body)).await
    }

    fn no_path(&self, r: &Got) {
        for root in [&self.lib, &self.sb.cfg] {
            let root = Sandbox::s(root);
            for form in [
                root.clone(),
                root.replace('\\', "/"),
                root.replace('\\', "\\\\"),
            ] {
                assert!(!r.text().contains(&form), "{}", r.text());
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_batch_is_prepared_read_narrowed_and_discarded() {
    let w = world().await;
    let r = w
        .prepare(json!({"scope": "selection",
            "album_ids": [w.id(TIDES), w.id(SUNDAY), w.id(WEST)]}))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    w.no_path(&r);
    let v = r.json();
    let id = v["id"].as_str().unwrap().to_string();
    assert_eq!(v["scope"]["kind"], "selection");
    assert_eq!(v["member_count"], 2);
    assert_eq!(v["new_items_in_review"], false);
    assert_eq!(v["totals"]["albums"], 2);
    assert_eq!(v["totals"]["changes"], 3);
    assert_eq!(v["totals"]["music_files"], 16);
    assert_eq!(v["totals"]["cover_files"], 2);
    assert_eq!(v["totals"]["digest"].as_str().unwrap().len(), 64);
    assert_eq!(v["left_out"][0]["reason"], "nothing_eligible");
    assert_eq!(v["left_out"][0]["title"], WEST);
    assert_eq!(v["left_out_more"], 0);
    assert_eq!((&v["offset"], &v["limit"]), (&json!(0), &json!(50)));
    let tides = &v["members"][1];
    assert_eq!(tides["title"], TIDES);
    assert_eq!(tides["tracks"], 8);
    assert_eq!(tides["editions_compared"], true);
    assert_eq!(
        tides["changes"][0],
        json!({"id": format!("{}:match", w.id(TIDES)), "kind": "match", "included": true,
               "release_title": TIDES, "music_files": 0, "cover_files": 0})
    );
    assert_eq!(tides["changes"][1]["kind"], "cover");

    let at = format!("{BATCHES}/{id}");
    let r = w
        .ask("GET", &format!("{at}?offset=1&limit=1&sort=album"), None)
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    w.no_path(&r);
    assert_eq!(r.json()["members"][0]["title"], TIDES);

    let out = format!("{}:cover", w.id(SUNDAY));
    let r = w.ask("PATCH", &at, Some(json!({"exclude": [out]}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["totals"]["albums"], 1);

    let cover = format!("{at}/covers/{}", w.id(TIDES));
    let r = w.ask("GET", &cover, None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.ctype(), "image/jpeg");
    assert_eq!(r.body, ART_ORANGE);

    for query in ["limit=201", "limit=0", "sort=size", "offset=x", "limit=-1"] {
        let r = w.ask("GET", &format!("{at}?{query}"), None).await;
        assert_eq!(r.status, 422, "{query}: {}", r.text());
    }
    for body in [
        json!({"exclude": ["nobody:match"]}),
        json!({"exclude": "x"}),
    ] {
        let r = w.ask("PATCH", &at, Some(body)).await;
        assert_eq!(r.status, 422, "{}", r.text());
    }
    for body in [
        json!({}),
        json!({"scope": "everything"}),
        json!({"scope": "category", "filter": "approvals"}),
        json!({"scope": "page"}),
        json!({"scope": "page", "album_ids": "x"}),
    ] {
        let r = w.prepare(body.clone()).await;
        assert_eq!(r.status, 422, "{body}: {}", r.text());
    }
    let r = w
        .ask("GET", &format!("{at}/covers/{}", w.id(WEST)), None)
        .await;
    assert_eq!(r.status, 404, "{}", r.text());

    for _ in 0..2 {
        assert_eq!(w.ask("DELETE", &at, None).await.status, 204);
    }
    for (method, path, body) in [
        ("GET", at.clone(), None),
        ("PATCH", at.clone(), Some(json!({}))),
        ("GET", cover, None),
    ] {
        let r = w.ask(method, &path, body).await;
        assert_eq!(r.status, 410, "{method} {path}: {}", r.text());
        assert_eq!(r.json()["code"], "batch_gone");
        w.no_path(&r);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn all_matching_and_manual_are_refused_in_words() {
    let w = world().await;
    // No check has run.
    let r = w.prepare(json!({"scope": "all"})).await;
    assert_eq!(r.status, 409, "{}", r.text());
    assert_eq!(r.json()["reason"], "incomplete");
    assert!(
        r.json()["why"]
            .as_array()
            .unwrap()
            .contains(&json!("checks_not_run")),
        "{}",
        r.text()
    );

    // More than two hundred left out are counted.
    let catalog = add_catalog_albums(
        &musaic_db::open_connection(w.state.db_path()).unwrap(),
        &w.lib,
        205,
    );
    let r = w
        .prepare(json!({"scope": "selection", "album_ids": catalog}))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    assert_eq!(r.json()["left_out"].as_array().unwrap().len(), 200);
    assert_eq!(r.json()["left_out_more"], 5);

    let r = w
        .free(
            "PUT",
            "/api/settings/cleanup-mode",
            Some(json!({"mode": "manual"})),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let r = w
        .prepare(json!({"scope": "selection", "album_ids": [w.id(TIDES)]}))
        .await;
    assert_eq!(r.status, 403, "{}", r.text());
    assert_eq!(r.json()["code"], "manual_mode");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_gates_refuse_as_everywhere() {
    let w = world().await;
    for (method, path) in [
        ("POST", BATCHES.to_string()),
        ("GET", format!("{BATCHES}/x")),
        ("PATCH", format!("{BATCHES}/x")),
        ("DELETE", format!("{BATCHES}/x")),
        ("GET", format!("{BATCHES}/x/covers/y")),
        ("POST", format!("{BATCHES}/x/approve")),
        ("POST", format!("{RUNS}/x/stop")),
        ("POST", format!("{RUNS}/x/dismiss")),
        ("GET", RUNS.to_string()),
        ("GET", format!("{RUNS}/x")),
    ] {
        let ask = |host: &str, origin: Option<&str>| {
            let mut b = Request::builder()
                .method(method)
                .uri(&path)
                .header("host", host)
                .header("content-type", "application/json");
            if let Some(o) = origin {
                b = b.header("origin", o);
            }
            b.body(Body::from("{}")).unwrap()
        };
        for req in [
            ask("evil.example.org", None),
            ask(HOST, Some("https://evil.example.org")),
        ] {
            let got = read(w.app.clone().oneshot(req).await.unwrap()).await;
            assert_eq!(got.status, 403, "{method} {path}: {}", got.text());
        }
        let gated = router_with(
            w.state.clone(),
            RouterOptions {
                launch: Some(Arc::new(LaunchGate::new(8765, "t".repeat(64)))),
            },
        );
        let got = read(gated.oneshot(ask(HOST, None)).await.unwrap()).await;
        assert_eq!(got.status, 403, "{method} {path}: {}", got.text());
    }
}

const RUNS: &str = "/api/album-batches";

impl World {
    /// Run every check, so that "all matching" can name every album.
    async fn checked(&self) {
        let r = self.ask("GET", "/api/checks", None).await;
        assert_eq!(r.status, 200, "{}", r.text());
        for check in r.json()["checks"].as_array().unwrap() {
            let id = check["meta"]["id"].as_str().unwrap();
            let r = self
                .free(
                    "POST",
                    &format!("/api/checks/{id}/run"),
                    Some(json!({"scope": "all"})),
                )
                .await;
            assert!(r.status < 300, "{id}: {}", r.text());
        }
    }

    async fn ended(&self, id: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let r = self.ask("GET", &format!("{RUNS}/{id}"), None).await;
            assert_eq!(r.status, 200, "{}", r.text());
            self.no_path(&r);
            let v = r.json()["batch"].clone();
            if v["state"] != "running" {
                return v;
            }
            assert!(Instant::now() < deadline, "the run did not end");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_batch_is_approved_read_and_dismissed() {
    let w = world().await;
    w.checked().await;
    let r = w.free("POST", BATCHES, Some(json!({"scope": "all"}))).await;
    assert_eq!(r.status, 201, "{}", r.text());
    let page = r.json();
    let id = page["id"].as_str().unwrap().to_string();
    let digest = page["totals"]["digest"].clone();
    let approve = format!("{BATCHES}/{id}/approve");
    let body = json!({"request_key": "batch-key-0001", "totals_digest": digest});

    for (bad, status) in [
        (json!({"totals_digest": digest}), 422),
        (json!({"request_key": "batch-key-0001"}), 422),
        (
            json!({"request_key": "short", "totals_digest": digest}),
            422,
        ),
    ] {
        let r = w.ask("POST", &approve, Some(bad.clone())).await;
        assert_eq!(r.status, status, "{bad}: {}", r.text());
    }
    let r = w
        .free(
            "POST",
            &approve,
            Some(json!({"request_key": "batch-key-0001", "totals_digest": "old"})),
        )
        .await;
    assert_eq!(r.status, 409, "{}", r.text());
    assert_eq!(r.json()["reason"], "totals_changed");
    let r = w
        .ask(
            "POST",
            &format!("{BATCHES}/nothing/approve"),
            Some(body.clone()),
        )
        .await;
    assert_eq!(r.status, 410, "{}", r.text());
    assert_eq!(r.json()["code"], "batch_gone");

    // The client gives up on the answer; the run goes on.
    let r = w.free("POST", &approve, Some(body.clone())).await;
    assert_eq!(r.status, 202, "{}", r.text());
    assert_eq!(r.json(), json!({"batch_id": id}));
    let r = w.ask("POST", &approve, Some(body.clone())).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json(), json!({"batch_id": id}));
    let r = w
        .ask(
            "POST",
            &approve,
            Some(json!({"request_key": "batch-key-0001", "totals_digest": "x"})),
        )
        .await;
    assert_eq!(r.status, 409, "{}", r.text());
    assert_eq!(r.json()["reason"], "key_reused");

    let run = w.ended(&id).await;
    assert_eq!(run["state"], "finished", "{run}");
    assert_eq!(run["batch_id"], id);
    assert_eq!(run["member_count"], 4);
    assert_eq!(run["counts"], json!({"saved": 4}));
    assert_eq!(run["resolved"], true);
    assert_eq!(run["scope"]["kind"], "all");
    assert_eq!(run["totals"]["albums"], 4);
    let first = &run["members"][0];
    assert_eq!(first["title"], SUNDAY);
    assert_eq!(first["changes"], json!(["cover"]));
    assert_eq!(first["outcome"], "saved");
    assert_eq!(first["reason"], Value::Null);
    let save_id = first["save_id"].as_str().unwrap().to_string();

    let r = w.ask("GET", "/api/album-saves", None).await;
    assert_eq!(r.json()["saves"], json!([]), "{}", r.text());
    let r = w
        .ask("GET", &format!("/api/album-saves?batch={id}"), None)
        .await;
    assert_eq!(r.json()["saves"].as_array().unwrap().len(), 4);
    assert_eq!(r.json()["saves"][0]["batch_id"], id);
    let r = w
        .ask("GET", &format!("/api/album-saves/{save_id}"), None)
        .await;
    assert_eq!(r.json()["save"]["batch_id"], id);

    let r = w.ask("GET", RUNS, None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    w.no_path(&r);
    assert_eq!(r.json()["batches"][0]["batch_id"], id);
    assert_eq!(r.json()["batches"][0]["counts"], json!({"saved": 4}));

    for _ in 0..2 {
        let r = w.ask("POST", &format!("{RUNS}/{id}/stop"), None).await;
        assert_eq!(r.status, 202, "{}", r.text());
    }
    let r = w.ask("POST", &format!("{RUNS}/{id}/dismiss"), None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["batch"]["dismissed"], true);
    for (method, path) in [
        ("GET", format!("{RUNS}/nothing")),
        ("POST", format!("{RUNS}/nothing/stop")),
        ("POST", format!("{RUNS}/nothing/dismiss")),
    ] {
        let r = w.ask(method, &path, None).await;
        assert_eq!(r.status, 404, "{method} {path}: {}", r.text());
    }

    // Manual refuses a new approval and answers the old one.
    let r = w
        .free(
            "PUT",
            "/api/settings/cleanup-mode",
            Some(json!({"mode": "manual"})),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let r = w.ask("POST", &approve, Some(body)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let r = w
        .ask(
            "POST",
            &approve,
            Some(json!({"request_key": "batch-key-0002", "totals_digest": digest})),
        )
        .await;
    assert_eq!(r.status, 403, "{}", r.text());
    assert_eq!(r.json()["code"], "manual_mode");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_batch_can_be_limited_to_a_scan() {
    let w = world().await;
    let r = w.ask("GET", "/api/scan/summary", None).await;
    let scan = r.json()["scan"]["id"].as_str().unwrap().to_string();
    let c = musaic_db::open_connection(w.state.db_path()).unwrap();
    c.execute(
        "DELETE FROM scan_commit_albums WHERE album_id <> ?1",
        [w.id(TIDES)],
    )
    .unwrap();

    let both = json!({"scope": "selection", "album_ids": [w.id(TIDES), w.id(SUNDAY)]});
    // Without the key the request answers as before.
    let r = w.prepare(both.clone()).await;
    assert_eq!(r.status, 201, "{}", r.text());
    assert_eq!(r.json()["member_count"], 2);
    assert_eq!(r.json()["scope"]["label"], "Selected");

    let r = w
        .prepare(json!({"scope": "selection", "album_ids": [w.id(TIDES)], "scan": scan}))
        .await;
    assert_eq!(r.status, 201, "{}", r.text());
    assert_eq!(r.json()["member_count"], 1);
    w.no_path(&r);

    let mut outside = both.clone();
    outside["scan"] = json!(scan);
    let r = w.prepare(outside).await;
    assert_eq!(r.status, 422, "{}", r.text());

    let mut empty = both.clone();
    empty["scan"] = json!("");
    let r = w.prepare(empty).await;
    assert_eq!(r.status, 400, "{}", r.text());

    let mut unknown = both.clone();
    unknown["scan"] = json!("no-such-scan");
    let r = w.prepare(unknown).await;
    assert_eq!(r.status, 410, "{}", r.text());
    assert_eq!(r.json()["code"], "scan_gone");
    w.no_path(&r);
}
