//! The background check sweep in the app (issue #187), on a copy of the
//! synthetic library, network offline: after a scan every registered check
//! has run on its own (including the ones that do not run during a scan)
//! and recorded its inputs for every Present album; a wake with nothing
//! changed runs nothing; a template change reruns only filename-mismatch;
//! offline, tags-out-of-sync (which needs MusicBrainz) is not swept;
//! `GET /api/checks/sweep` and the checks stream report progress; a
//! snapshot restore is not refused because of the sweep; shutdown stops it.
//! Throughout, no file of the library is written.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{Sandbox, call, no_key_fingerprinting};
use http_body_util::BodyExt;
use musaic_api::{AppState, Network, router};
use musaic_services::check_sweep::SweepStatus;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Every file under `dir`: relative path -> (size, mtime, SHA-256).
fn tree(dir: &Path) -> BTreeMap<PathBuf, (u64, std::time::SystemTime, Vec<u8>)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let m = e.metadata().unwrap();
            if m.is_dir() {
                stack.push(p);
            } else {
                let bytes = std::fs::read(&p).unwrap();
                out.insert(
                    p.strip_prefix(dir).unwrap().to_path_buf(),
                    (
                        m.len(),
                        m.modified().unwrap(),
                        Sha256::digest(&bytes).to_vec(),
                    ),
                );
            }
        }
    }
    out
}

fn state(sb: &Sandbox) -> AppState {
    AppState::builder(&sb.cfg)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .fingerprinting(no_key_fingerprinting())
        .frontend_dir(None)
        .auto_snapshot(false)
        .check_sweep(true)
        .sweep_settle(Duration::from_millis(50))
        .build()
        .unwrap()
}

async fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

/// Wait until the sweep has nothing planned or running for a while (and
/// the bus-driven reruns are done).
async fn quiet(st: &AppState) {
    let mut since = Instant::now();
    eventually("the sweep to go quiet", || {
        let busy = st.sweeper().is_busy() || st.sweep_should_wait();
        if busy {
            since = Instant::now();
        }
        since.elapsed() > Duration::from_millis(300)
    })
    .await;
    assert!(st.bus().wait_background_idle(Duration::from_secs(30)));
}

fn conn(st: &AppState) -> rusqlite::Connection {
    musaic_db::open_connection(st.db_path()).unwrap()
}

