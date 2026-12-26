//! The cleanup mode over HTTP (spec 014): the write, its refusals, the
//! settings read, and the several-album routes that Manual refuses.

mod common;

use common::{Sandbox, call};
use musaic_api::router;
use serde_json::json;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_mode_round_trips_and_manual_refuses_the_several_album_routes() {
    let sb = Sandbox::new();
    let st = sb.state_no_lifespan();
    let app = router(st.clone());
    let route = "/api/settings/cleanup-mode";

    let r = call(&app, "GET", "/api/settings", None).await;
    assert_eq!(r.json()["cleanup_mode"], "assisted");
    let r = call(&app, "PUT", route, Some(&json!({"mode": "manual"}))).await;
    assert_eq!((r.status, r.json()), (200, json!({"mode": "manual"})));
    let r = call(&app, "GET", "/api/settings", None).await;
    assert_eq!(r.json()["cleanup_mode"], "manual");

    for bad in [
        json!({"mode": "automatic"}),
        json!({"mode": ""}),
        json!({"mode": 1}),
        json!({}),
    ] {
        let r = call(&app, "PUT", route, Some(&bad)).await;
        assert_eq!(r.status, 422, "{bad}");
    }

    for (path, body) in [
        (
            "/api/checks/tags-out-of-sync/quick-fix-all?confirmed=0",
            None,
        ),
        (
            "/api/checks/inconsistent-artist-sort/findings/1/apply-sort",
            Some(json!({"sort_value": "Sorted, Artist"})),
        ),
    ] {
        let r = call(&app, "POST", path, body.as_ref()).await;
        assert_eq!(r.status, 403, "{path}");
        assert_eq!(r.json()["code"], "manual_mode", "{path}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn put_accepts_intelligent() {
    let sb = Sandbox::new();
    let app = router(sb.state_no_lifespan());
    let route = "/api/settings/cleanup-mode";
    let r = call(&app, "PUT", route, Some(&json!({"mode": "intelligent"}))).await;
    assert_eq!((r.status, r.json()), (200, json!({"mode": "intelligent"})));
    let r = call(&app, "GET", "/api/settings", None).await;
    assert_eq!(r.json()["cleanup_mode"], "intelligent");
}
