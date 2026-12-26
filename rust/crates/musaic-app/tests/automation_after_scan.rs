//! The rule after a scan (spec 020): an activated rule handles each later
//! scan once, and stops when told. Real scans of invented albums, a stub
//! catalog; nothing goes to the network.

mod common;
#[path = "common/dispatch_world.rs"]
mod world;

#[path = "common/rule_world.rs"]
mod rule;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use musaic_app::app::DispatchPoint;
use musaic_app::ops::OpError;
use musaic_app::ops::automation::{LapsedReason, RuleStatus, Waiting};
use musaic_db::automation_runs::{Outcome, RunState, SkipReason};
use musaic_events::{Event, EventKind, Subscriber, Topic};
use rule::*;
use world::*;

type Decided = (Option<Outcome>, Option<String>);

fn said(outcome: Outcome, reason: Option<&str>) -> Decided {
    (Some(outcome), reason.map(str::to_owned))
}

/// `op` once nothing holds the work gate.
fn when_free<T>(mut op: impl FnMut() -> Result<T, OpError>) -> T {
    until("the work gate", || match op() {
        Ok(out) => Some(out),
        Err(OpError::Busy { .. }) => None,
        Err(e) => panic!("{e:?}"),
    })
}

fn status(w: &World) -> RuleStatus {
    w.app.ops().automation().status().unwrap().status
}

/// Run `act` at the first point `at` answers for; `go_on` is the hook's answer
/// there.
fn at(
    w: &World,
    at: impl Fn(&DispatchPoint) -> bool + Send + 'static,
    go_on: bool,
    act: impl FnOnce(&Seen) + Send + 'static,
) -> Arc<AtomicBool> {
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    let seen = Seen {
        app: w.app.clone(),
        lib: w.lib.clone(),
    };
    let mut act = Some(act);
    w.steps.then(move |p| {
        if at(p)
            && let Some(act) = act.take()
        {
            act(&seen);
            flag.store(true, Ordering::SeqCst);
            return go_on;
        }
        true
    });
    done
}

/// What a hook may use of the world.
struct Seen {
    app: musaic_app::App,
    lib: PathBuf,
}

impl Seen {
    fn conn(&self) -> rusqlite::Connection {
        musaic_db::open_connection(self.app.db_path()).unwrap()
    }

    fn sql(&self, sql: &str) {
        self.conn().execute_batch(sql).unwrap();
    }

    fn id(&self, title: &str) -> String {
        self.conn()
            .query_row(
                "SELECT id FROM albums WHERE dir_name = ?1",
                [dir(title)],
                |r| r.get(0),
            )
            .unwrap()
    }
}

fn rule_lookup(id: &str) -> impl Fn(&DispatchPoint) -> bool + Send + 'static {
    let want = DispatchPoint::RuleLookup(id.to_owned());
    move |p| *p == want
}

fn any_commit(p: &DispatchPoint) -> bool {
    matches!(p, DispatchPoint::RuleCommitted(_))
}

/// A ruled world with `titles`, uniquely evidenced, scanned while the
/// dispatcher is held.
fn held_scan(titles: &[&str]) -> (World, String) {
    let w = World::ruled();
    for title in titles {
        w.invent(title, Kind::Unique);
    }
    w.hold();
    let scan = w.scan();
    (w, scan)
}

