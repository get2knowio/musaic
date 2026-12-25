//! The acceptance albums of an approved batch (spec 016): five with a
//! decision to make and three clean ones, eight header-only FLACs each, with
//! the stored matches and the catalog's answers. Every name, id and image is
//! invented. Included with `#[path]` by the app's and the API's tests.
#![allow(dead_code, unused_imports)]

#[path = "editions.rs"]
mod catalog;
#[path = "flac.rs"]
#[allow(clippy::duplicate_mod)]
mod flac;

use std::path::{Path, PathBuf};

pub use catalog::{ART_BLUE, ART_GREEN, ART_ORANGE, Stub, image_response, json_response};
use catalog::{full_art_answers, preview_art_answers};
use musaic_net::MusicBrainzClient;
use musaic_net::ReplayTransport;
use rusqlite::{Connection, params};
use serde_json::{Value, json};

pub const NIGHT: &str = "Night Drive";
pub const SUNDAY: &str = "Sunday";
pub const TIDES: &str = "Tides";
pub const BURN: &str = "Burn Bright";
pub const HORIZON: &str = "Horizon";
pub const WEST: &str = "West";
pub const MIRROR: &str = "Mirror";
pub const MORNING: &str = "Morning";

pub const ALBUMS: [(&str, &str); 8] = [
    (NIGHT, "Glass Meridian"),
    (SUNDAY, "Ada Vale"),
    (TIDES, "Harbour Lights Trio"),
    (BURN, "Copper Field"),
    (HORIZON, "Lantern Row"),
    (WEST, "Mira Solen"),
    (MIRROR, "Quiet Engine"),
    (MORNING, "Ochre Sails"),
];

pub const TRACKS: usize = 8;

fn index(title: &str) -> usize {
    ALBUMS.iter().position(|(t, _)| *t == title).unwrap()
}

pub fn artist(title: &str) -> &'static str {
    ALBUMS[index(title)].1
}

pub fn dir_name(title: &str) -> String {
    format!("{} - {title} [FLAC]", artist(title))
}

pub fn group_id(title: &str) -> String {
    format!("c0000000-0000-4000-8000-{:012}", index(title) + 1)
}

pub fn release_id(title: &str) -> String {
    format!("d0000000-0000-4000-8000-{:012}", index(title) + 1)
}

/// The second release of Night Drive, alike in every compared attribute.
pub fn night_twin() -> String {
    format!("e0000000-0000-4000-8000-{:012}", 1)
}

pub fn track_title(i: usize) -> String {
    format!(
        "Part {}",
        [
            "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight"
        ][i]
    )
}

fn seconds(i: usize) -> u64 {
    30 + i as u64
}

/// A file's name: as the template gives it, but for the two albums whose
/// names are wrong.
pub fn file_name(title: &str, i: usize) -> String {
    let t = track_title(i);
    match title {
        NIGHT | BURN => format!("track {}.flac", i + 1),
        _ => format!("{:02} - {t}.flac", i + 1),
    }
}

fn recipe(title: &str) -> Value {
    let files: Vec<Value> = (0..TRACKS)
        .map(|i| {
            // Night Drive's numbers disagree with its titles.
            let number = match (title, i) {
                (NIGHT, 0) => 2,
                (NIGHT, 1) => 1,
                _ => i + 1,
            };
            let number = number.to_string();
            let name = track_title(i);
            let mut tags = vec![
                json!(["title", name]),
                json!(["artist", artist(title)]),
                json!(["albumartist", artist(title)]),
                json!(["albumartistsort", artist(title)]),
                json!(["artistsort", artist(title)]),
                json!(["albumsort", title]),
                json!(["album", title]),
                json!(["genre", "Ambient"]),
                json!(["tracknumber", number]),
            ];
            if title != SUNDAY {
                tags.push(json!(["date", "2001"]));
            }
            json!({"name": file_name(title, i), "seconds": seconds(i), "padding": 1024, "tags": tags})
        })
        .collect();
    json!({"dir": dir_name(title), "files": files})
}

