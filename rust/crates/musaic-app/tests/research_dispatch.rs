//! The research after a scan (spec 019): what is owed is sent once, or is
//! accounted for. Real scans of copies of generated albums, a stub catalog
//! service and a stub fingerprinter; nothing goes to the network.

mod common;
#[path = "common/rule_world.rs"]
mod rule;
#[path = "common/dispatch_world.rs"]
mod world;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use musaic_app::App;
use musaic_app::app::DispatchPoint;
use musaic_app::ops::research::{PreviewRequest, Scope};
use musaic_app::ops::scan::CheckState;
use musaic_commands::PermissionKind;
use musaic_db::automation_runs::{Outcome as Ruled, RunState};
use musaic_db::scan_dispatches::{self, SkipReason, State, Waiting};
use musaic_events::Event;
use rule::*;
use world::*;

#[test]
fn one_request_per_question_and_none_on_later_scans() {
    let w = World::off_with(true);
    w.add(&[OLD]);
    w.scan();
    w.enable();
    w.add(&[ONE, TWO, THREE]);
    let before = files(&w.lib);
    // The third is identified by the time of dispatch.
    let scan = w.scan_then(|w| {
        w.sql(&format!(
            "UPDATE albums SET mb_release_group_mbid='rg', mb_release_mbid='r', mb_anchor_chosen=1
             WHERE dir_name='{THREE}';
             DELETE FROM check_findings WHERE album_id='{}';",
            w.id(THREE)
        ));
    });
    let row = w.ended(&scan);
    assert_eq!((row.state, row.queued), (State::Done, 2), "{row:?}");
    assert_eq!(w.asked(), [ONE, TWO]);
    assert!(w.requests().iter().all(|r| r.1 == "metadata.identify"));
    assert_eq!(w.batches(), 1);
    let named: String = w
        .conn()
        .query_row("SELECT scan_id FROM work_batches", [], |r| r.get(0))
        .unwrap();
    assert_eq!(named, scan);

    for force in [false, true] {
        let again = w.scan_as(force);
        assert!(w.row(&again).is_none(), "no album is new");
    }
    assert_eq!(w.asked(), [ONE, TWO]);
    w.untouched(&before);
}

#[test]
fn a_new_album_is_looked_up_once_and_one_the_lookup_settles_is_not_asked() {
    let w = World::on();
    w.add(&[ONE, TWO, THREE]);
    w.hold();
    let scan = w.scan();
    // TWO is gone by the time of dispatch; THREE is settled by its lookup.
    w.sql(&format!(
        "UPDATE albums SET missing_since='2026-01-01T00:00:00Z' WHERE dir_name='{TWO}'"
    ));
    let third = w.id(THREE);
    let db = w.app.db_path().to_path_buf();
    w.steps.then({
        let third = third.clone();
        move |p| {
            if *p == DispatchPoint::Lookup(third.clone()) {
                let c = musaic_db::open_connection(&db).unwrap();
                let digest = musaic_services::attempt::attempt_digest(&c, &third)
                    .unwrap()
                    .unwrap();
                c.execute_batch(&format!(
                    "UPDATE albums SET mb_release_group_mbid='rg', mb_release_mbid='r',
                         mb_anchor_chosen=1 WHERE id='{third}';
                     DELETE FROM check_findings WHERE album_id='{third}';
                     INSERT INTO local_attempts(album_id, inputs_digest, outcome, cover, at)
                     VALUES ('{third}', '{digest}', 'matched', 'found', 1);"
                ))
                .unwrap();
            }
            true
        }
    });
    w.release();
    let row = w.ended(&scan);
    assert_eq!(w.asked(), [ONE]);
    assert_eq!((row.queued, row.left_out.missing), (1, 1), "{row:?}");
    let mut looked = w.steps.lookups();
    looked.sort();
    let mut expected = vec![w.id(ONE), third];
    expected.sort();
    assert_eq!(looked, expected, "each once, and not the Missing one");
}

#[test]
fn nothing_is_looked_up_while_it_is_off() {
    let w = World::off_with(true);
    w.add(&[ONE]);
    let scan = w.scan();
    assert_eq!(w.ended(&scan).reason, Some(SkipReason::Off));
    w.enable();
    w.add(&[TWO]);
    let scan = w.scan();
    w.ended(&scan);
    assert_eq!(w.steps.lookups(), [w.id(TWO)], "only the scan's new album");
}