#[test]
fn six_albums_one_confirmed() {
    let w = World::ruled();
    for (title, kind) in [
        ("Unique", Kind::Unique),
        ("Twins", Kind::Twins),
        ("Unknown", Kind::NoDurations),
        ("Rejected", Kind::Unique),
        ("Grouped", Kind::NoFit),
        ("Vanishes", Kind::Unique),
    ] {
        w.invent(title, kind);
    }
    w.hold();
    let scan = w.scan();
    let id = w.id(&dir("Rejected"));
    w.sql(&format!(
        "INSERT INTO album_blocked_mb_release_groups VALUES ('{id}', '{}', 't');
         UPDATE albums SET mb_release_group_mbid = '{}', mb_match_score = 100
         WHERE dir_name = '{}';",
        group_id("Rejected"),
        group_id("Grouped"),
        dir("Grouped"),
    ));
    std::fs::remove_dir_all(w.lib.join(dir("Vanishes"))).unwrap();
    w.scan();
    let before = files(&w.lib);
    let others = ["Twins", "Unknown", "Rejected", "Grouped", "Vanishes"];
    let anchors: Vec<Anchor> = others.iter().map(|t| w.anchor(t)).collect();
    w.release();
    w.ran(&scan);
    let decided = w.decided(&scan);
    assert_eq!(decided.len(), 6, "{decided:?}");
    assert_eq!(decided["Unique"], said(Outcome::Confirmed, None));
    assert_eq!(decided["Twins"], said(Outcome::NotUnique, None));
    assert_eq!(
        decided["Unknown"],
        said(Outcome::Incomplete, Some("release_unclear"))
    );
    assert_eq!(
        decided["Rejected"],
        said(Outcome::Excluded, Some("rejected"))
    );
    assert_eq!(decided["Grouped"], said(Outcome::NoFit, None));
    assert_eq!(
        decided["Vanishes"],
        said(Outcome::Excluded, Some("missing"))
    );
    assert!(w.is_confirmed("Unique"));
    assert_eq!(w.confirmations(), 1);
    let after: Vec<Anchor> = others.iter().map(|t| w.anchor(t)).collect();
    assert_eq!(after, anchors, "no other catalog entry changed");
    assert_eq!(files(&w.lib), before, "no file was written");
}

/// The Review rows without what differs between two worlds.
fn review(w: &World) -> Vec<String> {
    w.checked();
    w.app.sweeper().is_busy();
    until("the sweep", || (!w.app.sweeper().is_busy()).then_some(()));
    let snapshot = w.app.ops().review().snapshot().unwrap();
    snapshot
        .albums
        .iter()
        .map(|a| {
            format!(
                "{} {} {:?} {}",
                a.title,
                a.missing,
                a.next.kind,
                a.items.len()
            )
        })
        .collect()
}

#[test]
fn unconfirmed_albums_are_in_review_as_without_the_rule() {
    let mut rows = Vec::new();
    for on in [true, false] {
        let w = if on {
            World::ruled()
        } else {
            World::off_with(true)
        };
        w.invent("Twins", Kind::Twins);
        w.invent("Grouped", Kind::NoFit);
        let scan = w.scan();
        if on {
            w.ran(&scan);
            assert_eq!(w.confirmations(), 0);
        }
        w.passes();
        rows.push(review(&w));
    }
    assert_eq!(rows[0], rows[1]);
    assert!(!rows[0].is_empty());
}

// ---------- once (FR-021) ----------

#[test]
fn a_completion_reported_twice_decides_once() {
    let w = World::ruled();
    w.invent("Unique", Kind::Unique);
    let scan = w.scan();
    let run = w.ran(&scan);
    let decided = w.decisions(&scan);
    for _ in 0..2 {
        w.app.bus().publish(&Event::LibraryScanCompleted {
            album_count: 1,
            scan_id: scan.clone(),
        });
    }
    w.passes();
    assert_eq!(w.run_of(&scan), Some(run));
    assert_eq!(w.decisions(&scan), decided);
    assert_eq!(w.count("SELECT COUNT(*) FROM automation_runs"), 1);
    assert_eq!(w.listed("Unique"), 1);
}

#[test]
fn a_restart_mid_run_goes_on_with_the_rest() {
    let (mut w, scan) = held_scan(&["Alpha", "Bravo", "Charlie"]);
    // The app dies after the first confirmation.
    let dead = at(&w, any_commit, false, |_| {});
    w.release();
    until("the first confirmation", || {
        dead.load(Ordering::SeqCst).then_some(())
    });
    assert_eq!(w.confirmations(), 1);
    w.restart();
    w.ran(&scan);
    assert_eq!(w.confirmations(), 3);
    for title in ["Alpha", "Bravo", "Charlie"] {
        assert_eq!(w.listed(title), 1, "{title}");
        assert!(w.is_confirmed(title), "{title}");
    }
}

#[test]
fn a_crash_after_the_confirmation_does_not_repeat_it() {
    let (mut w, scan) = held_scan(&["Alpha"]);
    let dead = at(&w, any_commit, false, |_| {});
    w.release();
    until("the confirmation", || {
        dead.load(Ordering::SeqCst).then_some(())
    });
    let decided = w.decisions(&scan);
    w.restart();
    w.ran(&scan);
    assert_eq!(w.listed("Alpha"), 1);
    assert_eq!(w.confirmations(), 1);
    let after = w.decisions(&scan);
    assert_eq!(
        (&after[0].id, after[0].outcome, &after[0].decided_at),
        (&decided[0].id, decided[0].outcome, &decided[0].decided_at)
    );
}

