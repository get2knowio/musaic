//! The process ended between the transaction that renamed or merged an album
//! and the event that tells the cover run records of it: they are settled at
//! the next start (spec 021). Invented albums; nothing goes to the network.

mod common;
#[path = "common/cover_world.rs"]
mod cover;
#[path = "common/dispatch_world.rs"]
mod world;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cover::Covers;
use musaic_app::ops::cover_rule::{FileRestore, Restored};
use musaic_app::ops::{Details, OpError};
use musaic_events::{Bus, Event};
use musaic_fsops::conversion_log;
use musaic_fsops::rename::{PlanEntry, RenameEnv, execute_renames};
use musaic_scan::TrackOrder;
use musaic_services::check_ops::ConversionPreview;
use musaic_services::cover_record::RunRecord;
use musaic_services::multi_disc_convert::{ConvertEnv, StopAt, convert};
use world::until;

const NIGHT: &str = "Night Drive";
const ONE: &str = "Long Set (Disc 1)";
const TWO: &str = "Long Set (Disc 2)";

fn settled<T>(mut ask: impl FnMut() -> Result<T, OpError>) -> Result<T, OpError> {
    until("the work gate", || match ask() {
        Err(OpError::Busy { .. }) => None,
        other => Some(other),
    })
}

fn restore(c: &Covers, run: &str, album: &str) -> Result<Restored, OpError> {
    settled(|| c.w.app.ops().cover_rule().restore(run, album))
}

fn all_restored(out: &Restored) -> bool {
    out.files.iter().all(|f| f.1 == FileRestore::Restored)
}

fn record_path(c: &Covers, run: &str) -> PathBuf {
    c.w.scratch
        .config
        .join("cover-runs")
        .join(format!("{run}.json"))
}

fn stored(c: &Covers, run: &str) -> RunRecord {
    serde_json::from_slice(&std::fs::read(record_path(c, run)).unwrap()).unwrap()
}

/// What each entry names: the album's id, and whether it was merged.
fn named(c: &Covers, run: &str) -> Vec<(String, bool)> {
    stored(c, run)
        .albums
        .into_iter()
        .map(|a| (a.album_id, a.merged))
        .collect()
}

fn tracks_in(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".flac"))
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap(),
            )
        })
        .collect()
}

/// Rename the album's folder as the app does, without a word to it: the new
/// id and folder.
fn renamed_unheard(c: &Covers, title: &str, to: &str) -> (String, PathBuf) {
    let _guard = until("the work gate", || c.w.app.gate().begin_work().ok());
    let lib = c.w.lib.to_string_lossy().into_owned();
    let done = execute_renames(
        &mut c.w.conn(),
        &RenameEnv {
            library_dir: Some(&lib),
            now: "2030-01-01T00:00:00Z",
            track_order: TrackOrder::DiscTrack,
        },
        &c.id(title),
        &[],
        Some(&PlanEntry {
            old: cover::folder(title),
            new: to.to_owned(),
        }),
    );
    assert!(done.ok, "{}", done.message);
    (done.album_renamed.unwrap().new_album_id, c.w.lib.join(to))
}

/// Two discs of one release, numbered through, so that the conversion only
/// moves files; those of `written` are written by one run. The run, and every
/// track as it was.
fn discs(written: &[&str]) -> (Covers, String, BTreeMap<String, Vec<u8>>) {
    let c = Covers::on();
    c.image(ONE);
    for (title, disc) in [(ONE, 1u8), (TWO, 2)] {
        std::fs::create_dir_all(c.dir(title)).unwrap();
        for n in [2 * disc - 1, 2 * disc] {
            let mut flac = cover::track("Long Set", n);
            flac.audio.push(disc);
            flac.write(&c.dir(title).join(format!("{n:02} - Track {n}.flac")));
        }
    }
    let mut before = tracks_in(&c.dir(ONE));
    before.extend(tracks_in(&c.dir(TWO)));
    let scan = c.w.scan_then(|_| {
        c.w.sql(&format!(
            "UPDATE albums SET mb_release_mbid = '{}', mb_release_group_mbid = '{}',
                 mb_anchor_chosen = 1",
            cover::release_of(ONE),
            cover::release_of("the group"),
        ));
        c.announce_choices();
    });
    let run = c.listed(&scan);
    c.approve_only(&run, Some(written)).unwrap();
    c.finished(&run);
    (c, run, before)
}

