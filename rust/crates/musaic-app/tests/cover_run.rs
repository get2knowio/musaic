//! The approved run of the cover rule (spec 021): what it writes, what stops
//! it, what a crash leaves, and what an album it has left in between refuses.
//! Invented albums; nothing goes to the network.

mod common;
#[path = "common/cover_world.rs"]
mod cover;
#[path = "common/dispatch_world.rs"]
mod world;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cover::{Covers, TRACKS, folder, track};
use musaic_app::app::CoverPoint;
use musaic_app::ops::OpError;
use musaic_app::ops::apply::ApplyChanges;
use musaic_app::ops::cover_rule::{RunState, Scope};
use musaic_db::cover_runs::{self, Reason};
use musaic_events::{Event, Subscriber, Topic};
use musaic_services::analyze::AnalysisKind;
use musaic_services::cover_write::Point;
use world::until;

fn left(reason: &str) -> (Option<&'static str>, Option<String>) {
    (Some("left_out"), Some(reason.to_string()))
}

fn written() -> (Option<&'static str>, Option<String>) {
    (Some("written"), None)
}

/// The files of an album, without their times.
fn others(c: &Covers, but: &str) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let dir = c.dir(but);
    c.files()
        .into_iter()
        .filter(|(path, _)| !path.starts_with(&dir))
        .collect()
}

/// Every column of every album row but one album's.
fn rows(c: &Covers, but: &str) -> Vec<String> {
    let conn = c.w.conn();
    let columns: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('albums')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let all = columns
        .iter()
        .map(|c| format!("quote({c})"))
        .collect::<Vec<_>>()
        .join(" || ',' || ");
    conn.prepare(&format!(
        "SELECT {all} FROM albums WHERE dir_name <> ?1 ORDER BY id"
    ))
    .unwrap()
    .query_map([folder(but)], |r| r.get(0))
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

fn open_cover_findings(c: &Covers, title: &str) -> i64 {
    let id = c.id(title);
    c.w.count(&format!(
        "SELECT COUNT(*) FROM check_findings WHERE album_id = '{id}'
         AND check_id = 'no-cover-art' AND resolved_at IS NULL AND ignored_at IS NULL"
    ))
}

/// Six albums of which one qualifies.
fn six() -> (Covers, String) {
    let c = Covers::on();
    let titles = [
        "Good",
        "With Art",
        "Has Folder Image",
        "Undecided",
        "No Image",
        "Another Image",
    ];
    for title in titles {
        c.add(title);
    }
    for title in ["Good", "With Art", "Has Folder Image", "Another Image"] {
        c.image(title);
    }
    let mut art = track("With Art", 2);
    art.picture = Some(3);
    art.write(&c.dir("With Art").join(TRACKS[1]));
    std::fs::write(c.dir("Has Folder Image").join("folder.jpg"), b"x").unwrap();
    std::fs::write(c.dir("Another Image").join("front.png"), b"x").unwrap();
    let scan = c.w.scan_then(|_| {
        for title in [
            "Good",
            "With Art",
            "Has Folder Image",
            "No Image",
            "Another Image",
        ] {
            c.choose(title);
        }
    });
    let run = c.listed(&scan);
    (c, run)
}

#[test]
fn six_albums_one_qualifies_and_only_it_changes() {
    let (c, run) = six();
    let before = (others(&c, "Good"), rows(&c, "Good"));
    let sizes: Vec<_> = TRACKS
        .iter()
        .map(|t| std::fs::read(c.dir("Good").join(t)).unwrap())
        .collect();
    assert_eq!(c.detail(&run).run.counts.eligible, 1);
    c.approve(&run);
    c.finished(&run);
    assert!(c.has_cover("Good"));
    assert_eq!(c.outcome(&run, "Good"), written());
    assert_eq!((others(&c, "Good"), rows(&c, "Good")), before);
    for (i, t) in TRACKS.iter().enumerate() {
        let now = std::fs::read(c.dir("Good").join(t)).unwrap();
        // The audio, at the end of each file, is untouched.
        let audio = track("Good", i as u8 + 1).audio;
        assert!(now.ends_with(&audio), "{t}");
        assert!(now.len() > sizes[i].len() - 1024);
        for (field, value) in track("Good", i as u8 + 1).tags {
            let comment = format!("{field}={value}").into_bytes();
            assert!(
                now.windows(comment.len()).any(|w| w == comment),
                "{t}: {field}"
            );
        }
    }
}

#[test]
fn the_written_album_is_no_longer_without_a_cover() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    until("the finding", || {
        (open_cover_findings(&c, "Night Drive") == 1).then_some(())
    });
    c.approve(&run);
    c.finished(&run);
    until("the finding to be resolved", || {
        (open_cover_findings(&c, "Night Drive") == 0).then_some(())
    });
}

