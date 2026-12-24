//! Writes a scratch config folder and invented albums with a recorded lookup of
//! every outcome, for checking spec 015 in the real app, where an offline run
//! cannot complete a lookup (`specs/015-research-all-unresolved/quickstart.md`).
//! Not a test of anything: run it by name with `--ignored`.

mod common;
#[path = "../../musaic-services/tests/common/editions.rs"]
mod fixture;
#[path = "../../musaic-services/tests/common/mod.rs"]
mod svc;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use axum::Router;
use common::{Sandbox, call};
use fixture::{NIGHT_DIR, TIDES_DIR, night_drive, tides, write_tides_cover};
use musaic_api::{AppState, Network, router};
use musaic_db::local_attempts::{self, Attempt, Outcome};
use musaic_scan::py_resolve;
use serde_json::{Value, json};

/// Only a scratch place: under the system temp dir, or in a directory named
/// `work`.
fn scratch_dir() -> PathBuf {
    let dir = PathBuf::from(
        std::env::var_os("MUSAIC_FIXTURE_DIR").expect("set MUSAIC_FIXTURE_DIR to a scratch dir"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let temp = std::env::temp_dir().canonicalize().unwrap();
    assert!(
        dir.starts_with(&temp) || dir.components().any(|c| c.as_os_str() == "work"),
        "{} is neither under the temp dir nor in a directory named work",
        dir.display()
    );
    dir
}

fn id_of(dir: &Path) -> String {
    musaic_core::album_id(&py_resolve(dir).to_string_lossy())
}

/// An invented album of two tracks, `disc` of it when the set has several.
fn invented(artist: &str, album: &str) -> Value {
    let files: Vec<Value> = ["One", "Two"]
        .iter()
        .enumerate()
        .map(|(i, title)| {
            json!({
                "name": format!("{:02} - {title}.flac", i + 1),
                "seconds": 20 + i,
                "tags": [
                    ["title", title], ["artist", artist], ["albumartist", artist],
                    ["album", album], ["date", "2001"], ["genre", "Jazz"],
                    ["tracknumber", (i + 1).to_string()],
                ],
            })
        })
        .collect();
    json!({"dir": format!("{artist} - {album} [FLAC]"), "files": files})
}

async fn ok(app: &Router, method: &str, path: &str, body: Option<Value>) -> Value {
    let r = call(app, method, path, body.as_ref()).await;
    assert_eq!(r.status, 200, "{method} {path}: {}", r.text());
    r.json()
}

fn looked_up(st: &AppState, album: &str, outcome: Outcome, cover: bool) {
    let c = musaic_db::open_connection(st.db_path()).unwrap();
    let digest = musaic_services::attempt::attempt_digest(&c, album)
        .unwrap()
        .unwrap();
    local_attempts::record(
        &c,
        &Attempt {
            album_id: album.into(),
            inputs_digest: digest,
            outcome,
            reason: (outcome == Outcome::Failed).then_some(local_attempts::FailReason::Offline),
            cover_found: (outcome != Outcome::Failed).then_some(cover),
            unmatched_tracks: (outcome != Outcome::Failed).then_some(0),
            at: 4_000_000_000_000,
        },
    )
    .unwrap();
}

/// Wait until the checks the scan started have stopped writing.
fn settle(st: &AppState) {
    let deadline = Instant::now() + Duration::from_secs(120);
    let read = || common::tables(st.db_path());
    let mut last = read();
    let mut quiet = 0;
    while quiet < 20 {
        assert!(Instant::now() < deadline, "the library did not settle");
        std::thread::sleep(Duration::from_millis(100));
        let now = read();
        quiet = if now == last && st.gate().snapshot() == (0, false) {
            quiet + 1
        } else {
            0
        };
        last = now;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "writes a fixture for the real app; see the spec's quickstart"]
async fn write_the_fixture() {
    let dir = scratch_dir();
    let config = dir.join("config");
    let library = dir.join("library");
    assert!(
        !config.exists() && !library.exists(),
        "use an empty scratch dir"
    );
    std::fs::create_dir_all(&config).unwrap();
    std::fs::create_dir_all(&library).unwrap();
    let library = py_resolve(&library);
    svc::build_album(&library, &night_drive());
    svc::build_album(&library, &tides());
    write_tides_cover(&library);
    // Each invented album shows one thing the preview says.
    let names = [
        "Unknown One",
        "Unknown Two",
        "Unknown Three",
        "No Cover",
        "Cover Found",
        "Offline",
        "Never Looked Up",
        "Gone",
        "Ignored",
    ];
    for name in names {
        svc::build_album(&library, &invented("The Fixtures", name));
    }
    let id = |name: &str| id_of(&library.join(format!("The Fixtures - {name} [FLAC]")));

    let st = AppState::builder(&config)
        .network(Network::Offline)
        .fingerprinting(common::no_key_fingerprinting())
        .auto_snapshot(false)
        .check_sweep(false)
        .build()
        .unwrap();
    let app = router(st.clone());
    ok(
        &app,
        "POST",
        "/api/config",
        Some(json!({"library_dir": Sandbox::s(&library)})),
    )
    .await;
    assert_eq!(common::scan(&app).await.status, 200);
    settle(&st);

    let night = id_of(&library.join(NIGHT_DIR));
    let tides_id = id_of(&library.join(TIDES_DIR));
    // Matched albums, one of them without a cover to be found.
    {
        let conn = musaic_db::open_connection(st.db_path()).unwrap();
        for (i, album) in [&tides_id, &id("No Cover"), &id("Cover Found")]
            .into_iter()
            .enumerate()
        {
            conn.execute(
                "UPDATE albums SET mb_release_group_mbid = ?1, mb_release_mbid = ?2 WHERE id = ?3",
                rusqlite::params![format!("group-{i}"), format!("release-{i}"), album],
            )
            .unwrap();
        }
    }
    looked_up(&st, &night, Outcome::Ambiguous, false);
    for name in ["Unknown One", "Unknown Two", "Unknown Three"] {
        looked_up(&st, &id(name), Outcome::NoMatch, false);
    }
    looked_up(&st, &tides_id, Outcome::Matched, true);
    looked_up(&st, &id("No Cover"), Outcome::Matched, false);
    looked_up(&st, &id("Cover Found"), Outcome::Matched, true);
    looked_up(&st, &id("Offline"), Outcome::Failed, false);
    looked_up(&st, &id("Gone"), Outcome::NoMatch, false);
    // Its folder goes, so the app's next scan agrees that it is Missing.
    std::fs::remove_dir_all(library.join("The Fixtures - Gone [FLAC]")).unwrap();
    looked_up(&st, &id("Ignored"), Outcome::NoMatch, false);
    {
        let conn = musaic_db::open_connection(st.db_path()).unwrap();
        conn.execute(
            "UPDATE albums SET missing_since = '2026-01-01T00:00:00Z' WHERE id = ?1",
            [id("Gone")],
        )
        .unwrap();
    }
    {
        let conn = musaic_db::open_connection(st.db_path()).unwrap();
        let ignored = conn
            .execute(
                "UPDATE check_findings SET ignored_at = '2026-01-01T00:00:00Z' \
                 WHERE album_id = ?1 AND check_id = 'unidentified-album'",
                [id("Ignored")],
            )
            .unwrap();
        assert_eq!(ignored, 1);
    }
    // A waiting request and a failed one, made as the album panel makes them.
    for (name, state) in [("Unknown Two", "queued"), ("Unknown Three", "failed")] {
        ok(
            &app,
            "POST",
            "/api/ai/jobs",
            Some(json!({"album_id": id(name), "job_type": "metadata", "hint": ""})),
        )
        .await;
        let conn = musaic_db::open_connection(st.db_path()).unwrap();
        conn.execute(
            "UPDATE delegated_work SET state = ?1 WHERE album_id = ?2",
            rusqlite::params![state, id(name)],
        )
        .unwrap();
    }
    settle(&st);

    println!("config:  {}", config.display());
    println!("library: {}", library.display());
}