/// Put a front picture into a header-only FLAC.
pub fn add_picture(path: &Path, image: &[u8]) {
    let bytes = std::fs::read(path).unwrap();
    let mut at = 4;
    let last = loop {
        let len = u32::from_be_bytes([0, bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        if bytes[at] & 0x80 != 0 {
            break (at, at + 4 + len);
        }
        at += 4 + len;
    };
    let mime = b"image/jpeg";
    let mut block = Vec::new();
    block.extend_from_slice(&3u32.to_be_bytes());
    block.extend_from_slice(&(mime.len() as u32).to_be_bytes());
    block.extend_from_slice(mime);
    for n in [0u32, 1, 1, 24, 0, image.len() as u32] {
        block.extend_from_slice(&n.to_be_bytes());
    }
    block.extend_from_slice(image);
    let mut out = bytes[..last.1].to_vec();
    out[last.0] &= 0x7f;
    out.push(0x86);
    out.extend_from_slice(&(block.len() as u32).to_be_bytes()[1..]);
    out.extend_from_slice(&block);
    out.extend_from_slice(&bytes[last.1..]);
    std::fs::write(path, out).unwrap();
}

/// Write the eight albums under `lib`. Night Drive has artwork of its own,
/// Sunday and Tides have none, and the rest have a cover file.
pub fn build_library(lib: &Path) {
    for (title, _) in ALBUMS {
        flac::build_album(lib, &recipe(title));
    }
    for title in [BURN, HORIZON, WEST, MIRROR, MORNING] {
        std::fs::write(album_dir(lib, title).join("cover.jpg"), ART_BLUE).unwrap();
    }
    let night = lib.join(dir_name(NIGHT));
    for i in 0..TRACKS {
        add_picture(&night.join(file_name(NIGHT, i)), ART_BLUE);
    }
}

pub fn album_dir(lib: &Path, title: &str) -> PathBuf {
    lib.join(dir_name(title))
}

/// The stored matches of the scanned albums: a lookup's for Night Drive,
/// Tides, Burn Bright and Horizon, the collector's own for Sunday. The clean
/// three were looked for and not found.
pub fn store_matches(conn: &Connection, lib: &Path) {
    let now = "2030-01-01T00:00:00Z";
    for (title, _) in ALBUMS {
        let id = musaic_core::album_id(&album_dir(lib, title).to_string_lossy());
        let (score, chosen) = match title {
            NIGHT => (95, false),
            TIDES => (92, false),
            BURN => (90, false),
            HORIZON => (88, false),
            SUNDAY => (90, true),
            _ => {
                conn.execute(
                    "UPDATE albums SET mb_last_checked_at = ?1 WHERE id = ?2",
                    params![now, id],
                )
                .unwrap();
                continue;
            }
        };
        let changed = conn
            .execute(
                "UPDATE albums SET mb_release_group_mbid = ?1, mb_release_mbid = ?2, \
                 mb_match_score = ?3, mb_last_checked_at = ?4, mb_anchor_chosen = ?5 \
                 WHERE id = ?6",
                params![group_id(title), release_id(title), score, now, chosen, id],
            )
            .unwrap();
        assert_eq!(changed, 1, "{title} is in the catalog");
    }
}

fn release(id: &str, title: &str) -> Value {
    let tracks: Vec<Value> = (0..TRACKS)
        .map(|i| {
            json!({"position": i + 1, "number": (i + 1).to_string(), "title": track_title(i),
                   "length": seconds(i) * 1000})
        })
        .collect();
    json!({
        "id": id, "title": title, "date": "2001-05-04", "country": "GB", "barcode": "",
        "label-info": [{"catalog-number": "INV-16", "label": {"name": "Invented Records"}}],
        "artist-credit": [{"name": artist(title), "artist": {"sort-name": artist(title)}}],
        "media": [{"format": "CD", "position": 1, "track-count": TRACKS, "tracks": tracks}],
    })
}

/// The answers a lookup and a save need for the albums whose editions are
/// looked up: Night Drive (two alike), Sunday and Tides.
pub fn stub() -> Stub {
    type Mb = MusicBrainzClient<ReplayTransport>;
    let stub = Stub::new();
    for title in [NIGHT, SUNDAY, TIDES] {
        let group = json!({
            "id": group_id(title), "title": title, "score": 100,
            "first-release-date": "2001-05-04",
            "artist-credit": [{"name": artist(title), "artist": {"sort-name": artist(title)}}],
        });
        let mut releases = vec![release(&release_id(title), title)];
        if title == NIGHT {
            releases.push(release(&night_twin(), title));
        }
        stub.answer(
            &Mb::release_group_request(&group_id(title)),
            json_response(&group),
        );
        stub.answer(
            &Mb::editions_request(&group_id(title), 0),
            json_response(&json!({"release-count": releases.len(), "releases": releases})),
        );
        for r in &releases {
            let id = r["id"].as_str().unwrap();
            for (request, response) in preview_art_answers(id, ART_ORANGE)
                .into_iter()
                .chain(full_art_answers(id, ART_GREEN))
            {
                stub.answer(&request, response);
            }
        }
    }
    stub
}

/// Catalog rows with empty folders, `n` of them.
pub fn add_catalog_albums(conn: &Connection, lib: &Path, n: usize) -> Vec<String> {
    let lib_text = lib.to_string_lossy().into_owned();
    let mut ids = Vec::with_capacity(n);
    let tx = conn.unchecked_transaction().unwrap();
    for i in 0..n {
        let dir = lib.join(format!("catalog {i:05}"));
        std::fs::create_dir(&dir).unwrap();
        let id = musaic_core::album_id(&dir.to_string_lossy());
        tx.execute(
            "INSERT INTO albums (id, library_path, path, dir_name, title, artist, track_count, \
             mb_last_checked_at) VALUES (?1, ?2, ?3, ?4, ?5, 'Catalog', 8, '2030-01-01T00:00:00Z')",
            params![
                id,
                lib_text,
                dir.to_string_lossy(),
                format!("catalog {i:05}"),
                format!("Catalog {i:05}")
            ],
        )
        .unwrap();
        ids.push(id);
    }
    tx.commit().unwrap();
    ids
}