#[test]
fn offline_the_scan_stays_owed_and_is_sent_when_the_network_returns() {
    let w = World::on();
    w.service.0.store(OFFLINE, Ordering::SeqCst);
    w.add(&[ONE, TWO]);
    let scan = w.scan();
    w.waiting(&scan, Waiting::LookupsIncomplete);
    // Far more than three tries: being offline is not one.
    until("further tries", || {
        (w.steps.lookups().len() > 4).then_some(())
    });
    assert!(w.asked().is_empty());
    w.service.0.store(ANSWERS, Ordering::SeqCst);
    let row = w.ended(&scan);
    assert_eq!((row.state, row.queued), (State::Done, 2), "{row:?}");
}

#[test]
fn a_failing_service_is_tried_three_times() {
    let w = World::on();
    w.service.0.store(BROKEN, Ordering::SeqCst);
    w.add(&[ONE]);
    let scan = w.scan();
    let row = w.ended(&scan);
    assert_eq!(
        (row.state, row.queued, row.left_out.not_askable),
        (State::Done, 0, 1),
        "{row:?}"
    );
    let id = w.id(ONE);
    assert_eq!(w.steps.lookups(), [id.clone(), id.clone(), id]);
    assert!(w.asked().is_empty());
}

#[test]
fn told_to_stay_offline_it_waits_without_trying() {
    let mut w = World::on();
    w.go_offline();
    w.add(&[ONE, TWO]);
    let scan = w.scan();
    w.waiting(&scan, Waiting::LookupsIncomplete);
    // Several more passes, each woken.
    w.passes();
    assert!(w.steps.lookups().is_empty(), "{:?}", w.steps.lookups());
    assert_eq!(w.service.1.load(Ordering::SeqCst), 0, "no request");
    assert_eq!(w.row(&scan).unwrap().state, State::Owed);
}

#[test]
fn told_to_stay_offline_it_sends_what_was_already_looked_up() {
    let mut w = World::on();
    w.go_offline();
    w.add(&[ONE, TWO]);
    let scan = w.scan_then(|w| {
        w.looked_up(ONE);
        w.looked_up(TWO);
    });
    let row = w.ended(&scan);
    assert_eq!((row.state, row.queued), (State::Done, 2), "{row:?}");
    assert_eq!(w.service.1.load(Ordering::SeqCst), 0, "no request");
}

#[test]
fn an_album_already_looked_up_as_it_is_is_not_looked_up_again() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let scan = w.scan_then(|w| w.looked_up(ONE));
    let row = w.ended(&scan);
    assert_eq!(row.queued, 2, "{row:?}");
    assert_eq!(w.steps.lookups(), [w.id(TWO)]);
}

#[test]
fn a_failing_service_is_not_given_new_tries_by_a_restart() {
    let mut w = World::on();
    w.service.0.store(BROKEN, Ordering::SeqCst);
    let lookups = Arc::new(AtomicUsize::new(0));
    let seen = lookups.clone();
    // The app dies as it is about to try for the third time.
    w.steps.then(move |p| {
        !matches!(p, DispatchPoint::Lookup(_)) || seen.fetch_add(1, Ordering::SeqCst) < 2
    });
    w.add(&[ONE]);
    let scan = w.scan();
    until("the third try", || {
        (lookups.load(Ordering::SeqCst) == 3).then_some(())
    });
    w.restart();
    let row = w.ended(&scan);
    assert_eq!(
        (row.state, row.left_out.not_askable),
        (State::Done, 1),
        "{row:?}"
    );
    assert_eq!(w.steps.lookups(), [w.id(ONE)], "two were used up before");
}

#[test]
fn a_restart_at_any_point_sends_each_question_once() {
    for (stop, made) in [
        (None, 0),
        (Some(DispatchPoint::BatchStored), 0),
        (Some(DispatchPoint::Queued(1)), 1),
        (Some(DispatchPoint::Finishing), 2),
    ] {
        let mut w = World::on();
        w.add(&[ONE, TWO]);
        let before = files(&w.lib);
        let stopped = Arc::new(AtomicBool::new(false));
        let (flag, at) = (stopped.clone(), stop.clone());
        w.steps.then(move |p| {
            // `None`: before the first look at all, so before any dispatch.
            let here = match &at {
                Some(at) => p == at,
                None => true,
            };
            if here {
                flag.store(true, Ordering::SeqCst);
            }
            !here
        });
        let scan = w.scan();
        until("the stop", || stopped.load(Ordering::SeqCst).then_some(()));
        assert_eq!(w.asked().len(), made, "{stop:?}");
        assert_eq!(w.row(&scan).unwrap().state, State::Owed, "{stop:?}");
        w.restart();
        let row = w.ended(&scan);
        assert_eq!(w.asked(), [ONE, TWO], "{stop:?}");
        assert_eq!(w.batches(), 1, "{stop:?}");
        assert_eq!(
            (row.state, row.queued, row.left_out.already_asked),
            (State::Done, 2, 0),
            "{stop:?}: {row:?}"
        );
        w.untouched(&before);
    }
}

