//! The routes of the `album_saves` operations (spec 014, T039): 202 for a new
//! save and 200 for a repeat, every status and body of the contract's errors,
//! no path in any answer, a save that goes on after the client has gone, and
//! the gates every route has. Invented albums, a stub catalog.

mod common;
#[path = "../../musaic-services/tests/common/editions.rs"]
mod fixture;
#[path = "../../musaic-services/tests/common/mod.rs"]
mod svc;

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
use musaic_services::album_save::StopAt;
use serde_json::{Value, json};
use tower::ServiceExt;

struct World {
    sb: Sandbox,
    state: AppState,
    app: Router,
    lib: PathBuf,
    night: String,
}

async fn world() -> World {
    world_of(None).await
}

/// A world whose saves stop at `stop`, as a process that died would.
async fn world_of(stop: Option<StopAt>) -> World {
    let sb = Sandbox::new();
    let builder = AppState::builder(&sb.cfg)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Live(Arc::new(Stub::new())))
        .fingerprinting(common::no_key_fingerprinting())
        .subscribers(false)
        .auto_snapshot(false);
    let builder = match stop {
        Some(at) => builder.save_stop_at(at),
        None => builder,
    };
    let state = builder.build().unwrap();
    let app = router(state.clone());
    let lib = py_resolve(&sb.lib).join("saves");
    std::fs::create_dir_all(&lib).unwrap();
    svc::build_album(&lib, &night_drive());
    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&lib)})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(common::scan(&app).await.status, 200);
    let night = musaic_core::album_id(&py_resolve(&lib.join(NIGHT_DIR)).to_string_lossy());
    let w = World {
        sb,
        state,
        app,
        lib,
        night,
    };
    let r = w
        .post(
            &format!("/api/albums/{}/editions/look-up", w.night),
            json!({}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    w
}

fn sources() -> Value {
    json!([{"kind": "edition", "release_id": NIGHT_ORIGINAL}])
}

impl World {
    async fn post(&self, path: &str, body: Value) -> Got {
        call(&self.app, "POST", path, Some(&body)).await
    }

    async fn get(&self, path: &str) -> Got {
        call(&self.app, "GET", path, None).await
    }

    async fn preview(&self, body: Value) -> Got {
        let path = format!("/api/albums/{}/editions/preview", self.night);
        self.post(&path, body).await
    }

    fn saves(&self) -> String {
        format!("/api/albums/{}/saves", self.night)
    }

    /// An approval of everything the original edition proposes.
    async fn approval(&self, key: &str) -> Value {
        let r = self.preview(json!({"sources": sources()})).await;
        assert_eq!(r.status, 200, "{}", r.text());
        json!({
            "request_key": key,
            "sources": sources(),
            "approval": r.json()["approval"],
        })
    }

    async fn ended(&self, save: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let r = self.get(&format!("/api/album-saves/{save}")).await;
            assert_eq!(r.status, 200, "{}", r.text());
            let v = r.json();
            if v["save"]["state"] != "running" {
                return v["save"].clone();
            }
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Ask again while the work gate refuses.
    async fn approve(&self, body: &Value) -> Got {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let r = self.post(&self.saves(), body.clone()).await;
            let busy = r.status == 409 && r.json().get("reason").is_none();
            if !busy || Instant::now() > deadline {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn no_path(&self, r: &Got) {
        for root in [&self.lib, &self.sb.cfg] {
            assert!(!r.text().contains(&Sandbox::s(root)), "{}", r.text());
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_preview_carries_what_an_approval_needs() {
    let w = world().await;
    let r = w.preview(json!({"sources": sources()})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let v = r.json();
    for part in ["library", "files", "settings", "evidence", "selection"] {
        assert_eq!(v["approval"][part].as_str().unwrap().len(), 64, "{part}");
    }
    assert_eq!(
        v["effects"],
        json!({"catalog": 1, "tags": 8, "names": 0, "beside": 1})
    );
    assert_eq!(v["blocked"], Value::Null);
    assert_eq!(v["unfinished_save"], Value::Null);
    w.no_path(&r);
    // The spec 013 form is one edition source.
    let old = w.preview(json!({"release_id": NIGHT_ORIGINAL})).await;
    assert_eq!(old.json(), v);

    let r = w
        .preview(json!({"sources": sources(), "derived_from": "other"}))
        .await;
    assert_eq!(r.json()["blocked"], "stale");
    assert_eq!(r.json()["approval"], Value::Null);
    for bad in [
        json!({"sources": []}),
        json!({"sources": [{"kind": "nowhere"}]}),
        json!({"sources": [{"kind": "file_names"}, {"kind": "save", "save_id": "s"}]}),
        json!({"sources": "x"}),
        json!({"sources": sources(), "ticked": ["a"], "unticked": ["b"]}),
    ] {
        let r = w.preview(bad.clone()).await;
        assert_eq!(r.status, 422, "{bad}: {}", r.text());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_save_is_accepted_once_and_read_back() {
    let w = world().await;
    let body = w.approval("request-0001").await;
    let r = w.approve(&body).await;
    assert_eq!(r.status, 202, "{}", r.text());
    w.no_path(&r);
    let save = r.json()["save"].clone();
    let id = save["save_id"].as_str().unwrap().to_string();
    assert_eq!(save["state"], "running");
    // Nothing reads the answer further: the save goes on.
    let done = w.ended(&id).await;
    assert_eq!(done["state"], "confirmed", "{done:#}");
    assert_eq!(done["album"]["title"], "Night Drive");
    assert_eq!(done["mode"], "assisted");
    assert_eq!(done["other_library"], false);
    assert_eq!(done["dismissed"], false);
    assert!(done["approved_at"].is_string() && done["finished_at"].is_string());
    let n = done["steps"].as_array().unwrap().len();
    assert_eq!(done["counts"]["confirmed"], json!(n));
    assert_eq!(done["counts"]["pending"], 0);
    let step = &done["steps"][0];
    for key in ["id", "group", "change_ids", "summary", "outcome", "reason"] {
        assert!(step.get(key).is_some(), "{key}: {step:#}");
    }
    assert!(done["steps"].as_array().unwrap().iter().any(|s| {
        s["group"] == "tags" && s["summary"]["field"].is_string() && s["file"].is_string()
    }));

    let r = w.post(&w.saves(), body).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["save"]["save_id"], id.as_str());

    let r = w.get(&format!("{}/current", w.saves())).await;
    assert_eq!((r.status, r.json()), (200, json!({"save": null})));
    let r = w.get("/api/album-saves").await;
    assert_eq!(r.status, 200, "{}", r.text());
    w.no_path(&r);
    let v = r.json();
    assert_eq!(v["saves"].as_array().unwrap().len(), 1);
    assert!(v["saves"][0].get("steps").is_none());
    assert!(v["revision"].as_u64().unwrap() > 0);
    let r = w.get(&format!("/api/album-saves?album={}", w.night)).await;
    assert_eq!(r.json()["saves"].as_array().unwrap().len(), 1);
    let r = w.get("/api/album-saves?album=nope").await;
    assert_eq!(r.json()["saves"], json!([]));
    w.no_path(&w.get(&format!("/api/album-saves/{id}")).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_refusal_has_its_status_and_body() {
    let w = world().await;
    let body = w.approval("request-0001").await;

    let r = w.get("/api/album-saves/s_nothing").await;
    assert_eq!(r.status, 404, "{}", r.text());
    let mut bad = body.clone();
    bad["request_key"] = json!("no");
    let r = w.post(&w.saves(), bad).await;
    assert_eq!(r.status, 422, "{}", r.text());
    for missing in ["request_key", "sources", "approval"] {
        let mut bad = body.clone();
        bad.as_object_mut().unwrap().remove(missing);
        let r = w.post(&w.saves(), bad).await;
        assert_eq!(r.status, 422, "{missing}: {}", r.text());
    }
    let mut stale = body.clone();
    stale["approval"]["settings"] = json!("0".repeat(64));
    let r = w.approve(&stale).await;
    assert_eq!(r.status, 409, "{}", r.text());
    assert_eq!(r.json()["reason"], "stale");
    assert_eq!(r.json()["changed"], json!(["settings"]));
    w.no_path(&r);

    // A writer holds the album.
    let slot = w.state.app().gate().album_slot(&[&w.night]).unwrap();
    let r = w.approve(&body).await;
    assert_eq!(r.status, 409, "{}", r.text());
    assert_eq!(
        (&r.json()["reason"], &r.json()["busy"]),
        (&json!("album_busy"), &json!("writer"))
    );
    drop(slot);

    // A restore.
    let restore = loop {
        match w.state.app().gate().begin_restore() {
            Ok(g) => break g,
            Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
        }
    };
    let r = w.post(&w.saves(), body.clone()).await;
    assert_eq!(r.status, 409, "{}", r.text());
    drop(restore);

    let conn = musaic_db::open_connection(w.state.app().db_path()).unwrap();
    musaic_db::albums::mark_album_missing(&conn, &w.night, "2030-01-02T00:00:00Z").unwrap();
    let r = w.approve(&body).await;
    assert_eq!(r.status, 409, "{}", r.text());
    assert_eq!(r.json()["reason"], "album_missing");
    conn.execute("UPDATE albums SET missing_since = NULL", [])
        .unwrap();

    let r = w.approve(&body).await;
    assert_eq!(r.status, 202, "{}", r.text());
    w.ended(r.json()["save"]["save_id"].as_str().unwrap()).await;
    let mut other = body.clone();
    other["approval"]["selection"] = json!("0".repeat(64));
    let r = w.post(&w.saves(), other).await;
    assert_eq!(r.status, 409, "{}", r.text());
    assert_eq!(r.json()["reason"], "key_reused");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_gates_refuse_as_everywhere() {
    let w = world().await;
    for (method, path) in [
        ("POST", w.saves()),
        ("GET", format!("{}/current", w.saves())),
        ("GET", "/api/album-saves".to_string()),
        ("GET", "/api/album-saves/s_x".to_string()),
        ("POST", "/api/album-saves/s_x/reconcile".to_string()),
        ("POST", "/api/album-saves/s_x/dismiss".to_string()),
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_interrupted_save_is_reconciled_and_dismissed() {
    let w = world_of(Some(StopAt::AfterFirstFile)).await;
    let body = w.approval("request-0001").await;
    let r = w.approve(&body).await;
    assert_eq!(r.status, 202, "{}", r.text());
    let id = r.json()["save"]["save_id"].as_str().unwrap().to_string();
    assert_eq!(w.ended(&id).await["state"], "unfinished");
    let path = |verb: &str| format!("/api/album-saves/{id}/{verb}");

    for verb in ["reconcile", "dismiss"] {
        let r = w
            .post(&format!("/api/album-saves/s_nothing/{verb}"), json!({}))
            .await;
        assert_eq!(r.status, 404, "{verb}: {}", r.text());
    }
    let r = w.post(&path("dismiss"), json!({})).await;
    assert_eq!(r.status, 409, "{}", r.text());

    // A writer holds the album.
    let slot = w.state.app().gate().album_slot(&[&w.night]).unwrap();
    let r = w.post(&path("reconcile"), json!({})).await;
    assert_eq!(r.status, 409, "{}", r.text());
    assert_eq!(r.json()["busy"], "writer");
    drop(slot);

    let r = w.post(&path("reconcile"), json!({})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["save"]["state"], "partly_saved");
    w.no_path(&r);
    let r = w.post(&path("dismiss"), json!({})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["save"]["dismissed"], true);

    // What is left is previewed from the save.
    let from = json!([{"kind": "save", "save_id": id}]);
    let r = w.preview(json!({"sources": from})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(r.json()["approval"].is_object(), "{}", r.text());
    w.no_path(&r);
    let r = w
        .preview(json!({"sources": [{"kind": "save", "save_id": "s_nothing"}]}))
        .await;
    assert_eq!(r.status, 404, "{}", r.text());
}