#[test]
fn a_crash_before_any_decision_loses_nothing() {
    let (mut w, scan) = held_scan(&["Alpha", "Bravo"]);
    let dead = at(
        &w,
        |p| matches!(p, DispatchPoint::RuleLookup(_)),
        false,
        |_| {},
    );
    w.release();
    until("the first lookup", || {
        dead.load(Ordering::SeqCst).then_some(())
    });
    assert!(w.decisions(&scan).iter().all(|d| d.outcome.is_none()));
    w.restart();
    w.ran(&scan);
    assert_eq!(w.confirmations(), 2);
}

#[test]
fn a_failing_lookup_is_tried_three_times_across_restarts_then_recorded() {
    let w = World::ruled();
    w.invent("Alpha", Kind::Unique);
    w.failing("Alpha", true);
    w.hold();
    let scan = w.scan();
    let mut w = w;
    let tries = Arc::new(AtomicUsize::new(0));
    let seen = tries.clone();
    // The app dies as it is about to try for the third time.
    w.steps.then(move |p| {
        !matches!(p, DispatchPoint::RuleLookup(_)) || seen.fetch_add(1, Ordering::SeqCst) < 2
    });
    w.release();
    until("the third try", || {
        (tries.load(Ordering::SeqCst) == 3).then_some(())
    });
    w.restart();
    w.ran(&scan);
    let row = &w.decisions(&scan)[0];
    assert_eq!(
        (row.outcome, row.reason.as_deref(), row.tries),
        (Some(Outcome::CouldNotEvaluate), Some("lookup_failed"), 3)
    );
    assert_eq!(w.listed("Alpha"), 3, "two were used up before the restart");
}

// ---------- stopping (FR-020) ----------

#[test]
fn a_pause_mid_run_confirms_no_later_album() {
    let (w, scan) = held_scan(&["Alpha", "Bravo", "Charlie"]);
    let paused = at(&w, any_commit, true, |w| {
        w.app.ops().automation().pause().unwrap();
    });
    w.release();
    until("the pause", || paused.load(Ordering::SeqCst).then_some(()));
    w.passes();
    assert_eq!(w.confirmations(), 1);
    assert_eq!(w.run_of(&scan).unwrap().state, RunState::Running);
    let pending = w
        .decisions(&scan)
        .iter()
        .filter(|d| d.outcome.is_none())
        .count();
    assert_eq!(pending, 2);
}

#[test]
fn a_pause_during_a_lookup_abandons_that_album() {
    let (w, scan) = held_scan(&["Alpha"]);
    let id = w.id(&dir("Alpha"));
    let paused = at(&w, rule_lookup(&id), true, |w| {
        w.app.ops().automation().pause().unwrap();
    });
    w.release();
    until("the pause", || paused.load(Ordering::SeqCst).then_some(()));
    w.passes();
    assert_eq!(w.outcome(&scan, "Alpha"), None);
    assert_eq!(w.confirmations(), 0);
    w.app.ops().automation().resume().unwrap();
    w.ran(&scan);
    assert!(w.is_confirmed("Alpha"));
    assert_eq!(w.listed("Alpha"), 2, "evaluated anew");
}

#[test]
fn resume_does_the_rest_once() {
    let (w, scan) = held_scan(&["Alpha", "Bravo", "Charlie"]);
    let paused = at(&w, any_commit, true, |w| {
        w.app.ops().automation().pause().unwrap();
    });
    w.release();
    until("the pause", || paused.load(Ordering::SeqCst).then_some(()));
    w.passes();
    w.app.ops().automation().resume().unwrap();
    w.ran(&scan);
    assert_eq!(w.confirmations(), 3);
    for title in ["Alpha", "Bravo", "Charlie"] {
        assert_eq!(w.listed(title), 1, "{title}");
    }
}

/// The run is skipped as lapsed and confirmed `confirmations` albums.
fn lapsed(w: &World, scan: &str, confirmations: i64) {
    let run = w.run_in(scan, RunState::Skipped);
    assert_eq!(run.reason, Some(SkipReason::Lapsed));
    w.passes();
    assert_eq!(w.confirmations(), confirmations);
}