fn runs(st: &AppState) -> Vec<(i64, String, String, String)> {
    let c = conn(st);
    let mut s = c
        .prepare("SELECT id, check_id, scope, status FROM check_runs ORDER BY id")
        .unwrap();
    s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// check id -> albums with an inputs row ("" = the library row).
fn inputs(st: &AppState) -> BTreeMap<String, Vec<String>> {
    let c = conn(st);
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut s = c
        .prepare("SELECT check_id, album_id FROM check_inputs ORDER BY check_id, album_id")
        .unwrap();
    for row in s
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .unwrap()
    {
        let (c, a) = row.unwrap();
        out.entry(c).or_default().push(a);
    }
    out
}

fn present_albums(st: &AppState) -> Vec<String> {
    let c = conn(st);
    let mut s = c
        .prepare("SELECT id FROM albums WHERE missing_since IS NULL ORDER BY id")
        .unwrap();
    s.query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_check_runs_on_its_own_and_the_library_is_never_written() {
    let sb = Sandbox::new();
    let files_before = tree(&sb.lib);
    let st = state(&sb);
    let app = router(st.clone());

    // Nothing configured: the sweep is idle.
    let r = call(&app, "GET", "/api/checks/sweep", None).await;
    assert_eq!(r.status, 200);
    assert_eq!(
        r.json(),
        json!({"status": "idle", "total": 0, "completed": 0, "current_check": null,
               "started_at": null, "completed_at": null})
    );

    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&sb.lib)})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let r = common::scan(&app).await;
    assert_eq!(r.status, 200);
    quiet(&st).await;

    // Every registered check ran and recorded its inputs: per album for
    // the per-album checks, once for the library-wide ones.
    let albums = present_albums(&st);
    assert!(albums.len() >= 10, "{albums:?}");
    let got = inputs(&st);
    let library_wide = [
        "inconsistent-artist-sort",
        "multi-disc-layout",
        "no-cover-art",
        "unidentified-album",
    ];
    let per_album = ["duplicate-tracks", "filename-mismatch", "track-gaps"];
    for c in library_wide {
        assert_eq!(got.get(c), Some(&vec![String::new()]), "{c}");
    }
    for c in per_album {
        assert_eq!(got.get(c), Some(&albums), "{c}");
    }
    // Offline, the check that asks MusicBrainz about matched albums is swept
    // for the others: none of these is matched.
    assert_eq!(got.get("tags-out-of-sync"), Some(&albums));
    let all_runs = runs(&st);
    for c in library_wide.iter().chain(&per_album) {
        assert!(
            all_runs
                .iter()
                .any(|(_, id, _, status)| id == c && status == "completed"),
            "{c} never completed a run"
        );
    }
    let sweep = st.sweeper().state();
    assert_eq!(sweep.status, SweepStatus::Idle);
    assert!(sweep.completed_at.is_some());

    // Nothing changed: a wake runs nothing.
    let n = all_runs.len();
    st.sweeper().wake();
    quiet(&st).await;
    assert_eq!(runs(&st).len(), n, "a pass with nothing stale ran checks");

    // A template change: filename-mismatch reruns over every album,
    // multi-disc-layout (which lists the templates among its inputs) once
    // over the library, and nothing else does.
    let r = call(
        &app,
        "PATCH",
        "/api/settings",
        Some(&json!({"filename_template_single_artist": "{tracknumber:02} {title}"})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    quiet(&st).await;
    let new: Vec<_> = runs(&st).into_iter().skip(n).collect();
    assert!(!new.is_empty(), "no rerun after a template change");
    assert!(
        new.iter()
            .all(|(_, id, _, _)| id == "filename-mismatch" || id == "multi-disc-layout"),
        "{new:?}"
    );
    assert_eq!(
        new.iter()
            .filter(|(_, id, scope, _)| id == "multi-disc-layout" && scope == "all")
            .count(),
        1,
        "{new:?}"
    );
    let rerun: usize = new
        .iter()
        .filter(|(_, id, _, _)| id == "filename-mismatch")
        .map(|(_, _, scope, _)| {
            serde_json::from_str::<Vec<String>>(scope)
                .map(|v| v.len())
                .unwrap_or(0)
        })
        .sum();
    assert_eq!(rerun, albums.len());

    // The checks stream: the summary, then the sweep's state.
    let resp = tower::ServiceExt::oneshot(app.clone(), common::get("/api/checks/stream"))
        .await
        .unwrap();
    let mut body = resp.into_body();
    let mut text = String::new();
    // The sweep frame comes once the stream has the sweep's state, which it
    // reads from the database. Frames arriving are the progress: only a
    // stream that goes quiet for `STALL` (or ends) fails, not one that is
    // slow because the runner's disk is.
    const STALL: Duration = Duration::from_secs(30);
    // A backstop for a stream that keeps sending and never gets there.
    const CAP: Duration = Duration::from_secs(600);
    let begun = Instant::now();
    while !text.contains("event: sweep") {
        assert!(
            begun.elapsed() < CAP,
            "no sweep frame on the checks stream: {text}"
        );
        let next = tokio::time::timeout(STALL, body.frame())
            .await
            .unwrap_or_else(|_| panic!("the checks stream was silent for {STALL:?}: {text}"));
        let Some(Ok(f)) = next else {
            panic!("the checks stream ended without a sweep frame: {text}");
        };
        if let Ok(d) = f.into_data() {
            text.push_str(&String::from_utf8_lossy(&d));
        }
    }
    assert!(text.starts_with("event: state\n"), "{text}");
    let sweep_frame = text
        .split("\n\n")
        .find(|f| f.starts_with("event: sweep"))
        .unwrap();
    let data: Value =
        serde_json::from_str(sweep_frame.trim_start_matches("event: sweep\ndata: ")).unwrap();
    assert_eq!(data["status"], "idle");
    drop(body);

    // A restore is not refused because of the sweep, and the sweep goes on.
    let r = call(&app, "POST", "/api/db/snapshots", None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let name = r.json()["filename"].as_str().unwrap().to_string();
    st.sweeper().wake();
    let r = call(
        &app,
        "POST",
        &format!("/api/db/snapshots/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    quiet(&st).await;
    assert_eq!(st.sweeper().state().status, SweepStatus::Idle);

    // The quit prompt never names the sweep.
    assert_eq!(st.work_snapshot().quit_prompt(), None);

    // No library file was written, renamed, added or removed.
    assert_eq!(tree(&sb.lib), files_before, "the library changed");

    let report = tokio::task::spawn_blocking({
        let st = st.clone();
        move || st.shutdown()
    })
    .await
    .unwrap();
    assert!(report.sweep_stopped);
}

fn open_counts(st: &AppState) -> BTreeMap<String, i64> {
    let c = conn(st);
    let mut s = c
        .prepare(
            "SELECT check_id, count(*) FROM check_findings \
             WHERE resolved_at IS NULL AND ignored_at IS NULL GROUP BY check_id",
        )
        .unwrap();
    s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

async fn configure_and_scan(app: &axum::Router, sb: &Sandbox, st: &AppState) {
    let r = call(
        app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&sb.lib)})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let r = common::scan(app).await;
    assert_eq!(r.status, 200);
    quiet(st).await;
}

// An unmounted library never reads as a clean one: with the library folder
// gone, neither the sweep nor a user-started run closes a finding or
// records the albums as checked; the findings are there after the remount.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unmounted_library_closes_no_finding() {
    let sb = Sandbox::new();
    let st = state(&sb);
    let app = router(st.clone());
    configure_and_scan(&app, &sb, &st).await;
    // A template no album matches: every album has a filename finding.
    let r = call(
        &app,
        "PATCH",
        "/api/settings",
        Some(&json!({"filename_template_single_artist": "{tracknumber:02} ZZZ {title}"})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    quiet(&st).await;
    let mounted = open_counts(&st);
    let fm = mounted.get("filename-mismatch").copied().unwrap_or(0);
    assert!(fm > 0, "{mounted:?}");

    // Unmount; as on a first start after the upgrade, nothing recorded.
    let away = sb.lib.with_extension("unmounted");
    std::fs::rename(&sb.lib, &away).unwrap();
    conn(&st).execute("DELETE FROM check_inputs", []).unwrap();
    let n = runs(&st).len();
    st.sweeper().wake();
    quiet(&st).await;
    assert_eq!(runs(&st).len(), n, "the sweep ran on an absent library");
    assert_eq!(open_counts(&st), mounted);
    // A user-started run: the albums it cannot read keep their findings
    // and are not recorded as checked.
    let r = call(
        &app,
        "POST",
        "/api/checks/filename-mismatch/run",
        Some(&json!({"scope": "all"})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["status"], "completed");
    assert_eq!(open_counts(&st), mounted);
    let recorded: i64 = conn(&st)
        .query_row(
            "SELECT count(*) FROM check_inputs WHERE check_id = 'filename-mismatch'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(recorded, 0);

    // Remount: the sweep checks again and the findings are still open.
    std::fs::rename(&away, &sb.lib).unwrap();
    st.sweeper().wake();
    quiet(&st).await;
    assert_eq!(
        open_counts(&st)
            .get("filename-mismatch")
            .copied()
            .unwrap_or(0),
        fm
    );
    let _ = tokio::task::spawn_blocking({
        let st = st.clone();
        move || st.shutdown()
    })
    .await;
}

// Offline, a MusicBrainz-derived finding is never closed: the sweep does
// not run tags-out-of-sync, and a user-started run leaves the album whose
// lookup failed alone (finding open, not recorded as checked).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_closes_no_musicbrainz_finding() {
    let sb = Sandbox::new();
    let st = state(&sb);
    let app = router(st.clone());
    configure_and_scan(&app, &sb, &st).await;
    let album = present_albums(&st)[0].clone();
    {
        let c = conn(&st);
        c.execute(
            "UPDATE albums SET mb_release_group_mbid = '11111111-2222-3333-4444-555555555555', \
             mb_match_score = 95, mb_last_checked_at = '2026-11-01T00:00:00Z' WHERE id = ?1",
            [&album],
        )
        .unwrap();
        c.execute(
            "INSERT INTO check_findings (check_id, album_id, severity, summary, detail_json, \
             first_seen_at, last_seen_at) VALUES ('tags-out-of-sync', ?1, 'info', \
             'OFFLINE: 1 canonical drift', '{}', 'x', 'x')",
            [&album],
        )
        .unwrap();
    }
    let resolved = |st: &AppState| -> Option<String> {
        conn(st)
            .query_row(
                "SELECT resolved_at FROM check_findings WHERE summary LIKE 'OFFLINE:%'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    st.sweeper().wake();
    quiet(&st).await;
    assert_eq!(resolved(&st), None);
    let r = call(
        &app,
        "POST",
        "/api/checks/tags-out-of-sync/run",
        Some(&json!({"scope": "albums", "album_ids": [album]})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(resolved(&st), None, "an offline run closed the finding");
    let row: i64 = conn(&st)
        .query_row(
            "SELECT count(*) FROM check_inputs WHERE check_id = 'tags-out-of-sync' AND album_id = ?1",
            [&album],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(row, 0, "an offline run recorded the album as checked");
    let _ = tokio::task::spawn_blocking({
        let st = st.clone();
        move || st.shutdown()
    })
    .await;
}