#[test]
fn replayed_events_change_nothing() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let scan = w.scan();
    w.ended(&scan);
    for _ in 0..2 {
        for event in [
            Event::BulkBatchCompleted,
            Event::ChecksRerunFinished {
                checks: vec![],
                failed: vec![],
                album_ids: vec![],
            },
            Event::LibraryScanCompleted {
                album_count: 2,
                scan_id: scan.clone(),
            },
        ] {
            w.app.bus().publish(&event);
        }
    }
    let looks = w.scan();
    assert!(w.row(&looks).is_none());
    assert_eq!(w.asked(), [ONE, TWO]);
    assert_eq!(w.row(&scan).unwrap().queued, 2);
}

#[test]
fn the_timer_alone_sends_it() {
    let w = World::off_with(false);
    w.enable();
    w.add(&[ONE]);
    let scan = w.scan();
    assert_eq!(w.ended(&scan).queued, 1);
}

#[test]
fn a_question_is_not_asked_again_whatever_became_of_it() {
    let w = World::on();
    w.add(&[ONE]);
    let scan = w.scan();
    assert_eq!(w.ended(&scan).queued, 1);
    for state in [
        "queued",
        "claimed",
        "awaiting_review",
        "applied",
        "discarded",
        "failed",
        "cancelled",
    ] {
        // Only timestamps differ from when it was asked.
        let lease = if state == "claimed" {
            "principal_id=(SELECT id FROM agent_pairings), lease_token_hash='h', lease_expires_at=1"
        } else {
            "lease_token_hash=NULL, lease_expires_at=NULL"
        };
        w.sql(&format!(
            "UPDATE delegated_work SET state='{state}', created_at=created_at-1000, {lease}"
        ));
        w.forget(ONE);
        let scan = w.scan();
        let row = w.ended(&scan);
        assert_eq!(
            (row.state, row.queued),
            (State::Done, 0),
            "{state}: {row:?}"
        );
        let left = row.left_out;
        assert_eq!(
            left.already_asked + left.awaiting_approval + left.settled,
            1,
            "{state}: {row:?}"
        );
        assert_eq!(w.requests().len(), 1, "{state}");
    }
}

#[test]
fn a_changed_input_makes_it_eligible_again() {
    let w = World::on();
    w.add(&[ONE]);
    let scan = w.scan();
    assert_eq!(w.ended(&scan).queued, 1);
    let changes = [
        "UPDATE albums SET title='Another title'",
        "UPDATE albums SET mb_release_group_mbid='other-edition'",
        "UPDATE albums SET mb_release_group_mbid='other-edition';
         INSERT INTO album_blocked_mb_release_groups SELECT id, 'rejected', 't' FROM albums",
    ];
    for (i, change) in changes.iter().enumerate() {
        w.sql("UPDATE delegated_work SET state='discarded'");
        w.forget(ONE);
        let scan = w.scan_then(|w| w.sql(change));
        let row = w.ended(&scan);
        assert_eq!(row.queued, 1, "{change}: {row:?}");
        assert_eq!(w.requests().len(), i + 2, "{change}");
    }
}

#[test]
fn a_scan_committed_while_off_or_paused_is_never_sent() {
    let w = World::off_with(true);
    w.add(&[ONE]);
    let off = w.scan();
    w.enable();
    assert_eq!(w.ended(&off).reason, Some(SkipReason::Off));

    w.app
        .ops()
        .agent()
        .create_pairing(
            "Second",
            &[PermissionKind::LibraryRead, PermissionKind::ProposalSubmit],
        )
        .unwrap();
    w.add(&[TWO]);
    let paused = w.scan();
    assert_eq!(w.ended(&paused).reason, Some(SkipReason::Paused));
    w.enable();

    w.add(&[THREE]);
    let lapsed = w.scan_then(World::disable);
    assert_eq!(w.ended(&lapsed).reason, Some(SkipReason::ConsentLapsed));
    w.enable();
    w.add(&[OLD]);
    // A pause between the save and the dispatch ends it the same way.
    let interrupted = w.scan_then(|w| {
        w.app
            .ops()
            .agent()
            .create_pairing(
                "Third",
                &[PermissionKind::LibraryRead, PermissionKind::ProposalSubmit],
            )
            .unwrap();
    });
    assert_eq!(
        w.ended(&interrupted).reason,
        Some(SkipReason::ConsentLapsed)
    );
    w.enable();
    let again = w.scan();
    assert!(w.row(&again).is_none());
    assert!(w.asked().is_empty());
}

