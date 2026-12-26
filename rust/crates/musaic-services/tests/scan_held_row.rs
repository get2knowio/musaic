//! A scan leaves an album alone while something writes it (spec 014, N21).
//! The writer may finish, and refresh or remove the album's row, before the
//! scan saves: the scan does not put back what it read at its start.

mod common;
#[path = "common/editions.rs"]
mod fixture;

use std::sync::Arc;

use common::{build_album, connect, fresh_db, recording_bus};
use fixture::*;
use musaic_scan::TrackOrder;
use musaic_services::scan::{HeldAlbums, ScanDeps, ScanService, StartScan};

fn artist_after(meanwhile: &'static str) -> Option<(String, String)> {
    let tmp = tempfile::tempdir().unwrap();
    let lib = musaic_scan::py_resolve(tmp.path()).join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    build_album(&lib, &night_drive());
    build_album(&lib, &tides());
    let db = fresh_db(tmp.path());
    let lib_s = lib.to_string_lossy().into_owned();
    let mut conn = connect(&db);
    let album = musaic_scan::scan_album(&lib.join(NIGHT_DIR), TrackOrder::DiscTrack).unwrap();
    musaic_db::albums::upsert_album(&mut conn, &lib_s, "2030-01-01T00:00:00Z", &album).unwrap();

    let svc = ScanService::new();
    let held = album.id.clone();
    svc.set_held(Arc::new(move || {
        let mut h = HeldAlbums::default();
        h.ids.insert(held.clone());
        h
    }));
    let (bus, _) = recording_bus();
    let (open, writer) = (db.clone(), db.clone());
    let deps = ScanDeps {
        origin: Default::default(),
        open_db: Arc::new(move || Ok(connect(&open))),
        bus,
        clock: Arc::new(|| "2030-02-01T00:00:00Z".to_string()),
        track_order: TrackOrder::DiscTrack,
        after_scan: None,
        // Another album is being read: the writer ends now.
        on_album: Some(Arc::new(move |_, _| {
            connect(&writer).execute_batch(meanwhile).unwrap();
        })),
        on_worker_done: None,
        log: None,
    };
    let StartScan::Started(_, job) = svc.start_scan(&lib_s, true, deps) else {
        panic!("a scan runs already")
    };
    job.run();
    assert_eq!(svc.state().status.as_str(), "done");
    conn.query_row(
        "SELECT album_artist, ifnull(missing_since, '') FROM albums WHERE id = ?1",
        [&album.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .ok()
}

#[test]
fn a_row_refreshed_during_the_scan_stays_refreshed() {
    let of = format!("dir_name = '{NIGHT_DIR}'");
    let sql: &'static str =
        Box::leak(format!("UPDATE albums SET album_artist = 'saved' WHERE {of}").into_boxed_str());
    assert_eq!(artist_after(sql), Some(("saved".into(), String::new())));
}

#[test]
fn a_row_removed_during_the_scan_is_not_put_back() {
    let sql: &'static str =
        Box::leak(format!("DELETE FROM albums WHERE dir_name = '{NIGHT_DIR}'").into_boxed_str());
    assert_eq!(artist_after(sql), None);
}
