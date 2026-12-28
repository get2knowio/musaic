//! Restoring what a cover run wrote, discarding what was kept for it, and the
//! history (spec 021). Invented albums; nothing goes to the network.

mod common;
#[path = "common/cover_world.rs"]
mod cover;
#[path = "common/dispatch_world.rs"]
mod world;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cover::{Covers, TRACKS};
use musaic_app::app::CoverPoint;
use musaic_app::ops::cover_rule::{FileRestore, Restored, RunSummary};
use musaic_app::ops::{Details, OpError};
use musaic_services::cover_record::{AlbumState, CoverStore};
use musaic_services::cover_write::Point;
use musaic_tags::FlacFile;
use world::until;

const NIGHT: &str = "Night Drive";
const DAY: &str = "Day Drive";

/// Ask again while the work gate refuses.
fn settled<T>(mut ask: impl FnMut() -> Result<T, OpError>) -> Result<T, OpError> {
    until("the work gate", || match ask() {
        Err(OpError::Busy { .. }) => None,
        other => Some(other),
    })
}

fn restore(c: &Covers, run: &str, title: &str) -> Result<Restored, OpError> {
    let id = c.id(title);
    settled(|| c.w.app.ops().cover_rule().restore(run, &id))
}

fn discard(c: &Covers, run: &str) -> Result<RunSummary, OpError> {
    settled(|| c.w.app.ops().cover_rule().discard_recovery(run, true))
}

fn reason(got: Result<impl std::fmt::Debug, OpError>) -> String {
    match got {
        Err(OpError::Conflict {
            details: Some(Details::CoverRule { reason }),
            ..
        }) => reason.to_string(),
        other => panic!("not a refusal with a reason: {other:?}"),
    }
}

fn found(out: &Restored) -> (Vec<FileRestore>, Option<FileRestore>) {
    (out.files.iter().map(|f| f.1).collect(), out.sidecar)
}

fn whole() -> (Vec<FileRestore>, Option<FileRestore>) {
    (vec![FileRestore::Restored; 2], Some(FileRestore::Restored))
}

fn run_summary(c: &Covers, run: &str) -> RunSummary {
    c.detail(run).run
}

/// The album's row, but for the times a scan or a re-read sets.
fn record(c: &Covers, title: &str) -> Vec<(String, String)> {
    let conn = c.w.conn();
    let columns: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('albums')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    columns
        .into_iter()
        .filter(|n| !n.contains("mtime") && !n.ends_with("_at"))
        .map(|n| {
            let value = conn
                .query_row(
                    &format!("SELECT quote({n}) FROM albums WHERE id = ?1"),
                    [c.id(title)],
                    |r| r.get(0),
                )
                .unwrap();
            (n, value)
        })
        .collect()
}

/// The `.lead` files kept for a run: their total size.
fn kept_on_disk(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .map(|e| {
            let path = e.unwrap().path();
            if path.is_dir() {
                kept_on_disk(&path)
            } else {
                std::fs::metadata(&path).unwrap().len()
            }
        })
        .sum()
}

fn run_dir(c: &Covers, run: &str) -> PathBuf {
    c.w.scratch.config.join("cover-runs").join(run)
}

fn missing_cover(c: &Covers, title: &str) -> i64 {
    let id = c.id(title);
    c.w.count(&format!(
        "SELECT COUNT(*) FROM check_findings WHERE album_id = '{id}'
         AND check_id = 'no-cover-art' AND resolved_at IS NULL AND ignored_at IS NULL"
    ))
}

fn written_one() -> (Covers, String) {
    let c = Covers::on();
    let run = c.written(&[NIGHT]);
    (c, run)
}

#[test]
fn an_untouched_album_is_restored_to_its_prior_hashes_sidecar_and_catalog_record() {
    let c = Covers::on();
    let run = c.prepared(&[NIGHT]);
    let bytes = c.bytes(NIGHT);
    let row = record(&c, NIGHT);
    c.approve(&run);
    c.finished(&run);
    assert!(c.has_cover(NIGHT));
    assert_ne!(record(&c, NIGHT), row);

    let out = restore(&c, &run, NIGHT).unwrap();
    assert_eq!(found(&out), whole());
    assert!(!out.damaged);
    assert_eq!(c.bytes(NIGHT), bytes);
    assert!(!c.dir(NIGHT).join("cover.jpg").exists());
    assert_eq!(record(&c, NIGHT), row);
    assert_eq!(c.outcome(&run, NIGHT).0, Some("restored"));
    assert_eq!(run_summary(&c, &run).counts.restored, 1);
}

