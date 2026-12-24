//! The routes of the `editions` operations (spec 013): their JSON, the status
//! of every refusal, the same gates as every route, the art answers' headers,
//! and both bodies of the art route. Invented albums, a stub catalog.

mod common;
#[path = "../../musaic-services/tests/common/editions.rs"]
mod fixture;
#[path = "../../musaic-services/tests/common/mod.rs"]
mod svc;

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::Request;
use common::{Got, HOST, Sandbox, call, read, send};
use fixture::*;
use musaic_api::launch::LaunchGate;
use musaic_api::{AppState, Network, RouterOptions, router, router_with};
use musaic_scan::py_resolve;
use serde_json::{Value, json};
use tower::ServiceExt;

struct World {
    sb: Sandbox,
    stub: Arc<Stub>,
    state: AppState,
    app: Router,
    lib: PathBuf,
    night: String,
    tides: String,
}

fn id_of(dir: &std::path::Path) -> String {
    musaic_core::album_id(&py_resolve(dir).to_string_lossy())
}

async fn world() -> World {
    let sb = Sandbox::new();
    let stub = Arc::new(Stub::new());
    let state = AppState::builder(&sb.cfg)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Live(stub.clone()))
        .fingerprinting(common::no_key_fingerprinting())
        .subscribers(false)
        .auto_snapshot(false)
        .build()
        .unwrap();
    let app = router(state.clone());
    let lib = py_resolve(&sb.lib).join("editions");
    std::fs::create_dir_all(&lib).unwrap();
    svc::build_album(&lib, &night_drive());
    svc::build_album(&lib, &tides());
    write_tides_cover(&lib);
    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&lib)})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(common::scan(&app).await.status, 200);
    let night = id_of(&lib.join(NIGHT_DIR));
    let tides = id_of(&lib.join(TIDES_DIR));
    World {
        sb,
        stub,
        state,
        app,
        lib,
        night,
        tides,
    }
}

impl World {
    fn url(&self, album: &str, tail: &str) -> String {
        format!("/api/albums/{album}/editions{tail}")
    }

    async fn look_up(&self, album: &str) -> Value {
        let r = call(
            &self.app,
            "POST",
            &self.url(album, "/look-up"),
            Some(&json!({})),
        )
        .await;
        assert_eq!(r.status, 200, "{}", r.text());
        r.json()
    }

    async fn post(&self, path: &str, body: Value) -> Got {
        call(&self.app, "POST", path, Some(&body)).await
    }
}