#[test]
fn turned_off_during_a_dispatch_it_stops_after_the_request_in_hand() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let app = w.app.clone();
    w.steps.then(move |p| {
        if *p == DispatchPoint::Queued(1) {
            app.ops().research().after_scan_disable().unwrap();
        }
        true
    });
    let before = files(&w.lib);
    let scan = w.scan();
    let row = w.ended(&scan);
    assert_eq!(
        (row.state, row.reason, row.queued),
        (State::Skipped, Some(SkipReason::ConsentLapsed), 1),
        "{row:?}"
    );
    assert_eq!(w.requests().len(), 1);
    assert_eq!(w.requests()[0].2, "queued", "what was queued stays");
    w.untouched(&before);
    w.steps.then(|_| true);
}

#[test]
fn a_running_writer_delays_it() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let slot = Arc::new(Mutex::new(None));
    let scan = w.scan_then(|w| {
        *slot.lock().unwrap() = w.app.gate().album_slot(&[&w.id(ONE)]);
    });
    // Looked at several times, and still owed.
    w.passes();
    assert_eq!(w.row(&scan).unwrap().state, State::Owed);
    assert!(w.asked().is_empty());
    slot.lock().unwrap().take();
    assert_eq!(w.ended(&scan).queued, 2);
}

#[test]
fn a_held_or_removed_album_gets_no_request() {
    let w = World::on();
    w.add(&[ONE, TWO, THREE]);
    let before = files(&w.lib);
    let scan = w.scan_then(|w| {
        w.convert(ONE);
        w.forget(TWO);
        w.sql(&format!(
            "UPDATE albums SET missing_since='2026-01-01T00:00:00Z' WHERE dir_name='{THREE}'"
        ));
    });
    let row = w.ended(&scan);
    assert_eq!(
        (row.queued, row.left_out.held, row.left_out.missing),
        (0, 1, 2),
        "{row:?}"
    );
    assert!(w.requests().is_empty());
    assert!(w.steps.lookups().is_empty(), "neither is looked up");
    w.untouched(&before);
}

#[test]
fn it_waits_while_the_library_folder_is_absent() {
    let w = World::on();
    w.add(&[ONE]);
    let away = w.lib.with_extension("away");
    let scan = w.scan_then(|w| {
        w.checked();
        std::fs::rename(&w.lib, &away).unwrap();
    });
    // Several more passes, each woken.
    w.passes();
    assert_eq!(w.row(&scan).unwrap().state, State::Owed);
    assert!(w.steps.lookups().is_empty() && w.asked().is_empty());
    std::fs::rename(&away, &w.lib).unwrap();
    assert_eq!(w.ended(&scan).queued, 1);
}

#[test]
fn the_app_can_be_dropped_while_the_dispatcher_sleeps() {
    let w = World::on();
    w.add(&[ONE]);
    let scan = w.scan();
    w.ended(&scan);
    let World {
        app,
        scratch,
        steps,
        ..
    } = w;
    app.shutdown();
    drop(app);
    // The hook went with the dispatcher's thread, so the thread has ended.
    assert_eq!(Arc::strong_count(&steps), 1);
    drop(scratch);
}