#[test]
fn it_is_listed_without_a_cover_again() {
    let (c, run) = written_one();
    until("the finding to close", || {
        (missing_cover(&c, NIGHT) == 0).then_some(())
    });
    restore(&c, &run, NIGHT).unwrap();
    until("the finding", || {
        (missing_cover(&c, NIGHT) == 1).then_some(())
    });
}

#[test]
fn a_tag_edit_survives_and_the_other_tracks_are_restored() {
    let c = Covers::on();
    let run = c.prepared(&[NIGHT]);
    let before = c.bytes(NIGHT);
    c.approve(&run);
    c.finished(&run);
    // A tag edited with another tool.
    let edited = c.dir(NIGHT).join(TRACKS[0]);
    let mut flac = FlacFile::open(&edited).unwrap();
    flac.tags_mut().set("TITLE", "My own title");
    flac.save().unwrap();
    let held = std::fs::read(&edited).unwrap();

    let out = restore(&c, &run, NIGHT).unwrap();
    assert_eq!(
        found(&out),
        (
            vec![FileRestore::LeftEdited, FileRestore::Restored],
            Some(FileRestore::Restored)
        )
    );
    assert_eq!(out.files[0].0, TRACKS[0]);
    assert_eq!(std::fs::read(&edited).unwrap(), held);
    let flac = FlacFile::open(&edited).unwrap();
    assert_eq!(flac.tags().unwrap().first("TITLE"), Some("My own title"));
    let second = c.dir(NIGHT).join(TRACKS[1]);
    assert_eq!(std::fs::read(&second).unwrap(), before[&second]);
    assert_eq!(c.outcome(&run, NIGHT).0, Some("partly_restored"));
}

#[test]
fn a_replaced_sidecar_survives() {
    let (c, run) = written_one();
    let sidecar = c.dir(NIGHT).join("cover.jpg");
    std::fs::write(&sidecar, b"my own picture").unwrap();
    let out = restore(&c, &run, NIGHT).unwrap();
    assert_eq!(out.sidecar, Some(FileRestore::LeftEdited));
    assert_eq!(std::fs::read(&sidecar).unwrap(), b"my own picture");
}

#[test]
fn damaged_recovery_restores_nothing_and_says_so() {
    let (c, run) = written_one();
    let lead = run_dir(&c, &run).join("0").join("0.lead");
    std::fs::write(&lead, b"not what was kept").unwrap();
    let before = c.files();
    let out = restore(&c, &run, NIGHT).unwrap();
    assert!(out.damaged);
    assert_eq!(
        found(&out).0,
        [FileRestore::RecoveryDamaged, FileRestore::Untouched]
    );
    assert_eq!(c.files(), before);
    assert_eq!(c.outcome(&run, NIGHT).0, Some("written"));
}

#[test]
fn a_missing_album_is_refused_until_it_returns() {
    let (c, run) = written_one();
    let before = c.files();
    c.w.sql("UPDATE albums SET missing_since = '2030-01-01T00:00:00Z'");
    assert_eq!(reason(restore(&c, &run, NIGHT)), "album_missing");
    assert_eq!(c.files(), before);
    c.w.sql("UPDATE albums SET missing_since = NULL");
    assert_eq!(found(&restore(&c, &run, NIGHT).unwrap()), whole());
}

#[test]
fn a_held_album_is_refused() {
    let (c, run) = written_one();
    let before = c.files();
    c.w.convert(&cover::folder(NIGHT));
    assert_eq!(reason(restore(&c, &run, NIGHT)), "album_held");
    let id = c.id(NIGHT);
    // And while another writer has it.
    std::fs::remove_dir_all(musaic_services::multi_disc_convert::log_dir(
        &c.w.scratch.config,
    ))
    .unwrap();
    let slot = until("the slot", || c.w.app.gate().album_slot(&[&id]));
    assert_eq!(reason(restore(&c, &run, NIGHT)), "album_held");
    drop(slot);
    assert_eq!(c.files(), before);
}