#[test]
fn an_album_left_out_stays_in_review_as_before() {
    let c = Covers::on();
    c.add("Undecided");
    let run = c.prepared(&["Night Drive"]);
    until("the finding", || {
        (open_cover_findings(&c, "Undecided") == 1).then_some(())
    });
    c.approve(&run);
    c.finished(&run);
    until("the reruns", || {
        (open_cover_findings(&c, "Night Drive") == 0).then_some(())
    });
    assert_eq!(open_cover_findings(&c, "Undecided"), 1);
}

#[test]
fn an_earlier_album_of_another_waiting_list_is_left_out_at_its_turn() {
    let c = Covers::on();
    let first = c.prepared(&["Night Drive"]);
    let second = c.w.app.ops().cover_rule().prepare(&Scope::Library).unwrap();
    c.run_in(&second, RunState::AwaitingApproval);
    c.approve(&first);
    c.finished(&first);
    let after = c.files();
    c.approve(&second);
    c.finished(&second);
    assert_eq!(c.outcome(&second, "Night Drive").0, Some("left_out"));
    assert_eq!(c.files(), after);
}

/// Change one thing between the list and the turn: nothing of the album is
/// written, for `reason`.
fn changed(reason: &str, change: impl FnOnce(&Covers)) {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let digest = c.detail(&run).digest.unwrap();
    change(&c);
    let before = c.files();
    let rule = c.w.app.ops();
    // What a change of the database itself shows is refused at the approval;
    // everything else at the turn.
    rule.cover_rule().approve(&run, &digest, None).unwrap();
    c.finished(&run);
    assert_eq!(c.outcome(&run, "Night Drive"), left(reason));
    assert_eq!(c.files(), before, "{reason}");
}

#[test]
fn embedded_art_on_one_track() {
    changed("embedded_art", |c| {
        let mut art = track("Night Drive", 2);
        art.picture = Some(3);
        art.write(&c.dir("Night Drive").join(TRACKS[1]));
    });
}

#[test]
fn an_existing_sidecar() {
    changed("cover_file_present", |c| {
        std::fs::write(c.dir("Night Drive").join("cover.jpg"), b"mine").unwrap();
    });
}

#[test]
fn a_stale_image() {
    changed("image_changed", |c| {
        let images = c.w.scratch.config.join("cover-images");
        for entry in std::fs::read_dir(images).unwrap() {
            std::fs::write(entry.unwrap().path(), b"other bytes").unwrap();
        }
    });
}

#[test]
fn a_read_only_target() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    // A folder's mode is read even where the process may write anyway; the
    // Windows attribute is the track's.
    let target = if cfg!(unix) {
        c.dir("Night Drive")
    } else {
        c.dir("Night Drive").join(TRACKS[1])
    };
    let mut permissions = std::fs::metadata(&target).unwrap().permissions();
    let was = permissions.clone();
    permissions.set_readonly(true);
    std::fs::set_permissions(&target, permissions).unwrap();
    let before = c.files();
    c.approve(&run);
    c.finished(&run);
    assert_eq!(c.outcome(&run, "Night Drive"), left("not_writable"));
    assert_eq!(c.files(), before);
    std::fs::set_permissions(&target, was).unwrap();
}

#[test]
fn exhausted_recovery_storage() {
    changed("insufficient_recovery_capacity", |c| {
        c.seams.free.store(0, Ordering::SeqCst);
    });
}

#[test]
fn a_replaced_file() {
    changed("content_changed", |c| {
        track("Night Drive", 7).write(&c.dir("Night Drive").join(TRACKS[1]));
    });
}

#[test]
fn another_release_chosen() {
    changed("release_changed", |c| {
        c.w.sql(&format!(
            "UPDATE albums SET mb_release_mbid = '{}'",
            cover::release_of("another")
        ));
    });
}

#[test]
fn a_missing_album() {
    changed("missing", |c| {
        c.w.sql("UPDATE albums SET missing_since = '2030-01-01T00:00:00Z'");
    });
}

#[test]
fn an_album_a_save_took() {
    changed("held", |c| c.w.convert(&folder("Night Drive")));
}

#[test]
fn a_merged_or_removed_album_is_gone() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive", "Day Drive"]);
    let day = c.id("Day Drive");
    let before = c.bytes("Day Drive");
    let digest = c.detail(&run).digest.unwrap();
    let app = c.w.app.clone();
    // The row goes after the approval, before the turn.
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Turn(_)) {
            let sql = format!("DELETE FROM albums WHERE id = '{day}'");
            musaic_db::open_connection(app.db_path())
                .unwrap()
                .execute_batch(&sql)
                .unwrap();
        }
        true
    });
    c.w.app
        .ops()
        .cover_rule()
        .approve(&run, &digest, None)
        .unwrap();
    c.finished(&run);
    assert_eq!(c.outcome(&run, "Day Drive").0, Some("gone"));
    assert_eq!(c.bytes("Day Drive"), before);
}

