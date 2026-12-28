//! Restoring what a cover run wrote after the discs it wrote were gathered
//! into one album by the multi-disc conversion (spec 021). Invented albums;
//! nothing goes to the network.

mod common;
#[path = "common/cover_world.rs"]
mod cover;
#[path = "common/dispatch_world.rs"]
mod world;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use cover::{Covers, Flac};
use musaic_app::app::CoverPoint;
use musaic_app::ops::OpError;
use musaic_app::ops::cover_rule::{FileRestore, Restored};
use musaic_services::check_ops::ConversionPreview;
use musaic_services::cover_record::sha256;
use musaic_services::cover_write::Point;
use world::until;

const ONE: &str = "Long Set (Disc 1)";
const TWO: &str = "Long Set (Disc 2)";

fn track_name(n: u8) -> String {
    format!("{n:02} - Track {n}.flac")
}

/// How the discs' tracks are numbered before the conversion.
#[derive(Clone, Copy, PartialEq)]
enum Numbered {
    /// 1, 2 and 3, 4, with no disc tags: the conversion has only to move the
    /// second disc's files, and changes no byte of them.
    Through,
    /// 1, 2 and 1, 2, with disc tags: it renames and retags.
    PerDisc,
}

fn add_disc(c: &Covers, title: &str, disc: u8, numbered: Numbered) {
    let dir = c.dir(title);
    std::fs::create_dir_all(&dir).unwrap();
    for i in 1..=2u8 {
        let n = match numbered {
            Numbered::Through => i + 2 * (disc - 1),
            Numbered::PerDisc => i,
        };
        let mut flac: Flac = cover::track("Long Set", n);
        flac.audio.push(disc);
        if numbered == Numbered::PerDisc {
            flac.tags.push(("DISCNUMBER".into(), disc.to_string()));
        }
        flac.write(&dir.join(track_name(n)));
    }
}

/// Both discs are one release.
fn choose(c: &Covers) {
    c.w.sql(&format!(
        "UPDATE albums SET mb_release_mbid = '{}', mb_release_group_mbid = '{}',
             mb_anchor_chosen = 1",
        cover::release_of(ONE),
        cover::release_of("the group"),
    ));
    c.announce_choices();
}

fn settled<T>(mut ask: impl FnMut() -> Result<T, OpError>) -> Result<T, OpError> {
    until("the work gate", || match ask() {
        Err(OpError::Busy { .. }) => None,
        other => Some(other),
    })
}

fn finding(c: &Covers) -> i64 {
    until("the multi-disc finding", || {
        c.w.conn()
            .query_row(
                "SELECT id FROM check_findings WHERE check_id = 'multi-disc-layout'
                 AND resolved_at IS NULL",
                [],
                |r| r.get(0),
            )
            .ok()
    })
}

fn digest_of(preview: ConversionPreview) -> String {
    match preview {
        ConversionPreview::Derived { preview, .. } => preview.digest(),
        other => panic!("not derived: {other:?}"),
    }
}

/// Gather the discs: the surviving album's id and folder.
fn convert(c: &Covers) -> (String, PathBuf) {
    let id = finding(c);
    let done = settled(|| {
        let ops = c.w.app.ops();
        let digest = digest_of(ops.checks().conversion_preview(id).unwrap());
        ops.fixes().convert_multi_disc(id, &digest, None)
    })
    .unwrap();
    assert_eq!(c.w.count("SELECT COUNT(*) FROM albums"), 1, "{done:?}");
    let (album, path): (String, String) =
        c.w.conn()
            .query_row("SELECT id, path FROM albums", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
    (album, path.into())
}

fn restore(c: &Covers, run: &str, album: &str) -> Restored {
    settled(|| c.w.app.ops().cover_rule().restore(run, album)).unwrap()
}

/// By file name: a digest of each, so that a failure can be read.
fn bytes_in(dir: &std::path::Path) -> BTreeMap<String, String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (
                e.file_name().to_string_lossy().into_owned(),
                sha256(&std::fs::read(e.path()).unwrap()),
            )
        })
        .collect()
}