#[test]
fn restoring_twice_changes_nothing() {
    let (c, run) = written_one();
    restore(&c, &run, NIGHT).unwrap();
    // The collector's own picture, added since.
    std::fs::write(c.dir(NIGHT).join("cover.jpg"), b"mine").unwrap();
    let before = c.files();
    assert_eq!(found(&restore(&c, &run, NIGHT).unwrap()), whole());
    assert_eq!(c.files(), before);
}

#[test]
fn an_album_renamed_since_is_restored() {
    let c = Covers::on();
    c.add(NIGHT);
    c.image(NIGHT);
    let old = c.w.lib.join("Legacy Name");
    std::fs::rename(c.dir(NIGHT), &old).unwrap();
    let scan = c.w.scan_then(|w| {
        w.sql(&format!(
            "UPDATE albums SET mb_release_mbid = '{}', mb_anchor_chosen = 1",
            cover::release_of(NIGHT)
        ));
        c.announce_choices();
    });
    let run = c.listed(&scan);
    let before: Vec<Vec<u8>> = TRACKS
        .iter()
        .map(|t| std::fs::read(old.join(t)).unwrap())
        .collect();
    c.approve(&run);
    c.finished(&run);
    let finding: i64 = until("the folder finding", || {
        c.w.conn()
            .query_row(
                "SELECT id FROM check_findings WHERE check_id = 'filename-mismatch'
                 AND resolved_at IS NULL",
                [],
                |r| r.get(0),
            )
            .ok()
    });
    let plan =
        c.w.app
            .ops()
            .checks()
            .filename_plan_preview(finding)
            .unwrap();
    let musaic_app::ops::checks::PlanPreview::Derived { plan, .. } = plan else {
        panic!("not derived");
    };
    let dir = plan.dir_rename.expect("a folder rename");
    let entry = musaic_app::ops::fixes::PlanEntry {
        old: dir.old.clone(),
        new: dir.new.clone(),
    };
    until("the rename", || {
        c.w.app
            .ops()
            .fixes()
            .apply_filename_rename(finding, &[], Some(&entry))
            .ok()
    });
    let renamed = c.w.lib.join(&dir.new);
    let id = c.w.id(&dir.new);
    assert!(renamed.is_dir() && !old.exists());

    let out = settled(|| c.w.app.ops().cover_rule().restore(&run, &id)).unwrap();
    assert_eq!(found(&out), whole());
    for (track, bytes) in TRACKS.iter().zip(before) {
        assert_eq!(std::fs::read(renamed.join(track)).unwrap(), bytes);
    }
}

#[test]
fn tracks_the_app_renamed_since_are_restored_under_their_new_names() {
    let c = Covers::on();
    c.add(NIGHT);
    c.image(NIGHT);
    let odd = ["a.flac", "b.flac"];
    for (from, to) in TRACKS.iter().zip(odd) {
        std::fs::rename(c.dir(NIGHT).join(from), c.dir(NIGHT).join(to)).unwrap();
    }
    let scan = c.w.scan_then(|_| c.choose(NIGHT));
    let run = c.listed(&scan);
    let before = odd.map(|n| std::fs::read(c.dir(NIGHT).join(n)).unwrap());
    c.approve(&run);
    c.finished(&run);
    // As an approved save does it: the names the template gives.
    let lib = c.w.lib.to_string_lossy().into_owned();
    let entries: Vec<_> = odd
        .iter()
        .zip(TRACKS)
        .map(|(old, new)| musaic_fsops::rename::PlanEntry {
            old: old.to_string(),
            new: new.to_owned(),
        })
        .collect();
    let done = musaic_fsops::rename::execute_renames(
        &mut c.w.conn(),
        &musaic_fsops::rename::RenameEnv {
            library_dir: Some(&lib),
            now: "2030-01-01T00:00:00Z",
            track_order: musaic_scan::TrackOrder::DiscTrack,
        },
        &c.id(NIGHT),
        &entries,
        None,
    );
    assert!(done.ok, "{}", done.message);
    assert!(!c.dir(NIGHT).join("a.flac").exists());

    let out = restore(&c, &run, NIGHT).unwrap();
    assert_eq!(found(&out), whole());
    for (entry, bytes) in entries.iter().zip(&before) {
        assert_eq!(
            &std::fs::read(c.dir(NIGHT).join(&entry.new)).unwrap(),
            bytes
        );
    }
    let named: Vec<String> = entries.iter().map(|e| e.new.clone()).collect();
    let shown = c.album(&run, NIGHT);
    let listed: Vec<String> = shown.files.iter().map(|f| f.0.clone()).collect();
    assert_eq!(listed, named);
    // Again: the same answer, and nothing is touched.
    let held = c.files();
    let again = restore(&c, &run, NIGHT).unwrap();
    assert_eq!(found(&again), whole());
    assert_eq!(again.files[0].0, named[0]);
    assert_eq!(c.files(), held);
}

