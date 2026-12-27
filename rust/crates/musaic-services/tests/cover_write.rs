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

fn rename(w: &World, from: u8, to: &str) {
    std::fs::rename(w.dir.join(name(from)), w.dir.join(to)).unwrap();
}

#[test]
fn a_renamed_track_is_restored_under_the_name_it_has() {
    let w = World::new();
    w.write();
    rename(&w, 3, "3. Closing.flac");
    let restored = w.restore();
    assert_eq!(
        restored.files[2],
        ("3. Closing.flac".into(), FileRestore::Restored)
    );
    let mut want = w.before.clone();
    let bytes = want.remove(&name(3)).unwrap();
    want.insert("3. Closing.flac".into(), bytes);
    assert_eq!(w.files(), want);
    let album = &w.stored().albums[0];
    assert_eq!(album.state, AlbumState::Restored);
    assert_eq!(album.files[2].name, "3. Closing.flac");
    assert_eq!(album.files[2].state, FileState::Restored);
}

// Numbers moved up by one: each old name but the first is another track's now.
#[test]
fn renumbered_tracks_are_each_restored() {
    let w = World::new();
    w.write();
    for n in [3, 2, 1] {
        rename(&w, n, &name(n + 1));
    }
    let restored = w.restore();
    for n in 1..=3 {
        let at = usize::from(n) - 1;
        assert_eq!(restored.files[at], (name(n + 1), FileRestore::Restored));
        assert_eq!(w.files()[&name(n + 1)], w.before[&name(n)]);
    }
    assert!(!w.dir.join(name(1)).exists());
    assert_eq!(w.stored().albums[0].state, AlbumState::Restored);
}

#[test]
fn a_renamed_track_with_a_copy_is_left_and_so_is_the_copy() {
    let w = World::new();
    w.write();
    rename(&w, 3, "renamed.flac");
    // Under a name that is no track's, it is a copy all the same.
    std::fs::copy(w.dir.join("renamed.flac"), w.dir.join("renamed.bak")).unwrap();
    let written = w.files();
    let restored = w.restore();
    assert_eq!(restored.files[2], (name(3), FileRestore::LeftCopies));
    for file in ["renamed.flac", "renamed.bak"] {
        assert_eq!(w.files()[file], written[file], "{file}");
    }
    assert_eq!(w.files()[&name(1)], w.before[&name(1)]);
    let album = &w.stored().albums[0];
    assert_eq!(album.state, AlbumState::PartlyRestored);
    assert_eq!(album.files[2].state, FileState::LeftCopies);
    // With the copy gone it can be told which one it is.
    std::fs::remove_file(w.dir.join("renamed.bak")).unwrap();
    assert_eq!(
        w.restore().files[2],
        ("renamed.flac".into(), FileRestore::Restored)
    );
    assert_eq!(w.files()["renamed.flac"], w.before[&name(3)]);
}

#[test]
fn a_track_renamed_and_edited_is_left_missing() {
    let w = World::new();
    w.write();
    let path = w.dir.join("renamed.flac");
    rename(&w, 3, "renamed.flac");
    let mut edited = musaic_tags::FlacFile::open(&path).unwrap();
    edited.tags_mut().set("MOOD", "calm");
    edited.save().unwrap();
    let edited = std::fs::read(&path).unwrap();
    let restored = w.restore();
    assert_eq!(restored.files[2], (name(3), FileRestore::LeftMissing));
    assert_eq!(std::fs::read(&path).unwrap(), edited);
    assert_eq!(w.files()[&name(1)], w.before[&name(1)]);
}

#[test]
fn a_track_moved_out_of_the_folder_is_not_looked_for() {
    let w = World::new();
    w.write();
    let (inner, outer) = (w.dir.join("bonus"), w.lib.join(name(2)));
    std::fs::create_dir(&inner).unwrap();
    rename(&w, 3, &format!("bonus/{}", name(3)));
    std::fs::rename(w.dir.join(name(2)), &outer).unwrap();
    let held = (
        std::fs::read(inner.join(name(3))).unwrap(),
        std::fs::read(&outer).unwrap(),
    );
    let restored = w.restore();
    assert_eq!(restored.files[1].1, FileRestore::LeftMissing);
    assert_eq!(restored.files[2].1, FileRestore::LeftMissing);
    assert_eq!(std::fs::read(inner.join(name(3))).unwrap(), held.0);
    assert_eq!(std::fs::read(&outer).unwrap(), held.1);
}

