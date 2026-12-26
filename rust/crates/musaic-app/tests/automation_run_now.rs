//! Run now (spec 020): a list evaluated for a scope the collector names,
//! which changes nothing until it is approved. Real scans of invented albums,
//! a stub catalog; nothing goes to the network.

mod common;
#[path = "common/dispatch_world.rs"]
mod world;

#[path = "common/rule_world.rs"]
mod rule;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use musaic_app::app::DispatchPoint;
use musaic_app::ops::automation::{RunDetail, RunKind, RunOutcome, RunReason, RunScope, RunState};
use musaic_app::ops::{Details, OpError};
use rule::*;
use world::*;

fn when_free<T>(mut op: impl FnMut() -> Result<T, OpError>) -> T {
    until("the work gate", || match op() {
        Ok(out) => Some(out),
        Err(OpError::Busy { .. }) => None,
        Err(e) => panic!("{e:?}"),
    })
}

fn reason<T: std::fmt::Debug>(result: Result<T, OpError>) -> String {
    match result {
        Err(OpError::Conflict {
            details: Some(Details::Automation { reason }),
            ..
        }) => reason.to_owned(),
        other => panic!("{other:?}"),
    }
}

/// A library with `titles`, scanned before the rule was activated, so that no
/// scan's run looks at them.
fn library(titles: &[(&str, Kind)]) -> (World, String) {
    let w = World::off_with(true);
    for (title, kind) in titles {
        w.invent(title, *kind);
    }
    let scan = w.scan();
    w.passes();
    w.activate();
    (w, scan)
}

fn prepare(w: &World, scope: &RunScope) -> String {
    when_free(|| w.app.ops().automation().run_now_prepare(scope))
}

fn detail(w: &World, id: &str) -> RunDetail {
    w.app.ops().automation().run(id).unwrap()
}

fn state_of(w: &World, id: &str, state: RunState) -> RunDetail {
    until(&format!("the run to be {state:?}"), || {
        Some(detail(w, id)).filter(|d| d.run.state == state)
    })
}

/// A list of the whole library, evaluated.
fn listed(w: &World) -> (String, String) {
    let id = prepare(w, &RunScope::Library);
    let digest = state_of(w, &id, RunState::AwaitingApproval).digest.unwrap();
    (id, digest)
}

fn approve(w: &World, id: &str, digest: &str) {
    when_free(|| w.app.ops().automation().run_now_approve(id, digest));
}

fn outcome(d: &RunDetail, title: &str) -> (Option<RunOutcome>, Option<String>) {
    let a = d
        .albums
        .iter()
        .find(|a| a.title == title)
        .unwrap_or_else(|| panic!("{title} is not listed: {d:?}"));
    (a.outcome, a.reason.clone())
}

fn said(outcome: RunOutcome, reason: Option<&str>) -> (Option<RunOutcome>, Option<String>) {
    (Some(outcome), reason.map(str::to_owned))
}

fn anchors(w: &World) -> Vec<Anchor> {
    ["Alpha", "Bravo"].iter().map(|t| w.anchor(t)).collect()
}

const TWO: [(&str, Kind); 2] = [("Alpha", Kind::Unique), ("Bravo", Kind::Unique)];

#[test]
fn needs_an_active_rule() {
    let w = World::off_with(true);
    w.invent("Alpha", Kind::Unique);
    w.scan();
    let prepare = || w.app.ops().automation().run_now_prepare(&RunScope::Library);
    assert_eq!(reason(prepare()), "not_active");
    w.activate();
    w.app.ops().automation().pause().unwrap();
    assert_eq!(reason(prepare()), "not_active");
    w.app.ops().automation().resume().unwrap();
    w.app.ops().settings().set_cleanup_mode("assisted").unwrap();
    assert_eq!(reason(prepare()), "not_active");
    assert!(w.app.ops().automation().runs().unwrap().is_empty());
}

#[test]
fn one_at_a_time() {
    let (w, _) = library(&TWO);
    let (id, _) = listed(&w);
    let again = w.app.ops().automation().run_now_prepare(&RunScope::Library);
    assert_eq!(reason(again), "run_now_open");
    when_free(|| w.app.ops().automation().run_now_cancel(&id));
    assert_ne!(prepare(&w, &RunScope::Library), id);
}

