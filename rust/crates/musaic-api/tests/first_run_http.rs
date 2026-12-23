//! First-run answers: a refused library folder leaves the configured one in place.

mod common;

use common::{Sandbox, call};
use musaic_api::router;
use serde_json::json;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_folder_leaves_the_configured_one_and_says_why() {
    let sb = Sandbox::new();
    let app = router(sb.state_no_lifespan());
    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&sb.lib)})),
    )
    .await;
    assert_eq!(r.status, 200);
    let stored = r.json()["library_dir"].clone();

    let missing = format!("{}/no-such-folder", Sandbox::s(&sb.lib));
    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({ "library_dir": missing })),
    )
    .await;
    assert_eq!(r.status, 400);
    assert!(
        r.json()["detail"]
            .as_str()
            .unwrap()
            .contains("no-such-folder")
    );

    let r = call(&app, "GET", "/api/config", None).await;
    assert_eq!(r.json()["library_dir"], stored);
    assert_eq!(r.json()["exists"], json!(true));
}
