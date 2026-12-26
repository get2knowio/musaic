//! The cover rule's consent over HTTP (spec 021,
//! `contracts/cover-rule.md`): the six routes' bodies and status codes.

mod common;

use common::{Got, Sandbox, call};
use musaic_api::router;
use serde_json::{Value, json};

fn conflict(got: &Got, reason: &str) {
    assert_eq!(got.status, 409, "{}", got.text());
    assert_eq!(got.json()["reason"], reason, "{}", got.text());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_rule_is_previewed_activated_paused_and_withdrawn() {
    let sb = Sandbox::new();
    let app = router(sb.state_no_lifespan());
    let post =
        async |path: &str, body: Option<Value>| call(&app, "POST", path, body.as_ref()).await;

    let r = call(&app, "GET", "/api/cover-rule", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let status = r.json();
    assert_eq!(status["state"], "off");
    assert_eq!(status["mode"], "assisted");
    assert_eq!(status["rule"]["id"], "add-missing-front-cover");
    assert_eq!(status["rule"]["version"], 1);
    assert_eq!(status["recovery"], json!({"bytes": 0, "runs": 0}));
    assert_eq!(status["lists"], json!([]));
    assert!(status.get("reason").is_none() && status.get("activatedAt").is_none());

    conflict(
        &call(&app, "GET", "/api/cover-rule/preview", None).await,
        "no_library",
    );
    conflict(
        &post("/api/cover-rule/activate", Some(json!({"digest": "x"}))).await,
        "no_library",
    );
    let dir = json!({"library_dir": Sandbox::s(&sb.lib)});
    assert_eq!(post("/api/config", Some(dir)).await.status, 200);

    let r = call(&app, "GET", "/api/cover-rule/preview", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let preview = r.json();
    for key in [
        "eligibility",
        "evidence",
        "effects",
        "recovery",
        "timing",
        "never",
        "limits",
        "stops",
        "reasons",
    ] {
        assert!(!preview[key].as_array().unwrap().is_empty(), "{key}");
    }
    assert!(preview["reasons"][0]["code"].is_string());
    assert!(preview["reasons"][0]["text"].is_string());
    assert!(preview["recoveryLocation"].is_string());
    let digest = preview["digest"].as_str().unwrap().to_owned();

    for bad in [
        None,
        Some(json!({})),
        Some(json!({"digest": 1})),
        Some(json!({"digest": digest, "more": true})),
    ] {
        let r = post("/api/cover-rule/activate", bad.clone()).await;
        assert_eq!(r.status, 422, "{bad:?}: {}", r.text());
    }
    conflict(
        &post("/api/cover-rule/activate", Some(json!({"digest": "stale"}))).await,
        "rule_changed",
    );
    conflict(&post("/api/cover-rule/pause", None).await, "not_active");
    conflict(&post("/api/cover-rule/resume", None).await, "not_paused");

    let agreed = Some(json!({"digest": digest}));
    let r = post("/api/cover-rule/activate", agreed.clone()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["state"], "active");
    assert!(r.json()["activatedAt"].is_string());
    let r = post("/api/cover-rule/pause", None).await;
    assert_eq!(r.json()["state"], "paused", "{}", r.text());
    let r = post("/api/cover-rule/resume", None).await;
    assert_eq!(r.json()["state"], "active", "{}", r.text());
    let r = post("/api/cover-rule/deactivate", None).await;
    assert_eq!(r.json()["state"], "off", "{}", r.text());

    let mode = json!({"mode": "manual"});
    let r = call(&app, "PUT", "/api/settings/cleanup-mode", Some(&mode)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let r = call(&app, "GET", "/api/cover-rule", None).await;
    assert_eq!(r.json()["state"], "unavailable", "{}", r.text());
    assert_eq!(r.json()["reason"], "manual");
    conflict(
        &post("/api/cover-rule/activate", agreed).await,
        "mode_manual",
    );
}
