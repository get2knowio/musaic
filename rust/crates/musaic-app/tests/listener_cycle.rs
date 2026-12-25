//! A client that follows the work-delegation skill takes every request once
//! (spec 017, FR-021 to FR-024), against the real operations. The client is
//! scripted test code, not a verified host.

mod common;
#[path = "common/listener.rs"]
mod listener;

use std::collections::{BTreeMap, BTreeSet};

use common::{AgentWorld, agent_world_scanned};
use listener::Listener;
use musaic_app::ops::Listening;
use musaic_app::ops::agent::ListenState;
use musaic_app::ops::research::{ConfirmRequest, NotConfirmable, Preview, PreviewRequest, Scope};
use musaic_commands::PermissionKind as K;
use musaic_commands::auth::hex_encode;
use musaic_db::delegated_work::{self as db, NewWork};
use musaic_db::local_attempts::{self, Attempt, Outcome};
use serde_json::json;
use sha2::{Digest, Sha256};

const RESEARCH: &[K] = &[K::LibraryRead, K::ProposalSubmit];

fn pair(w: &AgentWorld, name: &str) -> String {
    w.pair(name, RESEARCH).pairing.id
}

fn conn(w: &AgentWorld) -> rusqlite::Connection {
    musaic_db::open_connection(w.app.db_path()).unwrap()
}

fn album_ids(w: &AgentWorld) -> Vec<String> {
    let albums = w.app.ops().library().list_albums(false).unwrap().albums;
    albums.iter().map(|a| a.id().to_string()).collect()
}

/// Asks about one album as the desktop does, and gives the request's work id.
fn ask(w: &AgentWorld, album: &str) -> String {
    let ops = w.app.ops();
    let jobs = ops.jobs();
    let group = jobs.enqueue(album, "metadata", "", false).unwrap();
    jobs.research_items(&group.id).unwrap().remove(0).id
}

/// `n` queued requests on the first album, each with a question of its own.
fn seed_many(w: &AgentWorld, n: usize) -> Vec<String> {
    let first = ask(w, &album_ids(w)[0]);
    let c = conn(w);
    let base = db::get(&c, &first).unwrap().unwrap();
    let mut ids = vec![first];
    for i in 1..n {
        let id = format!("3ef3f326-6a82-406c-a473-{i:012x}");
        let mut input: serde_json::Value = serde_json::from_str(&base.input_json).unwrap();
        input["hint"] = json!(format!("copy {i}"));
        let input = input.to_string();
        db::enqueue(
            &c,
            &[NewWork {
                id: &id,
                group_id: &id,
                kind: &base.kind,
                album_id: &base.album_id,
                base_revision: &base.base_revision,
                input_json: &input,
                input_digest: &hex_encode(&Sha256::digest(input.as_bytes())),
                max_attempts: 3,
            }],
            w.app
                .now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64,
        )
        .unwrap();
        ids.push(id);
    }
    ids
}

fn state(w: &AgentWorld, work: &str) -> String {
    conn(w)
        .query_row(
            "SELECT state FROM delegated_work WHERE id=?1",
            [work],
            |r| r.get(0),
        )
        .unwrap()
}

