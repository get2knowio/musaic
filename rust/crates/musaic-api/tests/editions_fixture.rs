//! Writes the two invented albums and their catalog answers to disk, for
//! checking spec 013 in the real app on replayed traffic
//! (`specs/013-edition-compare-preview/quickstart.md`). Not a test of
//! anything: run it by name with `--ignored`.

#[path = "../../musaic-services/tests/common/editions.rs"]
mod fixture;
#[path = "../../musaic-services/tests/common/mod.rs"]
mod svc;

use std::path::PathBuf;

use base64::Engine;
use fixture::*;
use musaic_net::preview::preview_request;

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
    svc::build_album(&library, &night_drive());
    svc::build_album(&library, &tides());
    write_tides_cover(&library);
    let mut records = answers();
    // An address to try "Cover from a web address" with.
    records.push((
        preview_request("https://images.example.org/ok.jpg").unwrap(),
        image_response(ART_GREEN),
    ));
    for (request, response) in records {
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
            replay.join(format!("{}.json", request.replay_key())),
            serde_json::to_vec_pretty(&record).unwrap(),
        )
        .unwrap();
    }
    println!("library: {}", library.display());
    println!("replay:  {}", replay.display());
}
