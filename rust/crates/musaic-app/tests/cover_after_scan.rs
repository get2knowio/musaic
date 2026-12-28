//! The lists the cover rule prepares after a scan (spec 021, User Story 2):
//! what is listed, when, and that preparing writes nothing to the library.

mod common;
#[path = "common/cover_world.rs"]
mod cover;
#[path = "common/rule_world.rs"]
mod rule;
#[path = "common/dispatch_world.rs"]
mod world;

use std::sync::atomic::Ordering;

use cover::{Covers, Flac, folder};
use musaic_app::app::DispatchPoint;
use musaic_app::ops::cover_rule::{RuleState, RunState, Status};
use musaic_app::ops::{Details, OpError};
use musaic_db::cover_runs::{self, SkipReason};
use musaic_events::Event;
use world::{BROKEN, OFFLINE, until};

fn tries(c: &Covers, run: &str) -> u32 {
    cover_runs::albums(&c.w.conn(), run)
        .unwrap()
        .iter()
        .map(|a| a.tries)
        .sum()
}

#[test]
fn a_scan_prepares_one_list_of_its_new_albums() {
    let c = Covers::on();
    c.add("Night Drive");
    c.image("Night Drive");
    c.add("Undecided");
    let scan = c.w.scan_then(|_| c.choose("Night Drive"));
    let run = c.listed(&scan);

    let detail = c.detail(&run);
    assert!(detail.digest.is_some());
    assert_eq!(detail.run.counts.eligible, 1);
    assert_eq!(detail.run.counts.left_out, 1);
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("eligible"));
    assert_eq!(
        c.outcome(&run, "Undecided"),
        (Some("left_out"), Some("not_confirmed".into()))
    );
    assert_eq!(c.w.app.ops().cover_rule().status().unwrap().lists, [run]);
    assert_eq!(c.w.count("SELECT COUNT(*) FROM cover_runs"), 1);
}

#[test]
fn a_scan_with_nothing_eligible_ends_without_a_list_to_approve() {
    let c = Covers::on();
    c.add("Undecided");
    let scan = c.w.scan();
    let id = until("the scan's run", || c.run_of(&scan).map(|r| r.id));
    c.run_in(&id, RunState::Done);
    assert!(c.detail(&id).digest.is_none());
    assert!(
        c.w.app
            .ops()
            .cover_rule()
            .status()
            .unwrap()
            .lists
            .is_empty()
    );
}

#[test]
fn two_scans_give_two_waiting_lists() {
    let c = Covers::on();
    let first = c.prepared(&["Night Drive"]);
    let second = c.prepared(&["Day Drive"]);
    assert_ne!(first, second);
    assert_eq!(
        c.w.app.ops().cover_rule().status().unwrap().lists,
        [first, second]
    );
}

#[test]
fn offline_the_list_waits_and_spends_no_try() {
    let c = Covers::on();
    c.w.service.0.store(OFFLINE, Ordering::SeqCst);
    let scan = c.scan_of(&["Night Drive"]);
    let id = until("the scan's run", || c.run_of(&scan).map(|r| r.id));
    until("a request that got no answer", || {
        c.w.service
            .2
            .sent
            .lock()
            .unwrap()
            .iter()
            .any(|u| u.contains("coverart"))
            .then_some(())
    });
    c.w.passes();
    assert_ne!(c.detail(&id).run.state, RunState::Done);
    assert_eq!(tries(&c, &id), 0);
    assert_eq!(c.outcome(&id, "Night Drive").0, None);

    c.w.service.0.store(0, Ordering::SeqCst);
    c.listed(&scan);
    assert_eq!(c.outcome(&id, "Night Drive").0, Some("eligible"));
}

#[test]
fn a_started_offline_app_asks_for_nothing() {
    let mut c = Covers::on();
    c.w.go_offline();
    let scan = c.scan_of(&["Night Drive"]);
    let id = until("the scan's run", || c.run_of(&scan).map(|r| r.id));
    c.w.passes();
    assert_eq!(c.detail(&id).run.state, RunState::Owed);
    assert!(
        !c.w.service
            .2
            .sent
            .lock()
            .unwrap()
            .iter()
            .any(|u| u.contains("coverart"))
    );
}