/// An album in a folder its tags do not name, listed; and what renames the
/// folder as the finding proposes.
fn misnamed() -> (
    Covers,
    String,
    PathBuf,
    impl Fn(&musaic_app::App) -> bool + Send,
) {
    let c = Covers::on();
    c.add("Night Drive");
    c.image("Night Drive");
    let old = c.w.lib.join("Legacy Name");
    std::fs::rename(c.dir("Night Drive"), &old).unwrap();
    let scan = c.w.scan_then(|c2| {
        c2.sql(&format!(
            "UPDATE albums SET mb_release_mbid = '{}', mb_anchor_chosen = 1",
            cover::release_of("Night Drive")
        ));
        c.announce_choices();
    });
    let run = c.listed(&scan);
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
    let renamed = c.w.lib.join(&dir.new);
    let rename = move |app: &musaic_app::App| {
        let entry = musaic_app::ops::fixes::PlanEntry {
            old: dir.old.clone(),
            new: dir.new.clone(),
        };
        app.ops()
            .fixes()
            .apply_filename_rename(finding, &[], Some(&entry))
            .is_ok()
    };
    (c, run, renamed, rename)
}

#[test]
fn a_renamed_album_with_the_same_content_is_written() {
    let (c, run, renamed, rename) = misnamed();
    until("the rename", || rename(&c.w.app).then_some(()));
    assert!(renamed.is_dir());
    c.approve(&run);
    c.finished(&run);
    assert_eq!(c.detail(&run).run.counts.written, 1);
    assert!(renamed.join("cover.jpg").is_file());
}

#[test]
fn an_album_renamed_as_its_turn_begins_is_written_and_not_gone() {
    let (c, run, renamed, rename) = misnamed();
    let app = c.w.app.clone();
    let done = AtomicBool::new(false);
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Turn(_)) && !done.swap(true, Ordering::SeqCst) {
            until("the rename", || rename(&app).then_some(()));
        }
        true
    });
    c.approve(&run);
    c.finished(&run);
    let counts = c.detail(&run).run.counts;
    assert_eq!((counts.written, counts.gone), (1, 0));
    assert!(renamed.join("cover.jpg").is_file());
}

#[test]
fn a_lapsed_consent() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let before = c.files();
    let app = c.w.app.clone();
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Turn(_)) {
            app.ops().cover_rule().deactivate().unwrap();
        }
        true
    });
    c.approve(&run);
    c.finished(&run);
    assert_eq!(c.outcome(&run, "Night Drive"), left("consent_ended"));
    assert_eq!(c.files(), before);
}

/// Change the second track just after the first is written.
fn edit_the_second_track(c: &Covers, title: &str) -> Arc<Mutex<Vec<u8>>> {
    let path = c.dir(title).join(TRACKS[1]);
    let edited: Arc<Mutex<Vec<u8>>> = Arc::default();
    let keep = edited.clone();
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Write(_, Point::Renamed(0))) {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes.extend_from_slice(b"edited elsewhere");
            std::fs::write(&path, &bytes).unwrap();
            *keep.lock().unwrap() = bytes;
        }
        true
    });
    edited
}

/// A run over one album that leaves it partly done.
fn partly_done() -> (Covers, String) {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    edit_the_second_track(&c, "Night Drive");
    c.approve(&run);
    c.finished(&run);
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("partly_done"));
    (c, run)
}

#[test]
fn an_external_edit_after_the_first_track_leaves_the_album_partly_done() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let edited = edit_the_second_track(&c, "Night Drive");
    c.approve(&run);
    c.finished(&run);
    let album = c.album(&run, "Night Drive");
    assert_eq!(album.outcome, Some("partly_done"));
    assert_eq!(album.files[0].1, "written");
    assert_eq!(
        std::fs::read(c.dir("Night Drive").join(TRACKS[1])).unwrap(),
        *edited.lock().unwrap()
    );
    assert!(!c.dir("Night Drive").join("cover.jpg").exists());
    assert!(c.w.app.gate().album_slot(&[&c.id("Night Drive")]).is_none());
}

/// Two albums listed, with something done when the first is written.
fn after_the_first(then: impl Fn(&musaic_app::App, &str) + Send + 'static) -> (Covers, String) {
    let c = Covers::on();
    let run = c.prepared(&["Day Drive", "Night Drive"]);
    let (app, id) = (c.w.app.clone(), run.clone());
    let done = AtomicBool::new(false);
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Written(_)) && !done.swap(true, Ordering::SeqCst) {
            then(&app, &id);
        }
        true
    });
    (c, run)
}