#[cfg(unix)]
#[test]
fn a_link_to_a_renamed_track_is_not_followed() {
    let w = World::new();
    w.write();
    let outer = w.lib.join("elsewhere.flac");
    std::fs::rename(w.dir.join(name(3)), &outer).unwrap();
    std::os::unix::fs::symlink(&outer, w.dir.join("renamed.flac")).unwrap();
    let written = std::fs::read(&outer).unwrap();
    assert_eq!(w.restore().files[2].1, FileRestore::LeftMissing);
    assert!(w.dir.join("renamed.flac").is_symlink());
    assert_eq!(std::fs::read(&outer).unwrap(), written);
}

// The file under the recorded name is the one asked about: a copy of the
// written one beside it is the collector's.
#[test]
fn a_copy_beside_an_edited_track_is_not_touched() {
    let w = World::new();
    w.write();
    std::fs::copy(w.dir.join(name(2)), w.dir.join("kept.flac")).unwrap();
    std::fs::write(w.dir.join(name(2)), b"theirs").unwrap();
    let kept = w.files()["kept.flac"].clone();
    // Also when another track's name is gone, and the folder is looked through.
    rename(&w, 3, "renamed.flac");
    let restored = w.restore();
    assert_eq!(restored.files[1], (name(2), FileRestore::LeftEdited));
    assert_eq!(restored.files[2].1, FileRestore::Restored);
    assert_eq!(w.files()["kept.flac"], kept);
}

#[test]
fn a_track_put_back_already_and_then_renamed_counts_as_restored() {
    let w = World::new();
    w.write();
    w.restore_at(&stop_at(Point::Restored(0)));
    rename(&w, 1, "one.flac");
    let restored = w.restore();
    assert_eq!(
        restored.files[0],
        ("one.flac".into(), FileRestore::Restored)
    );
    assert_eq!(w.files()["one.flac"], w.before[&name(1)]);
    assert_eq!(w.stored().albums[0].state, AlbumState::Restored);
}

// Recorded first: what a stopped restore leaves is read back by that name.
#[test]
fn the_new_name_is_recorded_before_the_file_is_replaced() {
    let w = World::new();
    w.write();
    rename(&w, 3, "renamed.flac");
    w.restore_at(&stop_at(Point::Restored(0)));
    assert_eq!(w.stored().albums[0].files[2].name, "renamed.flac");
    assert_eq!(found(&w)[2], Found::Written);
}

/// Give track `n` the name of track `to[n - 1]`, all at once.
fn permute(w: &World, to: &[u8]) {
    for n in 1..=to.len() as u8 {
        rename(w, n, &format!("{n}.moving"));
    }
    for (n, to) in (1u8..).zip(to) {
        std::fs::rename(w.dir.join(format!("{n}.moving")), w.dir.join(name(*to))).unwrap();
    }
}

/// Every track as it was, under the name `to` gave it.
fn assert_put_back(w: &World, to: &[u8]) {
    let mut want = w.before.clone();
    for (n, to) in (1u8..).zip(to) {
        want.insert(name(*to), w.before[&name(n)].clone());
    }
    assert!(w.files() == want, "not the files as they were");
    let album = &w.stored().albums[0];
    assert_eq!(album.state, AlbumState::Restored);
    for (file, to) in album.files.iter().zip(to) {
        assert_eq!((&file.name, file.state), (&name(*to), FileState::Restored));
    }
}

const SWAPPED: [u8; 3] = [2, 1, 3];
const ROTATED: [u8; 3] = [2, 3, 1];

