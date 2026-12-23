//! Invented rows for the prototype's tests.
#![allow(dead_code)]

use musaic_core::Album;
use musaic_db_proto::{Db, NewRequest, Options, ScannedAlbum};
use serde_json::{Value, json};

pub const LIBRARY: &str = "/invented";
pub const NOW: i64 = 1_800_000_000_000;

pub fn album(i: usize) -> Album {
    Album {
        id: format!("{i:016x}"),
        path: format!("{LIBRARY}/Album {i:04}"),
        dir_name: format!("Album {i:04}"),
        title: Some(format!("Album {i:04}")),
        artist: Some("Artist".into()),
        album_artist: None,
        year: None,
        genre: None,
        track_count: 1,
        total_seconds: 100.5,
        has_embedded_cover: false,
        cover_file: None,
        sample_track: String::new(),
        dir_mtime: 1.5,
        dir_artist: None,
        dir_album: None,
        is_compilation: false,
        disc_number: None,
        disc_total: None,
        sample_rate: Some(44100),
        bits_per_sample: Some(16),
        channels: Some(2),
        track_numbers: vec![Some(1)],
        album_artist_sort: None,
        artist_sort: None,
        album_sort: None,
        track_artists: Vec::new(),
        track_discs: None,
        tag_disc_total: None,
    }
}

pub fn scanned(range: std::ops::Range<usize>) -> Vec<ScannedAlbum> {
    range
        .map(|i| ScannedAlbum::new(LIBRARY, &album(i)))
        .collect()
}

/// The rows a catalog cannot do without.
pub fn seed(db: &Db) {
    let rows = |table: &str, row: Value| db.import(table, vec![row]).unwrap();
    rows("schema_version", json!({ "version": 24 }));
    db.set_epoch("epoch-1").unwrap();
    rows(
        "delegation_event_state",
        json!({ "singleton": 1, "pruned_through": 0 }),
    );
    rows(
        "settings",
        json!({ "key": "acoustid_api_key", "value": "not-a-key" }),
    );
    rows("settings", json!({ "key": "other", "value": "kept" }));
}

pub fn request(i: usize) -> (String, String, String) {
    (format!("w-{i:03}"), format!("{i:016x}"), format!("d-{i}"))
}

pub fn enqueue(db: &Db, i: usize, now: i64) {
    let (id, album_id, digest) = request(i);
    db.enqueue(
        &NewRequest {
            id: &id,
            kind: "metadata.identify",
            album_id: &album_id,
            input_digest: &digest,
            max_attempts: 5,
        },
        now,
    )
    .unwrap();
}

/// A new catalog of `albums` albums, one finding and one queued request each.
pub fn catalog(path: &std::path::Path, albums: usize) -> Db {
    let db = Db::create(path, &Options::default()).unwrap();
    fill(&db, albums);
    db
}

pub fn fill(db: &Db, albums: usize) {
    seed(db);
    db.save_snapshot(LIBRARY, "t0", "t0", &scanned(0..albums))
        .unwrap();
    for i in 0..albums {
        let id = format!("{i:016x}");
        db.upsert_finding("check", Some(&id), "warn", "s", None, "t0")
            .unwrap();
        enqueue(db, i, NOW);
    }
}