/// Night Drive written by a run, its two tracks having exchanged names since:
/// the run, and what each name has to hold once they are put back.
fn written_and_exchanged() -> (Covers, String, [Vec<u8>; 2]) {
    let c = Covers::on();
    let run = c.prepared(&[NIGHT]);
    let read = |t: &str| std::fs::read(c.dir(NIGHT).join(t)).unwrap();
    let want = [read(TRACKS[1]), read(TRACKS[0])];
    c.approve(&run);
    c.finished(&run);
    let at = |name: &str| c.dir(NIGHT).join(name);
    std::fs::rename(at(TRACKS[0]), at("moving")).unwrap();
    std::fs::rename(at(TRACKS[1]), at(TRACKS[0])).unwrap();
    std::fs::rename(at("moving"), at(TRACKS[1])).unwrap();
    (c, run, want)
}

fn assert_exchanged_and_put_back(c: &Covers, run: &str, want: &[Vec<u8>; 2]) {
    for (track, bytes) in TRACKS.iter().zip(want) {
        let now = std::fs::read(c.dir(NIGHT).join(track)).unwrap();
        assert!(now == *bytes, "{track}");
    }
    let shown = c.album(run, NIGHT);
    assert_eq!(shown.outcome, Some("restored"));
    let names: Vec<&str> = shown.files.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names, [TRACKS[1], TRACKS[0]]);
}

#[test]
fn tracks_that_exchanged_names_are_restored_and_shown_under_those_they_have() {
    let (c, run, want) = written_and_exchanged();
    let out = restore(&c, &run, NIGHT).unwrap();
    assert_eq!(found(&out), whole());
    assert_eq!(out.files[0].0, TRACKS[1]);
    assert_exchanged_and_put_back(&c, &run, &want);
}

#[test]
fn a_restore_of_exchanged_names_that_stopped_is_read_back_and_finished() {
    let (mut c, run, want) = written_and_exchanged();
    c.seams
        .then(|point| !matches!(point, CoverPoint::Restore(_, Point::Restored(0))));
    restore(&c, &run, NIGHT).unwrap();
    c.restart();
    let shown = c.album(&run, NIGHT);
    assert_eq!(shown.outcome, Some("partly_done"));
    let states: Vec<_> = shown.files.iter().map(|f| (f.0.as_str(), f.1)).collect();
    assert_eq!(states, [(TRACKS[1], "restored"), (TRACKS[0], "written")]);
    assert_eq!(found(&restore(&c, &run, NIGHT).unwrap()), whole());
    assert_exchanged_and_put_back(&c, &run, &want);
}

// The album is recorded as being restored before its files are looked for: a
// stop in between leaves the names the run wrote under, and nothing put back.
#[test]
fn a_restore_that_stopped_before_it_recorded_the_names_is_read_back_as_written() {
    let (mut c, run, want) = written_and_exchanged();
    // As a process that died there leaves the record. The run writes it once
    // more after its end.
    let read = || CoverStore::open(&c.w.scratch.config.join("cover-runs"));
    let mut record = until("the refresh after the run", || {
        read().get(&run).filter(|r| !r.info.refresh_owed)
    });
    record.albums[0].state = AlbumState::Restoring;
    let held = c.files();
    read().save(&record).unwrap();
    c.restart();
    assert_eq!(c.files(), held);
    let shown = c.album(&run, NIGHT);
    assert_eq!(shown.outcome, Some("written"));
    let states: Vec<_> = shown.files.iter().map(|f| (f.0.as_str(), f.1)).collect();
    assert_eq!(states, [(TRACKS[1], "written"), (TRACKS[0], "written")]);
    assert_eq!(found(&restore(&c, &run, NIGHT).unwrap()), whole());
    assert_exchanged_and_put_back(&c, &run, &want);
}