fn finding(c: &Covers) -> (i64, String) {
    let id: i64 = until("the multi-disc finding", || {
        c.w.conn()
            .query_row(
                "SELECT id FROM check_findings WHERE check_id = 'multi-disc-layout'
                 AND resolved_at IS NULL",
                [],
                |r| r.get(0),
            )
            .ok()
    });
    let ops = c.w.app.ops();
    match ops.checks().conversion_preview(id).unwrap() {
        ConversionPreview::Derived { preview, .. } => (id, preview.digest()),
        other => panic!("not derived: {other:?}"),
    }
}

/// Convert the set up to `stop`, on a bus the app does not hear.
fn convert_unheard(c: &Covers, stop: Option<StopAt>) {
    let (id, digest) = finding(c);
    let logs = musaic_services::multi_disc_convert::log_dir(&c.w.scratch.config);
    let lib = c.w.lib.to_string_lossy().into_owned();
    let app = &c.w.app;
    let _guard = until("the work gate", || app.gate().begin_work().ok());
    convert(
        &mut ConvertEnv {
            conn: &mut c.w.conn(),
            bus: &Bus::new(),
            library_dir: Some(&lib),
            now: &|| app.now_iso(),
            track_order: TrackOrder::DiscTrack,
            logs: &logs,
            scan: app.scan(),
            stop_at: stop,
            trash: &c.w.scratch.config.join("trash"),
            pool: None,
            sweeper: None,
            on_progress: None,
            gate: app.gate(),
        },
        id,
        &digest,
    )
    .unwrap();
}

/// The conversion stopped right after the transaction of the fold: its record
/// does not say that it was done.
fn folded_unheard(c: &Covers) {
    convert_unheard(c, Some(StopAt::AfterFold));
    let logs = conversion_log::log_dir(&c.w.scratch.config);
    let mut log = conversion_log::unfinished(&logs).pop().unwrap();
    let steps = &mut log.attempts.last_mut().unwrap().steps;
    assert_eq!(steps.pop().unwrap()["step"], "fold");
    log.save().unwrap();
}

/// The one album there is.
fn survivor(c: &Covers) -> (String, PathBuf) {
    assert_eq!(c.w.count("SELECT COUNT(*) FROM albums"), 1);
    c.w.conn()
        .query_row("SELECT id, path FROM albums", [], |r| {
            Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?)))
        })
        .unwrap()
}

#[test]
fn a_rename_whose_event_was_lost_is_followed_at_the_next_start() {
    let mut c = Covers::on();
    let run = c.prepared(&[NIGHT]);
    let before = tracks_in(&c.dir(NIGHT));
    c.approve(&run);
    c.finished(&run);
    let old = c.id(NIGHT);
    let (id, dir) = renamed_unheard(&c, NIGHT, "Night Drive, renamed");
    assert_eq!(named(&c, &run), [(old.clone(), false)]);
    c.restart();
    assert_eq!(named(&c, &run), [(id.clone(), false)]);
    assert_eq!(
        Path::new(&stored(&c, &run).albums[0].path),
        musaic_scan::py_resolve(&dir)
    );
    // Another start, and the event after all: nothing more changes.
    let text = std::fs::read(record_path(&c, &run)).unwrap();
    c.restart();
    c.w.app.bus().publish(&Event::AlbumRenamed {
        old_album_id: old,
        new_album_id: id.clone(),
    });
    assert_eq!(std::fs::read(record_path(&c, &run)).unwrap(), text);

    let out = restore(&c, &run, &id).unwrap();
    assert!(all_restored(&out), "{out:?}");
    assert_eq!(out.sidecar, Some(FileRestore::Restored));
    assert_eq!(tracks_in(&dir), before);
}

#[test]
fn a_merge_whose_event_was_lost_is_followed_at_the_next_start() {
    // With both discs on the list, and with only the one merged away: the
    // database keeps a row of its own only in the second case.
    for written in [&[ONE, TWO][..], &[TWO]] {
        let (mut c, run, before) = discs(written);
        let one = c.id(ONE);
        folded_unheard(&c);
        assert!(named(&c, &run).iter().any(|a| *a == (one.clone(), false)) == (written.len() == 2));
        c.restart();
        let want: Vec<_> = written.iter().map(|t| (one.clone(), *t == TWO)).collect();
        assert_eq!(named(&c, &run), want);
        let text = std::fs::read(record_path(&c, &run)).unwrap();
        c.restart();
        assert_eq!(std::fs::read(record_path(&c, &run)).unwrap(), text);

        // The conversion is finished, this time heard, and all is put back.
        let (id, digest) = finding(&c);
        settled(|| c.w.app.ops().fixes().convert_multi_disc(id, &digest, None)).unwrap();
        let (album, dir) = survivor(&c);
        assert!(named(&c, &run).iter().all(|a| a.0 == album));
        let out = restore(&c, &run, &album).unwrap();
        assert!(all_restored(&out), "{out:?}");
        assert_eq!(tracks_in(&dir), before);
    }
}