#[test]
fn a_mode_change_mid_run_stops_it() {
    let (w, scan) = held_scan(&["Alpha", "Bravo"]);
    let changed = at(&w, any_commit, true, |w| {
        w.app.ops().settings().set_cleanup_mode("assisted").unwrap();
    });
    w.release();
    until("the change", || {
        changed.load(Ordering::SeqCst).then_some(())
    });
    lapsed(&w, &scan, 1);
}

#[test]
fn a_restore_mid_run_stops_it() {
    let (w, scan) = held_scan(&["Alpha", "Bravo"]);
    let snapshot = when_free(|| w.app.ops().database().create_snapshot());
    // At the first confirmation the dispatcher waits until the restore holds
    // the gate; the restore then waits for the pass to end.
    let restoring = Arc::new(AtomicBool::new(false));
    let flag = restoring.clone();
    let committed = Arc::new(AtomicBool::new(false));
    let first = committed.clone();
    let app = w.app.clone();
    w.steps.then(move |p| {
        if any_commit(p) {
            first.store(true, Ordering::SeqCst);
            while !app.gate().snapshot().1 && !flag.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        true
    });
    w.release();
    until("the first confirmation", || {
        committed.load(Ordering::SeqCst).then_some(())
    });
    when_free(|| w.app.ops().database().restore_snapshot(&snapshot.filename));
    restoring.store(true, Ordering::SeqCst);
    w.passes();
    // The restored database is from before any confirmation.
    assert_eq!(w.confirmations(), 0);
    assert_eq!(status(&w), RuleStatus::Lapsed(LapsedReason::Restored));
    until("the owed run to end", || {
        w.run_of(&scan)
            .is_none_or(|r| r.state == RunState::Skipped)
            .then_some(())
    });
}

#[test]
fn a_folder_change_mid_run_stops_it() {
    let (w, scan) = held_scan(&["Alpha", "Bravo"]);
    let other = w.scratch.tmp.path().join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    let seen = Arc::new(AtomicBool::new(false));
    let go = Arc::new(AtomicBool::new(false));
    let (flag, wait) = (seen.clone(), go.clone());
    w.steps.then(move |p| {
        if any_commit(p) && !flag.swap(true, Ordering::SeqCst) {
            while !wait.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        true
    });
    w.release();
    until("the first confirmation", || {
        seen.load(Ordering::SeqCst).then_some(())
    });
    when_free(|| {
        w.app
            .ops()
            .library()
            .set_library_dir(other.to_str().unwrap())
    });
    go.store(true, Ordering::SeqCst);
    // The other folder's database state has no such run to go on with.
    w.run_in(&scan, RunState::Skipped);
    w.passes();
    assert_eq!(w.confirmations(), 1);
    assert_eq!(status(&w), RuleStatus::Lapsed(LapsedReason::LibraryChanged));
}

#[test]
fn none_goes_on_before_a_new_activation() {
    let (w, scan) = held_scan(&["Alpha"]);
    w.app.ops().automation().deactivate().unwrap();
    w.release();
    lapsed(&w, &scan, 0);
    w.activate();
    w.invent("Bravo", Kind::Unique);
    let later = w.scan();
    w.ran(&later);
    assert!(w.is_confirmed("Bravo"));
    assert_eq!(w.run_of(&scan).unwrap().state, RunState::Skipped);
    assert_eq!(w.listed("Alpha"), 0);
}

#[test]
fn a_run_owed_when_the_consent_lapses_is_skipped() {
    let (w, scan) = held_scan(&["Alpha"]);
    w.app.ops().settings().set_cleanup_mode("manual").unwrap();
    w.release();
    lapsed(&w, &scan, 0);
    assert_eq!(w.listed("Alpha"), 0);
}

// ---------- changes between evaluation and effect (FR-019) ----------

/// Scan one uniquely evidenced album, make `change` when the rule has
/// evaluated it and is about to confirm, and return what was decided.
fn meanwhile(change: impl FnOnce(&Seen) + Send + 'static) -> (World, String, Decided) {
    let (w, scan) = held_scan(&["Alpha"]);
    let changed = at(
        &w,
        |p| matches!(p, DispatchPoint::RuleEffect(_)),
        true,
        change,
    );
    w.release();
    w.ran(&scan);
    assert!(changed.load(Ordering::SeqCst));
    let decided = w.decided(&scan)["Alpha"].clone();
    assert_eq!(w.confirmations(), 0);
    (w, scan, decided)
}

#[test]
fn a_tag_edited_meanwhile_is_recorded_as_changed() {
    let (_, _, decided) = meanwhile(|w| {
        let file = w.lib.join(dir("Alpha")).join("01 - Headlights.flac");
        let mut bytes = std::fs::read(&file).unwrap();
        bytes.extend_from_slice(&[0; 7]);
        std::fs::write(&file, bytes).unwrap();
    });
    assert_eq!(decided, said(Outcome::Changed, Some("inputs_changed")));
}

/// The consent is read again under the lock the write is made in.
#[test]
fn a_consent_that_ends_before_the_effect_stops_it() {
    for end in ["pause", "deactivate", "change the mode"] {
        let (w, scan) = held_scan(&["Alpha"]);
        let ended = at(
            &w,
            |p| matches!(p, DispatchPoint::RuleEffect(_)),
            true,
            move |w| {
                let ops = w.app.ops();
                match end {
                    "pause" => drop(ops.automation().pause().unwrap()),
                    "deactivate" => drop(ops.automation().deactivate().unwrap()),
                    _ => {
                        ops.settings().set_cleanup_mode("assisted").unwrap();
                    }
                }
            },
        );
        w.release();
        until("the consent to end", || {
            ended.load(Ordering::SeqCst).then_some(())
        });
        untried(&w, &scan);
        if end == "pause" {
            w.app.ops().automation().resume().unwrap();
            w.ran(&scan);
            assert!(w.is_confirmed("Alpha"));
        } else {
            w.run_in(&scan, RunState::Skipped);
            assert_eq!(w.confirmations(), 0);
        }
    }
}

#[test]
fn a_collectors_choice_meanwhile_is_kept() {
    let (w, _, decided) = meanwhile(|w| {
        musaic_db::mb_anchor::set_chosen_mb_anchor(
            &w.conn(),
            &w.id("Alpha"),
            &group_id("Alpha"),
            &release_id("Alpha", 1),
            "2030-01-01T00:00:00Z",
        )
        .unwrap();
    });
    assert_eq!(decided, said(Outcome::Excluded, Some("collector_choice")));
    assert_eq!(w.anchor("Alpha").1, Some(release_id("Alpha", 1)));
}

#[test]
fn a_rejection_meanwhile_is_kept() {
    let (_, _, decided) = meanwhile(|w| {
        w.sql(&format!(
            "INSERT INTO album_blocked_mb_release_groups VALUES ('{}', '{}', 't')",
            w.id("Alpha"),
            group_id("Alpha")
        ));
    });
    assert_eq!(decided, said(Outcome::Excluded, Some("rejected")));
}

#[test]
fn a_request_queued_meanwhile_excludes() {
    let (w, _, decided) = meanwhile(|w| {
        let id = w.id("Alpha");
        when_free(|| w.app.ops().jobs().enqueue(&id, "cover", "", false));
    });
    assert_eq!(decided, said(Outcome::Excluded, Some("open_request")));
    assert_eq!(w.requests()[0].2, "queued");
}

#[test]
fn a_renamed_album_is_decided_under_its_new_id() {
    let (w, scan) = held_scan(&["Alpha"]);
    let old = w.id(&dir("Alpha"));
    let renamed = at(&w, rule_lookup(&old), true, |w| {
        let id = w.id("Alpha");
        let to = w.lib.join("Renamed");
        std::fs::rename(w.lib.join(dir("Alpha")), &to).unwrap();
        let conn = w.conn();
        let tx = musaic_db::immediate(&conn).unwrap();
        musaic_db::renames::move_album_rows(&tx, &id, "renamed", to.to_str().unwrap(), "Renamed")
            .unwrap();
        tx.commit().unwrap();
        w.app.bus().publish(&Event::AlbumRenamed {
            old_album_id: id,
            new_album_id: "renamed".into(),
        });
    });
    w.release();
    w.ran(&scan);
    assert!(renamed.load(Ordering::SeqCst));
    let rows = w.decisions(&scan);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].album_id.as_deref(), rows[0].outcome),
        (Some("renamed"), Some(Outcome::Confirmed))
    );
}