#[test]
fn restore_works_with_the_rule_off() {
    let (c, run) = written_one();
    c.w.app.ops().cover_rule().deactivate().unwrap();
    assert_eq!(found(&restore(&c, &run, NIGHT).unwrap()), whole());
}

#[test]
fn discard_needs_the_confirmation() {
    let (c, run) = written_one();
    let got = c.w.app.ops().cover_rule().discard_recovery(&run, false);
    assert!(matches!(got, Err(OpError::InvalidInput { .. })), "{got:?}");
    assert!(kept_on_disk(&run_dir(&c, &run)) > 0);
}

#[test]
fn discard_is_refused_while_a_run_or_a_partly_done_album_needs_it() {
    let c = Covers::on();
    let run = c.prepared(&[DAY, NIGHT]);
    let asked: Arc<Mutex<Option<String>>> = Arc::default();
    let (app, id, said) = (c.w.app.clone(), run.clone(), asked.clone());
    let (path, night) = (c.dir(NIGHT).join(TRACKS[1]), c.id(NIGHT));
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Written(_)) && said.lock().unwrap().is_none() {
            let got = app.ops().cover_rule().discard_recovery(&id, true);
            *said.lock().unwrap() = Some(reason(got));
        }
        // The second album, Night Drive, is edited under the run.
        if let CoverPoint::Write(album, Point::Renamed(0)) = point
            && *album == night
        {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes.extend_from_slice(b"edited elsewhere");
            std::fs::write(&path, &bytes).unwrap();
        }
        true
    });
    c.approve(&run);
    c.finished(&run);
    assert_eq!(asked.lock().unwrap().as_deref(), Some("run_active"));
    assert_eq!(c.outcome(&run, NIGHT).0, Some("partly_done"));
    assert_eq!(reason(discard(&c, &run)), "partly_done");
    assert!(kept_on_disk(&run_dir(&c, &run)) > 0);
    let id = c.id(NIGHT);
    settled(|| c.w.app.ops().cover_rule().keep(&run, &id)).unwrap();
    assert!(discard(&c, &run).unwrap().recovery_discarded);
}

#[test]
fn a_discarded_album_cannot_be_restored() {
    let (c, run) = written_one();
    let after = discard(&c, &run).unwrap();
    assert!(after.recovery_discarded && !after.restorable);
    assert_eq!(after.recovery_bytes, 0);
    assert!(!run_dir(&c, &run).exists());
    let before = c.files();
    let got = restore(&c, &run, NIGHT);
    assert!(
        matches!(
            got,
            Err(OpError::Gone {
                code: Some("recovery_discarded"),
                ..
            })
        ),
        "{got:?}"
    );
    assert_eq!(c.files(), before);
}

#[test]
fn the_size_shown_is_what_is_kept() {
    let c = Covers::on();
    let run = c.written(&[DAY, NIGHT]);
    let on_disk = kept_on_disk(&run_dir(&c, &run));
    assert!(on_disk > 0);
    assert_eq!(run_summary(&c, &run).recovery_bytes, on_disk);
    let status = c.w.app.ops().cover_rule().status().unwrap();
    assert_eq!((status.recovery.bytes, status.recovery.runs), (on_disk, 1));
    restore(&c, &run, DAY).unwrap();
    let left = kept_on_disk(&run_dir(&c, &run));
    assert!(left < on_disk);
    assert_eq!(run_summary(&c, &run).recovery_bytes, left);
}

#[test]
fn a_fully_restored_album_keeps_no_recovery() {
    let (c, run) = written_one();
    restore(&c, &run, NIGHT).unwrap();
    assert_eq!(kept_on_disk(&run_dir(&c, &run)), 0);
    let after = run_summary(&c, &run);
    assert_eq!((after.recovery_bytes, after.restorable), (0, false));
}

#[test]
fn nothing_expires_by_itself() {
    let (mut c, run) = written_one();
    let kept = kept_on_disk(&run_dir(&c, &run));
    c.restart();
    c.written(&[DAY]);
    c.w.app.ops().cover_rule().deactivate().unwrap();
    c.restart();
    assert_eq!(kept_on_disk(&run_dir(&c, &run)), kept);
    assert!(run_summary(&c, &run).restorable);
}