#[test]
fn an_archive_that_keeps_failing_leaves_the_album_out() {
    let c = Covers::on();
    c.w.service.0.store(BROKEN, Ordering::SeqCst);
    let scan = c.scan_of(&["Night Drive"]);
    let id = until("the scan's run", || c.run_of(&scan).map(|r| r.id));
    c.run_in(&id, RunState::Done);
    assert_eq!(
        c.outcome(&id, "Night Drive"),
        (Some("left_out"), Some("image_unavailable".into()))
    );
    assert_eq!(tries(&c, &id), 3);
}

#[test]
fn a_running_scan_and_an_absent_folder_are_waited_for() {
    let c = Covers::on();
    c.add("Night Drive");
    c.image("Night Drive");
    let away = c.w.lib.with_extension("away");
    let scan = c.w.scan_then(|_| {
        c.choose("Night Drive");
        std::fs::rename(&c.w.lib, &away).unwrap();
    });
    let id = until("the scan's run", || c.run_of(&scan).map(|r| r.id));
    c.w.passes();
    assert_eq!(c.detail(&id).run.state, RunState::Owed);
    std::fs::rename(&away, &c.w.lib).unwrap();

    // A second scan is held at its album: the list is not prepared meanwhile.
    c.w.hold();
    c.w.scan_gate.0.store(true, Ordering::SeqCst);
    until("the scan to start", || {
        c.w.app.ops().scan().start(true).ok()
    });
    c.w.release();
    c.w.passes();
    assert_eq!(c.detail(&id).run.state, RunState::Owed);
    c.w.scan_gate.0.store(false, Ordering::SeqCst);
    c.listed(&scan);
}

#[test]
fn a_list_being_prepared_at_a_restart_is_interrupted() {
    let mut c = Covers::on();
    c.w.steps
        .then(|point| !matches!(point, DispatchPoint::CoverLookup(_)));
    let scan = c.scan_of(&["Night Drive"]);
    let id = until("the scan's run", || c.run_of(&scan).map(|r| r.id));
    until("the list to be under way", || {
        (c.detail(&id).run.state == RunState::Evaluating).then_some(())
    });
    c.restart();
    assert_eq!(c.detail(&id).run.state, RunState::Interrupted);
    c.w.passes();
    assert_eq!(c.detail(&id).run.state, RunState::Interrupted);
}

#[test]
fn preparing_changes_no_file_folder_or_match() {
    let c = Covers::on();
    c.add("Night Drive");
    c.image("Night Drive");
    let mut before = None;
    let scan = c.w.scan_then(|_| {
        c.choose("Night Drive");
        before = Some(c.files());
    });
    c.listed(&scan);
    assert_eq!(Some(c.files()), before);
    assert_eq!(
        c.w.count("SELECT COUNT(*) FROM albums WHERE mb_anchor_chosen = 1"),
        1
    );
    assert!(
        !c.w.scratch
            .config
            .join("cover-runs")
            .join(&c.run_of(&scan).unwrap().id)
            .exists()
    );
}

#[test]
fn a_waiting_list_changes_nothing_however_many_passes() {
    let mut c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let before = c.files();
    for _ in 0..3 {
        c.w.passes();
    }
    c.restart();
    c.w.passes();
    assert_eq!(c.detail(&run).run.state, RunState::AwaitingApproval);
    assert_eq!(c.files(), before);
    assert!(c.seams.points.lock().unwrap().is_empty());
}