fn outcomes(c: &Covers, run: &str) -> Vec<Option<&'static str>> {
    c.detail(run).albums.iter().map(|a| a.outcome).collect()
}

/// Both discs written by one run: the run, and every track as it was.
fn both_written(numbered: Numbered) -> (Covers, String, BTreeMap<String, String>) {
    let c = Covers::on();
    c.image(ONE);
    add_disc(&c, ONE, 1, numbered);
    add_disc(&c, TWO, 2, numbered);
    let scan = c.w.scan_then(|_| choose(&c));
    let run = c.listed(&scan);
    let mut before = bytes_in(&c.dir(ONE));
    before.extend(bytes_in(&c.dir(TWO)));
    c.approve(&run);
    c.finished(&run);
    assert_eq!(outcomes(&c, &run), [Some("written"); 2]);
    (c, run, before)
}

#[test]
fn every_disc_of_a_merged_set_is_restored() {
    let (c, run, before) = both_written(Numbered::Through);
    let (album, dir) = convert(&c);
    assert_eq!(bytes_in(&dir).len(), 5, "four tracks and one cover");
    assert_eq!(outcomes(&c, &run), [Some("written"); 2]);

    let out = restore(&c, &run, &album);
    assert_eq!(out.files.len(), 4);
    assert!(out.files.iter().all(|f| f.1 == FileRestore::Restored));
    assert_eq!(out.sidecar, Some(FileRestore::Restored));
    assert_eq!(bytes_in(&dir), before);
    assert_eq!(outcomes(&c, &run), [Some("restored"); 2]);
    let summary = c.detail(&run).run;
    assert_eq!((summary.restorable, summary.recovery_bytes), (false, 0));
    // Again: nothing is left to do, and nothing is touched.
    std::fs::write(dir.join("cover.jpg"), b"mine").unwrap();
    let held = c.files();
    let again = restore(&c, &run, &album);
    assert!(again.files.iter().all(|f| f.1 == FileRestore::Restored));
    assert_eq!(c.files(), held);
}

#[test]
fn tracks_of_a_merged_set_renamed_since_are_restored() {
    let (c, run, before) = both_written(Numbered::Through);
    let (album, dir) = convert(&c);
    // One of each disc, and the second takes the name the first had.
    std::fs::rename(dir.join(track_name(1)), dir.join("first.flac")).unwrap();
    std::fs::rename(dir.join(track_name(3)), dir.join(track_name(1))).unwrap();
    let out = restore(&c, &run, &album);
    assert!(
        out.files.iter().all(|f| f.1 == FileRestore::Restored),
        "{out:?}"
    );
    let now = bytes_in(&dir);
    assert_eq!(now["first.flac"], before[&track_name(1)]);
    assert_eq!(now[&track_name(1)], before[&track_name(3)]);
    assert_eq!(now[&track_name(4)], before[&track_name(4)]);
    assert_eq!(outcomes(&c, &run), [Some("restored"); 2]);
}

/// A merged set in which a track of each disc has the other's name.
fn exchanged_across_discs() -> (Covers, String, BTreeMap<String, String>, String, PathBuf) {
    let (c, run, mut before) = both_written(Numbered::Through);
    let (album, dir) = convert(&c);
    std::fs::rename(dir.join(track_name(1)), dir.join("moving")).unwrap();
    std::fs::rename(dir.join(track_name(3)), dir.join(track_name(1))).unwrap();
    std::fs::rename(dir.join("moving"), dir.join(track_name(3))).unwrap();
    let first = before.remove(&track_name(1)).unwrap();
    let third = before.insert(track_name(3), first).unwrap();
    before.insert(track_name(1), third);
    (c, run, before, album, dir)
}

#[test]
fn tracks_of_two_discs_that_exchanged_names_are_restored() {
    let (c, run, want, album, dir) = exchanged_across_discs();
    let out = restore(&c, &run, &album);
    assert!(
        out.files.iter().all(|f| f.1 == FileRestore::Restored),
        "{out:?}"
    );
    assert_eq!(bytes_in(&dir), want);
    assert_eq!(outcomes(&c, &run), [Some("restored"); 2]);
}

