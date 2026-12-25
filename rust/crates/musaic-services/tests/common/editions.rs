//! Two invented albums with editions (spec 013): the FLAC recipes
//! (`build_album` of `common/mod.rs` writes them), the catalog's answers and
//! art, and a counting stub [`Transport`] keyed by the requests' replay keys.
//! Included with `#[path]` by the app's and the API's tests, so it depends on
//! nothing but `musaic-net` and `serde_json`. Every name, id and image here
//! is invented.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use musaic_net::preview::preview_request;
use musaic_net::{
    MusicBrainzClient, ReplayTransport, Request, Response, Transport, TransportError,
};
use serde_json::{Value, json};

pub const ART_BLUE: &[u8] = include_bytes!("art_blue.jpg");
pub const ART_ORANGE: &[u8] = include_bytes!("art_orange.jpg");
pub const ART_GREEN: &[u8] = include_bytes!("art_green.jpg");

pub const NIGHT_DIR: &str = "The Invented - Night Drive [FLAC]";
pub const NIGHT_GROUP: &str = "aaaaaaaa-0000-4000-8000-000000000001";
pub const NIGHT_ORIGINAL: &str = "aaaaaaaa-0000-4000-8000-000000000008";
pub const NIGHT_REISSUE: &str = "aaaaaaaa-0000-4000-8000-000000000010";
pub const NIGHT_CATALOG: &str = "INV-010R";

pub const TIDES_DIR: &str = "Harbour Lights Trio - Tides [FLAC]";
pub const TIDES_GROUP: &str = "bbbbbbbb-0000-4000-8000-000000000001";
pub const TIDES_EDITION: &str = "bbbbbbbb-0000-4000-8000-000000000005";

pub const NIGHT_TITLES: [&str; 10] = [
    "Headlights",
    "Ring Road",
    "Sodium Lamps",
    "Overpass",
    "Service Station",
    "Wet Asphalt",
    "Last Exit",
    "Daybreak",
    "Slip Lane",
    "Tail Lights",
];
pub const NIGHT_SECONDS: [u64; 10] = [31, 42, 53, 64, 45, 56, 37, 48, 29, 40];
pub const TIDES_TITLES: [&str; 5] = ["Low Water", "Slack", "Flood", "Spring Tide", "Ebb"];
pub const TIDES_SECONDS: [u64; 5] = [30, 41, 52, 33, 44];

fn file(name: String, seconds: u64, tags: &[(&str, &str)]) -> Value {
    json!({
        "name": name,
        "seconds": seconds,
        "padding": 1024,
        "tags": tags.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
    })
}

/// Eight tracks: the album artist is written "Invented", one file has another
/// year, one has none, and one title differs in case.
pub fn night_drive() -> Value {
    let files: Vec<Value> = (0..8)
        .map(|i| {
            let number = (i + 1).to_string();
            let title = if i == 1 { "Ring road" } else { NIGHT_TITLES[i] };
            let mut tags = vec![
                ("title", title),
                ("artist", "The Invented"),
                ("albumartist", "Invented"),
                ("album", "Night Drive"),
                ("tracknumber", number.as_str()),
            ];
            match i {
                1 => tags.push(("date", "1999")),
                2 => {}
                _ => tags.push(("date", "2001")),
            }
            file(
                format!("{:02} - {}.flac", i + 1, NIGHT_TITLES[i]),
                NIGHT_SECONDS[i],
                &tags,
            )
        })
        .collect();
    json!({"dir": NIGHT_DIR, "files": files})
}

/// Five tracks tagged as the catalog has them, but for the year.
pub fn tides() -> Value {
    let files: Vec<Value> = (0..5)
        .map(|i| {
            let number = (i + 1).to_string();
            file(
                format!("{:02} - {}.flac", i + 1, TIDES_TITLES[i]),
                TIDES_SECONDS[i],
                &[
                    ("title", TIDES_TITLES[i]),
                    ("artist", "Harbour Lights Trio"),
                    ("albumartist", "Harbour Lights Trio"),
                    ("album", "Tides"),
                    ("date", "1987"),
                    ("tracknumber", number.as_str()),
                ],
            )
        })
        .collect();
    json!({"dir": TIDES_DIR, "files": files})
}