fn claims_made(w: &AgentWorld, work: &str) -> i64 {
    conn(w)
        .query_row(
            "SELECT attempts FROM delegated_work WHERE id=?1",
            [work],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn a_request_between_listing_and_the_first_cursor_is_taken_once() {
    let w = agent_world_scanned();
    let pairing = pair(&w, "Listener");
    let album = album_ids(&w)[0].clone();

    // The order of skill 1.1.0, list and then cursor, misses it for good.
    let mut old = Listener::new(&w, &pairing);
    assert!(old.list_queued().is_empty());
    let work = ask(&w, &album);
    old.take_cursor();
    assert_eq!(old.poll(), (Vec::new(), false));

    // Cursor and then list: the same gap is covered by the list, and the event
    // that was already past is not needed.
    let mut new = Listener::new(&w, &pairing);
    new.take_cursor();
    let second = ask(&w, &album_ids(&w)[1]);
    let listed: Vec<_> = new
        .list_queued()
        .iter()
        .map(|i| i["workId"].as_str().unwrap().to_string())
        .collect();
    assert!(listed.contains(&work) && listed.contains(&second));
    assert_eq!(new.claim_many(), 2);
    // Its event arrives too: it is held already, so nothing is claimed again.
    let (events, _) = new.poll();
    assert_eq!(events, std::slice::from_ref(&second));
    new.claim(&second).unwrap();
    assert_eq!(claims_made(&w, &second), 1);
}

#[test]
fn a_duplicate_delivery_claims_once() {
    let w = agent_world_scanned();
    let mut l = Listener::new(&w, &pair(&w, "Listener"));
    l.take_cursor();
    let start = l.cursor();
    let work = ask(&w, &album_ids(&w)[0]);
    let (events, _) = l.poll();
    assert_eq!(events, std::slice::from_ref(&work));
    l.claim(&work).unwrap();
    // The same page again: the same event ids, all handled.
    l.rewind(start);
    assert_eq!(l.poll(), (Vec::new(), false));
    assert_eq!(claims_made(&w, &work), 1);
}

#[test]
fn two_claimants_one_holder() {
    let w = agent_world_scanned();
    let mut a = Listener::new(&w, &pair(&w, "First"));
    let mut b = Listener::new(&w, &pair(&w, "Second"));
    a.take_cursor();
    b.take_cursor();
    let work = ask(&w, &album_ids(&w)[0]);
    assert_eq!(a.poll().0, b.poll().0);
    a.claim(&work).unwrap();
    assert_eq!(b.claim(&work).unwrap_err(), "ALREADY_CLAIMED");
    assert_eq!(b.claim_many(), 0);
    assert_eq!(claims_made(&w, &work), 1);
}

#[test]
fn twenty_six_items_take_two_claims_and_complete_one_by_one() {
    let w = agent_world_scanned();
    let pairing = pair(&w, "Listener");
    let work = seed_many(&w, 26);
    let mut l = Listener::new(&w, &pairing);
    l.take_cursor();
    assert_eq!(l.list_queued().len(), 26);
    assert_eq!(l.claim_many(), 25);
    assert_eq!(l.claim_many(), 1);
    assert_eq!(l.claim_many(), 0);
    for (done, id) in work.iter().enumerate() {
        l.complete(id, "no_match").unwrap();
        let waiting = work.iter().filter(|i| state(&w, i) == "claimed").count();
        assert_eq!(waiting, 25 - done);
    }
    assert!(work.iter().all(|i| state(&w, i) == "awaiting_review"));
}

#[test]
fn an_expired_lease_is_offered_again_with_the_next_attempt_and_fails_when_spent() {
    let w = agent_world_scanned();
    let pairing = pair(&w, "Listener");
    let work = ask(&w, &album_ids(&w)[0]);
    for attempt in 1..=3 {
        // A token lasts fifteen minutes; each round logs in again.
        let mut l = Listener::new(&w, &pairing);
        l.take_cursor();
        assert_eq!(l.claim_many(), 1, "attempt {attempt}");
        assert_eq!(claims_made(&w, &work), attempt);
        w.clock.advance(301);
        assert!(
            ["LEASE_EXPIRED", "STALE_GENERATION"].contains(&l.renew(&work).unwrap_err().as_str())
        );
        w.app.ops().agent().sweep_delegation();
        if attempt < 3 {
            assert_eq!(state(&w, &work), "queued");
            assert_eq!(l.poll().0, std::slice::from_ref(&work));
            w.clock.advance(60);
        }
    }
    assert_eq!(state(&w, &work), "failed");
}

#[test]
fn a_cancelled_request_refuses_the_late_reply_and_keeps_nothing() {
    let w = agent_world_scanned();
    let mut l = Listener::new(&w, &pair(&w, "Listener"));
    let work = ask(&w, &album_ids(&w)[0]);
    l.take_cursor();
    l.claim(&work).unwrap();
    let ops = w.app.ops();
    let jobs = ops.jobs();
    let group = jobs.delegated_work().unwrap().remove(0).group_id;
    jobs.cancel_research_group(&group).unwrap();
    assert!(l.complete(&work, "proposal").is_err());
    assert_eq!(state(&w, &work), "cancelled");
    let child = jobs.research_items(&group).unwrap().remove(0);
    assert!(child.result.is_none() && child.digest.is_none());
}

/// Records, for every album, that a lookup found nothing: what "Research all"
/// asks about.
fn looked_up(w: &AgentWorld) {
    let c = conn(w);
    c.execute_batch(
        "UPDATE albums SET mb_release_group_mbid = NULL, mb_release_mbid = NULL, \
             mb_anchor_chosen = 0",
    )
    .unwrap();
    for id in album_ids(w) {
        let digest = musaic_services::attempt::attempt_digest(&c, &id)
            .unwrap()
            .unwrap();
        local_attempts::record(
            &c,
            &Attempt {
                album_id: id,
                inputs_digest: digest,
                outcome: Outcome::NoMatch,
                reason: None,
                cover_found: Some(true),
                unmatched_tracks: Some(0),
                at: 1,
            },
        )
        .unwrap();
    }
}

fn preview(w: &AgentWorld) -> Preview {
    w.app
        .ops()
        .research()
        .preview(&PreviewRequest {
            scope: Scope::All,
            offset: 0,
            limit: None,
            compare_with: None,
            rows_of: Vec::new(),
            scan: None,
        })
        .unwrap()
}

fn confirm(w: &AgentWorld, preview: &Preview) -> String {
    w.app
        .ops()
        .research()
        .confirm(
            &ConfirmRequest {
                preview_id: preview.preview_id.clone(),
                removed: Vec::new(),
                hint: None,
            },
            &mut |_| Listening::Yes,
        )
        .unwrap()
        .unwrap()
        .batch_id
        .expect("a batch was made")
}

fn counts(w: &AgentWorld, batch: &str) -> (BTreeMap<String, i64>, i64) {
    let summary = w.app.ops().jobs().research_batch(batch).unwrap().summary;
    let c = &summary.counts;
    let by_state = [
        ("queued", c.queued),
        ("claimed", c.claimed),
        ("running", c.running),
        ("awaiting_review", c.awaiting_review),
        ("applied", c.applied),
        ("discarded", c.discarded),
        ("failed", c.failed),
        ("cancelled", c.cancelled),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .map(|(k, n)| (k.to_string(), n))
    .collect();
    (by_state, summary.waiting)
}

/// Applies or discards one returned result, as the Review page does.
fn decide(w: &AgentWorld, work: &str, action: &str) {
    let ops = w.app.ops();
    let jobs = ops.jobs();
    let group = jobs
        .delegated_work()
        .unwrap()
        .into_iter()
        .find(|i| i.work_id == work)
        .unwrap()
        .group_id;
    let item = jobs
        .research_items(&group)
        .unwrap()
        .into_iter()
        .find(|i| i.id == work)
        .unwrap();
    if action == "apply" {
        let digest = item.digest.unwrap();
        let shown = jobs.research_preview(work, &digest).unwrap();
        jobs.research_decide(
            work,
            shown.revision,
            Some(&digest),
            action,
            Some(&shown.digest),
        )
        .unwrap();
    } else {
        jobs.research_decide(work, item.revision, item.digest.as_deref(), action, None)
            .unwrap();
    }
}

#[test]
fn mixed_outcomes_in_one_batch() {
    let w = agent_world_scanned();
    let pairing = pair(&w, "Listener");
    looked_up(&w);
    let batch = confirm(&w, &preview(&w));
    let mut l = Listener::new(&w, &pairing);
    l.take_cursor();
    let n = l.claim_many();
    assert!(n >= 6, "{n} requests");
    let held: Vec<String> = l.held.keys().cloned().collect();
    l.complete(&held[0], "proposal").unwrap();
    l.complete(&held[1], "proposal").unwrap();
    l.complete(&held[2], "no_match").unwrap();
    l.complete(&held[3], "needs_input").unwrap();
    l.fail(&held[4], false).unwrap();
    for rest in &held[5..] {
        let group = w
            .app
            .ops()
            .jobs()
            .delegated_work()
            .unwrap()
            .into_iter()
            .find(|i| &i.work_id == rest)
            .unwrap()
            .group_id;
        w.app.ops().jobs().cancel_research_group(&group).unwrap();
    }
    decide(&w, &held[0], "apply");
    decide(&w, &held[1], "discard");

    let (by_state, waiting) = counts(&w, &batch);
    let want: BTreeMap<String, i64> = [
        ("applied", 1),
        ("discarded", 1),
        ("awaiting_review", 2),
        ("failed", 1),
        ("cancelled", n as i64 - 5),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    assert_eq!((by_state, waiting), (want, 0));
    let outcomes: BTreeSet<Option<String>> = w
        .app
        .ops()
        .jobs()
        .delegated_work()
        .unwrap()
        .into_iter()
        .filter(|i| i.state == "awaiting_review")
        .map(|i| i.outcome)
        .collect();
    assert_eq!(
        outcomes,
        [
            Some("needs_input".to_string()),
            Some("no_match".to_string())
        ]
        .into()
    );
}

#[test]
fn a_reconnect_and_a_truncated_cursor_list_again() {
    let w = agent_world_scanned();
    let pairing = pair(&w, "Listener");
    let albums = album_ids(&w);
    let mut l = Listener::new(&w, &pairing);
    l.take_cursor();
    let start = l.cursor();
    // Away for eight days: the history it would have read is gone.
    let work = ask(&w, &albums[0]);
    w.clock.advance(8 * 24 * 3600);
    w.app.ops().agent().sweep_delegation();
    let mut l = Listener::new(&w, &pairing);
    l.rewind(start);
    assert_eq!(l.poll(), (Vec::new(), true));
    assert_eq!(l.list_queued()[0]["workId"], json!(work));
    l.claim(&work).unwrap();
    // The fresh cursor of the truncated answer goes on working.
    let later = ask(&w, &albums[1]);
    assert_eq!(l.poll(), (vec![later], false));
}

#[test]
fn a_restart_while_claimed_keeps_the_claim() {
    let mut w = agent_world_scanned();
    let pairing = pair(&w, "Listener");
    let work = ask(&w, &album_ids(&w)[0]);
    let claim = {
        let mut l = Listener::new(&w, &pairing);
        l.claim(&work).unwrap();
        l.held[&work].clone()
    };
    w.app.shutdown();
    w.app = musaic_app::App::builder(&w.scratch.config)
        .agent_secrets(w.store.clone())
        .clock(w.clock.wall())
        .subscribers(false)
        .check_sweep(false)
        .auto_snapshot(false)
        .build()
        .unwrap();
    let mut l = Listener::new(&w, &pairing);
    assert!(l.list_queued().is_empty());
    l.held.insert(work.clone(), claim);
    l.renew(&work).unwrap();
    l.complete(&work, "no_match").unwrap();
    assert_eq!(claims_made(&w, &work), 1);
}

#[test]
fn a_retryable_failure_is_found_again_without_an_event() {
    let w = agent_world_scanned();
    let mut l = Listener::new(&w, &pair(&w, "Listener"));
    let work = ask(&w, &album_ids(&w)[0]);
    l.take_cursor();
    l.claim(&work).unwrap();
    l.fail(&work, true).unwrap();
    // The requeue is announced at once, while the item still waits its turn.
    assert_eq!(l.poll().0, std::slice::from_ref(&work));
    assert_eq!(l.claim(&work).unwrap_err(), "RATE_LIMITED");
    w.clock.advance(60);
    // No event says the wait is over: the list, with availableAt, does.
    assert_eq!(l.poll(), (Vec::new(), false));
    let listed = l.list_queued();
    assert!(listed[0]["availableAt"].as_str().is_some());
    l.claim(&work).unwrap();
    assert_eq!(claims_made(&w, &work), 2);
}

/// What the desktop reads: the request's work item, the batch, Review and
/// readiness.
struct Seen {
    state: String,
    waiting: bool,
    batch: (BTreeMap<String, i64>, i64),
    suggestions: u64,
    listening: Vec<ListenState>,
}

fn seen(w: &AgentWorld, batch: &str, work: &str) -> Seen {
    let ops = w.app.ops();
    let item = ops
        .jobs()
        .delegated_work()
        .unwrap()
        .into_iter()
        .find(|i| i.work_id == work);
    Seen {
        state: state(w, work),
        waiting: item.is_some_and(|i| i.waiting_for_agent),
        batch: counts(w, batch),
        suggestions: ops.review().snapshot().unwrap().counts.suggestions,
        listening: ops
            .agent()
            .research_readiness()
            .unwrap()
            .into_iter()
            .map(|a| a.listening)
            .collect(),
    }
}

/// One batch over the library, and one of its identify requests to follow.
fn sent(w: &AgentWorld) -> (String, Vec<String>) {
    let batch = confirm(w, &preview(w));
    let items = w.app.ops().jobs().research_batch(&batch).unwrap().items;
    (batch, items.into_iter().map(|i| i.work_id).collect())
}

#[test]
fn full_cycle_with_a_listener() {
    let w = agent_world_scanned();
    looked_up(&w);
    assert_eq!(
        preview(&w).not_confirmable,
        Some(NotConfirmable::NoAssistant)
    );
    // Connected for reading only, then granted the research rights.
    let pairing = w.pair("Listener", &[K::LibraryRead]).pairing.id;
    w.app.ops().agent().grant_research_rights(&pairing).unwrap();
    let ready = preview(&w);
    assert_eq!(ready.not_confirmable, None);
    let (batch, ids) = sent(&w);
    let work = ids[0].clone();
    let total = ids.len() as i64;
    let now = seen(&w, &batch, &work);
    assert_eq!((now.state.as_str(), now.waiting), ("queued", true));
    assert_eq!(now.batch.1, total);
    assert_eq!(now.listening, [ListenState::Never]);

    let mut l = Listener::new(&w, &pairing);
    l.take_cursor();
    let now = seen(&w, &batch, &work);
    assert_eq!((now.waiting, now.batch.1), (false, 0));
    assert_eq!(now.listening, [ListenState::Now]);

    l.claim(&work).unwrap();
    let now = seen(&w, &batch, &work);
    assert_eq!(now.state, "claimed");
    assert_eq!(now.batch.0["claimed"], 1);
    l.progress(&work).unwrap();
    assert_eq!(seen(&w, &batch, &work).state, "running");
    l.complete(&work, "proposal").unwrap();
    let now = seen(&w, &batch, &work);
    assert_eq!(
        (now.state.as_str(), now.suggestions),
        ("awaiting_review", 1)
    );
    // The collector's one action.
    decide(&w, &work, "apply");
    let now = seen(&w, &batch, &work);
    assert_eq!((now.state.as_str(), now.suggestions), ("applied", 0));
    assert_eq!(now.batch.0["applied"], 1);
}

#[test]
fn full_cycle_with_a_manual_host() {
    let w = agent_world_scanned();
    looked_up(&w);
    let pairing = pair(&w, "By hand");
    let (batch, ids) = sent(&w);
    let total = ids.len();
    let now = seen(&w, &batch, &ids[0]);
    assert_eq!((now.waiting, now.batch.1), (true, total as i64));
    assert_eq!(now.listening, [ListenState::Never]);

    // Someone pastes the instructions: one session takes what is pending and
    // stops.
    {
        let mut l = Listener::new(&w, &pairing);
        l.take_cursor();
        while l.claim_many() > 0 {}
        for id in &ids {
            l.complete(id, "no_match").unwrap();
        }
    }
    w.clock.advance(180);
    let now = seen(&w, &batch, &ids[0]);
    assert_eq!(now.state, "awaiting_review");
    assert!(
        matches!(now.listening[0], ListenState::Last(_)),
        "{:?}",
        now.listening
    );
    // Asked again later: nobody is listening, and it says so.
    // The same album as the dismissed answer: its question is open again.
    let dismissed = db::get(&conn(&w), &ids[0]).unwrap().unwrap().album_id;
    decide(&w, &ids[0], "discard");
    let later = ask(&w, &dismissed);
    let item = w
        .app
        .ops()
        .jobs()
        .delegated_work()
        .unwrap()
        .into_iter()
        .find(|i| i.work_id == later)
        .unwrap();
    assert!(item.waiting_for_agent);
}