fn one_written(c: &Covers) -> usize {
    ["Day Drive", "Night Drive"]
        .iter()
        .filter(|t| c.has_cover(t))
        .count()
}

#[test]
fn a_pause_starts_no_later_album_and_resume_goes_on() {
    let (c, run) = after_the_first(|app, _| {
        app.ops().cover_rule().pause().unwrap();
    });
    c.approve(&run);
    until("the first album", || (one_written(&c) == 1).then_some(()));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(one_written(&c), 1);
    assert_eq!(c.detail(&run).run.state, RunState::Running);
    c.w.app.ops().cover_rule().resume().unwrap();
    c.finished(&run);
    assert_eq!(one_written(&c), 2);
}

/// The run ends after one album, the other left for `reason`.
fn ends_after_one(reason: &str, then: impl Fn(&musaic_app::App, &str) + Send + 'static) {
    let (c, run) = after_the_first(then);
    c.approve(&run);
    c.finished(&run);
    assert_eq!(one_written(&c), 1);
    let detail = c.detail(&run);
    assert_eq!(
        (detail.run.counts.written, detail.run.counts.left_out),
        (1, 1)
    );
    assert!(
        detail
            .albums
            .iter()
            .any(|a| a.reason.as_deref() == Some(reason)),
        "{detail:?}"
    );
    assert_eq!(detail.run.reason.as_deref(), Some(reason));
}

#[test]
fn a_lapse_stops_before_the_next_album() {
    ends_after_one("consent_ended", |app, _| {
        app.ops().settings().set_cleanup_mode("manual").unwrap();
    });
}

#[test]
fn stop_ends_the_run_and_names_the_rest() {
    ends_after_one("stopped", |app, run| {
        app.ops().cover_rule().stop(run).unwrap();
    });
}

#[test]
fn turning_the_rule_off_stops_it() {
    ends_after_one("consent_ended", |app, _| {
        app.ops().cover_rule().deactivate().unwrap();
    });
}

/// Approve with the run parked before its second album, do `meanwhile`, and
/// let it go.
fn between_two_albums(meanwhile: impl FnOnce(&Covers, &str)) {
    let c = Covers::on();
    let run = c.prepared(&["Day Drive", "Night Drive"]);
    let parked = Arc::new(AtomicBool::new(false));
    let go = Arc::new(AtomicBool::new(false));
    let (at, on) = (parked.clone(), go.clone());
    let turns = std::sync::atomic::AtomicUsize::new(0);
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Turn(_)) && turns.fetch_add(1, Ordering::SeqCst) == 1 {
            at.store(true, Ordering::SeqCst);
            while !on.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        true
    });
    c.approve(&run);
    until("the second turn", || {
        parked.load(Ordering::SeqCst).then_some(())
    });
    meanwhile(&c, &run);
    go.store(true, Ordering::SeqCst);
    c.finished(&run);
    assert_eq!(one_written(&c), 2);
}

#[test]
fn a_scan_or_restore_between_two_albums_is_let_in() {
    between_two_albums(|c, _| {
        let restore = common::hold_restore(&c.w.app);
        drop(restore);
    });
    between_two_albums(|c, _| {
        c.w.scan_as(true);
    });
}

/// Wait until the run has looked at an album's turn `n` times: whatever the
/// ones before the last came to is over.
fn turns(c: &Covers, n: usize) {
    until("the turns", || {
        let points = c.seams.points.lock().unwrap();
        let seen = points
            .iter()
            .filter(|p| matches!(p, CoverPoint::Turn(_)))
            .count();
        (seen >= n).then_some(())
    });
}

// A scan that starts while the album is being looked at read its row before
// the write: the album waits, unwritten.
#[test]
fn a_scan_that_starts_during_the_turn_is_waited_for() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let before = c.files();
    let gate = c.w.scan_gate.clone();
    gate.0.store(true, Ordering::SeqCst);
    let (app, seams) = (c.w.app.clone(), c.seams.clone());
    let asked = AtomicBool::new(false);
    let at_album = gate.clone();
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Turn(_)) && !asked.swap(true, Ordering::SeqCst) {
            let (app, gate) = (app.clone(), at_album.clone());
            // The free space is read after the turn found no scan running. The
            // turn goes on once the scan has the album: one that first asks
            // what is held when the turn has recorded its write leaves the
            // album alone, and has nothing to wait at.
            *seams.at_space.lock().unwrap() = Some(Box::new(move || {
                app.ops().scan().start(true).unwrap();
                until("the scan at the album", || {
                    gate.1.load(Ordering::SeqCst).then_some(())
                });
            }));
        }
        true
    });
    c.approve(&run);
    turns(&c, 3);
    assert!(c.w.app.scan().is_running());
    assert_eq!(c.files(), before);
    assert_eq!(c.outcome(&run, "Night Drive"), (Some("eligible"), None));
    gate.0.store(false, Ordering::SeqCst);
    c.finished(&run);
    assert_eq!(c.outcome(&run, "Night Drive"), written());
}

