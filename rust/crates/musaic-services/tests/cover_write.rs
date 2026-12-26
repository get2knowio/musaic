//! Writing one album's cover and putting it back, byte for byte (spec 021).

mod common;
#[path = "common/flac_audio.rs"]
mod invented;
#[path = "common/cover_world.rs"]
mod world;

use std::cell::RefCell;

use common::{connect, fresh_db, recording_bus};
use invented::{Flac, odd_layouts};
use musaic_db::cover_runs::Reason;
use musaic_events::Event;
use musaic_scan::TrackOrder;
use musaic_services::cover_record::{AlbumState, FileState};
use musaic_services::cover_write::{
    FileRestore, Flow, Found, Point, WriteOutcome, inspect, refresh_album,
};
use world::{IMAGE, World, name};

fn stop_at(want: Point) -> impl Fn(Point) -> Flow {
    move |point| {
        if point == want {
            Flow::Stop
        } else {
            Flow::Continue
        }
    }
}

fn when(want: Point, then: impl Fn()) -> impl Fn(Point) -> Flow {
    move |point| {
        if point == want {
            then();
        }
        Flow::Continue
    }
}

fn found(w: &World) -> Vec<Found> {
    inspect(&w.stored().albums[0])
        .files
        .into_iter()
        .map(|(_, f)| f)
        .collect()
}

#[test]
fn a_restored_album_has_the_prior_hashes_and_no_sidecar() {
    let layouts = odd_layouts();
    let w = World::of(layouts.into_iter().map(|(_, f)| f).collect());
    assert_eq!(w.write(), WriteOutcome::Written);
    let written = w.files();
    assert_eq!(written["cover.jpg"], IMAGE);
    for (file, bytes) in &w.before {
        assert_eq!(*bytes != written[file], file.ends_with(".flac"), "{file}");
    }
    assert_eq!(w.stored().albums[0].state, AlbumState::Written);
    let restored = w.restore();
    assert!(
        restored
            .files
            .iter()
            .all(|(_, r)| *r == FileRestore::Restored),
        "{restored:?}"
    );
    assert_eq!(restored.sidecar, Some(FileRestore::Restored));
    assert_eq!(w.files(), w.before);
    assert_eq!(w.stored().albums[0].state, AlbumState::Restored);
}

#[test]
fn a_later_tag_edit_survives_and_is_named() {
    let w = World::new();
    w.write();
    let path = w.dir.join(name(2));
    let mut edited = musaic_tags::FlacFile::open(&path).unwrap();
    edited
        .tags_mut()
        .comments
        .push(("MOOD".into(), "calm".into()));
    edited.save().unwrap();
    let edited = std::fs::read(&path).unwrap();
    let restored = w.restore();
    assert_eq!(restored.files[1], (name(2), FileRestore::LeftEdited));
    assert_eq!(restored.files[0].1, FileRestore::Restored);
    assert_eq!(std::fs::read(&path).unwrap(), edited);
    assert_eq!(w.files()[&name(1)], w.before[&name(1)]);
    assert_eq!(w.stored().albums[0].state, AlbumState::PartlyRestored);
}

#[test]
fn a_replaced_sidecar_survives_and_is_named() {
    let w = World::new();
    w.write();
    std::fs::write(w.dir.join("cover.jpg"), b"theirs").unwrap();
    let restored = w.restore();
    assert_eq!(restored.sidecar, Some(FileRestore::LeftEdited));
    assert_eq!(w.files()["cover.jpg"], b"theirs");
}

#[test]
fn damaged_recovery_restores_nothing() {
    let w = World::new();
    w.write();
    let written = w.files();
    std::fs::write(w.lead_path(2), b"damaged").unwrap();
    let restored = w.restore();
    assert!(restored.damaged);
    assert_eq!(restored.files[2].1, FileRestore::RecoveryDamaged);
    assert_eq!(w.files(), written);
}

#[test]
fn a_renamed_track_is_left_missing() {
    let w = World::new();
    w.write();
    std::fs::rename(w.dir.join(name(3)), w.dir.join("renamed.flac")).unwrap();
    let restored = w.restore();
    assert_eq!(restored.files[2], (name(3), FileRestore::LeftMissing));
    assert_eq!(w.files()[&name(1)], w.before[&name(1)]);
}

#[test]
fn a_restore_stopped_between_two_files_can_be_read_back() {
    let w = World::new();
    w.write();
    w.restore_at(&stop_at(Point::Restored(0)));
    assert_eq!(w.files()[&name(1)], w.before[&name(1)]);
    assert_ne!(w.files()[&name(2)], w.before[&name(2)]);
    assert_eq!(
        found(&w),
        [Found::NotWritten, Found::Written, Found::Written]
    );
    assert_eq!(w.stored().albums[0].state, AlbumState::Restoring);
    w.restore();
    assert_eq!(w.files(), w.before);
}

