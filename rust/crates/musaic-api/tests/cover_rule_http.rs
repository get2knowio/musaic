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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lists_and_runs_are_asked_for_and_refused() {
    let sb = Sandbox::new();
    let app = router(sb.state_no_lifespan());
    let post =
        async |path: &str, body: Option<Value>| call(&app, "POST", path, body.as_ref()).await;
    let dir = json!({"library_dir": Sandbox::s(&sb.lib)});
    assert_eq!(post("/api/config", Some(dir)).await.status, 200);

    let r = call(&app, "GET", "/api/cover-rule/runs", None).await;
    assert_eq!((r.status, r.json()), (200, json!({"runs": []})));

    let library = json!({"scope": "library"});
    conflict(
        &post("/api/cover-rule/prepare", Some(library.clone())).await,
        "not_active",
    );
    for bad in [
        None,
        Some(json!({})),
        Some(json!({"scope": "all"})),
        Some(json!({"scope": {}})),
        Some(json!({"scope": {"scan": "a", "albums": []}})),
        Some(json!({"scope": {"albums": "a"}})),
        Some(json!({"scope": "library", "more": 1})),
        Some(json!({"scope": {"albums": []}})),
    ] {
        let r = post("/api/cover-rule/prepare", bad.clone()).await;
        assert_eq!(r.status, 422, "{bad:?}: {}", r.text());
    }
    let r = post(
        "/api/cover-rule/prepare",
        Some(json!({"scope": {"scan": "none"}})),
    )
    .await;
    assert_eq!(r.status, 410, "{}", r.text());
    assert_eq!(r.json()["code"], "scan_gone");

    let preview = call(&app, "GET", "/api/cover-rule/preview", None)
        .await
        .json();
    let digest = json!({"digest": preview["digest"]});
    assert_eq!(
        post("/api/cover-rule/activate", Some(digest)).await.status,
        200
    );
    // Nothing to list: the list is done at once, and a second is refused only
    // while one is open.
    let r = post("/api/cover-rule/prepare", Some(library)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["kind"], "asked");
    let id = r.json()["id"].as_str().unwrap().to_owned();
    let r = post(&format!("/api/cover-rule/runs/{id}/cancel"), None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    conflict(
        &post(&format!("/api/cover-rule/runs/{id}/stop"), None).await,
        "not_running",
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unknown_run_or_an_id_that_is_a_path_is_not_found() {
    let sb = Sandbox::new();
    let app = router(sb.state_no_lifespan());
    for id in ["none", "..%2F..%2Fconfig", "%2Fetc%2Fpasswd"] {
        let run = format!("/api/cover-rule/runs/{id}");
        for (method, path, body) in [
            ("GET", run.clone(), None),
            ("POST", format!("{run}/cancel"), None),
            ("POST", format!("{run}/stop"), None),
            (
                "POST",
                format!("{run}/approve"),
                Some(json!({"digest": "x"})),
            ),
            ("GET", format!("{run}/albums/{id}/image"), None),
            ("POST", format!("{run}/albums/{id}/keep"), None),
            ("POST", format!("{run}/albums/{id}/restore"), None),
            (
                "POST",
                format!("{run}/discard-recovery"),
                Some(json!({"confirm": true})),
            ),
        ] {
            let r = call(&app, method, &path, body.as_ref()).await;
            // An encoded slash reads as a separator here, so such a path may
            // reach another route's refusal of the method.
            assert!(
                r.status == 404 || (id != "none" && r.status == 405),
                "{method} {path}: {}",
                r.text()
            );
            assert!(!r.text().contains(&Sandbox::s(&sb.cfg)), "{}", r.text());
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn discarding_needs_a_confirmation_in_the_body() {
    let sb = Sandbox::new();
    let app = router(sb.state_no_lifespan());
    let path = "/api/cover-rule/runs/none/discard-recovery";
    for bad in [
        None,
        Some(json!({})),
        Some(json!({"confirm": "true"})),
        Some(json!({"confirm": true, "more": 1})),
        Some(json!({"confirm": false})),
    ] {
        let r = call(&app, "POST", path, bad.as_ref()).await;
        assert_eq!(r.status, 422, "{bad:?}: {}", r.text());
    }
}