// A folder that cannot be listed says nothing about its files: a start on an
// absent drive must not settle what the run did, or forget what it kept.
#[test]
fn an_interrupted_album_whose_folder_is_away_at_the_start_is_read_back_later() {
    let mut c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let id = c.id("Night Drive");
    let before = c.bytes("Night Drive");
    let died = Arc::new(AtomicBool::new(false));
    let at = died.clone();
    c.seams.then(move |p| {
        let stop = matches!(p, CoverPoint::Write(_, Point::Renamed(0)));
        at.fetch_or(stop, Ordering::SeqCst);
        !stop
    });
    c.approve(&run);
    until("the point", || died.load(Ordering::SeqCst).then_some(()));
    let away = c.w.scratch.tmp.path().join("aside");
    std::fs::rename(c.dir("Night Drive"), &away).unwrap();
    c.restart();
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("writing"));
    std::fs::rename(&away, c.dir("Night Drive")).unwrap();
    until("the work gate", || {
        c.w.app.ops().cover_rule().restore(&run, &id).ok()
    });
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("restored"));
    assert_eq!(c.bytes("Night Drive"), before);
}

#[test]
fn an_absent_library_folder_is_waited_for_and_marks_nothing() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let away = c.w.lib.with_extension("away");
    let (lib, to) = (c.w.lib.clone(), away.clone());
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Turn(_)) && lib.exists() {
            std::fs::rename(&lib, &to).unwrap();
        }
        true
    });
    c.approve(&run);
    until("a turn with the folder away", || {
        away.exists().then_some(())
    });
    turns(&c, 3);
    assert_eq!(c.detail(&run).run.state, RunState::Running);
    assert_eq!(
        c.w.count("SELECT COUNT(*) FROM albums WHERE missing_since IS NOT NULL"),
        0
    );
    *c.seams.act.lock().unwrap() = None;
    std::fs::rename(&away, &c.w.lib).unwrap();
    c.finished(&run);
    assert!(c.has_cover("Night Drive"));
}

#[test]
fn quitting_finishes_the_album_in_hand_and_starts_no_other() {
    let mut c = Covers::on();
    let run = c.prepared(&["Day Drive", "Night Drive"]);
    let app = c.w.app.clone();
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Write(_, Point::TracksDone)) {
            app.begin_shutdown();
        }
        true
    });
    c.approve(&run);
    until("the album in hand", || (one_written(&c) == 1).then_some(()));
    c.restart();
    assert_eq!(one_written(&c), 1);
    let detail = c.detail(&run);
    assert_eq!(detail.run.state, RunState::Interrupted);
    assert_eq!(
        (detail.run.counts.written, detail.run.counts.left_out),
        (1, 1)
    );
}

/// Approve and die at `point`, then start again.
fn crashed(point: Point) -> (Covers, String, String) {
    let mut c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let digest = c.detail(&run).digest.unwrap();
    let died = Arc::new(AtomicBool::new(false));
    let at = died.clone();
    c.seams.then(move |p| {
        if matches!(p, CoverPoint::Write(_, seen) if *seen == point) {
            at.store(true, Ordering::SeqCst);
            return false;
        }
        true
    });
    c.approve(&run);
    until("the point", || died.load(Ordering::SeqCst).then_some(()));
    let left = c.bytes("Night Drive");
    c.restart();
    until("the refresh", || (!refresh_owed(&c, &run)).then_some(()));
    assert_eq!(c.detail(&run).run.state, RunState::Interrupted);
    assert_eq!(c.bytes("Night Drive"), left, "nothing is written again");
    let got = c.w.app.ops().cover_rule().approve(&run, &digest, None);
    assert!(matches!(got, Err(OpError::Conflict { .. })), "{got:?}");
    assert_eq!(c.bytes("Night Drive"), left);
    (c, run, digest)
}

fn files_of(c: &Covers, run: &str) -> Vec<&'static str> {
    let album = c.album(run, "Night Drive");
    album
        .files
        .iter()
        .map(|f| f.1)
        .chain(album.sidecar)
        .collect()
}

