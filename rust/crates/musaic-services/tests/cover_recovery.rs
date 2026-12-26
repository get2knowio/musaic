//! What is kept to restore from, and that it is kept before anything is
//! written (spec 021).

mod common;
#[path = "common/flac_audio.rs"]
mod invented;
#[path = "common/cover_world.rs"]
mod world;

use std::cell::RefCell;

use musaic_db::cover_runs::Reason;
use musaic_services::cover_record::{AlbumState, CoverStore, FileState, RecoveryError, RunRecord};
use musaic_services::cover_write::{Flow, Point, WriteOutcome};
use world::{World, name};

#[test]
fn every_lead_is_kept_synced_and_read_back_before_the_first_write() {
    let w = World::new();
    let seen = RefCell::new(Vec::new());
    let at = |point: Point| {
        if point == Point::BeforeStage(0) {
            for i in 0..3 {
                let kept = std::fs::read(w.lead_path(i)).unwrap();
                seen.borrow_mut().push(kept);
            }
            // Nothing is written yet.
            assert_eq!(w.files(), w.before);
            let record = w.stored();
            assert!(
                record.albums[0]
                    .files
                    .iter()
                    .all(|f| f.state == FileState::RecoveryKept)
            );
        }
        Flow::Continue
    };
    assert_eq!(w.write_at(&at), WriteOutcome::Written);
    let leads: Vec<Vec<u8>> = (1..=3)
        .map(|n| {
            let bytes = &w.before[&name(n)];
            bytes[..bytes.len() - invented::Flac::numbered(n).audio.len()].to_vec()
        })
        .collect();
    assert_eq!(*seen.borrow(), leads);
}

#[test]
fn a_failed_store_writes_nothing_to_the_album() {
    let w = World::new();
    // A file where the album's recovery folder would be.
    std::fs::create_dir_all(w.lead_path(0).parent().unwrap().parent().unwrap()).unwrap();
    std::fs::write(w.lead_path(0).parent().unwrap(), b"in the way").unwrap();
    assert_eq!(w.write(), WriteOutcome::NotWritten(Reason::Io));
    assert_eq!(w.files(), w.before);
    assert_eq!(w.stored().albums[0].state, AlbumState::NotWritten);
}

#[test]
fn exhausted_storage_during_the_store_writes_nothing() {
    let w = World::new();
    // The second lead cannot be written.
    std::fs::create_dir_all(w.lead_path(1)).unwrap();
    assert_eq!(w.write(), WriteOutcome::NotWritten(Reason::Io));
    assert_eq!(w.files(), w.before);
}

#[test]
fn a_lead_damaged_afterwards_is_found() {
    let w = World::new();
    assert_eq!(w.write(), WriteOutcome::Written);
    let record = w.stored();
    let file = &record.albums[0].files[1];
    std::fs::write(w.lead_path(1), b"damaged").unwrap();
    let got = w
        .store
        .lead(&record.run_id, 0, 1, file.lead_sha256.as_deref().unwrap());
    assert!(matches!(got, Err(RecoveryError::Damaged)), "{got:?}");
}

#[test]
fn a_record_that_cannot_be_read_is_kept_and_said() {
    let w = World::new();
    w.write();
    let dir = w.config.join("cover-runs");
    std::fs::write(dir.join("broken.json"), b"not json").unwrap();
    let store = CoverStore::open(&dir);
    assert_eq!(store.unreadable(), ["broken.json"]);
    assert_eq!(std::fs::read(dir.join("broken.json")).unwrap(), b"not json");
    assert_eq!(store.runs().len(), 1);
}

#[test]
fn file_names_from_a_record_must_be_bare_names() {
    let w = World::new();
    w.write();
    let good = w.stored();
    for bad in ["../x.flac", "a/b.flac", "a\\b.flac", "", ".."] {
        let mut record: RunRecord = good.clone();
        record.albums[0].files[0].name = bad.into();
        assert!(w.store.save(&record).is_err(), "{bad:?}");
    }
    // Written by another hand, such a record is not read.
    let path = w
        .config
        .join("cover-runs")
        .join(format!("{}.json", good.run_id));
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace(&name(1), "../escape.flac")).unwrap();
    let store = CoverStore::open(&w.config.join("cover-runs"));
    assert!(store.runs().is_empty());
    assert_eq!(store.unreadable().len(), 1);
}

#[test]
fn an_album_renamed_since_finds_its_recovery() {
    let w = World::new();
    let stop = |p: Point| {
        if p == Point::Renamed(0) {
            Flow::Stop
        } else {
            Flow::Continue
        }
    };
    assert_eq!(w.write_at(&stop), WriteOutcome::Stopped);
    let root = w.lib.to_string_lossy().into_owned();
    assert!(w.store.held(Some(&root)).ids.contains(&w.album));
    let moved = w.lib.join("moved");
    std::fs::rename(&w.dir, &moved).unwrap();
    w.store
        .album_renamed(&w.album, "newid", &moved.to_string_lossy());
    let held = w.store.held(Some(&root));
    assert!(held.ids.contains("newid") && !held.ids.contains(&w.album));
    let record = w.stored();
    let file = &record.albums[0].files[0];
    w.store
        .lead(&record.run_id, 0, 0, file.lead_sha256.as_deref().unwrap())
        .unwrap();
    w.store.give_up("newid").unwrap();
    assert!(w.store.held(Some(&root)).ids.is_empty());
}