#[test]
fn nothing_is_prepared_with_the_rule_off_paused_lapsed_or_in_manual() {
    for state in ["off", "paused", "lapsed", "manual"] {
        for mode in ["manual", "assisted", "intelligent"] {
            let c = Covers::off();
            let ops = c.w.app.ops();
            let settings = ops.settings();
            settings.set_cleanup_mode("assisted").unwrap();
            if state != "off" {
                c.activate();
            }
            match state {
                "paused" => {
                    c.w.app.ops().cover_rule().pause().unwrap();
                }
                // Manual lapses the consent; choosing back does not revive it.
                "lapsed" => {
                    settings.set_cleanup_mode("manual").unwrap();
                }
                _ => {}
            }
            settings
                .set_cleanup_mode(if state == "manual" { "manual" } else { mode })
                .unwrap();
            let scan = c.scan_of(&["Night Drive"]);
            c.w.passes();
            let run = c.run_of(&scan);
            match run {
                None => {}
                Some(run) => assert_eq!(
                    (run.state.as_str(), run.reason),
                    ("skipped", Some(SkipReason::Paused)),
                    "{state} {mode}"
                ),
            }
            assert!(
                c.w.app
                    .ops()
                    .cover_rule()
                    .status()
                    .unwrap()
                    .lists
                    .is_empty()
            );
            assert!(
                !c.w.scratch.config.join("cover-images").exists(),
                "{state} {mode}: something was fetched"
            );
        }
    }
}

#[test]
fn a_waiting_list_ends_when_the_rule_is_turned_off() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    c.w.app.ops().cover_rule().deactivate().unwrap();
    let detail = c.detail(&run);
    assert_eq!(detail.run.state, RunState::Skipped);
    assert_eq!(detail.run.reason.as_deref(), Some("lapsed"));
    assert!(detail.digest.is_none());
}

