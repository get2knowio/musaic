//! Invented albums and their catalog entries, for the tests of the automation
//! rule (spec 020) in this crate and in `musaic-api`. Included with `#[path]`.
#![allow(dead_code)]

use std::path::Path;

use musaic_net::{MusicBrainzClient, ReplayTransport, Request, Response};
use serde_json::{Value, json};

#[path = "../../../musaic-services/tests/common/flac.rs"]
mod flac;

type Mb = MusicBrainzClient<ReplayTransport>;

pub const ARTIST: &str = "The Invented";
const TRACKS: [(&str, u64); 3] = [("Headlights", 31), ("Ring Road", 42), ("Overpass", 53)];

/// What the catalog holds about an album.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One release that fits, beside one that does not.
    Unique,
    /// Two releases that fit.
    Twins,
    /// One release whose last track has no duration.
    NoDurations,
    /// Only a release with a track fewer.
    NoFit,
}

pub fn dir(title: &str) -> String {
    format!("{ARTIST} - {title} [FLAC]")
}

fn number(title: &str) -> u64 {
    title
        .bytes()
        .fold(7u64, |n, b| n.wrapping_mul(131).wrapping_add(u64::from(b)))
        % 1_000_000_000_000
}

pub fn group_id(title: &str) -> String {
    format!("cccccccc-0000-4000-8000-{:012}", number(title))
}

pub fn release_id(title: &str, n: u8) -> String {
    format!("dddddddd-000{n}-4000-8000-{:012}", number(title))
}

fn release(title: &str, n: u8, tracks: usize, durations: bool) -> Value {
    let listed: Vec<Value> = TRACKS[..tracks]
        .iter()
        .enumerate()
        .map(|(i, (name, seconds))| {
            let known = durations || i + 1 < tracks;
            json!({
                "position": i + 1,
                "title": name,
                "length": known.then_some(seconds * 1000),
            })
        })
        .collect();
    json!({
        "id": release_id(title, n),
        "title": title,
        "date": "2001-05-04",
        "country": "GB",
        "label-info": [{"label": {"name": "Invented Records"}}],
        "artist-credit": [{"name": ARTIST}],
        "media": [{"format": "CD", "position": 1, "track-count": tracks, "tracks": listed}],
    })
}

fn ok(body: &Value) -> Response {
    Response {
        status: 200,
        headers: vec![("content-type".into(), "application/json".into())],
        body: serde_json::to_vec(body).unwrap(),
    }
}

/// The answers the rule's listing of `title` needs.
pub fn catalog(title: &str, kind: Kind) -> Vec<(Request, Response)> {
    let releases = match kind {
        Kind::Unique => vec![release(title, 1, 2, true), release(title, 2, 3, true)],
        Kind::Twins => vec![release(title, 1, 3, true), release(title, 2, 3, true)],
        Kind::NoDurations => vec![release(title, 2, 3, false)],
        Kind::NoFit => vec![release(title, 1, 2, true)],
    };
    let group = json!({
        "id": group_id(title),
        "title": title,
        "score": 100,
        "artist-credit": [{"name": ARTIST}],
    });
    vec![
        (
            Mb::listing_search_request(ARTIST, title),
            ok(&json!({"count": 1, "release-groups": [group]})),
        ),
        (
            Mb::editions_request(&group_id(title), 0),
            ok(&json!({"release-count": releases.len(), "releases": releases})),
        ),
    ]
}

/// Write the album's three tagged files under `lib`.
pub fn build(lib: &Path, title: &str) {
    let files: Vec<Value> = TRACKS
        .iter()
        .enumerate()
        .map(|(i, (name, seconds))| {
            json!({
                "name": format!("{:02} - {name}.flac", i + 1),
                "seconds": seconds,
                "padding": 1024,
                "tags": [
                    ["title", name], ["artist", ARTIST], ["albumartist", ARTIST],
                    ["album", title], ["tracknumber", (i + 1).to_string()],
                ],
            })
        })
        .collect();
    flac::build_album(lib, &json!({"dir": dir(title), "files": files}));
}

/// The URL of the rule's search for `title`.
pub fn search_url(title: &str) -> String {
    Mb::listing_search_request(ARTIST, title).url()
}