#[test]
fn a_removed_and_a_merged_album_are_gone() {
    let (w, scan) = held_scan(&["Alpha", "Bravo", "Charlie"]);
    // Between the scan and the rule: one removed, one folded into another.
    let ids: Vec<String> = ["Alpha", "Bravo", "Charlie"]
        .iter()
        .map(|t| w.id(&dir(t)))
        .collect();
    let conn = w.conn();
    musaic_db::albums::delete_album(&conn, &ids[0]).unwrap();
    w.app.bus().publish(&Event::AlbumDeleted {
        album_id: ids[0].clone(),
    });
    let from = vec![ids[1].clone()];
    // The merge refuses while a per-file row is left, and the fingerprint pool
    // or the sweep may still be writing one: try until none is.
    until("the merge", || {
        for table in ["track_fingerprints", "track_tags", "fingerprint_rejects"] {
            w.sql(&format!("DELETE FROM {table}"));
        }
        musaic_db::merge::merge_album_rows(
            &conn,
            &musaic_db::merge::MergeRequest {
                from_ids: &from,
                into_id: &ids[2],
                emptied: &[],
                now: "2030-01-01T00:00:00Z",
            },
        )
        .map_or_else(
            |e| match e {
                musaic_db::Error::MergeRefused(musaic_db::merge::MergeRefusal::FileRowsLeft {
                    ..
                }) => None,
                e => panic!("{e:?}"),
            },
            Some,
        )
    });
    musaic_events::context::with_bulk_run(|| {
        w.app.bus().publish(&Event::AlbumRenamed {
            old_album_id: ids[1].clone(),
            new_album_id: ids[2].clone(),
        });
    });
    w.release();
    w.ran(&scan);
    let decided = w.decided(&scan);
    assert_eq!(decided["Alpha"], said(Outcome::Gone, None));
    assert_eq!(decided["Bravo"], said(Outcome::Gone, None));
    assert_eq!(decided["Charlie"], said(Outcome::Confirmed, None));
    assert_eq!((w.listed("Alpha"), w.listed("Bravo")), (0, 0));
}