/// The cover Tides already has on disk: not the edition's.
pub fn write_tides_cover(library: &std::path::Path) {
    std::fs::write(library.join(TIDES_DIR).join("cover.jpg"), ART_GREEN).unwrap();
}

fn tracks(titles: &[&str], seconds: &[u64]) -> Vec<Value> {
    titles
        .iter()
        .zip(seconds)
        .enumerate()
        .map(|(i, (title, s))| {
            json!({
                "position": i + 1,
                "number": (i + 1).to_string(),
                "title": title,
                "length": s * 1000,
            })
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn release(
    id: &str,
    title: &str,
    artist: &str,
    date: &str,
    country: &str,
    catalog: &str,
    titles: &[&str],
    seconds: &[u64],
) -> Value {
    json!({
        "id": id,
        "title": title,
        "date": date,
        "country": country,
        "barcode": "",
        "label-info": [{"catalog-number": catalog, "label": {"name": "Invented Records"}}],
        "artist-credit": [{"name": artist, "artist": {"sort-name": artist}}],
        "media": [{"format": "CD", "position": 1, "track-count": titles.len(),
                   "tracks": tracks(titles, seconds)}],
    })
}

pub fn night_releases() -> Vec<Value> {
    vec![
        release(
            NIGHT_ORIGINAL,
            "Night Drive",
            "The Invented",
            "2001-05-04",
            "GB",
            "INV-001",
            &NIGHT_TITLES[..8],
            &NIGHT_SECONDS[..8],
        ),
        release(
            NIGHT_REISSUE,
            "Night Drive (Expanded)",
            "The Invented",
            "2011-09-30",
            "US",
            NIGHT_CATALOG,
            &NIGHT_TITLES,
            &NIGHT_SECONDS,
        ),
    ]
}

pub fn night_group() -> Value {
    json!({
        "id": NIGHT_GROUP,
        "title": "Night Drive",
        "score": 100,
        "first-release-date": "2001-05-04",
        "artist-credit": [{"name": "The Invented", "artist": {"sort-name": "Invented, The"}}],
    })
}

pub fn tides_releases() -> Vec<Value> {
    vec![release(
        TIDES_EDITION,
        "Tides",
        "Harbour Lights Trio",
        "1987-03-02",
        "NO",
        "HLT-5",
        &TIDES_TITLES,
        &TIDES_SECONDS,
    )]
}

pub fn tides_group() -> Value {
    json!({
        "id": TIDES_GROUP,
        "title": "Tides",
        "score": 100,
        "first-release-date": "1987-03-02",
        "artist-credit": [{"name": "Harbour Lights Trio",
                           "artist": {"sort-name": "Harbour Lights Trio"}}],
    })
}

pub fn json_response(v: &Value) -> Response {
    Response {
        status: 200,
        headers: vec![("content-type".into(), "application/json".into())],
        body: serde_json::to_vec(v).unwrap(),
    }
}

pub fn image_response(bytes: &[u8]) -> Response {
    Response {
        status: 200,
        headers: vec![("content-type".into(), "image/jpeg".into())],
        body: bytes.to_vec(),
    }
}

fn status(code: u16) -> Response {
    Response {
        status: code,
        headers: Vec::new(),
        body: Vec::new(),
    }
}

/// The release's front cover, as the lookup asks for it.
pub fn art_request(release: &str) -> Request {
    preview_request(&musaic_net::release_front_url(release)).unwrap()
}

/// The redirect the archive answers with, then the image at its end.
pub fn preview_art_answers(release: &str, bytes: &[u8]) -> Vec<(Request, Response)> {
    let end = format!("https://archive.example.org/art/{release}.jpg");
    vec![
        (
            art_request(release),
            Response {
                status: 307,
                headers: vec![("location".into(), end.clone())],
                body: Vec::new(),
            },
        ),
        (preview_request(&end).unwrap(), image_response(bytes)),
    ]
}

type Mb = MusicBrainzClient<ReplayTransport>;

fn group_answers(
    artist: &str,
    title: &str,
    group: &Value,
    releases: &[Value],
) -> Vec<(Request, Response)> {
    let id = group["id"].as_str().unwrap();
    vec![
        (
            Mb::search_request(artist, title),
            json_response(&json!({"release-groups": [group]})),
        ),
        (Mb::release_group_request(id), json_response(group)),
        (
            Mb::editions_request(id, 0),
            json_response(&json!({"release-count": releases.len(), "releases": releases})),
        ),
    ]
}

/// The full-size front of a release, as a save asks for it.
pub fn full_art_request(release: &str) -> Request {
    preview_request(&musaic_net::release_full_front_url(release)).unwrap()
}

/// The full-size image: the thumbnail's redirect shape, other bytes, so a
/// test can tell which was saved.
pub fn full_art_answers(release: &str, bytes: &[u8]) -> Vec<(Request, Response)> {
    let end = format!("https://archive.example.org/full/{release}.jpg");
    vec![
        (
            full_art_request(release),
            Response {
                status: 307,
                headers: vec![("location".into(), end.clone())],
                body: Vec::new(),
            },
        ),
        (preview_request(&end).unwrap(), image_response(bytes)),
    ]
}

/// Every answer the two albums need.
pub fn answers() -> Vec<(Request, Response)> {
    let mut out = group_answers(
        "The Invented",
        "Night Drive",
        &night_group(),
        &night_releases(),
    );
    out.extend(group_answers(
        "Harbour Lights Trio",
        "Tides",
        &tides_group(),
        &tides_releases(),
    ));
    out.extend(preview_art_answers(NIGHT_ORIGINAL, ART_BLUE));
    out.extend(preview_art_answers(NIGHT_REISSUE, ART_ORANGE));
    out.extend(preview_art_answers(TIDES_EDITION, ART_ORANGE));
    out.extend(full_art_answers(NIGHT_ORIGINAL, ART_GREEN));
    out.extend(full_art_answers(NIGHT_REISSUE, ART_GREEN));
    out.extend(full_art_answers(TIDES_EDITION, ART_GREEN));
    out
}

/// Counts what is sent and answers from a table; anything else is a 404.
#[derive(Default)]
pub struct Stub {
    answers: Mutex<HashMap<String, Response>>,
    sent: Mutex<Vec<String>>,
    offline: Mutex<bool>,
    /// Requests whose URL contains one of these answer 503.
    failing: Mutex<Vec<String>>,
    delay_ms: AtomicU64,
}

impl Stub {
    pub fn new() -> Stub {
        let stub = Stub::default();
        for (req, resp) in answers() {
            stub.answer(&req, resp);
        }
        stub
    }

    pub fn answer(&self, request: &Request, response: Response) {
        self.answers
            .lock()
            .unwrap()
            .insert(request.replay_key(), response);
    }

    /// Every answer with the key a replayed request is found by.
    pub fn records(&self) -> Vec<(String, Response)> {
        self.answers
            .lock()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Every URL asked for, in order.
    pub fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }

    pub fn count(&self, part: &str) -> usize {
        self.sent().iter().filter(|u| u.contains(part)).count()
    }

    pub fn set_offline(&self, offline: bool) {
        *self.offline.lock().unwrap() = offline;
    }

    pub fn fail(&self, url_part: &str) {
        self.failing.lock().unwrap().push(url_part.to_string());
    }

    pub fn recover(&self) {
        self.failing.lock().unwrap().clear();
    }

    pub fn slow(&self, delay: Duration) {
        self.delay_ms
            .store(delay.as_millis() as u64, Ordering::SeqCst);
    }
}

impl Transport for Stub {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        let url = request.url();
        self.sent.lock().unwrap().push(url.clone());
        std::thread::sleep(Duration::from_millis(self.delay_ms.load(Ordering::SeqCst)));
        if *self.offline.lock().unwrap() {
            return Err(TransportError::Dns {
                host: request.host().to_string(),
            });
        }
        if self.failing.lock().unwrap().iter().any(|p| url.contains(p)) {
            return Ok(status(503));
        }
        Ok(self
            .answers
            .lock()
            .unwrap()
            .get(&request.replay_key())
            .cloned()
            .unwrap_or_else(|| status(404)))
    }
}