// The conversion was carried through and none of its events arrived: the fold
// and then the new name of the folder.
#[test]
fn a_whole_conversion_not_heard_of_is_followed() {
    let (mut c, run, before) = discs(&[ONE, TWO]);
    convert_unheard(&c, None);
    let (album, dir) = survivor(&c);
    c.restart();
    assert_eq!(
        named(&c, &run),
        [(album.clone(), false), (album.clone(), true)]
    );
    assert!(all_restored(&restore(&c, &run, &album).unwrap()));
    assert_eq!(tracks_in(&dir), before);
}

// The fold was heard, the folder's rename after it was not: the entry of the
// merged disc has no row of its own and goes where the album goes.
#[test]
fn a_merged_disc_follows_the_album_it_is_part_of() {
    let (mut c, run, before) = discs(&[ONE, TWO]);
    let (one, two) = (c.id(ONE), c.id(TWO));
    convert_unheard(&c, Some(StopAt::AfterFold));
    c.w.app.bus().publish(&Event::AlbumRenamed {
        old_album_id: two,
        new_album_id: one.clone(),
    });
    assert_eq!(named(&c, &run), [(one.clone(), false), (one.clone(), true)]);
    convert_unheard(&c, None);
    let (album, dir) = survivor(&c);
    assert_ne!(album, one, "the folder has a new name");
    c.restart();
    assert_eq!(
        named(&c, &run),
        [(album.clone(), false), (album.clone(), true)]
    );
    assert!(all_restored(&restore(&c, &run, &album).unwrap()));
    assert_eq!(tracks_in(&dir), before);
}

// Before the fold nothing of it is so: both albums are there.
#[test]
fn a_conversion_stopped_before_the_fold_moves_no_record() {
    let (mut c, run, _) = discs(&[ONE, TWO]);
    let (one, two) = (c.id(ONE), c.id(TWO));
    convert_unheard(&c, Some(StopAt::AfterRecord));
    c.restart();
    assert_eq!(named(&c, &run), [(one, false), (two, false)]);
}

#[test]
fn an_album_nothing_tells_of_is_left_and_the_restore_says_so() {
    let mut c = Covers::on();
    let run = c.written(&[NIGHT]);
    let old = c.id(NIGHT);
    renamed_unheard(&c, NIGHT, "Night Drive, renamed");
    // The database's rows of old runs are dropped after some time.
    c.w.sql("DELETE FROM cover_run_albums; DELETE FROM cover_runs;");
    let files = c.files();
    c.restart();
    assert_eq!(named(&c, &run), [(old.clone(), false)]);
    match restore(&c, &run, &old) {
        Err(OpError::Conflict {
            details: Some(Details::CoverRule { reason }),
            message,
        }) => {
            assert_eq!(reason, "album_missing");
            assert!(message.contains("no album under the name"), "{message}");
        }
        other => panic!("not refused: {other:?}"),
    }
    assert_eq!(c.files(), files);
}

// A restored database can hold a row from before the rename the record knows.
#[test]
fn an_older_row_of_a_restored_database_does_not_move_the_record() {
    let mut c = Covers::on();
    let run = c.written(&[NIGHT]);
    let old = c.id(NIGHT);
    let made = settled(|| c.w.app.ops().database().create_snapshot()).unwrap();
    let (id, _) = renamed_unheard(&c, NIGHT, "Night Drive, renamed");
    c.w.app.bus().publish(&Event::AlbumRenamed {
        old_album_id: old.clone(),
        new_album_id: id.clone(),
    });
    settled(|| c.w.app.ops().database().restore_snapshot(&made.filename)).unwrap();
    c.restart();
    assert_eq!(named(&c, &run), [(id, false)]);
    // Named back outside the app: now the row and the folder say the same.
    std::fs::rename(c.w.lib.join("Night Drive, renamed"), c.dir(NIGHT)).unwrap();
    c.restart();
    assert_eq!(named(&c, &run), [(old, false)]);
}