fn multipart(path: &str, name: &str, bytes: &[u8]) -> Request<Body> {
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--XX\r\ncontent-disposition: form-data; name=\"{name}\"; filename=\"c.jpg\"\r\n\
             content-type: image/jpeg\r\n\r\n"
        )
        .as_bytes(),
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn held_and_look_up_have_the_contract_shape() {
    let w = world().await;
    let r = call(&w.app, "GET", &w.url(&w.night, ""), None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let v = r.json();
    assert_eq!(v["presence"], "present");
    assert_eq!(v["revision"], 0);
    assert_eq!(v["editions"], json!([]));
    assert_eq!(v["stored_match"], Value::Null);
    assert_eq!(v["truncated"], Value::Null);
    assert_eq!(v["files"][1]["title"], "Ring road");
    assert_eq!(v["files"][1]["number"], 2);
    assert_eq!(v["files"][1]["duration_s"], 42.0);

    let v = w.look_up(&w.night).await;
    assert_eq!(v["editions"].as_array().unwrap().len(), 2);
    let e = &v["editions"][1];
    assert_eq!(e["release_id"], NIGHT_REISSUE);
    assert_eq!(e["catalog_numbers"], json!([NIGHT_CATALOG]));
    assert_eq!(e["art"], json!({"state": "held", "reason": null}));
    assert_eq!(e["tracks"][8]["title"], "Slip Lane");
    assert_eq!(e["comparison"]["reading"], "different_edition");
    assert_eq!(
        e["comparison"]["reasons"],
        json!([{"code": "another_edition_matches", "count": null}])
    );
    assert_eq!(
        e["comparison"]["missing_on_disk"][1]["title"],
        "Tail Lights"
    );
    assert_eq!(v["editions"][0]["comparison"]["reading"], "complete");
    assert!(v["looked_up_at"].is_string());
    assert!(!v.to_string().contains(&Sandbox::s(&w.lib)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_refusal_has_its_status() {
    let w = world().await;
    let r = call(&w.app, "GET", &w.url("nope", ""), None).await;
    assert_eq!(r.status, 404, "{}", r.text());
    let r = w
        .post(&w.url(&w.night, "/look-up"), json!({"hint": 4}))
        .await;
    assert_eq!(r.status, 422, "{}", r.text());
    w.stub.set_offline(true);
    let r = w.post(&w.url(&w.night, "/look-up"), json!({})).await;
    assert_eq!(r.status, 503, "{}", r.text());
    let art = w.url(&w.night, "/art");
    let r = w
        .post(&art, json!({"url": "https://images.example.org/a.jpg"}))
        .await;
    assert_eq!(r.status, 503, "{}", r.text());
    w.stub.set_offline(false);
    let r = w
        .post(&art, json!({"url": "http://images.example.org/a.jpg"}))
        .await;
    assert_eq!(r.status, 422, "{}", r.text());
    let r = w
        .post(&art, json!({"url": "https://images.example.org/gone.jpg"}))
        .await;
    assert_eq!(r.status, 502, "{}", r.text());
    // A missing or misspelt field.
    let r = w
        .post(&art, json!({"uri": "https://images.example.org/a.jpg"}))
        .await;
    assert_eq!(r.status, 422, "{}", r.text());
    let preview = w.url(&w.night, "/preview");
    let r = w.post(&preview, json!({})).await;
    assert_eq!(r.status, 422, "{}", r.text());
    let r = w
        .post(
            &preview,
            json!({"release_id": NIGHT_REISSUE, "unticked": "a"}),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.text());
    let r = w
        .post(
            &preview,
            json!({"release_id": NIGHT_REISSUE, "kinds": ["genre"]}),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.text());
    let r = w.post(&preview, json!({"release_id": NIGHT_REISSUE})).await;
    assert_eq!(r.status, 410, "{}", r.text());
    let r = send(&w.app, multipart(&art, "picture", ART_BLUE)).await;
    assert_eq!(r.status, 422, "{}", r.text());
    let r = send(&w.app, multipart(&art, "cover", b"text")).await;
    assert_eq!(r.status, 422, "{}", r.text());
    let r = send(&w.app, multipart(&art, "cover", &vec![0; 27 * 1024 * 1024])).await;
    assert_eq!(r.status, 413, "{}", r.text());
    let r = call(&w.app, "GET", &w.url(&w.night, "/art/nothing"), None).await;
    assert_eq!(r.status, 404, "{}", r.text());
    let r = call(
        &w.app,
        "POST",
        "/api/albums/nope/editions/look-up",
        Some(&json!({})),
    )
    .await;
    assert_eq!(r.status, 404, "{}", r.text());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn art_is_uploaded_or_fetched_and_served_like_a_preview() {
    let w = world().await;
    let art = w.url(&w.night, "/art");
    let r = send(&w.app, multipart(&art, "cover", ART_BLUE)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let v = r.json();
    assert_eq!(
        (&v["width"], &v["height"], &v["mime"]),
        (&json!(8), &json!(6), &json!("image/jpeg"))
    );
    let token = v["token"].as_str().unwrap().to_string();
    let got = read(
        w.app
            .clone()
            .oneshot(common::get(&w.url(&w.night, &format!("/art/{token}"))))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(got.status, 200);
    assert_eq!(got.ctype(), "image/jpeg");
    let h = |name: &str| got.headers.get(name).map_or("", String::as_str);
    assert_eq!(h("cache-control"), "private, no-store");
    assert_eq!(h("x-content-type-options"), "nosniff");
    assert_eq!(h("content-security-policy"), "default-src 'none'; sandbox");

    let ok = musaic_net::preview::preview_request("https://images.example.org/ok.jpg").unwrap();
    w.stub.answer(&ok, image_response(ART_GREEN));
    let r = w
        .post(&art, json!({"url": "https://images.example.org/ok.jpg"}))
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_gates_refuse_as_everywhere() {
    let w = world().await;
    for (method, tail) in [
        ("GET", ""),
        ("POST", "/look-up"),
        ("POST", "/preview"),
        ("POST", "/art"),
        ("GET", "/art/x"),
    ] {
        let path = w.url(&w.night, tail);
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
    assert!(w.stub.sent().is_empty());
    let _ = (&w.sb, &w.tides);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plan_has_the_contract_shape_and_no_path() {
    let w = world().await;
    w.look_up(&w.night).await;
    let preview = w.url(&w.night, "/preview");
    let r = w.post(&preview, json!({"release_id": NIGHT_REISSUE})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let v = r.json();
    assert_eq!(v["presence"], "present");
    assert_eq!(v["folder"], NIGHT_DIR);
    assert_eq!(v["kinds"], json!(["match", "tags", "cover", "files"]));
    assert_eq!(v["derived_from"].as_str().unwrap().len(), 32);
    let changes = v["changes"].as_array().unwrap();
    let m = &changes[0];
    assert_eq!(
        (&m["kind"], &m["group"], &m["ticked"]),
        (&json!("match"), &json!("verified"), &json!(true))
    );
    assert_eq!(m["reason"], Value::Null);
    let artist = changes
        .iter()
        .find(|c| c["field"] == "album_artist")
        .unwrap();
    assert_eq!(artist["old"], "Invented");
    assert_eq!(artist["marks"], json!(["overwrite"]));
    assert_eq!(artist["requires"], json!([m["id"]]));
    assert_eq!(artist["files"].as_array().unwrap().len(), 8);
    assert_eq!(artist["effects"][0]["what"], "tags");
    let cover = changes.iter().find(|c| c["kind"] == "cover").unwrap();
    assert_eq!(cover["cover"]["new"]["ref"], NIGHT_REISSUE);
    assert!(!r.text().contains(&Sandbox::s(&w.lib)));
    assert!(!r.text().contains(&Sandbox::s(&w.sb.cfg)));
    // What an approval of it needs (spec 014).
    assert_eq!(v["approval"]["files"].as_str().unwrap().len(), 64);
    assert_eq!(v["effects"]["tags"], 8);
    assert_eq!(v["blocked"], Value::Null);
    assert_eq!(v["unfinished_save"], Value::Null);
    // Blocked, so it cannot be approved.
    let conn = musaic_db::open_connection(w.state.app().db_path()).unwrap();
    musaic_db::albums::mark_album_missing(&conn, &w.night, "2030-01-02T00:00:00Z").unwrap();
    let gone = w.post(&preview, json!({"release_id": NIGHT_REISSUE})).await;
    assert_eq!(gone.json()["blocked"], "album_missing", "{}", gone.text());
    assert_eq!(gone.json()["approval"], Value::Null);
    conn.execute("UPDATE albums SET missing_since = NULL", [])
        .unwrap();

    let r = w
        .post(
            &preview,
            json!({"release_id": NIGHT_REISSUE, "unticked": [m["id"]]}),
        )
        .await;
    let removed = r.json()["removed"].clone();
    assert!(
        removed
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["needed"] == m["id"])
    );
    assert!(!removed.as_array().unwrap().is_empty());

    // The other edition's answer holds nothing of this one.
    let r = w
        .post(&preview, json!({"release_id": NIGHT_ORIGINAL}))
        .await;
    assert!(!r.text().contains(NIGHT_REISSUE), "{}", r.text());
    assert!(!r.text().contains("Expanded"));
}