#[test]
fn a_restore_across_discs_that_stopped_is_finished_by_another() {
    let (mut c, run, want, album, dir) = exchanged_across_discs();
    c.seams
        .then(|point| !matches!(point, CoverPoint::Restore(_, Point::Restored(_))));
    restore(&c, &run, &album);
    c.restart();
    let states: Vec<_> = c
        .detail(&run)
        .albums
        .iter()
        .flat_map(|a| a.files.clone())
        .map(|f| f.1)
        .collect();
    assert_eq!(states, ["restored", "written", "written", "written"]);
    restore(&c, &run, &album);
    assert_eq!(bytes_in(&dir), want);
    assert_eq!(outcomes(&c, &run), [Some("restored"); 2]);
}

// The conversion renumbers and retags the second disc, so its files are not
// what the run left; the first disc's old names now name other content or the
// same files with their disc tags gone.
#[test]
fn a_disc_the_conversion_retagged_is_left_and_named() {
    let (c, run, _) = both_written(Numbered::PerDisc);
    let (album, dir) = convert(&c);
    let mut held = bytes_in(&dir);
    let out = restore(&c, &run, &album);
    assert_eq!(out.files.len(), 4);
    assert!(
        out.files.iter().all(|f| f.1 != FileRestore::Restored),
        "{out:?}"
    );
    let now = bytes_in(&dir);
    held.remove("cover.jpg");
    assert!(
        held.iter()
            .all(|(name, bytes)| now.get(name) == Some(bytes))
    );
    assert_eq!(outcomes(&c, &run), [Some("partly_restored"); 2]);
}

// The cover the run made for the second disc went to the trash as a copy of
// the one the first disc already had: that one is the collector's.
#[test]
fn the_surviving_albums_own_cover_is_not_removed() {
    let c = Covers::on();
    c.image(ONE);
    add_disc(&c, TWO, 2, Numbered::Through);
    let scan = c.w.scan_then(|_| choose(&c));
    let run = c.listed(&scan);
    let before = bytes_in(&c.dir(TWO));
    c.approve(&run);
    c.finished(&run);
    let mine = std::fs::read(c.dir(TWO).join("cover.jpg")).unwrap();
    add_disc(&c, ONE, 1, Numbered::Through);
    std::fs::write(c.dir(ONE).join("cover.jpg"), &mine).unwrap();
    c.w.scan_then(|_| choose(&c));
    let (album, dir) = convert(&c);

    let out = restore(&c, &run, &album);
    assert!(out.files.iter().all(|f| f.1 == FileRestore::Restored));
    assert_eq!(out.sidecar, Some(FileRestore::LeftEdited));
    let now = bytes_in(&dir);
    assert_eq!(now.get("cover.jpg"), Some(&sha256(&mine)));
    for (name, bytes) in before {
        assert_eq!(now[&name], bytes, "{name}");
    }
    assert_eq!(outcomes(&c, &run), [Some("partly_restored")]);
}

#[test]
fn damaged_recovery_of_one_disc_restores_none_of_the_set() {
    let (c, run, _) = both_written(Numbered::Through);
    let (album, _) = convert(&c);
    let lead = c.w.scratch.config.join("cover-runs").join(&run);
    std::fs::write(lead.join("1").join("0.lead"), b"not what was kept").unwrap();
    let before = c.files();
    let out = restore(&c, &run, &album);
    assert!(out.damaged);
    assert!(out.files.iter().all(|f| f.1 != FileRestore::Restored));
    assert_eq!(c.files(), before);
    assert_eq!(outcomes(&c, &run), [Some("written"); 2]);
}