#[test]
fn tracks_that_exchanged_names_are_each_restored() {
    for to in [SWAPPED, ROTATED] {
        let w = World::new();
        w.write();
        permute(&w, &to);
        let restored = w.restore();
        for (n, to) in to.iter().enumerate() {
            assert_eq!(restored.files[n], (name(*to), FileRestore::Restored));
        }
        assert_put_back(&w, &to);
    }
}

// The names are recorded together before the first replacement: whatever was
// done, each file is read back as the track it is, and another restore does
// only the rest.
#[test]
fn a_restore_of_exchanged_names_stopped_at_any_file_is_finished_by_another() {
    for to in [SWAPPED, ROTATED] {
        for stop in 0..3 {
            let w = World::new();
            w.write();
            permute(&w, &to);
            w.restore_at(&stop_at(Point::Restored(stop)));
            let want: Vec<Found> = (0..3)
                .map(|i| match i <= stop {
                    true => Found::NotWritten,
                    false => Found::Written,
                })
                .collect();
            assert_eq!(found(&w), want, "{to:?} {stop}");
            let again = RefCell::new(Vec::new());
            let restored = w.restore_at(&|point| {
                again.borrow_mut().push(point);
                Flow::Continue
            });
            assert!(restored.files.iter().all(|f| f.1 == FileRestore::Restored));
            let rest: Vec<Point> = (stop + 1..3).map(Point::Restored).collect();
            assert_eq!(*again.borrow(), rest, "{to:?} {stop}");
            assert_put_back(&w, &to);
        }
    }
}

// Exchanged back between the two restores: one is as it was already, under a
// name the record gives to the other.
#[test]
fn names_exchanged_again_after_a_stopped_restore_are_followed() {
    let w = World::new();
    w.write();
    permute(&w, &SWAPPED);
    w.restore_at(&stop_at(Point::Restored(0)));
    permute(&w, &SWAPPED);
    w.restore();
    assert_put_back(&w, &[1, 2, 3]);
}

#[test]
fn an_edited_track_beside_exchanged_names_is_left() {
    let w = World::new();
    w.write();
    permute(&w, &SWAPPED);
    std::fs::write(w.dir.join(name(3)), b"theirs").unwrap();
    let restored = w.restore();
    assert_eq!(restored.files[0], (name(2), FileRestore::Restored));
    assert_eq!(restored.files[1], (name(1), FileRestore::Restored));
    assert_eq!(restored.files[2], (name(3), FileRestore::LeftEdited));
    assert_eq!(w.files()[&name(3)], b"theirs");
}

// Exchanged, and one of the two edited: what is under the other's name is
// that other one, and the edited one is no track the run left.
#[test]
fn one_of_two_exchanged_tracks_that_was_edited_is_left() {
    let w = World::new();
    w.write();
    permute(&w, &SWAPPED);
    // The second track, under the first one's name.
    std::fs::write(w.dir.join(name(1)), b"theirs").unwrap();
    let restored = w.restore();
    assert_eq!(restored.files[0], (name(1), FileRestore::LeftEdited));
    assert_eq!(restored.files[1], (name(2), FileRestore::LeftMissing));
    assert_eq!(w.files()[&name(1)], b"theirs");
}

// The name of a deleted track taken by another: that is the other one, not an
// edit of the deleted one.
#[test]
fn a_track_whose_name_another_took_is_missing_not_edited() {
    let w = World::new();
    w.write();
    std::fs::remove_file(w.dir.join(name(2))).unwrap();
    rename(&w, 1, &name(2));
    for _ in 0..2 {
        let restored = w.restore();
        assert_eq!(restored.files[0], (name(2), FileRestore::Restored));
        assert_eq!(restored.files[1], (name(2), FileRestore::LeftMissing));
        assert_eq!(w.files()[&name(2)], w.before[&name(1)]);
    }
    let album = &w.stored().albums[0];
    assert_eq!(album.files[1].state, FileState::LeftMissing);
    assert_eq!(album.state, AlbumState::PartlyRestored);
}