#[test]
fn a_replaced_file_is_refused() {
    let w = World::new();
    let other = Flac::numbered(9);
    let path = w.dir.join(name(2));
    let replace = when(Point::BeforeStage(1), || other.write(&path));
    assert_eq!(
        w.write_at(&replace),
        WriteOutcome::PartlyDone(Reason::ContentChanged)
    );
    assert_eq!(std::fs::read(&path).unwrap(), other.bytes());
    assert_eq!(w.files()[&name(3)], w.before[&name(3)]);
    assert!(!w.dir.join("cover.jpg").exists());
}

#[test]
fn an_edit_before_the_write_is_refused() {
    let w = World::new();
    let mut flac = Flac::numbered(1);
    flac.tags.push(("MOOD".into(), "calm".into()));
    flac.write(&w.dir.join(name(1)));
    assert_eq!(w.write(), WriteOutcome::NotWritten(Reason::ContentChanged));
    assert_eq!(std::fs::read(w.dir.join(name(1))).unwrap(), flac.bytes());
    assert_eq!(w.files()[&name(2)], w.before[&name(2)]);
}

#[test]
fn an_edit_while_the_copy_is_staged_is_refused() {
    let w = World::new();
    let path = w.dir.join(name(1));
    let mut edited = w.before[&name(1)].clone();
    edited.push(1);
    let edit = when(Point::Staged(0), || std::fs::write(&path, &edited).unwrap());
    assert_eq!(
        w.write_at(&edit),
        WriteOutcome::NotWritten(Reason::ContentChanged)
    );
    assert_eq!(std::fs::read(&path).unwrap(), edited);
}

#[test]
fn a_change_only_in_the_audio_is_refused() {
    let w = World::new();
    let mut flac = Flac::numbered(1);
    *flac.audio.last_mut().unwrap() ^= 1;
    flac.write(&w.dir.join(name(1)));
    assert_eq!(w.write(), WriteOutcome::NotWritten(Reason::ContentChanged));
}

#[test]
fn a_write_that_fails_leaves_the_file_whole() {
    let w = World::new();
    std::fs::create_dir(musaic_tags::add_picture::temporary(&w.dir.join(name(1)))).unwrap();
    assert_eq!(w.write(), WriteOutcome::NotWritten(Reason::NotWritable));
    for n in 1..=3 {
        assert_eq!(w.files()[&name(n)], w.before[&name(n)]);
    }
}

#[test]
fn the_temporary_file_is_gone_after_a_refusal() {
    let w = World::new();
    let path = w.dir.join(name(1));
    let edit = when(Point::Staged(0), || std::fs::write(&path, b"x").unwrap());
    w.write_at(&edit);
    assert!(
        w.files().keys().all(|f| !f.ends_with(".tmp")),
        "{:?}",
        w.files().keys()
    );
}

#[test]
fn each_file_is_written_not_written_or_different() {
    use Found::{NotWritten, Written};
    let cases = [
        (Point::RecoveryKept, [NotWritten; 3], false),
        (Point::Staged(1), [Written, NotWritten, NotWritten], false),
        (Point::Recorded(1), [Written, NotWritten, NotWritten], false),
        (Point::Renamed(1), [Written, Written, NotWritten], false),
        (Point::TracksDone, [Written; 3], false),
        (Point::SidecarDone, [Written; 3], true),
    ];
    for (point, want, sidecar) in cases {
        let w = World::new();
        assert_eq!(w.write_at(&stop_at(point)), WriteOutcome::Stopped);
        assert_eq!(found(&w), want, "{point:?}");
        let seen = inspect(&w.stored().albums[0]);
        assert_eq!(seen.sidecar == Some(Written), sidecar, "{point:?}");
        // Whatever it was stopped at, the album can be put back.
        w.restore();
        let mut files = w.files();
        files.retain(|f, _| !f.ends_with(".tmp"));
        assert_eq!(files, w.before, "{point:?}");
    }
    let w = World::new();
    w.write();
    std::fs::write(w.dir.join(name(2)), b"theirs").unwrap();
    assert_eq!(found(&w)[1], Found::Different);
}

#[test]
fn nothing_is_carried_out_again_by_reading_back() {
    let w = World::new();
    w.write_at(&stop_at(Point::Recorded(0)));
    let files = w.files();
    inspect(&w.stored().albums[0]);
    assert_eq!(w.files(), files);
    assert_eq!(w.stored().albums[0].files[0].state, FileState::Staged);
}