/// A restore of the merged set that stopped as a process that died would,
/// after `n` files, and the app started again.
fn stopped_after(n: usize) -> (Covers, String, BTreeMap<String, String>, String, PathBuf) {
    let (mut c, run, before) = both_written(Numbered::Through);
    let (album, dir) = convert(&c);
    let left = std::sync::atomic::AtomicUsize::new(n);
    c.seams.then(move |point| {
        !matches!(point, CoverPoint::Restore(_, Point::Restored(_)))
            || left.fetch_sub(1, Ordering::SeqCst) > 1
    });
    restore(&c, &run, &album);
    c.restart();
    assert!(c.w.app.gate().album_slot(&[&album]).is_none(), "held");
    (c, run, before, album, dir)
}

#[test]
fn a_restore_of_the_set_that_stopped_is_finished_by_another() {
    for n in [1, 3] {
        let (c, run, before, album, dir) = stopped_after(n);
        restore(&c, &run, &album);
        assert_eq!(bytes_in(&dir), before, "{n}");
        assert_eq!(outcomes(&c, &run), [Some("restored"); 2], "{n}");
    }
}

#[test]
fn keeping_a_merged_set_as_it_is_ends_the_hold_of_every_disc() {
    for n in [1, 3] {
        let (c, run, _, album, _) = stopped_after(n);
        let before = c.files();
        settled(|| c.w.app.ops().cover_rule().keep(&run, &album)).unwrap();
        assert!(c.w.app.gate().album_slot(&[&album]).is_some(), "{n}");
        assert_eq!(c.files(), before);
    }
}

#[test]
fn a_disc_left_in_between_refuses_the_conversion() {
    let c = Covers::on();
    c.image(ONE);
    add_disc(&c, ONE, 1, Numbered::Through);
    add_disc(&c, TWO, 2, Numbered::Through);
    let scan = c.w.scan_then(|_| choose(&c));
    let run = c.listed(&scan);
    let (second, path) = (c.id(TWO), c.dir(TWO).join(track_name(4)));
    let done = AtomicBool::new(false);
    c.seams.then(move |point| {
        if let CoverPoint::Write(album, Point::Renamed(0)) = point
            && *album == second
            && !done.swap(true, Ordering::SeqCst)
        {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes.extend_from_slice(b"edited elsewhere");
            std::fs::write(&path, &bytes).unwrap();
        }
        true
    });
    c.approve(&run);
    c.finished(&run);
    let id = finding(&c);
    let before = c.files();
    let ask = || {
        let ops = c.w.app.ops();
        let digest = digest_of(ops.checks().conversion_preview(id).unwrap());
        ops.fixes().convert_multi_disc(id, &digest, None).map(drop)
    };
    let got = settled(ask);
    assert!(matches!(got, Err(OpError::Conflict { .. })), "{got:?}");
    assert_eq!(c.files(), before);
    let two = c.id(TWO);
    settled(|| c.w.app.ops().cover_rule().keep(&run, &two)).unwrap();
    convert(&c);
}

// The set is merged between two turns: the disc whose album is no more is not
// written, and the survivor is not what the list showed.
#[test]
fn a_disc_merged_away_before_its_turn_is_gone() {
    let c = Covers::on();
    c.image(ONE);
    add_disc(&c, ONE, 1, Numbered::Through);
    add_disc(&c, TWO, 2, Numbered::Through);
    let scan = c.w.scan_then(|_| choose(&c));
    let run = c.listed(&scan);
    finding(&c);
    let (at, on) = (
        std::sync::Arc::new(AtomicBool::new(false)),
        std::sync::Arc::new(AtomicBool::new(false)),
    );
    let (parked, go) = (at.clone(), on.clone());
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Turn(_)) && !at.swap(true, Ordering::SeqCst) {
            until("the conversion", || on.load(Ordering::SeqCst).then_some(()));
        }
        true
    });
    c.approve(&run);
    until("the first turn", || {
        parked.load(Ordering::SeqCst).then_some(())
    });
    convert(&c);
    let before = c.files();
    go.store(true, Ordering::SeqCst);
    c.finished(&run);
    let mut found = outcomes(&c, &run);
    found.sort();
    assert_eq!(found, [Some("gone"), Some("left_out")]);
    assert_eq!(c.files(), before);
}