// ---------- waiting (FR-022, FR-023) ----------

fn untried(w: &World, scan: &str) {
    w.passes();
    assert!(
        w.decisions(scan)
            .iter()
            .all(|d| d.outcome.is_none() && d.tries == 0)
    );
    assert_eq!(w.confirmations(), 0);
}

#[test]
fn offline_waits_and_decides_nothing() {
    let mut w = World::ruled();
    w.invent("Alpha", Kind::Unique);
    // Unreachable: a request is made, and it counts as no try.
    w.service.0.store(1, Ordering::SeqCst);
    let scan = w.scan();
    until("further tries", || (w.listed("Alpha") > 4).then_some(()));
    assert_eq!(w.outcome(&scan, "Alpha"), None);
    assert!(w.decisions(&scan).iter().all(|d| d.tries == 0));
    // Told to stay off the network: nothing is asked at all.
    w.go_offline();
    let asked = w.listed("Alpha");
    untried(&w, &scan);
    assert_eq!(w.listed("Alpha"), asked);
    w.service.0.store(0, Ordering::SeqCst);
    w.online = true;
    w.restart();
    w.ran(&scan);
    assert!(w.is_confirmed("Alpha"));
}

#[test]
fn an_absent_folder_waits() {
    let (w, scan) = held_scan(&["Alpha"]);
    // Checks the absence cuts short run again only at the sweep's next wake.
    w.checked();
    let away = w.scratch.tmp.path().join("away");
    std::fs::rename(&w.lib, &away).unwrap();
    w.release();
    untried(&w, &scan);
    assert_eq!(w.listed("Alpha"), 0);
    std::fs::rename(&away, &w.lib).unwrap();
    w.ran(&scan);
    assert!(w.is_confirmed("Alpha"));
}

#[test]
fn it_waits_for_a_running_scan() {
    let (w, scan) = held_scan(&["Alpha"]);
    // A second scan that stays running.
    w.scan_gate.0.store(true, Ordering::SeqCst);
    w.invent("Bravo", Kind::Unique);
    when_free(|| w.app.ops().scan().start(false));
    until("the second scan", || {
        w.app.scan().is_running().then_some(())
    });
    w.release();
    untried(&w, &scan);
    assert_eq!(w.listed("Alpha"), 0);
    w.scan_gate.0.store(false, Ordering::SeqCst);
    w.ran(&scan);
    assert!(w.is_confirmed("Alpha"));
}