#[test]
fn each_scope_names_its_albums() {
    let (w, scan) = library(&TWO);
    w.invent("Charlie", Kind::Twins);
    let later = w.scan();
    let one = w.id(&dir("Bravo"));
    let named = |scope: RunScope| {
        let id = prepare(&w, &scope);
        let d = state_of(&w, &id, RunState::AwaitingApproval);
        when_free(|| w.app.ops().automation().run_now_cancel(&id));
        let mut titles: Vec<String> = d.albums.into_iter().map(|a| a.title).collect();
        titles.sort();
        (d.run.kind, d.run.scope.unwrap(), titles)
    };
    w.ran(&later);
    let (kind, scope, titles) = named(RunScope::Library);
    assert_eq!((kind, scope.as_str()), (RunKind::RunNow, "library"));
    assert_eq!(titles, ["Alpha", "Bravo", "Charlie"]);
    assert_eq!(named(RunScope::Scan(later.clone())).2, ["Charlie"]);
    let (_, scope, titles) = named(RunScope::Albums(vec![one, "no-such-album".into()]));
    assert_eq!(
        (scope.as_str(), titles),
        ("albums", vec!["Bravo".to_owned()])
    );
    let gone = w
        .app
        .ops()
        .automation()
        .run_now_prepare(&RunScope::Scan("no-such-scan".into()));
    assert!(
        matches!(
            &gone,
            Err(OpError::Gone {
                code: Some("scan_gone"),
                ..
            })
        ),
        "{gone:?}"
    );
    let _ = scan;
}

#[test]
fn preparing_changes_nothing() {
    let (w, _) = library(&[
        ("Alpha", Kind::Unique),
        ("Bravo", Kind::Unique),
        ("Twins", Kind::Twins),
    ]);
    let before = (files(&w.lib), anchors(&w));
    let (id, _) = listed(&w);
    let d = detail(&w, &id);
    assert_eq!(outcome(&d, "Alpha"), said(RunOutcome::WouldConfirm, None));
    assert_eq!(outcome(&d, "Twins"), said(RunOutcome::NotUnique, None));
    assert_eq!(d.run.counts.would_confirm, 2);
    assert_eq!(d.run.counts.not_unique, 1);
    let release = d.albums.iter().find(|a| a.title == "Alpha").unwrap();
    assert_eq!(release.release_mbid, Some(release_id("Alpha", 2)));
    assert_eq!(release.evidence.as_ref().unwrap().title, "Alpha");
    assert_eq!((files(&w.lib), anchors(&w)), before);
    assert_eq!(w.confirmations(), 0);
}

#[test]
fn cancelling_the_list_changes_nothing() {
    let (w, _) = library(&TWO);
    let before = anchors(&w);
    let (id, digest) = listed(&w);
    let run = when_free(|| w.app.ops().automation().run_now_cancel(&id));
    assert_eq!(run.state, RunState::Cancelled);
    let approved = w.app.ops().automation().run_now_approve(&id, &digest);
    assert_eq!(reason(approved), "not_awaiting_approval");
    w.passes();
    assert_eq!((anchors(&w), w.confirmations()), (before, 0));
}

#[test]
fn cancelling_while_evaluating_stops() {
    let (w, _) = library(&TWO);
    w.hold();
    let id = prepare(&w, &RunScope::Library);
    when_free(|| w.app.ops().automation().run_now_cancel(&id));
    w.release();
    w.passes();
    let d = detail(&w, &id);
    assert_eq!(d.run.state, RunState::Cancelled);
    assert_eq!(d.run.counts.pending, 2);
    assert_eq!(w.listed("Alpha") + w.listed("Bravo"), 0);
}

#[test]
fn an_old_digest_is_refused() {
    let (w, _) = library(&TWO);
    let (id, _) = listed(&w);
    let approved = w.app.ops().automation().run_now_approve(&id, "another");
    assert_eq!(reason(approved), "list_changed");
    assert_eq!(w.confirmations(), 0);
}

