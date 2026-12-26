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
use musaic_app::ops::cover_rule::RunState;
use musaic_db::cover_runs::{self, SkipReason};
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
        .then(|point| !matches!(point, musaic_app::app::DispatchPoint::CoverLookup(_)));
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