/// The library goes away (an unmounted drive) between the evaluation and the
/// effect: nothing is decided from its absence.
#[test]
fn a_folder_that_goes_away_before_the_effect_is_waited_for() {
    let (w, scan) = held_scan(&["Alpha"]);
    let away = w.scratch.tmp.path().join("away");
    let to = away.clone();
    let gone = at(
        &w,
        |p| matches!(p, DispatchPoint::RuleEffect(_)),
        true,
        move |w| std::fs::rename(&w.lib, &to).unwrap(),
    );
    w.release();
    until("the drive to go", || {
        gone.load(Ordering::SeqCst).then_some(())
    });
    untried(&w, &scan);
    std::fs::rename(&away, &w.lib).unwrap();
    w.ran(&scan);
    assert!(w.is_confirmed("Alpha"), "{:?}", w.decided(&scan));
}

/// A lookup waits for a running scan by itself; the write has to as well.
#[test]
fn a_scan_that_starts_before_the_effect_goes_first() {
    let (w, scan) = held_scan(&["Alpha"]);
    let gate = w.scan_gate.clone();
    let started = at(
        &w,
        |p| matches!(p, DispatchPoint::RuleEffect(_)),
        true,
        move |w| {
            gate.0.store(true, Ordering::SeqCst);
            when_free(|| w.app.ops().scan().start(false));
            until("the second scan", || {
                w.app.scan().is_running().then_some(())
            });
        },
    );
    w.invent("Bravo", Kind::Unique);
    w.release();
    until("the scan to start", || {
        started.load(Ordering::SeqCst).then_some(())
    });
    untried(&w, &scan);
    w.scan_gate.0.store(false, Ordering::SeqCst);
    w.ran(&scan);
    assert!(w.is_confirmed("Alpha"));
}

#[test]
fn an_album_held_by_a_save_is_excluded_as_held() {
    let (w, scan) = held_scan(&["Alpha", "Bravo"]);
    w.convert(&dir("Alpha"));
    let looked = Arc::new(Mutex::new(Vec::new()));
    let seen = looked.clone();
    w.steps.then(move |p| {
        if let DispatchPoint::RuleLookup(id) = p {
            seen.lock().unwrap().push(id.clone());
        }
        true
    });
    w.release();
    w.ran(&scan);
    let decided = w.decided(&scan);
    assert_eq!(decided["Alpha"], said(Outcome::Excluded, Some("held")));
    assert_eq!(decided["Bravo"], said(Outcome::Confirmed, None));
    // Looked at last.
    assert_eq!(
        *looked.lock().unwrap(),
        [w.id(&dir("Bravo")), w.id(&dir("Alpha"))]
    );
}

#[test]
fn one_album_at_a_time() {
    let (w, scan) = held_scan(&["Alpha", "Bravo", "Charlie"]);
    w.release();
    w.ran(&scan);
    // Each album's requests together: its search, then its editions.
    let sent = w.service.2.sent.lock().unwrap().clone();
    let of: Vec<usize> = sent
        .iter()
        .filter_map(|u| {
            ["Alpha", "Bravo", "Charlie"]
                .iter()
                .position(|t| catalog(t, Kind::Unique).iter().any(|(r, _)| r.url() == *u))
        })
        .collect();
    let mut grouped = of.clone();
    grouped.dedup();
    assert_eq!((of.len(), grouped.len()), (6, 3), "{of:?}");
}

// ---------- one refresh per run (FR-025) ----------

