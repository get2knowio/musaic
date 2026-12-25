//! Writes the acceptance albums of spec 016 and their catalog answers to disk,
//! for checking a reviewed batch in the real app on replayed traffic. Not a
//! test of anything: run it by name with `--ignored`.
//!
//! 1. `write_the_fixture` writes `library/` and `replay/`.
//! 2. Start the server with `--network replay`, set the library, scan, stop it.
//! 3. `store_the_matches` gives the scanned albums their stored matches.

#[path = "../../musaic-services/tests/common/batch.rs"]
mod fixture;
#[path = "../../musaic-services/tests/common/flac.rs"]
#[allow(clippy::duplicate_mod)]
mod flac;

use std::path::PathBuf;

use base64::Engine;
use fixture::*;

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

#[test]
#[ignore = "writes a fixture for the real app; see the spec's quickstart"]
fn write_the_fixture() {
    let dir = scratch_dir();
    let library = dir.join("library");
    let replay = dir.join("replay");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::create_dir_all(&replay).unwrap();
    build_library(&library);
    for (key, response) in stub().records() {
        let headers: serde_json::Map<String, serde_json::Value> = response
            .headers
            .iter()
            .map(|(k, v)| (k.clone(), v.clone().into()))
            .collect();
        let record = serde_json::json!({
            "status": response.status,
            "headers": headers,
            "content_b64": base64::engine::general_purpose::STANDARD.encode(&response.body),
        });
        std::fs::write(
            replay.join(format!("{key}.json")),
            serde_json::to_vec_pretty(&record).unwrap(),
        )
        .unwrap();
    }
    println!("library: {}", library.display());
    println!("replay:  {}", replay.display());
}

#[test]
#[ignore = "writes a fixture for the real app; see the spec's quickstart"]
fn store_the_matches() {
    let dir = scratch_dir();
    let conn = musaic_db::open_connection(dir.join("config/library.db")).unwrap();
    store_matches(&conn, &dir.join("library"));
}

/// `count` one-track albums in `large/`, for timing a big batch.
#[test]
#[ignore = "writes a fixture for the real app; see the spec's quickstart"]
fn write_the_large_library() {
    let lib = scratch_dir().join("large");
    std::fs::create_dir_all(&lib).unwrap();
    for i in 0..large_count() {
        flac::build_album(
            &lib,
            &serde_json::json!({
                "dir": large_dir(i),
                "files": [{"name": "01 - One.flac", "seconds": 1, "padding": 64, "tags": [
                    ["title", "One"], ["artist", format!("Artist {:03}", i / 25)],
                    ["albumartist", format!("Artist {:03}", i / 25)],
                    ["albumartistsort", format!("Artist {:03}", i / 25)],
                    ["artistsort", format!("Artist {:03}", i / 25)],
                    ["albumsort", format!("Album {i:05}")], ["album", format!("Album {i:05}")],
                    ["genre", "Ambient"], ["date", "2001"], ["tracknumber", "1"]]}],
            }),
        );
    }
}

/// A lookup's match for every album of the large library, but the last
/// `MUSAIC_FIXTURE_HELD_BACK` of them.
#[test]
#[ignore = "writes a fixture for the real app; see the spec's quickstart"]
fn store_the_large_matches() {
    let dir = scratch_dir();
    let conn = musaic_db::open_connection(dir.join("config/library.db")).unwrap();
    let held: usize = std::env::var("MUSAIC_FIXTURE_HELD_BACK")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let tx = conn.unchecked_transaction().unwrap();
    for i in 0..large_count() - held {
        let path = dir.join("large").join(large_dir(i));
        tx.execute(
            "UPDATE albums SET mb_release_group_mbid = ?1, mb_release_mbid = ?2, \
             mb_match_score = 95, mb_last_checked_at = '2030-01-01T00:00:00Z' \
             WHERE id = ?3 AND mb_release_mbid IS NULL",
            (
                format!("c1000000-0000-4000-8000-{i:012}"),
                format!("d1000000-0000-4000-8000-{i:012}"),
                musaic_core::album_id(&path.to_string_lossy()),
            ),
        )
        .unwrap();
    }
    tx.commit().unwrap();
}

fn large_count() -> usize {
    std::env::var("MUSAIC_FIXTURE_COUNT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10_000)
}

fn large_dir(i: usize) -> String {
    format!("Artist {:03} - Album {i:05} [FLAC]", i / 25)
}
