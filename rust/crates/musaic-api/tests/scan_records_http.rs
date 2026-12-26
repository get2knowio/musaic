//! The four scan record routes (spec 018, `contracts/scan-records.md`) and the
//! record's fields on the scan stream's `done` event. Not routes of the Python
//! app (`EXTRA_ROUTES`), so nothing is recorded.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use common::{Sandbox, call};
use musaic_api::{AppState, Network, router};
use serde_json::{Value, json};

fn keys(v: &Value) -> Vec<&str> {
    let mut k: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    k.sort_unstable();
    k
}

/// The data of the stream's `done` event.
fn done(stream: &str) -> Value {
    let block = stream
        .split("\n\n")
        .find(|b| b.starts_with("event: done\n"))
        .unwrap_or_else(|| panic!("no done event: {stream}"));
    serde_json::from_str(block.split_once("data: ").unwrap().1).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_routes_answer_the_record_and_no_path() {
    let sb = Sandbox::new();
    let park = Arc::new(AtomicBool::new(false));
    let parked = Arc::clone(&park);
    let st = AppState::builder(&sb.cfg)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .fingerprinting(common::no_key_fingerprinting())
        .frontend_dir(None)
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false)
        .on_scan_album(Arc::new(move |_, _| {
            let deadline = Instant::now() + Duration::from_secs(30);
            while parked.load(Ordering::SeqCst) {
                assert!(Instant::now() < deadline, "the scan was never released");
                std::thread::sleep(Duration::from_millis(2));
            }
        }))
        .build()
        .unwrap();
    let gate = st.gate().clone();
    let db = st.app().db_path().to_path_buf();
    let app = router(st);
    let idle = || {
        let deadline = Instant::now() + Duration::from_secs(30);
        while gate.snapshot() != (0, false) {
            assert!(Instant::now() < deadline, "the scan did not let go");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let root = Sandbox::s(&sb.lib);
    let no_path = |text: &str| assert!(!text.contains(&root), "a path: {text}");

    let r = call(&app, "GET", "/api/scan/summary", None).await;
    assert_eq!(
        (r.status, r.json()),
        (
            200,
            json!({"scan": null, "checks": null, "latest": null, "research": null, "automation": null,
                   "coverRule": null})
        )
    );
    let r = call(&app, "GET", "/api/scan/records", None).await;
    assert_eq!((r.status, r.json()), (200, json!({"records": []})));

    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": root})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let stream = common::scan(&app).await;
    idle();
    let live = done(&stream.text());

    let summary = call(&app, "GET", "/api/scan/summary", None).await;
    assert_eq!(summary.status, 200, "{}", summary.text());
    no_path(&summary.text());
    let summary = summary.json();
    assert_eq!(
        keys(&summary),
        [
            "automation",
            "checks",
            "coverRule",
            "latest",
            "research",
            "scan"
        ]
    );
    // No rule is activated, so the scan owed no run.
    assert_eq!(summary["automation"], Value::Null);
    assert_eq!(summary["coverRule"], Value::Null);
    // Committed while research after scans was off.
    let off = json!({"state": "skipped", "reason": "off", "queued": 0, "leftOut": {
        "alreadyAsked": 0, "awaitingApproval": 0, "settled": 0, "missing": 0, "held": 0,
        "notAskable": 0
    }});
    assert_eq!(summary["research"], off);
    let record = &summary["scan"];
    assert_eq!(
        keys(record),
        ["albumCount", "committedAt", "counts", "firstScan", "id"]
    );
    assert_eq!(
        keys(&record["counts"]),
        ["changed", "missing", "new", "returned"]
    );
    assert_eq!(record["firstScan"], true);
    assert!(record["counts"]["new"].as_u64().unwrap() > 2);
    // Offline, the tag check still judges the albums without a match.
    assert_eq!(
        summary["checks"],
        json!({"state": "running", "incomplete": []})
    );
    // For a matched one it is already known not to run.
    let conn = musaic_db::open_connection(&db).unwrap();
    conn.execute(
        "UPDATE albums SET mb_release_group_mbid = 'rg' WHERE id = (SELECT MIN(id) FROM albums)",
        [],
    )
    .unwrap();
    let matched = call(&app, "GET", "/api/scan/summary", None).await.json();
    assert_eq!(
        matched["checks"],
        json!({"state": "running", "incomplete": [
            {"check": "tags-out-of-sync", "reason": "needs_network"}
        ]})
    );
    let id = record["id"].as_str().unwrap().to_string();
    assert_eq!(
        summary["latest"],
        json!({"id": id, "committedAt": record["committedAt"]})
    );

    // The done event names the record, live and followed again from 0.
    assert_eq!(live["scan_id"], id.as_str());
    assert_eq!(live["new_count"], record["counts"]["new"]);
    assert_eq!(live["changed_count"], 0);
    let again = call(&app, "GET", "/api/scan/follow", None).await;
    assert_eq!(done(&again.text()), live);

    let r = call(&app, "GET", "/api/scan/records", None).await;
    no_path(&r.text());
    let listed = r.json()["records"].clone();
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["id"], id.as_str());
    assert_eq!(listed[0]["current"], true);
    assert_eq!(listed[0]["counts"], record["counts"]);
    assert_eq!(listed[0]["research"], off);
    assert_eq!(listed[0]["automation"], Value::Null);
    assert_eq!(listed[0]["coverRule"], Value::Null);

    let albums = format!("/api/scan/records/{id}/albums");
    let r = call(&app, "GET", &format!("{albums}?kind=new"), None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    no_path(&r.text());
    let body = r.json();
    assert_eq!(keys(&body), ["albumIds", "kind", "scanId"]);
    assert_eq!(body["scanId"], id.as_str());
    assert_eq!(body["kind"], "new");
    assert_eq!(
        body["albumIds"].as_array().unwrap().len() as u64,
        record["counts"]["new"].as_u64().unwrap()
    );
    let r = call(&app, "GET", &format!("{albums}?kind=changed"), None).await;
    assert_eq!(r.json()["albumIds"], json!([]));
    for bad in ["", "?kind=", "?kind=older"] {
        let r = call(&app, "GET", &format!("{albums}{bad}"), None).await;
        assert_eq!(r.status, 400, "{bad}: {}", r.text());
    }

    for (method, path) in [
        ("GET", "/api/scan/records/none/albums?kind=new"),
        ("POST", "/api/scan/records/none/retry-checks"),
    ] {
        let r = call(&app, method, path, None).await;
        assert_eq!(r.status, 410, "{path}: {}", r.text());
        assert_eq!(r.json()["code"], "scan_gone", "{}", r.text());
    }

    let retry = format!("/api/scan/records/{id}/retry-checks");
    park.store(true, Ordering::SeqCst);
    // A Rescan: it reads every album, so it parks.
    let r = call(&app, "POST", "/api/scan/rescan", None).await;
    let running = call(&app, "POST", &retry, None).await;
    park.store(false, Ordering::SeqCst);
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(running.status, 409, "{}", running.text());
    call(&app, "GET", "/api/scan/follow", None).await;
    idle();

    let r = call(&app, "POST", &retry, None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    no_path(&r.text());
    assert_eq!(keys(&r.json()), ["checks", "ran"]);
    // Offline, the one check already known to be incomplete.
    assert_eq!(r.json()["ran"], json!(["tags-out-of-sync"]));
}