/// The invented album the release rule can confirm: three tracks as the
/// catalog holds them, with audio.
fn invent_confirmable(c: &Covers, title: &str) {
    let dir = c.w.lib.join(rule::dir(title));
    std::fs::create_dir_all(&dir).unwrap();
    for (i, (name, seconds)) in [("Headlights", 31), ("Ring Road", 42), ("Overpass", 53)]
        .iter()
        .enumerate()
    {
        let n = i as u8 + 1;
        let mut flac = Flac::numbered(n);
        flac.seconds = *seconds;
        flac.tags = [
            ("title", name.to_string()),
            ("artist", rule::ARTIST.to_string()),
            ("albumartist", rule::ARTIST.to_string()),
            ("album", title.to_string()),
            ("tracknumber", n.to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        flac.write(&dir.join(format!("{n:02} - {name}.flac")));
    }
    let mut answers = c.w.service.2.answers.lock().unwrap();
    for (request, response) in rule::catalog(title, rule::Kind::Unique) {
        answers.insert(request.replay_key(), response);
    }
    drop(answers);
    c.image(title);
    let png = c.w.service.2.images.lock().unwrap()[&cover::release_of(title)].clone();
    c.w.service
        .2
        .images
        .lock()
        .unwrap()
        .insert(rule::release_id(title, 2), png);
}

#[test]
fn an_album_the_release_rule_confirms_is_on_the_same_scans_list() {
    let c = Covers::off();
    c.w.activate();
    c.activate();
    invent_confirmable(&c, "Night Drive");
    let scan = c.w.scan();
    let run = c.listed(&scan);
    let album = c.album(&run, "Night Drive");
    assert_eq!(album.outcome, Some("eligible"));
    assert_eq!(album.release_mbid, Some(rule::release_id("Night Drive", 2)));
    assert!(c.w.is_confirmed("Night Drive"));
}

#[test]
fn a_paused_or_lapsed_release_rule_holds_no_list_back() {
    for lapsed in [false, true] {
        let c = Covers::off();
        c.w.activate();
        c.activate();
        if lapsed {
            let ops = c.w.app.ops();
            ops.settings().set_cleanup_mode("assisted").unwrap();
        } else {
            c.w.app.ops().automation().pause().unwrap();
        }
        let run = c.prepared(&["Night Drive"]);
        assert_eq!(
            c.outcome(&run, "Night Drive").0,
            Some("eligible"),
            "{lapsed}"
        );
    }
}

#[test]
fn research_does_not_wait_for_the_list() {
    let c = Covers::on();
    c.w.enable();
    // Only the full front image gets no answer; lookups go on.
    let full = format!("{}/front", cover::release_of("Night Drive"));
    c.w.service.2.silent.lock().unwrap().push(full);
    c.add("Undecided");
    let scan = c.scan_of(&["Night Drive"]);
    until("the research request", || {
        c.w.asked().contains(&folder("Undecided")).then_some(())
    });
    let id = c.run_of(&scan).unwrap().id;
    // Research is queued before the dispatcher has necessarily started on the
    // list; either way the list is not made yet.
    let state = c.detail(&id).run.state;
    assert!(
        matches!(state, RunState::Owed | RunState::Evaluating),
        "{state:?}"
    );
    c.w.service.2.silent.lock().unwrap().clear();
    c.listed(&scan);
}

// A lookup of another album has stored its match and not said so yet: for a
// moment a check of the whole library is behind and the sweep idle.
#[test]
fn a_write_announced_a_moment_later_leaves_no_album_out() {
    let c = Covers::on();
    c.add("Undecided");
    c.add("Night Drive");
    c.image("Night Drive");
    let (app, w) = (c.w.app.clone(), &c.w);
    let scan = w.scan_then(|w| {
        c.choose("Night Drive");
        w.checked();
        w.quiet();
        let other = c.id("Undecided");
        let mut looks = 0;
        w.steps.then(move |point| {
            if matches!(point, DispatchPoint::CoverLookup(id) if *id != other) {
                looks += 1;
                if looks == 1 {
                    musaic_db::open_connection(app.db_path())
                        .unwrap()
                        .execute(
                            "UPDATE albums SET mb_match_score = 95 WHERE id = ?1",
                            [&other],
                        )
                        .unwrap();
                } else if looks == 2 {
                    app.bus().publish(&Event::AlbumMatchRefreshed {
                        album_id: other.clone(),
                    });
                }
            }
            true
        });
    });
    let run = c.listed(&scan);
    assert_eq!(c.outcome(&run, "Night Drive").0, Some("eligible"));
}

#[test]
fn an_image_just_fetched_is_not_removed_as_unused() {
    let c = Covers::on();
    let first = c.prepared(&["Night Drive"]);
    let (app, id) = (c.w.app.clone(), first.clone());
    *c.seams.at_space.lock().unwrap() = Some(Box::new(move || {
        app.ops().cover_rule().cancel(&id).unwrap();
    }));
    let second = c.prepared(&["Another Drive"]);
    assert!(c.seams.at_space.lock().unwrap().is_none());
    assert_eq!(
        c.detail(&first).run.state,
        musaic_app::ops::cover_rule::RunState::Cancelled
    );
    c.approve(&second);
    c.finished(&second);
    assert_eq!(c.outcome(&second, "Another Drive"), (Some("written"), None));
}

// ---------- turned off around a restore ----------

fn row_state(c: &Covers, run: &str) -> RunState {
    cover_runs::get(&c.w.conn(), run).unwrap().unwrap().state
}

fn consent_state(c: &Covers) -> Option<String> {
    let bytes = std::fs::read(c.w.scratch.config.join("cover-rule.json")).ok()?;
    let consent: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    Some(consent["state"].as_str().unwrap().to_owned())
}

/// Ask while a restore replaces the database file: the consent becomes
/// `wanted` at once, the waiting list stays as it is until the file is there
/// again, and then there is the answer.
fn while_the_file_is_replaced(
    c: &Covers,
    run: &str,
    wanted: Option<&str>,
    ask: impl Fn(&musaic_app::App) -> Result<Status, OpError> + Send + 'static,
) -> Status {
    let app = c.w.app.clone();
    let replacing = app.0.db_gate.write().unwrap();
    let asked = {
        let app = app.clone();
        std::thread::spawn(move || ask(&app))
    };
    until("the consent", || {
        (consent_state(c).as_deref() == wanted).then_some(())
    });
    // What it does next would be done within these.
    for _ in 0..40 {
        assert!(!asked.is_finished(), "the database was opened");
        assert_eq!(row_state(c, run), RunState::AwaitingApproval);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    drop(replacing);
    asked.join().unwrap().unwrap()
}

#[test]
fn turning_the_rule_off_during_a_restore_holds_at_once_and_ends_the_lists_after() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let after =
        while_the_file_is_replaced(&c, &run, None, |app| app.ops().cover_rule().deactivate());
    assert_eq!(after.state, RuleState::Off);
    assert!(after.lists.is_empty());
    assert_eq!(row_state(&c, &run), RunState::Skipped);
}

#[test]
fn pausing_during_a_restore_holds_at_once() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let after = while_the_file_is_replaced(&c, &run, Some("paused"), |app| {
        app.ops().cover_rule().pause()
    });
    assert_eq!(after.state, RuleState::Paused);
    assert_eq!(after.lists, std::slice::from_ref(&run));
    assert_eq!(row_state(&c, &run), RunState::AwaitingApproval);
}

// The restore refuses the file it is given, so the database stays: what the
// withdrawal owed is done in it.
#[test]
fn a_refused_restore_leaves_no_list_of_a_rule_turned_off_meanwhile() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let restore = common::hold_restore(&c.w.app);
    c.w.app.ops().cover_rule().deactivate().unwrap();
    drop(restore);
    let bad = c.w.scratch.tmp.path().join("bad.db");
    std::fs::write(&bad, b"not a database").unwrap();
    let got = until("the restore", || {
        match c.w.app.ops().database().restore_from(&bad) {
            Err(OpError::Busy { .. }) => None,
            other => Some(other),
        }
    });
    assert!(got.is_err());
    assert_eq!(row_state(&c, &run), RunState::Skipped);
    assert_eq!(
        c.w.app.ops().cover_rule().status().unwrap().state,
        RuleState::Off
    );
}