#[test]
fn a_written_album_refreshes_its_row_and_publishes() {
    let w = World::new();
    let mut conn = connect(&fresh_db(w.tmp.path()));
    let album = musaic_scan::scan_album(&w.dir, TrackOrder::DiscTrack).unwrap();
    let lib = w.lib.to_string_lossy().into_owned();
    musaic_db::albums::upsert_album(&mut conn, &lib, "2030-01-01T00:00:00Z", &album).unwrap();
    let has_cover = |c: &rusqlite::Connection| -> bool {
        c.query_row("SELECT has_embedded_cover FROM albums", [], |r| r.get(0))
            .unwrap()
    };
    assert!(!has_cover(&conn));
    w.write();
    let (bus, events) = recording_bus();
    let seen = RefCell::new(&mut conn);
    refresh_album(
        &mut seen.borrow_mut(),
        &bus,
        Some(&lib),
        TrackOrder::DiscTrack,
        "2030-01-02T00:00:00Z",
        &w.album,
        &w.dir,
    )
    .unwrap();
    assert!(has_cover(&conn));
    assert_eq!(
        *events.lock().unwrap(),
        [
            Event::AlbumTagsChanged {
                album_id: w.album.clone(),
                fields: Vec::new()
            },
            Event::AlbumCoverChanged {
                album_id: w.album.clone()
            },
        ]
    );
}

// Every track is looked at before the first is written: one changed further on
// leaves the whole album as it was, not partly done.
#[test]
fn an_edit_of_the_last_track_before_the_write_leaves_the_album_whole() {
    let w = World::new();
    let mut flac = Flac::numbered(3);
    flac.tags.push(("MOOD".into(), "calm".into()));
    flac.write(&w.dir.join(name(3)));
    let before = w.files();
    assert_eq!(w.write(), WriteOutcome::NotWritten(Reason::ContentChanged));
    assert_eq!(w.files(), before);
}

// A rename that reports a failure may have been done all the same (a network
// volume): the file is the one written, so it counts as written and stays
// restorable. (Windows does not let the test replace the file while the write
// holds it open.)
#[cfg(unix)]
#[test]
fn a_new_file_in_place_counts_as_written_whatever_the_rename_said() {
    let w = World::new();
    let path = w.dir.join(name(1));
    let done = when(Point::Recorded(0), || {
        std::fs::rename(musaic_tags::add_picture::temporary(&path), &path).unwrap();
    });
    assert_eq!(w.write_at(&done), WriteOutcome::Written);
    assert_eq!(w.stored().albums[0].files[0].state, FileState::Written);
    w.restore();
    assert_eq!(w.files(), w.before);
}

#[test]
fn a_rename_that_fails_over_the_old_file_writes_nothing() {
    let w = World::new();
    let path = w.dir.join(name(1));
    let lose = when(Point::Recorded(0), || {
        std::fs::remove_file(musaic_tags::add_picture::temporary(&path)).unwrap();
    });
    assert_eq!(
        w.write_at(&lose),
        WriteOutcome::NotWritten(Reason::ContentChanged)
    );
    assert_eq!(w.files(), w.before);
}

// What would be put back must be the file recorded before the write, or it is
// not put back.
#[test]
fn a_file_that_would_not_be_the_recorded_one_is_left() {
    let w = World::new();
    w.write();
    let written = w.files();
    let mut record = w.stored();
    record.albums[0].files[1].sha256 = "0".repeat(64);
    w.store.save(&record).unwrap();
    let restored = w.restore();
    assert_eq!(restored.files[1].1, FileRestore::LeftEdited);
    assert_eq!(w.files()[&name(2)], written[&name(2)]);
    assert_eq!(w.files()[&name(1)], w.before[&name(1)]);
}

#[cfg(unix)]
#[test]
fn a_link_put_in_a_tracks_place_is_left_and_the_others_are_restored() {
    let w = World::new();
    w.write();
    let path = w.dir.join(name(1));
    let elsewhere = w.config.join("moved.flac");
    std::fs::rename(&path, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
    let written = std::fs::read(&elsewhere).unwrap();
    let restored = w.restore();
    assert_eq!(restored.files[0].1, FileRestore::LeftEdited);
    assert!(path.is_symlink());
    assert_eq!(std::fs::read(&elsewhere).unwrap(), written);
    for n in 2..=3 {
        assert_eq!(w.files()[&name(n)], w.before[&name(n)]);
    }
    assert!(!w.dir.join("cover.jpg").exists());
    assert_eq!(w.stored().albums[0].state, AlbumState::PartlyRestored);
}