#[test]
fn approving_twice_is_refused() {
    let (w, _) = library(&TWO);
    let (id, digest) = listed(&w);
    approve(&w, &id, &digest);
    let again = w.app.ops().automation().run_now_approve(&id, &digest);
    assert_eq!(reason(again), "not_awaiting_approval");
}

#[test]
fn approving_confirms_only_listed_albums() {
    let (w, _) = library(&[("Alpha", Kind::Unique), ("Twins", Kind::Twins)]);
    let (id, digest) = listed(&w);
    let files_before = files(&w.lib);
    approve(&w, &id, &digest);
    let d = state_of(&w, &id, RunState::Done);
    assert_eq!(outcome(&d, "Alpha"), said(RunOutcome::Confirmed, None));
    assert_eq!(outcome(&d, "Twins"), said(RunOutcome::NotUnique, None));
    assert!(w.is_confirmed("Alpha"));
    assert_eq!(w.confirmations(), 1);
    assert_eq!(files(&w.lib), files_before);
}

#[test]
fn an_album_that_no_longer_qualifies_is_recorded_and_left() {
    let (w, _) = library(&TWO);
    let (id, digest) = listed(&w);
    w.sql(&format!(
        "INSERT INTO album_blocked_mb_release_groups VALUES ('{}', '{}', 't')",
        w.id(&dir("Alpha")),
        group_id("Alpha")
    ));
    approve(&w, &id, &digest);
    let d = state_of(&w, &id, RunState::Done);
    assert_eq!(
        outcome(&d, "Alpha"),
        said(RunOutcome::Excluded, Some("rejected"))
    );
    assert_eq!(outcome(&d, "Bravo"), said(RunOutcome::Confirmed, None));
    assert_eq!(w.confirmations(), 1);
}

#[test]
fn another_release_fitting_at_its_turn_is_not_confirmed() {
    let (w, _) = library(&[("Alpha", Kind::Unique)]);
    let (id, digest) = listed(&w);
    // The catalog now answers that another release is the one that fits.
    {
        let mut answers = w.service.2.answers.lock().unwrap();
        for (request, mut response) in catalog("Alpha", Kind::Unique) {
            let body = String::from_utf8(response.body).unwrap();
            response.body = body
                .replace(&release_id("Alpha", 2), &release_id("Alpha", 7))
                .into_bytes();
            answers.insert(request.replay_key(), response);
        }
    }
    approve(&w, &id, &digest);
    let d = state_of(&w, &id, RunState::Done);
    assert_eq!(
        outcome(&d, "Alpha"),
        said(RunOutcome::Changed, Some("another_release"))
    );
    assert_eq!(w.confirmations(), 0);
}

#[test]
fn an_album_added_after_the_list_is_not_touched() {
    let (w, _) = library(&[("Alpha", Kind::Unique)]);
    let (id, digest) = listed(&w);
    w.invent("Bravo", Kind::Unique);
    let scan = w.scan();
    w.ran(&scan);
    // Its own scan's run saw to it; the list did not.
    approve(&w, &id, &digest);
    let d = state_of(&w, &id, RunState::Done);
    assert_eq!(d.albums.len(), 1);
    assert_eq!(w.confirmations(), 2);
}

#[test]
fn an_album_named_twice_is_listed_once() {
    let (w, _) = library(&TWO);
    let alpha = w.id(&dir("Alpha"));
    let id = prepare(&w, &RunScope::Albums(vec![alpha.clone(), alpha]));
    let d = state_of(&w, &id, RunState::AwaitingApproval);
    assert_eq!(d.albums.len(), 1);
}

