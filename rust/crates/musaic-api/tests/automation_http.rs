//! The automation rule's consent over HTTP (spec 020,
//! `contracts/automation.md`): the six routes' bodies and status codes.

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
    let rule = json!({
        "id": "confirm-unique-release",
        "version": 1,
        "name": "Confirm a uniquely evidenced release",
    });

    let r = call(&app, "GET", "/api/automation", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(
        r.json(),
        json!({
            "mode": "assisted",
            "rule": rule,
            "status": "off",
            "researchAfterScan": false,
        })
    );
    let r = call(&app, "GET", "/api/automation/preview", None).await;
    assert_eq!(r.status, 409, "{}", r.text());
    let r = call(
        &app,
        "POST",
        "/api/automation/activate",
        Some(&json!({"digest": "x"})),
    )
    .await;
    conflict(&r, "not_intelligent_mode");

    let mode = json!({"mode": "intelligent"});
    let r = call(&app, "PUT", "/api/settings/cleanup-mode", Some(&mode)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let r = call(
        &app,
        "POST",
        "/api/automation/activate",
        Some(&json!({"digest": "x"})),
    )
    .await;
    conflict(&r, "no_library");

    let dir = json!({"library_dir": Sandbox::s(&sb.lib)});
    assert_eq!(
        call(&app, "POST", "/api/config", Some(&dir)).await.status,
        200
    );
    let r = call(&app, "GET", "/api/automation/preview", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let preview = r.json();
    assert_eq!(preview["rule"], rule);
    assert_eq!(preview["eligible"], 0);
    assert_eq!(
        preview["excluded"],
        json!({
            "confirmed": 0,
            "rejected": 0,
            "priorDecision": 0,
            "openRequest": 0,
            "missing": 0,
            "held": 0,
        })
    );
    assert_eq!(preview["lookups"], json!(["musicbrainz"]));
    for key in ["timing", "effects", "never", "stops"] {
        assert!(!preview[key].as_array().unwrap().is_empty(), "{key}");
    }
    let digest = preview["digest"].as_str().unwrap().to_owned();

    for bad in [
        None,
        Some(json!({})),
        Some(json!({"digest": 1})),
        Some(json!({"digest": digest, "more": true})),
    ] {
        let r = call(&app, "POST", "/api/automation/activate", bad.as_ref()).await;
        assert_eq!(r.status, 422, "{bad:?}: {}", r.text());
    }
    let r = call(
        &app,
        "POST",
        "/api/automation/activate",
        Some(&json!({"digest": "stale"})),
    )
    .await;
    conflict(&r, "preview_changed");
    conflict(
        &call(&app, "POST", "/api/automation/pause", None).await,
        "not_active",
    );
    conflict(
        &call(&app, "POST", "/api/automation/resume", None).await,
        "not_paused",
    );

    let r = call(
        &app,
        "POST",
        "/api/automation/activate",
        Some(&json!({"digest": digest})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["status"], "active");
    assert!(r.json()["activatedAt"].is_string());

    let r = call(&app, "POST", "/api/automation/pause", None).await;
    assert_eq!(
        (r.status, r.json()["status"].clone()),
        (200, json!("paused"))
    );
    let r = call(&app, "POST", "/api/automation/resume", None).await;
    assert_eq!(
        (r.status, r.json()["status"].clone()),
        (200, json!("active"))
    );

    let other = sb.lib.parent().unwrap().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let dir = json!({"library_dir": Sandbox::s(&other)});
    assert_eq!(
        call(&app, "POST", "/api/config", Some(&dir)).await.status,
        200
    );
    let r = call(&app, "GET", "/api/automation", None).await.json();
    assert_eq!(r["status"], "lapsed");
    assert_eq!(r["lapsedReason"], "library_changed");

    let r = call(&app, "POST", "/api/automation/deactivate", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["status"], "not_activated");
    assert_eq!(r.json()["activatedAt"], Value::Null);
}