/// Counts the library-wide refreshes asked for.
fn refreshes(w: &World) -> Arc<AtomicUsize> {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    w.app.bus().register(
        Topic::Kind(EventKind::BulkBatchCompleted),
        Subscriber::from_fn(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .name("test_refreshes"),
    );
    count
}

#[test]
fn a_run_causes_one_library_wide_refresh() {
    let (w, scan) = held_scan(&["Alpha", "Bravo", "Charlie"]);
    let count = refreshes(&w);
    w.release();
    w.ran(&scan);
    w.passes();
    assert_eq!(w.confirmations(), 3);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn a_paused_run_refreshes_what_it_confirmed() {
    let (w, scan) = held_scan(&["Alpha", "Bravo"]);
    let count = refreshes(&w);
    let paused = at(&w, any_commit, true, |w| {
        w.app.ops().automation().pause().unwrap();
    });
    w.release();
    until("the pause", || paused.load(Ordering::SeqCst).then_some(()));
    until("the refresh", || {
        (count.load(Ordering::SeqCst) == 1).then_some(())
    });
    w.passes();
    assert_eq!(count.load(Ordering::SeqCst), 1);
    w.app.ops().automation().resume().unwrap();
    w.ran(&scan);
    w.passes();
    assert_eq!(count.load(Ordering::SeqCst), 2, "one more for the rest");
}

#[test]
fn a_run_that_confirmed_nothing_publishes_none() {
    let w = World::ruled();
    w.invent("Twins", Kind::Twins);
    let count = refreshes(&w);
    let scan = w.scan();
    w.ran(&scan);
    w.passes();
    assert_eq!(count.load(Ordering::SeqCst), 0);
}

#[test]
fn a_run_finished_after_a_crash_still_refreshes() {
    let (mut w, scan) = held_scan(&["Alpha"]);
    let dead = at(&w, any_commit, false, |_| {});
    w.release();
    until("the confirmation", || {
        dead.load(Ordering::SeqCst).then_some(())
    });
    assert_eq!(
        w.count("SELECT COUNT(*) FROM automation_decisions WHERE refreshed = 1"),
        0
    );
    w.restart();
    w.ran(&scan);
    assert_eq!(
        w.count("SELECT COUNT(*) FROM automation_decisions WHERE refreshed = 1"),
        1,
        "published after the restart"
    );
}

// ---------- the matrix (FR-026, SC-002) ----------

#[test]
fn modes_and_research_matrix() {
    let mut confirmed = Vec::new();
    for mode in ["assisted", "manual", "intelligent"] {
        for research in [false, true] {
            let w = World::off_with(true);
            if mode == "intelligent" {
                w.activate();
            } else {
                w.app.ops().settings().set_cleanup_mode(mode).unwrap();
            }
            if research {
                w.enable();
            }
            w.invent("Unique", Kind::Unique);
            w.invent("Twins", Kind::Twins);
            let scan = w.scan();
            if research {
                w.ended(&scan);
            }
            if mode == "intelligent" {
                w.ran(&scan);
            } else {
                assert_eq!(w.run_of(&scan), None);
            }
            w.passes();
            confirmed.push((w.anchor("Unique"), w.anchor("Twins")));
            assert_eq!(w.confirmations(), i64::from(mode == "intelligent"));
        }
    }
    let none = (None, None, false);
    assert!(
        confirmed[..4]
            .iter()
            .all(|c| *c == (none.clone(), none.clone()))
    );
    assert_eq!(confirmed[4], confirmed[5]);
    assert_eq!(confirmed[4].1, none);
    assert_eq!(confirmed[4].0.1, Some(release_id("Unique", 2)));
}

// ---------- why a run waits ----------

/// What the run of `scan` says it waits for, and what the scan's entry says.
fn waits(w: &World, scan: &str) -> (Option<Waiting>, Option<Waiting>) {
    let run = w.run_of(scan).unwrap();
    let listed = w.app.ops().automation().run(&run.id).unwrap().run.waiting;
    let records = w.app.ops().scan().records().unwrap();
    let entry = records
        .into_iter()
        .find(|r| r.record.id == scan)
        .and_then(|r| r.automation)
        .unwrap();
    (listed, entry.waiting)
}

#[test]
fn a_waiting_run_says_why() {
    let (mut w, scan) = held_scan(&["Alpha"]);
    w.app.ops().automation().pause().unwrap();
    assert_eq!(
        waits(&w, &scan),
        (Some(Waiting::Paused), Some(Waiting::Paused))
    );
    w.app.ops().automation().resume().unwrap();
    let away = w.scratch.tmp.path().join("away");
    std::fs::rename(&w.lib, &away).unwrap();
    assert_eq!(
        waits(&w, &scan),
        (Some(Waiting::NoLibrary), Some(Waiting::NoLibrary))
    );
    std::fs::rename(&away, &w.lib).unwrap();
    w.go_offline();
    until("the checks", || {
        (waits(&w, &scan).0 == Some(Waiting::Offline)).then_some(())
    });
    w.online = true;
    w.restart();
    w.ran(&scan);
    assert_eq!(waits(&w, &scan), (None, None));
}