#[test]
fn history_and_counts_are_the_same_after_a_restart() {
    let (mut c, run) = written_one();
    c.written(&[DAY]);
    restore(&c, &run, NIGHT).unwrap();
    let before = c.w.app.ops().cover_rule().runs().unwrap();
    let detail = c.detail(&run);
    c.restart();
    assert_eq!(c.w.app.ops().cover_rule().runs().unwrap(), before);
    assert_eq!(c.detail(&run), detail);
}

#[test]
fn they_survive_a_database_restore() {
    let c = Covers::on();
    let run = c.prepared(&[NIGHT]);
    let bytes = c.bytes(NIGHT);
    // A snapshot from before the approval: the database forgets the run.
    let made = settled(|| c.w.app.ops().database().create_snapshot()).unwrap();
    c.approve(&run);
    c.finished(&run);
    let before = c.w.app.ops().cover_rule().runs().unwrap();
    settled(|| c.w.app.ops().database().restore_snapshot(&made.filename)).unwrap();
    assert_eq!(c.w.app.ops().cover_rule().runs().unwrap(), before);
    assert!(
        c.w.app
            .ops()
            .cover_rule()
            .status()
            .unwrap()
            .lists
            .is_empty()
    );
    assert_eq!(found(&restore(&c, &run, NIGHT).unwrap()), whole());
    assert_eq!(c.bytes(NIGHT), bytes);
}

#[test]
fn a_run_of_another_library_is_shown_and_not_restorable_here() {
    let (c, run) = written_one();
    let other = c.w.scratch.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let id = c.id(NIGHT);
    let before = c.files();
    settled(|| {
        c.w.app
            .ops()
            .library()
            .set_library_dir(other.to_str().unwrap())
    })
    .unwrap();
    let shown = run_summary(&c, &run);
    assert!(!shown.here && !shown.restorable);
    assert_eq!(c.w.app.ops().cover_rule().runs().unwrap().len(), 1);
    let got = settled(|| c.w.app.ops().cover_rule().restore(&run, &id));
    assert_eq!(reason(got), "other_library");
    assert_eq!(c.files(), before);
}

#[test]
fn a_discard_that_was_cut_short_is_finished_at_the_next_start() {
    let (mut c, run) = written_one();
    let dir = run_dir(&c, &run);
    let lead = dir.join("0").join("0.lead");
    let held = std::fs::read(&lead).unwrap();
    discard(&c, &run).unwrap();
    std::fs::create_dir_all(lead.parent().unwrap()).unwrap();
    std::fs::write(&lead, held).unwrap();
    c.restart();
    assert!(!dir.exists());
    assert!(run_summary(&c, &run).recovery_discarded);
}

#[test]
fn a_restore_that_fails_before_the_first_file_leaves_the_album_written() {
    let (c, run) = written_one();
    let before = c.files();
    // The new file cannot be made beside the first track.
    let in_the_way = musaic_tags::add_picture::temporary(&c.dir(NIGHT).join(TRACKS[0]));
    std::fs::create_dir(&in_the_way).unwrap();
    let got = restore(&c, &run, NIGHT);
    assert!(matches!(got, Err(OpError::Internal { .. })), "{got:?}");
    assert_eq!(c.outcome(&run, NIGHT), (Some("written"), None));
    std::fs::remove_dir(&in_the_way).unwrap();
    assert_eq!(c.files(), before);
    let id = c.id(NIGHT);
    assert!(c.w.app.gate().album_slot(&[&id]).is_some(), "not held");
    assert_eq!(found(&restore(&c, &run, NIGHT).unwrap()), whole());
}

#[test]
fn a_restore_during_a_scan_is_refused_and_changes_nothing() {
    use std::sync::atomic::Ordering;
    let (c, run) = written_one();
    let before = c.files();
    c.w.scan_gate.0.store(true, Ordering::SeqCst);
    settled(|| c.w.app.ops().scan().start(true).map(drop)).unwrap();
    assert_eq!(reason(restore(&c, &run, NIGHT)), "scan_running");
    assert_eq!(c.files(), before);
    assert_eq!(c.outcome(&run, NIGHT).0, Some("written"));
    c.w.scan_gate.0.store(false, Ordering::SeqCst);
    until("the scan", || (!c.w.app.scan().is_running()).then_some(()));
    assert_eq!(found(&restore(&c, &run, NIGHT).unwrap()), whole());
}