/// Failed lookups while the list was made are not held against its approval.
#[test]
fn an_approved_album_has_its_own_tries() {
    let (w, _) = library(&[("Alpha", Kind::Unique)]);
    // Two failures, an answer, a failure, an answer.
    let service = w.service.clone();
    let mut lookups = 0;
    w.steps.then(move |p| {
        if matches!(p, DispatchPoint::RuleLookup(_)) {
            lookups += 1;
            let mut failing = service.2.failing.lock().unwrap();
            failing.clear();
            if [1, 2, 4].contains(&lookups) {
                failing.push(search_url("Alpha"));
            }
        }
        true
    });
    let (id, digest) = listed(&w);
    approve(&w, &id, &digest);
    let d = state_of(&w, &id, RunState::Done);
    assert_eq!(outcome(&d, "Alpha"), said(RunOutcome::Confirmed, None));
}

/// Run `act` once, at the first confirmation.
fn at_first_commit(
    w: &World,
    act: impl FnOnce(&musaic_app::App) + Send + 'static,
) -> Arc<AtomicBool> {
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    let app = w.app.clone();
    let mut act = Some(act);
    w.steps.then(move |p| {
        if matches!(p, DispatchPoint::RuleCommitted(_))
            && let Some(act) = act.take()
        {
            act(&app);
            flag.store(true, Ordering::SeqCst);
        }
        true
    });
    done
}

#[test]
fn a_pause_keeps_the_rest_for_resume() {
    let (w, _) = library(&TWO);
    let (id, digest) = listed(&w);
    let paused = at_first_commit(&w, |app| {
        app.ops().automation().pause().unwrap();
    });
    approve(&w, &id, &digest);
    until("the pause", || paused.load(Ordering::SeqCst).then_some(()));
    w.passes();
    assert_eq!(w.confirmations(), 1);
    assert_eq!(detail(&w, &id).run.state, RunState::Running);
    w.app.ops().automation().resume().unwrap();
    state_of(&w, &id, RunState::Done);
    assert_eq!(w.confirmations(), 2);
}

#[test]
fn a_lapse_ends_it() {
    let (w, _) = library(&TWO);
    let (id, digest) = listed(&w);
    w.app.ops().automation().deactivate().unwrap();
    let d = state_of(&w, &id, RunState::Skipped);
    assert_eq!(d.run.reason, Some(RunReason::Lapsed));
    assert_eq!(d.digest, None);
    let approved = w.app.ops().automation().run_now_approve(&id, &digest);
    assert_eq!(reason(approved), "not_awaiting_approval");
    assert_eq!(w.confirmations(), 0);
}

#[test]
fn a_restart_while_evaluating_is_interrupted() {
    let (mut w, _) = library(&TWO);
    let died = Arc::new(AtomicBool::new(false));
    let flag = died.clone();
    w.steps.then(move |p| {
        if matches!(p, DispatchPoint::RuleLookup(_)) {
            flag.store(true, Ordering::SeqCst);
            return false;
        }
        true
    });
    let id = prepare(&w, &RunScope::Library);
    until("the first lookup", || {
        died.load(Ordering::SeqCst).then_some(())
    });
    w.restart();
    assert_eq!(detail(&w, &id).run.state, RunState::Interrupted);
    w.passes();
    assert_eq!(w.listed("Alpha") + w.listed("Bravo"), 0);
    // A list that is waiting survives.
    let (id, digest) = listed(&w);
    w.restart();
    assert_eq!(detail(&w, &id).run.state, RunState::AwaitingApproval);
    approve(&w, &id, &digest);
    state_of(&w, &id, RunState::Done);
    assert_eq!(w.confirmations(), 2);
}

#[test]
fn an_owed_scan_goes_first() {
    let (w, _) = library(&[("Alpha", Kind::Unique)]);
    w.hold();
    let id = prepare(&w, &RunScope::Albums(vec![w.id(&dir("Alpha"))]));
    w.invent("Bravo", Kind::Unique);
    w.scan();
    let order = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = order.clone();
    w.steps.then(move |p| {
        if let DispatchPoint::RuleLookup(album) = p {
            seen.lock().unwrap().push(album.clone());
        }
        true
    });
    // A scan whose checks are still running holds nothing up, so wait.
    w.checked();
    w.release();
    state_of(&w, &id, RunState::AwaitingApproval);
    assert_eq!(
        *order.lock().unwrap(),
        [w.id(&dir("Bravo")), w.id(&dir("Alpha"))]
    );
}