#[test]
fn a_crash_after_a_track() {
    let (c, run, _) = crashed(Point::Renamed(0));
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("partly_done"));
    assert_eq!(files_of(&c, &run), ["written", "recovery_kept"]);
}

#[test]
fn a_crash_after_all_tracks() {
    let (c, run, _) = crashed(Point::TracksDone);
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("partly_done"));
    assert_eq!(files_of(&c, &run), ["written", "written"]);
}

#[test]
fn a_crash_after_the_sidecar() {
    let (c, run, _) = crashed(Point::SidecarDone);
    assert_eq!(c.outcome(&run, "Night Drive"), written());
    assert_eq!(files_of(&c, &run), ["written", "written", "written"]);
}

#[test]
fn a_crash_during_a_restore() {
    let mut c = Covers::on();
    let run = c.written(&["Night Drive"]);
    let id = c.id("Night Drive");
    let died = Arc::new(AtomicBool::new(false));
    let at = died.clone();
    c.seams.then(move |p| {
        if matches!(p, CoverPoint::Restore(_, Point::Restored(0))) {
            at.store(true, Ordering::SeqCst);
            return false;
        }
        true
    });
    until("the work gate", || {
        c.w.app.ops().cover_rule().restore(&run, &id).ok()
    });
    assert!(died.load(Ordering::SeqCst));
    let left = c.bytes("Night Drive");
    c.restart();
    assert_eq!(c.bytes("Night Drive"), left, "nothing is written again");
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("partly_done"));
    assert_eq!(files_of(&c, &run), ["restored", "written", "written"]);
}

#[test]
fn a_partly_done_album_refuses_every_other_writer() {
    let (c, _) = partly_done();
    let id = c.id("Night Drive");
    let before = c.files();
    let gate = c.w.app.gate();
    assert!(gate.album_slot(&[&id]).is_none(), "every writer asks here");
    let changes = ApplyChanges {
        suggestions: vec![("title".into(), "Other".into())],
        ..ApplyChanges::default()
    };
    let got =
        c.w.app
            .ops()
            .apply()
            .prepare_changes(&id, &changes)
            .map(drop);
    assert!(matches!(got, Err(OpError::Conflict { .. })), "{got:?}");
    let got =
        c.w.app
            .ops()
            .analyze()
            .prepare(&id, AnalysisKind::Bpm)
            .map(drop);
    assert!(matches!(got, Err(OpError::Conflict { .. })), "{got:?}");
    let got =
        c.w.app
            .ops()
            .tags()
            .add_album_tag(&id, "kept", None)
            .map(drop);
    assert!(matches!(got, Err(OpError::Conflict { .. })), "{got:?}");
    assert_eq!(c.files(), before);
    // After a restart too.
    let mut c = c;
    c.restart();
    assert!(c.w.app.gate().album_slot(&[&id]).is_none());
}

#[test]
fn a_scan_keeps_its_row() {
    let (c, _) = partly_done();
    let id = c.id("Night Drive");
    let row = |c: &Covers| rows(c, "nothing");
    c.w.scan_as(true);
    let kept = row(&c);
    std::fs::write(
        c.dir("Night Drive").join("03 - Track 3.flac"),
        track("Night Drive", 3).bytes(),
    )
    .unwrap();
    c.w.scan_as(true);
    assert_eq!(row(&c), kept);
    assert_eq!(c.id("Night Drive"), id);
}

#[test]
fn keeping_it_as_it_is_ends_the_hold() {
    let (c, run) = partly_done();
    let id = c.id("Night Drive");
    let before = c.files();
    let summary = until("the work gate", || {
        c.w.app.ops().cover_rule().keep(&run, &id).ok()
    });
    assert_eq!(summary.counts.partly_done, 1);
    assert!(summary.restorable && summary.recovery_bytes > 0);
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("kept"));
    assert_eq!(c.files(), before);
    assert!(c.w.app.gate().album_slot(&[&id]).is_some());
    let again = c.w.app.ops().cover_rule().keep(&run, &id);
    assert!(matches!(again, Err(OpError::Conflict { .. })), "{again:?}");
}

#[test]
fn restoring_ends_the_hold() {
    let (c, run) = partly_done();
    let id = c.id("Night Drive");
    until("the work gate", || {
        c.w.app.ops().cover_rule().restore(&run, &id).ok()
    });
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("partly_restored"));
    assert!(c.w.app.gate().album_slot(&[&id]).is_some());
}

#[test]
fn removing_the_album_ends_the_hold() {
    let (c, run) = partly_done();
    let id = c.id("Night Drive");
    std::fs::rename(c.dir("Night Drive"), c.w.scratch.tmp.path().join("aside")).unwrap();
    c.w.scan_as(true);
    assert_eq!(
        c.w.count("SELECT COUNT(*) FROM albums WHERE missing_since IS NOT NULL"),
        1
    );
    until("the removal", || {
        c.w.app.ops().library().remove_album(&id).ok()
    });
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("kept"));
}