#[test]
fn a_copy_of_one_of_two_exchanged_tracks_leaves_that_one() {
    let w = World::new();
    w.write();
    permute(&w, &SWAPPED);
    std::fs::copy(w.dir.join(name(2)), w.dir.join("copy.flac")).unwrap();
    let written = w.files();
    let restored = w.restore();
    assert_eq!(restored.files[0].1, FileRestore::LeftCopies);
    assert_eq!(restored.files[1], (name(1), FileRestore::Restored));
    for file in [name(2), "copy.flac".into()] {
        assert_eq!(w.files()[&file], written[&file], "{file}");
    }
}

/// An album whose first two tracks are the same bytes.
fn with_twins() -> World {
    World::of([Flac::numbered(1), Flac::numbered(1), Flac::numbered(3)].to_vec())
}

#[test]
fn identical_tracks_are_restored_under_whatever_names_they_have() {
    // Both renamed; and one having taken the name of the third.
    for third_moves in [false, true] {
        let w = with_twins();
        w.write();
        if third_moves {
            permute(&w, &ROTATED);
        } else {
            rename(&w, 1, "x.flac");
            rename(&w, 2, "y.flac");
        }
        let restored = w.restore();
        assert!(
            restored.files.iter().all(|f| f.1 == FileRestore::Restored),
            "{restored:?}"
        );
        let mut names: Vec<&String> = restored.files.iter().map(|f| &f.0).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 3, "each file is one track");
        let mut now: Vec<_> = w.files().into_values().collect();
        let mut before: Vec<_> = w.before.clone().into_values().collect();
        now.sort();
        before.sort();
        assert!(now == before);
    }
}

#[test]
fn more_files_than_identical_tracks_are_all_left() {
    let w = with_twins();
    w.write();
    rename(&w, 1, "x.flac");
    rename(&w, 2, "y.flac");
    std::fs::copy(w.dir.join("x.flac"), w.dir.join("z.flac")).unwrap();
    let written = w.files();
    let restored = w.restore();
    for i in [0, 1] {
        assert_eq!(restored.files[i].1, FileRestore::LeftCopies);
    }
    for file in ["x.flac", "y.flac", "z.flac"] {
        assert_eq!(w.files()[file], written[file], "{file}");
    }
}

// The same content as written and not the same before: which one a file is
// can only be told by its name, so not once a name is lost.
#[test]
fn tracks_alike_only_as_written_are_left_once_one_is_renamed() {
    for renamed in [false, true] {
        let w = with_twins();
        w.write();
        let mut record = w.stored();
        record.albums[0].files[1].sha256 = "0".repeat(64);
        w.store.save(&record).unwrap();
        if renamed {
            rename(&w, 1, "x.flac");
        }
        let written = w.files();
        let restored = w.restore();
        if renamed {
            assert_eq!(restored.files[0], (name(1), FileRestore::LeftCopies));
            assert_eq!(restored.files[1], (name(2), FileRestore::LeftCopies));
            assert_eq!(w.files()["x.flac"], written["x.flac"]);
        } else {
            assert_eq!(restored.files[0].1, FileRestore::Restored);
        }
        assert_eq!(w.files()[&name(2)], written[&name(2)]);
        assert_eq!(restored.files[2].1, FileRestore::Restored);
    }
}

#[test]
fn a_renamed_cover_is_left_and_named() {
    let w = World::new();
    w.write();
    std::fs::rename(w.dir.join("cover.jpg"), w.dir.join("scan of the front.jpg")).unwrap();
    let restored = w.restore();
    assert!(restored.files.iter().all(|f| f.1 == FileRestore::Restored));
    assert_eq!(restored.sidecar, Some(FileRestore::LeftRenamed));
    assert_eq!(w.files()["scan of the front.jpg"], IMAGE);
    let album = &w.stored().albums[0];
    assert_eq!(album.state, AlbumState::PartlyRestored);
    assert_eq!(
        album.sidecar.as_ref().unwrap().state,
        FileState::LeftRenamed
    );
}

#[test]
fn a_removed_cover_is_as_it_was() {
    let w = World::new();
    w.write();
    std::fs::remove_file(w.dir.join("cover.jpg")).unwrap();
    assert_eq!(w.restore().sidecar, Some(FileRestore::Restored));
    assert_eq!(w.stored().albums[0].state, AlbumState::Restored);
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