/// It is held back while a check is unfinished, and says whether one is still
/// to come or could not do its work.
#[test]
fn unfinished_checks_hold_it_back_until_they_are_final() {
    for (what, change, why) in [
        (
            "one failed",
            "UPDATE check_runs SET status = 'failed' WHERE id =
                 (SELECT MAX(id) FROM check_runs WHERE check_id = 'track-gaps')",
            Waiting::ChecksIncomplete,
        ),
        (
            "one could not look at the album",
            "UPDATE check_runs SET unevaluated_json = (SELECT json_array(id) FROM albums)
             WHERE id = (SELECT MAX(id) FROM check_runs WHERE check_id = 'track-gaps')",
            Waiting::ChecksIncomplete,
        ),
        (
            "one is still to run",
            "DELETE FROM check_runs WHERE check_id = 'track-gaps'",
            Waiting::ChecksRunning,
        ),
    ] {
        let w = World::on();
        w.add(&[ONE]);
        // Changed before the scan is looked at. No later run may take its
        // place: the fingerprints' own rerun can come after the checks already
        // count as finished.
        let scan = w.scan_then(|w| {
            w.checked();
            w.quiet();
            w.sql(change);
        });
        w.waiting(&scan, why);
        w.passes();
        assert_eq!(w.row(&scan).unwrap().waiting, Some(why), "{what}");
        assert!(w.asked().is_empty(), "{what}");
        if why == Waiting::ChecksIncomplete {
            until("the retry", || w.app.ops().scan().retry_checks(&scan).ok());
        } else {
            until("the check", || {
                w.app.ops().checks().run("track-gaps", "all", None).ok()
            });
        }
        assert_eq!(w.ended(&scan).queued, 1, "{what}");
        assert_eq!(w.asked(), [ONE], "{what}");
    }
}

#[test]
fn a_waiting_scan_is_passed_over_and_ready_ones_go_in_commit_order() {
    let w = World::on();
    let slot = Arc::new(Mutex::new(None));
    w.add(&[ONE]);
    let first = w.scan_then(|w| {
        *slot.lock().unwrap() = w.app.gate().album_slot(&[&w.id(ONE)]);
    });
    w.add(&[TWO]);
    let second = w.scan();
    assert_eq!(w.ended(&second).queued, 1);
    assert_eq!(w.asked(), [TWO]);
    assert_eq!(w.row(&first).unwrap().state, State::Owed);
    slot.lock().unwrap().take();
    assert_eq!(w.ended(&first).queued, 1);

    w.hold();
    w.add(&[THREE]);
    let third = w.scan();
    w.add(&[OLD]);
    let fourth = w.scan();
    // Both are ready by the time the dispatcher looks.
    for scan in [&third, &fourth] {
        until("the checks of both", || {
            let answer = w.app.ops().scan().retry_checks(scan).ok()?;
            (answer.checks.state == CheckState::Final).then_some(())
        });
    }
    w.release();
    w.ended(&third);
    w.ended(&fourth);
    let order: Vec<String> = {
        let conn = w.conn();
        let mut stmt = conn
            .prepare("SELECT scan_id FROM work_batches ORDER BY rowid")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    assert_eq!(order[2..], [third, fourth]);
}

#[test]
fn an_album_under_a_new_id_is_asked_about_once_under_it() {
    let w = World::on();
    w.add(&[ONE]);
    // Said as a rename says it, so the checks know the album under its new id
    // however far they had got when it moved.
    let scan = w.scan_then(|w| rename(&w.app, &w.id(ONE), "renamed"));
    assert_eq!(w.ended(&scan).queued, 1);
    let id: String = w
        .conn()
        .query_row("SELECT album_id FROM delegated_work", [], |r| r.get(0))
        .unwrap();
    assert_eq!(id, "renamed");
}

/// Move an album's row to the id `new` and say so, as a rename of its folder
/// does.
fn rename(app: &App, old: &str, new: &str) {
    let mut conn = musaic_db::open_connection(app.db_path()).unwrap();
    let (path, name): (String, String) = conn
        .query_row(
            "SELECT path, dir_name FROM albums WHERE id = ?1",
            [old],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    musaic_db::renames::rename_album_directory(&mut conn, old, new, &path, &name).unwrap();
    app.bus().publish(&Event::AlbumRenamed {
        old_album_id: old.into(),
        new_album_id: new.into(),
    });
}

/// The lookups are paced, so there is time for much else during them.
#[test]
fn an_album_renamed_during_the_lookups_is_still_asked_about() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let app = w.app.clone();
    let first = Arc::new(Mutex::new(None::<String>));
    w.steps.then(move |p| {
        if let DispatchPoint::Lookup(album) = p {
            let mut first = first.lock().unwrap();
            match first.as_deref() {
                None => *first = Some(album.clone()),
                Some("renamed") => {}
                Some(earlier) => {
                    rename(&app, earlier, "renamed");
                    *first = Some("renamed".into());
                }
            }
        }
        true
    });
    let scan = w.scan();
    let row = w.ended(&scan);
    assert_eq!((row.queued, row.left_out.missing), (2, 0), "{row:?}");
    assert_eq!(w.asked(), [ONE, TWO]);
    assert_eq!(
        w.count("SELECT COUNT(*) FROM delegated_work WHERE album_id='renamed'"),
        1
    );
    w.steps.then(|_| true);
}

#[test]
fn an_album_renamed_while_requests_are_made_is_still_asked_about() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let app = w.app.clone();
    w.steps.then(move |p| {
        if *p == DispatchPoint::Queued(1) {
            let other: Option<String> = musaic_db::open_connection(app.db_path())
                .unwrap()
                .query_row(
                    "SELECT id FROM albums WHERE id <> 'renamed'
                       AND id NOT IN (SELECT album_id FROM delegated_work)",
                    [],
                    |r| r.get(0),
                )
                .ok();
            if let Some(other) = other {
                rename(&app, &other, "renamed");
            }
        }
        true
    });
    let scan = w.scan();
    let row = w.ended(&scan);
    assert_eq!((row.queued, row.left_out.missing), (2, 0), "{row:?}");
    assert_eq!(w.asked(), [ONE, TWO]);
    assert_eq!(w.batches(), 1);
    w.steps.then(|_| true);
}