#[test]
fn a_partly_done_album_cannot_qualify_until_it_is_restored() {
    let (c, _) = partly_done();
    let rule = c.w.app.ops();
    let held = rule.cover_rule().assess(&c.id("Night Drive")).unwrap();
    assert_eq!(
        held,
        musaic_app::ops::cover_rule::Assessment::Left(Reason::Held)
    );
}

fn events(c: &Covers) -> Arc<Mutex<Vec<Event>>> {
    let seen: Arc<Mutex<Vec<Event>>> = Arc::default();
    let log = seen.clone();
    c.w.app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |e| {
            log.lock().unwrap().push(e.clone());
            Ok(())
        })
        .priority(500)
        .name("cover_run_recorder"),
    );
    seen
}

fn refresh_owed(c: &Covers, run: &str) -> bool {
    let path =
        c.w.scratch
            .config
            .join("cover-runs")
            .join(format!("{run}.json"));
    let text = std::fs::read_to_string(path).unwrap();
    text.contains("\"refresh_owed\":true") || text.contains("\"refresh_owed\": true")
}

#[test]
fn each_written_album_publishes_its_cover_and_tags_change() {
    let c = Covers::on();
    let run = c.prepared(&["Day Drive", "Night Drive"]);
    let seen = events(&c);
    c.approve(&run);
    c.finished(&run);
    until("the refresh", || (!refresh_owed(&c, &run)).then_some(()));
    let seen = seen.lock().unwrap().clone();
    let mut last_write = 0;
    for title in ["Day Drive", "Night Drive"] {
        let id = c.id(title);
        let at = seen
            .iter()
            .position(|e| matches!(e, Event::AlbumCoverChanged { album_id } if *album_id == id))
            .unwrap_or_else(|| panic!("no cover change of {title}"));
        assert!(
            seen.iter()
                .any(|e| matches!(e, Event::AlbumTagsChanged { album_id, .. } if *album_id == id))
        );
        last_write = last_write.max(at);
    }
    assert!(
        seen[last_write..]
            .iter()
            .any(|e| matches!(e, Event::BulkBatchCompleted))
    );
}

#[test]
fn a_finished_run_owes_no_refresh() {
    // At its end, at a pause, and at the start after a crash.
    let c = Covers::on();
    let run = c.written(&["Night Drive"]);
    until("the refresh", || (!refresh_owed(&c, &run)).then_some(()));

    let (c, run) = after_the_first(|app, _| {
        app.ops().cover_rule().pause().unwrap();
    });
    let seen = events(&c);
    c.approve(&run);
    until("the first album", || (one_written(&c) == 1).then_some(()));
    until("the refresh while paused", || {
        (!refresh_owed(&c, &run)).then_some(())
    });
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, Event::BulkBatchCompleted))
    );

    // `crashed` waits for the refresh after the restart.
    crashed(Point::Renamed(0));
}

#[test]
fn a_crash_leaves_no_temporary_file_after_the_next_start() {
    let mut c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let died = Arc::new(AtomicBool::new(false));
    let at = died.clone();
    c.seams.then(move |p| {
        if matches!(p, CoverPoint::Write(_, Point::Renamed(0))) {
            at.store(true, Ordering::SeqCst);
            return false;
        }
        true
    });
    c.approve(&run);
    until("the point", || died.load(Ordering::SeqCst).then_some(()));
    let dir = c.dir("Night Drive");
    let left = [
        musaic_tags::add_picture::temporary(&dir.join(TRACKS[1])),
        dir.join(".cover.jpg.musaic-cover.tmp"),
    ];
    for path in &left {
        std::fs::write(path, b"half written").unwrap();
    }
    c.restart();
    for path in &left {
        assert!(!path.exists(), "{path:?}");
    }
}

/// The database refuses to put a run, or an album of one, in `state`.
fn refuse(c: &Covers, table: &str, column: &str, state: &str) {
    c.w.sql(&format!(
        "CREATE TRIGGER refused BEFORE UPDATE ON {table} WHEN NEW.{column} = '{state}'
         BEGIN SELECT RAISE(ABORT, 'refused by the test'); END"
    ));
}

#[test]
fn an_approval_that_fails_writes_nothing() {
    let mut c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let before = c.files();
    refuse(&c, "cover_runs", "state", "running");
    assert!(c.approve_only(&run, None).is_err());
    assert_eq!(c.outcome(&run, "Night Drive"), left("interrupted"));
    assert_eq!(c.detail(&run).run.state, RunState::Interrupted);
    c.w.sql("DROP TRIGGER refused");
    c.restart();
    assert_eq!(c.files(), before);
    assert!(c.seams.points.lock().unwrap().is_empty(), "no album's turn");
    // The list does not go on waiting beside its record.
    let ops = c.w.app.ops();
    assert!(ops.cover_rule().status().unwrap().lists.is_empty());
}

