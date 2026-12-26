//! The automation rule's consent over HTTP (spec 020,
//! `contracts/automation.md`): the six routes' bodies and status codes.

mod common;

use std::time::{Duration, Instant};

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

/// Ask until the run is in `state`.
async fn run_in(app: &axum::Router, id: &str, state: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let r = call(app, "GET", &format!("/api/automation/runs/{id}"), None).await;
        assert_eq!(r.status, 200, "{}", r.text());
        if r.json()["state"] == state {
            return r.json();
        }
        assert!(Instant::now() < deadline, "not {state}: {}", r.text());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Ask again while the work gate refuses.
async fn post(app: &axum::Router, path: &str, body: Option<&Value>) -> Got {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let r = call(app, "POST", path, body).await;
        let busy = r.status == 409 && r.json().get("reason").is_none();
        if !busy || Instant::now() > deadline {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runs_are_read_and_a_list_is_prepared_approved_and_cancelled() {
    let sb = Sandbox::new();
    let app = router(sb.state_no_lifespan());
    let lib = sb.lib.parent().unwrap().join("empty");
    std::fs::create_dir_all(&lib).unwrap();
    let dir = json!({"library_dir": Sandbox::s(&lib)});
    assert_eq!(
        call(&app, "POST", "/api/config", Some(&dir)).await.status,
        200
    );
    let library = json!({"scope": "library"});

    let r = call(&app, "GET", "/api/automation/runs", None).await;
    assert_eq!((r.status, r.json()), (200, json!({"runs": []})));
    let r = call(&app, "GET", "/api/automation/runs/none", None).await;
    assert_eq!(r.status, 404, "{}", r.text());
    assert_eq!(r.json()["reason"], "run_gone");
    for path in ["approve", "cancel"] {
        let path = format!("/api/automation/runs/none/{path}");
        let body = json!({"digest": "x"});
        let body = path.ends_with("approve").then_some(&body);
        let r = post(&app, &path, body).await;
        assert_eq!(r.status, 404, "{path}: {}", r.text());
    }
    conflict(
        &post(&app, "/api/automation/run-now", Some(&library)).await,
        "not_active",
    );
    for bad in [
        json!({}),
        json!({"scope": "everything"}),
        json!({"scope": "library", "scan": "x"}),
        json!({"albums": "x"}),
        json!({"scan": 1}),
        json!({"other": true}),
    ] {
        let r = call(&app, "POST", "/api/automation/run-now", Some(&bad)).await;
        assert_eq!(r.status, 422, "{bad}: {}", r.text());
    }

    let mode = json!({"mode": "intelligent"});
    let r = call(&app, "PUT", "/api/settings/cleanup-mode", Some(&mode)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let preview = call(&app, "GET", "/api/automation/preview", None).await;
    let digest = json!({"digest": preview.json()["digest"]});
    let r = post(&app, "/api/automation/activate", Some(&digest)).await;
    assert_eq!(r.status, 200, "{}", r.text());

    let gone = json!({"scan": "none"});
    let r = post(&app, "/api/automation/run-now", Some(&gone)).await;
    assert_eq!(r.status, 410, "{}", r.text());

    let r = post(&app, "/api/automation/run-now", Some(&library)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let id = r.json()["runId"].as_str().unwrap().to_owned();
    let run = run_in(&app, &id, "awaiting_approval").await;
    assert_eq!(run["kind"], "run_now");
    assert_eq!(run["scope"], "library");
    assert_eq!(run["albums"], json!([]));
    assert_eq!(run["counts"]["wouldConfirm"], 0);
    assert_eq!(run["counts"]["pending"], 0);
    assert!(run["createdAt"].is_string());
    let list = run["digest"].as_str().unwrap().to_owned();
    conflict(
        &post(&app, "/api/automation/run-now", Some(&library)).await,
        "run_now_open",
    );

    let approve = format!("/api/automation/runs/{id}/approve");
    let r = post(&app, &approve, Some(&json!({"digest": "old"}))).await;
    conflict(&r, "list_changed");
    for bad in [json!({}), json!({"digest": list, "more": 1})] {
        let r = call(&app, "POST", &approve, Some(&bad)).await;
        assert_eq!(r.status, 422, "{bad}: {}", r.text());
    }
    let r = post(&app, &approve, Some(&json!({"digest": list}))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["id"], id.as_str());
    run_in(&app, &id, "done").await;
    let r = post(&app, &approve, Some(&json!({"digest": list}))).await;
    conflict(&r, "not_awaiting_approval");

    let r = post(
        &app,
        "/api/automation/run-now",
        Some(&json!({"albums": []})),
    )
    .await;
    let second = r.json()["runId"].as_str().unwrap().to_owned();
    run_in(&app, &second, "awaiting_approval").await;
    let cancel = format!("/api/automation/runs/{second}/cancel");
    let r = post(&app, &cancel, None).await;
    assert_eq!(
        (r.status, r.json()["state"].clone()),
        (200, json!("cancelled"))
    );
    let runs = call(&app, "GET", "/api/automation/runs", None).await.json();
    let ids: Vec<&str> = runs["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [second.as_str(), id.as_str()]);
    assert!(runs["runs"][0]["endedAt"].is_string());
    assert_eq!(runs["runs"][0].get("albums"), None);
}