#[test]
fn a_writer_that_starts_during_the_lookups_delays_it() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let slot = Arc::new(Mutex::new(None));
    let first = Arc::new(Mutex::new(None::<String>));
    let (gate, held) = (w.app.gate().clone(), slot.clone());
    w.steps.then(move |p| {
        if let DispatchPoint::Lookup(album) = p {
            let earlier = first.lock().unwrap().replace(album.clone());
            if let Some(earlier) = earlier {
                *held.lock().unwrap() = gate.album_slot(&[&earlier]);
            }
        }
        true
    });
    let scan = w.scan();
    until("the writer", || {
        slot.lock().unwrap().is_some().then_some(())
    });
    w.passes();
    assert_eq!(w.row(&scan).unwrap().state, State::Owed);
    assert!(w.asked().is_empty());
    slot.lock().unwrap().take();
    assert_eq!(w.ended(&scan).queued, 2);
}

#[test]
fn a_lapse_found_after_a_restart_ends_the_batch_too() {
    let mut w = World::on();
    w.add(&[ONE, TWO]);
    let stopped = Arc::new(AtomicBool::new(false));
    let flag = stopped.clone();
    w.steps.then(move |p| {
        let here = *p == DispatchPoint::Queued(1);
        if here {
            flag.store(true, Ordering::SeqCst);
        }
        !here
    });
    let scan = w.scan();
    until("the stop", || stopped.load(Ordering::SeqCst).then_some(()));
    w.disable();
    w.restart();
    let row = w.ended(&scan);
    assert_eq!(
        (row.reason, row.queued),
        (Some(SkipReason::ConsentLapsed), 1)
    );
    // Else Activity would call the run unfinished for good.
    until("the end of the batch", || {
        (w.count("SELECT COUNT(*) FROM work_batches WHERE finished_at IS NOT NULL") == 1)
            .then_some(())
    });
}

/// An album that was asked about was not left out, whatever else about it
/// has to wait.
#[test]
fn an_album_asked_about_is_not_counted_as_left_out() {
    let w = World::on();
    // One has a further finding, which waits until the album is identified.
    w.add(&[ONE, TWO]);
    let scan = w.scan();
    let row = w.ended(&scan);
    assert_eq!(row.queued, 2, "{row:?}");
    assert_eq!(row.left_out, Default::default(), "{row:?}");
}

/// Nothing was asked before about an album its first lookup identified: the
/// match waits for the collector.
#[test]
fn a_match_waiting_for_approval_is_not_called_already_asked() {
    let w = World::on();
    w.add(&[ONE]);
    let scan = w.scan_then(|w| {
        w.looked_up(ONE);
        w.sql("UPDATE local_attempts SET outcome = 'matched'");
    });
    let row = w.ended(&scan);
    assert_eq!((row.state, row.queued), (State::Done, 0), "{row:?}");
    assert_eq!(row.left_out.already_asked, 0, "{row:?}");
    assert_eq!(row.left_out.awaiting_approval, 1, "{row:?}");
}

#[test]
fn a_record_gone_or_of_another_database_sends_nothing() {
    let w = World::on();
    w.add(&[ONE]);
    let pruned = w.scan_then(|w| w.sql("DELETE FROM scan_commits"));
    w.add(&[TWO]);
    let earlier = w.scan_then(|w| w.sql("UPDATE scan_commits SET library_epoch='earlier'"));
    assert_eq!(w.ended(&earlier).reason, Some(SkipReason::ScanGone));
    assert!(w.row(&pruned).is_none());
    assert!(w.asked().is_empty());
}