#[test]
fn a_written_album_is_announced_when_the_database_cannot_note_it() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let seen = events(&c);
    refuse(&c, "cover_run_albums", "outcome", "written");
    c.approve(&run);
    c.finished(&run);
    let id = c.id("Night Drive");
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, Event::AlbumCoverChanged { album_id } if *album_id == id))
    );
    assert_eq!(c.outcome(&run, "Night Drive"), written());
}

#[test]
fn a_partly_done_album_whose_folder_went_and_returned_can_be_restored() {
    let (c, run) = partly_done();
    let id = c.id("Night Drive");
    let away = c.w.scratch.tmp.path().join("aside");
    let missing = || {
        c.w.count("SELECT COUNT(*) FROM albums WHERE missing_since IS NOT NULL")
    };
    std::fs::rename(c.dir("Night Drive"), &away).unwrap();
    c.w.scan_as(true);
    assert_eq!(missing(), 1);
    std::fs::rename(&away, c.dir("Night Drive")).unwrap();
    // Every other writer is still refused, before the scan and after it.
    assert!(c.w.app.gate().album_slot(&[&id]).is_none());
    c.w.scan_as(false);
    assert_eq!(missing(), 0);
    assert!(c.w.app.gate().album_slot(&[&id]).is_none());
    until("the work gate", || {
        c.w.app.ops().cover_rule().restore(&run, &id).ok()
    });
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("partly_restored"));
}

// Between the record of the sidecar and the file: it was never created, so
// one that is there later is the collector's, even with the same bytes.
#[test]
fn a_sidecar_never_created_is_not_taken_for_the_runs() {
    let mut c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let id = c.id("Night Drive");
    let image = c.w.app.ops().cover_rule().image(&run, &id).unwrap().bytes;
    let died = Arc::new(AtomicBool::new(false));
    let at = died.clone();
    c.seams.then(move |p| {
        let stop = matches!(p, CoverPoint::Write(_, Point::TracksDone));
        at.fetch_or(stop, Ordering::SeqCst);
        !stop
    });
    c.approve(&run);
    until("the point", || died.load(Ordering::SeqCst).then_some(()));
    let path =
        c.w.scratch
            .config
            .join("cover-runs")
            .join(format!("{run}.json"));
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let sha = record["albums"][0]["image_sha256"].clone();
    record["albums"][0]["sidecar"] =
        serde_json::json!({"name": "cover.jpg", "sha256": sha, "state": "staged"});
    std::fs::write(&path, record.to_string()).unwrap();
    c.restart();
    assert_eq!(files_of(&c, &run), ["written", "written"]);

    let sidecar = c.dir("Night Drive").join("cover.jpg");
    std::fs::write(&sidecar, &image).unwrap();
    until("the work gate", || {
        c.w.app.ops().cover_rule().restore(&run, &id).ok()
    });
    assert_eq!(std::fs::read(&sidecar).unwrap(), image);
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("restored"));
}

// Turning the rule off ends the run in the database too: not while a restore
// may be replacing the file.
#[test]
fn a_run_ends_only_once_the_restore_is_over() {
    let c = Covers::on();
    let run = c.prepared(&["Day Drive", "Night Drive"]);
    let (at, on) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (parked, go) = (at.clone(), on.clone());
    c.seams.then(move |point| {
        if matches!(point, CoverPoint::Turn(_)) && !at.swap(true, Ordering::SeqCst) {
            until("the restore", || on.load(Ordering::SeqCst).then_some(()));
        }
        true
    });
    c.approve(&run);
    until("the first turn", || {
        parked.load(Ordering::SeqCst).then_some(())
    });
    let restore = common::hold_restore(&c.w.app);
    c.w.app.ops().cover_rule().deactivate().unwrap();
    go.store(true, Ordering::SeqCst);
    // The runner looks every few milliseconds.
    for _ in 0..60 {
        let row = cover_runs::get(&c.w.conn(), &run).unwrap().unwrap();
        assert_eq!(row.state, RunState::Running);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    drop(restore);
    let ended = c.finished(&run);
    assert_eq!(ended.run.counts.left_out, 2);
    until("the database's row", || {
        let row = cover_runs::get(&c.w.conn(), &run).unwrap().unwrap();
        (row.state == RunState::Done).then_some(())
    });
    assert_eq!(one_written(&c), 0);
}
