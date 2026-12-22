//! `GET /api/albums/{id}/resolution` says when the catalog was not reached:
//! `"incomplete": true`, and only then (spec 009); and when matching by audio
//! did not finish: `"audio_incomplete": true`. The transport is an in-process
//! stub; nothing touches the network.

mod common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use common::{Sandbox, call};
use musaic_api::{AppState, Network, router};
use musaic_net::{Request, Response, Transport, TransportError};
use serde_json::{Value, json};

const RG: &str = "11111111-2222-3333-4444-555555555555";

#[derive(Clone, Copy, Default)]
enum Catalog {
    #[default]
    Down,
    FindsNothing,
    HasTheAlbum,
}

#[derive(Clone, Copy, Default)]
enum Audio {
    #[default]
    FindsNothing,
    Down,
    RefusesTheKey,
}

#[derive(Default)]
struct Stub {
    catalog: Mutex<Catalog>,
    audio: Mutex<Audio>,
    /// The album's duration and track count, so the found release agrees.
    millis: AtomicU64,
    tracks: AtomicU64,
}

impl Transport for Stub {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        if request.host().ends_with("acoustid.org") {
            let (status, body) = match *self.audio.lock().unwrap() {
                Audio::FindsNothing => (200, json!({"status": "ok", "results": []})),
                Audio::Down => (503, Value::Null),
                Audio::RefusesTheKey => (
                    200,
                    json!({"status": "error", "error": {"code": 4, "message": "invalid API key"}}),
                ),
            };
            return Ok(Response {
                status,
                headers: vec![("content-type".into(), "application/json".into())],
                body: serde_json::to_vec(&body).unwrap(),
            });
        }
        let catalog = *self.catalog.lock().unwrap();
        let tracks = self.tracks.load(Ordering::SeqCst);
        let each = self.millis.load(Ordering::SeqCst) / tracks.max(1);
        let search = request.query.iter().any(|(k, _)| k == "query");
        let body: Value = match catalog {
            Catalog::Down => {
                return Ok(Response {
                    status: 503,
                    headers: Vec::new(),
                    body: Vec::new(),
                });
            }
            Catalog::FindsNothing => json!({"count": 0, "release-groups": [], "releases": []}),
            Catalog::HasTheAlbum if search => json!({"release-groups": [
                {"id": RG, "title": "First Light", "score": 100}
            ]}),
            Catalog::HasTheAlbum if request.path.ends_with("/release") => json!({"releases": [{
                "id": "66666666-7777-8888-9999-000000000000",
                "title": "First Light",
                "media": [{
                    "track-count": tracks,
                    "tracks": (0..tracks).map(|i| json!({
                        "position": i + 1,
                        "number": (i + 1).to_string(),
                        "title": format!("Track {}", i + 1),
                        "length": each,
                    })).collect::<Vec<_>>(),
                }],
            }]}),
            Catalog::HasTheAlbum => json!({"id": RG, "title": "First Light"}),
        };
        Ok(Response {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: serde_json::to_vec(&body).unwrap(),
        })
    }
}

async fn resolution(app: &axum::Router, id: &str) -> Value {
    let r = call(app, "GET", &format!("/api/albums/{id}/resolution"), None).await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_lookup_says_when_the_catalog_was_not_reached() {
    let sb = Sandbox::new();
    let stub = Arc::new(Stub::default());
    let st = AppState::builder(&sb.cfg)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Live(stub.clone()))
        .fingerprinting(common::no_key_fingerprinting())
        .subscribers(false)
        .auto_snapshot(false)
        .build()
        .unwrap();
    let app = router(st);
    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&sb.lib)})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(
        call(&app, "GET", "/api/scan/stream", None).await.status,
        200
    );
    let albums = call(&app, "GET", "/api/albums", None).await.json();
    let album = albums["albums"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["dir_name"] == "Aurora Fields - First Light [FLAC]")
        .expect("the album is scanned");
    let id = album["id"].as_str().unwrap().to_owned();
    stub.tracks
        .store(album["track_count"].as_u64().unwrap(), Ordering::SeqCst);
    stub.millis.store(
        (album["total_seconds"].as_f64().unwrap() * 1000.0) as u64,
        Ordering::SeqCst,
    );

    let down = resolution(&app, &id).await;
    assert_eq!(down["incomplete"], json!(true), "{down:#}");
    assert_eq!(down["anchor"], Value::Null);

    *stub.catalog.lock().unwrap() = Catalog::FindsNothing;
    let nothing = resolution(&app, &id).await;
    assert!(nothing.get("incomplete").is_none(), "{nothing:#}");
    assert_eq!(nothing["anchor"], Value::Null);

    // The "nothing found" answer is memoized; a forced lookup asks again.
    *stub.catalog.lock().unwrap() = Catalog::HasTheAlbum;
    let r = call(
        &app,
        "GET",
        &format!("/api/albums/{id}/resolution?force=true"),
        None,
    )
    .await;
    let found = r.json();
    assert!(found.get("incomplete").is_none(), "{found:#}");
    assert_eq!(found["anchor"]["value"], RG, "{found:#}");
    let after = call(&app, "GET", &format!("/api/albums/{id}"), None)
        .await
        .json();
    assert_eq!(after["mb_release_group_mbid"], RG, "the match is stored");
}

struct Fixed;

impl musaic_services::fingerprint::Fingerprinter for Fixed {
    fn fingerprint(&self, _path: &std::path::Path) -> Result<(String, u64), String> {
        Ok(("AQAAstub".into(), 180))
    }
    fn implementation(&self) -> &str {
        musaic_db::FINGERPRINT_IMPL_RUST
    }
}

/// AcoustID down, or refusing the key, says nothing about the album: the
/// answer must not read as "no match by audio". It says so apart from
/// `incomplete`, since MusicBrainz did answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_lookup_says_when_matching_by_audio_did_not_finish() {
    let sb = Sandbox::new();
    let stub = Arc::new(Stub::default());
    *stub.catalog.lock().unwrap() = Catalog::FindsNothing;
    let secrets = Arc::new(musaic_secrets::MemoryStore::new());
    musaic_secrets::set_secret(secrets.as_ref(), "acoustid_api_key", "stub-key").unwrap();
    let st = AppState::builder(&sb.cfg)
        .secrets(secrets)
        .network(Network::Live(stub.clone()))
        .fingerprinting(musaic_api::Fingerprinting::Local(Arc::new(Fixed)))
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false)
        .build()
        .unwrap();
    let app = router(st);
    let r = call(
        &app,
        "POST",
        "/api/config",
        Some(&json!({"library_dir": Sandbox::s(&sb.lib)})),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(
        call(&app, "GET", "/api/scan/stream", None).await.status,
        200
    );
    let albums = call(&app, "GET", "/api/albums", None).await.json();
    let id = albums["albums"][0]["id"].as_str().unwrap().to_owned();
    let by_audio = async || {
        let path = format!("/api/albums/{id}/resolution?force=true");
        let r = call(&app, "GET", &path, None).await;
        assert_eq!(r.status, 200, "{}", r.text());
        let body = r.json();
        assert_eq!(body["anchor"], Value::Null, "{body:#}");
        assert!(body.get("incomplete").is_none(), "{body:#}");
        body
    };

    for audio in [Audio::Down, Audio::RefusesTheKey] {
        *stub.audio.lock().unwrap() = audio;
        let body = by_audio().await;
        assert_eq!(body["audio_incomplete"], json!(true), "{body:#}");
    }
    *stub.audio.lock().unwrap() = Audio::FindsNothing;
    let body = by_audio().await;
    assert!(body.get("audio_incomplete").is_none(), "{body:#}");
}