#[test]
fn shutdown_and_a_restore_wait_their_turn() {
    let w = World::on();
    w.add(&[ONE, TWO]);
    let inside = Arc::new(AtomicBool::new(false));
    let go = Arc::new(AtomicBool::new(false));
    let (at, leave) = (inside.clone(), go.clone());
    w.steps.then(move |p| {
        if *p == DispatchPoint::Queued(1) {
            at.store(true, Ordering::SeqCst);
            while !leave.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        true
    });
    w.scan();
    until("a dispatch under way", || {
        inside.load(Ordering::SeqCst).then_some(())
    });
    // It holds the work guard while it asks.
    assert!(w.app.gate().restore_allowed().is_err());
    let app = w.app.clone();
    let closing = std::thread::spawn(move || app.shutdown());
    until("shutdown to begin", || {
        closing.is_finished().then_some(()).or_else(|| {
            go.store(true, Ordering::SeqCst);
            None
        })
    });
    closing.join().unwrap();
}

#[test]
fn the_first_scan_of_a_library_is_sent_like_any_other() {
    let w = World::on();
    let status = || w.app.ops().research().after_scan_status().unwrap();
    assert!(status().never_scanned);
    w.add(&[ONE]);
    let scan = w.scan();
    assert_eq!(w.ended(&scan).queued, 1);
    assert!(!status().never_scanned);
}

/// For quickstart.md and the timing of SC-006, run by hand on a scratch
/// database, never a real one: records a completed lookup, "no match", for
/// every new album of the scans still owed, as they are now. Offline no lookup
/// completes, so nothing would otherwise be askable. Also times what a wake
/// with nothing owed reads.
///
/// `MUSAIC_SEED_DB=<config>/library.db cargo test -p musaic-app --test
/// research_dispatch -- --ignored --nocapture seed_recorded_lookups`
#[test]
#[ignore = "run by hand on a scratch database"]
fn seed_recorded_lookups() {
    let Some(db) = std::env::var_os("MUSAIC_SEED_DB").map(PathBuf::from) else {
        panic!("set MUSAIC_SEED_DB to the scratch database");
    };
    let conn = musaic_db::open_connection(&db).unwrap();
    let albums: Vec<String> = conn
        .prepare(
            "SELECT a.album_id FROM scan_dispatches d
             JOIN scan_commit_albums a ON a.scan_id = d.scan_id AND a.kind = 'new'
             WHERE d.state = 'owed'",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut seeded = 0;
    for album in &albums {
        let digest = musaic_services::attempt::attempt_digest(&conn, album)
            .unwrap()
            .unwrap();
        seeded += conn
            .execute(
                "INSERT OR REPLACE INTO local_attempts(album_id, inputs_digest, outcome, cover, at)
                 VALUES (?1, ?2, 'no_match', NULL, 1)",
                [album, &digest],
            )
            .unwrap();
    }
    println!("seeded {seeded} of {} new albums", albums.len());
    let started = Instant::now();
    for _ in 0..100 {
        let conn = musaic_db::open_connection(&db).unwrap();
        scan_dispatches::any_owed(&conn).unwrap();
    }
    println!("an idle wake's read: {:?}", started.elapsed() / 100);
}

// ---------- with the automation rule (spec 020) ----------

/// Research on and the rule activated, with a uniquely evidenced album and
/// one that two releases fit.
fn ruled_and_researching() -> World {
    let w = World::on();
    w.activate();
    w.invent("Unique", Kind::Unique);
    w.invent("Twins", Kind::Twins);
    w
}

/// The kinds asked about `title`.
fn asked_of(w: &World, title: &str) -> Vec<String> {
    w.requests()
        .into_iter()
        .filter(|r| r.0 == rule::dir(title))
        .map(|r| r.1)
        .collect()
}

#[test]
fn research_waits_for_the_rules_run() {
    let w = ruled_and_researching();
    w.hold();
    let scan = w.scan();
    w.release();
    let row = w.ended(&scan);
    assert_eq!(row.state, State::Done, "{row:?}");
    w.ran(&scan);
    let seen = w.steps.seen.lock().unwrap().clone();
    let rule_last = seen
        .iter()
        .rposition(|p| {
            matches!(
                p,
                DispatchPoint::RuleLookup(_) | DispatchPoint::RuleCommitted(_)
            )
        })
        .expect("the rule ran");
    let research_first = seen
        .iter()
        .position(|p| {
            matches!(
                p,
                DispatchPoint::Lookup(_) | DispatchPoint::BatchStored | DispatchPoint::Queued(_)
            )
        })
        .expect("research ran");
    assert!(rule_last < research_first, "{seen:?}");
}

#[test]
fn no_request_asks_to_identify_a_confirmed_album() {
    let w = ruled_and_researching();
    let scan = w.scan();
    w.ended(&scan);
    w.ran(&scan);
    assert!(w.is_confirmed("Unique"));
    assert!(
        !asked_of(&w, "Unique").contains(&"metadata.identify".to_owned()),
        "{:?}",
        w.requests()
    );
    assert!(asked_of(&w, "Twins").contains(&"metadata.identify".to_owned()));
}

#[test]
fn a_paused_or_lapsed_rule_does_not_hold_research() {
    for paused in [true, false] {
        let w = ruled_and_researching();
        w.hold();
        let scan = w.scan();
        if paused {
            w.app.ops().automation().pause().unwrap();
        } else {
            w.app.ops().automation().deactivate().unwrap();
        }
        w.release();
        let row = w.ended(&scan);
        assert_eq!(row.state, State::Done, "{row:?}");
        assert!(asked_of(&w, "Unique").contains(&"metadata.identify".to_owned()));
        if paused {
            assert_eq!(w.run_of(&scan).unwrap().state, RunState::Owed);
        } else {
            w.run_in(&scan, RunState::Skipped);
        }
        assert_eq!(w.confirmations(), 0);
    }
}

#[test]
fn without_the_rule_nothing_changes() {
    let w = World::on();
    w.invent("Unique", Kind::Unique);
    let scan = w.scan();
    w.ended(&scan);
    assert!(asked_of(&w, "Unique").contains(&"metadata.identify".to_owned()));
    assert_eq!(w.run_of(&scan), None);
    assert_eq!(w.listed("Unique"), 0);
}

#[test]
fn with_research_off_the_rule_runs_and_nothing_is_queued() {
    let w = World::ruled();
    w.invent("Unique", Kind::Unique);
    w.invent("Twins", Kind::Twins);
    let scan = w.scan();
    w.ran(&scan);
    assert!(w.is_confirmed("Unique"));
    w.passes();
    assert!(w.requests().is_empty(), "{:?}", w.requests());
    assert_eq!(w.batches(), 0);
}

#[test]
fn a_confirmation_does_not_repeat_a_question_already_asked() {
    let w = ruled_and_researching();
    w.hold();
    let scan = w.scan();
    // A correction of its tags asked and answered before the rule looked,
    // from the album as it was then.
    let id = w.id(&rule::dir("Unique"));
    until("the work gate", || {
        w.app.ops().jobs().enqueue(&id, "metadata", "", false).ok()
    });
    let question = musaic_services::attempt::question_digest(&w.conn(), &id)
        .unwrap()
        .unwrap();
    w.sql(&format!(
        "UPDATE delegated_work SET state = 'applied', kind = 'metadata.correct',
             question_digest = '{question}'"
    ));
    w.release();
    w.ran(&scan);
    assert!(w.is_confirmed("Unique"));
    let row = w.ended(&scan);
    assert_eq!(asked_of(&w, "Unique"), ["metadata.correct"], "{row:?}");
    // Research all does not ask it again either.
    let preview = w
        .app
        .ops()
        .research()
        .preview(&PreviewRequest {
            scope: Scope::Selected(vec![id.clone()]),
            offset: 0,
            limit: None,
            compare_with: None,
            rows_of: Vec::new(),
            scan: None,
        })
        .unwrap();
    assert_eq!(preview.albums, 0, "{preview:?}");
}

#[test]
fn a_confirmation_leaves_every_queued_request_claimable() {
    let w = ruled_and_researching();
    w.hold();
    let scan = w.scan();
    let twins = w.id(&rule::dir("Twins"));
    until("the work gate", || {
        w.app.ops().jobs().enqueue(&twins, "cover", "", false).ok()
    });
    w.release();
    w.ran(&scan);
    w.ended(&scan);
    assert!(w.is_confirmed("Unique"));
    assert_eq!(w.outcome(&scan, "Twins"), Some(Ruled::Excluded));
    assert!(
        w.requests().iter().all(|r| r.2 == "queued"),
        "{:?}",
        w.requests()
    );
}