// The consent is withdrawn before the waiting lists are ended: a process that
// died in between owes the second.
#[test]
fn a_list_whose_consent_was_withdrawn_is_ended_at_the_next_start() {
    let mut c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    std::fs::remove_file(c.w.scratch.config.join("cover-rule.json")).unwrap();
    c.restart();
    assert_eq!(row_state(&c, &run), RunState::Skipped);
}

#[test]
fn a_paused_or_unreadable_consent_ends_no_list_at_the_next_start() {
    let mut c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    c.w.app.ops().cover_rule().pause().unwrap();
    c.restart();
    assert_eq!(row_state(&c, &run), RunState::AwaitingApproval);
    std::fs::write(c.w.scratch.config.join("cover-rule.json"), b"{").unwrap();
    c.restart();
    assert_eq!(row_state(&c, &run), RunState::AwaitingApproval);
}

// A list of the database before the restore is not acted on, even under a new
// consent and even were it left waiting.
#[test]
fn a_list_from_before_a_restore_is_never_written() {
    let c = Covers::on();
    let run = c.prepared(&["Night Drive"]);
    let before = c.files();
    let made = until("the snapshot", || {
        c.w.app.ops().database().create_snapshot().ok()
    });
    until("the restore", || {
        c.w.app
            .ops()
            .database()
            .restore_snapshot(&made.filename)
            .ok()
    });
    until("the activation", || {
        let ops = c.w.app.ops();
        let digest = ops.cover_rule().preview().ok()?.digest;
        ops.cover_rule().activate(&digest).ok()
    });
    assert_eq!(row_state(&c, &run), RunState::Skipped);
    let consent: serde_json::Value =
        serde_json::from_slice(&std::fs::read(c.w.scratch.config.join("cover-rule.json")).unwrap())
            .unwrap();
    // No pass of the preparer in between, which would end it again.
    c.w.hold();
    c.w.sql(&format!(
        "UPDATE cover_runs SET state = 'awaiting_approval', reason = NULL, ended_at = NULL,
             consent_id = '{}' WHERE id = '{run}'",
        consent["consent_id"].as_str().unwrap()
    ));
    let status = c.w.app.ops().cover_rule().status().unwrap();
    assert!(status.lists.is_empty());
    let digest = c.detail(&run).digest.unwrap();
    let got = until("the work gate", || {
        match c.w.app.ops().cover_rule().approve(&run, &digest, None) {
            Err(OpError::Busy { .. }) => None,
            other => Some(other),
        }
    });
    assert!(
        matches!(
            got,
            Err(OpError::Conflict {
                details: Some(Details::CoverRule {
                    reason: "not_active"
                }),
                ..
            })
        ),
        "{got:?}"
    );
    c.w.release();
    c.w.passes();
    assert_eq!(c.files(), before);
}
