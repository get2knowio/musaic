//! `agent.research_readiness` (spec 017): one answer to "can an assistant take
//! research, and is it listening", and the last-listened time that survives a
//! restart.

mod common;

use std::sync::{Arc, Mutex};

use common::{AgentWorld, agent_world_scanned, config_id, hold_restore};
use musaic_app::ops::agent::{AssistantReadiness, ListenState, Principal, SetupState};
use musaic_commands::auth::{ExchangeRequest, client_proof, hex_decode, random_hex};
use musaic_commands::events::{EVENT_REQUESTED, PollParams};
use musaic_commands::{Decision, PermissionKind as K};
use musaic_events::{AgentWhat, Event, Subscriber, Topic};

const RESEARCH: &[K] = &[K::LibraryRead, K::ProposalSubmit];

fn readiness(w: &AgentWorld) -> Vec<AssistantReadiness> {
    w.app.ops().agent().research_readiness().unwrap()
}

fn of<'a>(list: &'a [AssistantReadiness], id: &str) -> &'a AssistantReadiness {
    list.iter()
        .find(|a| a.id == id)
        .unwrap_or_else(|| panic!("{id} is not listed: {list:?}"))
}

fn params(cursor: Option<String>, wait_ms: Option<u32>) -> PollParams {
    PollParams {
        name: EVENT_REQUESTED.into(),
        cursor,
        wait_ms,
        ..Default::default()
    }
}

/// A poll that does not park.
fn poll(w: &AgentWorld, p: &Principal) {
    w.app
        .ops()
        .agent()
        .events_poll(p, &params(None, None))
        .unwrap();
}

fn stored(w: &AgentWorld, id: &str) -> Option<String> {
    let c = musaic_db::open_connection(w.app.db_path()).unwrap();
    musaic_db::agent::get_pairing(&c, id)
        .unwrap()
        .unwrap()
        .last_listened_at
}

/// The same config dir and secrets, a new app.
fn restart(w: &mut AgentWorld) {
    w.app.shutdown();
    w.app = musaic_app::App::builder(&w.scratch.config)
        .agent_secrets(w.store.clone())
        .clock(w.clock.wall())
        .subscribers(false)
        .check_sweep(false)
        .auto_snapshot(false)
        .build()
        .unwrap();
}

#[test]
fn each_assistant_is_added_or_authenticated_and_listens_now_once_or_never() {
    let w = agent_world_scanned();
    assert!(readiness(&w).is_empty());
    let added = w.pair("Added", RESEARCH).pairing.id;
    let used = w.pair("Used", RESEARCH).pairing.id;
    let gone = w.pair("Gone", RESEARCH).pairing.id;
    let p = w.login(&used);
    w.app.ops().agent().revoke_pairing(&gone).unwrap();

    let list = readiness(&w);
    assert_eq!(list.len(), 2, "a revoked pairing is absent: {list:?}");
    assert_eq!(
        (of(&list, &added).setup, of(&list, &added).name.as_str()),
        (SetupState::Added, "Added")
    );
    assert_eq!(of(&list, &used).setup, SetupState::Authenticated);
    for a in &list {
        assert_eq!(a.listening, ListenState::Never, "{}", a.name);
    }

    poll(&w, &p);
    assert_eq!(of(&readiness(&w), &used).listening, ListenState::Now);
    w.clock.advance(100);
    let ListenState::Last(at) = of(&readiness(&w), &used).listening.clone() else {
        panic!("{:?}", readiness(&w));
    };
    assert_eq!(Some(at), stored(&w, &used));
}

#[test]
fn missing_rights_come_from_the_scope_and_the_policy() {
    let w = agent_world_scanned();
    let both = w.pair("Both", RESEARCH).pairing.id;
    let narrow = w.pair("Narrow", &[K::LibraryRead]).pairing.id;
    let refused = w.pair("Refused", RESEARCH).pairing.id;
    w.app
        .ops()
        .agent()
        .set_policy(&refused, &[(K::ProposalSubmit, Decision::Refuse)])
        .unwrap();
    let list = readiness(&w);
    for (id, missing) in [
        (&both, vec![]),
        (&narrow, vec![K::ProposalSubmit]),
        (&refused, vec![K::ProposalSubmit]),
    ] {
        let a = of(&list, id);
        assert_eq!(a.missing_rights, missing, "{}", a.name);
        assert_eq!(a.eligible, missing.is_empty(), "{}", a.name);
    }
}

#[test]
fn listening_and_eligibility_are_separate_facts() {
    let w = agent_world_scanned();
    let narrow = w.pair("Narrow", &[K::LibraryRead]).pairing.id;
    let idle = w.pair("Idle", RESEARCH).pairing.id;
    let busy = w.pair("Busy", RESEARCH).pairing.id;
    poll(&w, &w.login(&narrow));
    poll(&w, &w.login(&busy));
    let list = readiness(&w);
    let fact = |id: &str| {
        let a = of(&list, id);
        (a.listening == ListenState::Now, a.eligible)
    };
    assert_eq!(fact(&narrow), (true, false));
    assert_eq!(fact(&idle), (false, true));
    assert_eq!(fact(&busy), (true, true));
}

#[test]
fn the_answer_holds_no_secret_and_reading_it_takes_no_guard_and_writes_nothing() {
    let w = agent_world_scanned();
    let id = w.pair("Plain", RESEARCH).pairing.id;
    w.login(&id);
    let c = musaic_db::open_connection(w.app.db_path()).unwrap();
    let version = || -> i64 {
        c.query_row("PRAGMA data_version", [], |r| r.get(0))
            .unwrap()
    };
    let before = version();
    let _restore = hold_restore(&w.app);
    let answer = format!("{:?}", readiness(&w));
    assert!(answer.contains("Plain"), "{answer}");
    assert_eq!(version(), before, "nothing was written");
    let secret = musaic_secrets::agent::get_secret(w.store.as_ref(), &config_id(&w.app), &id)
        .unwrap()
        .unwrap();
    let fingerprint = musaic_db::agent::get_pairing(&c, &id)
        .unwrap()
        .unwrap()
        .secret_fingerprint;
    for hidden in [
        secret,
        fingerprint,
        w.scratch.tmp.path().display().to_string(),
    ] {
        assert!(!answer.contains(&hidden), "{answer}");
    }
}

#[test]
fn listening_is_recorded_at_arrival_and_return_at_most_once_a_minute() {
    let w = Arc::new(agent_world_scanned());
    let id = w.pair("Steady", RESEARCH).pairing.id;
    let p = w.login(&id);
    assert_eq!(stored(&w, &id), None);
    poll(&w, &p);
    let first = stored(&w, &id).expect("written on arrival");
    w.clock.advance(30);
    poll(&w, &p);
    assert_eq!(stored(&w, &id), Some(first.clone()), "throttled");
    w.clock.advance(31);
    poll(&w, &p);
    let second = stored(&w, &id).unwrap();
    assert!(second > first, "{first} {second}");

    // A parked poll writes again when it returns.
    w.clock.advance(61);
    let head = w
        .app
        .ops()
        .agent()
        .events_poll(&p, &params(None, None))
        .unwrap()
        .cursor;
    let arrived = stored(&w, &id).unwrap();
    let parked = {
        let (w, p) = (Arc::clone(&w), p.clone());
        std::thread::spawn(move || {
            w.app
                .ops()
                .agent()
                .events_poll(&p, &params(Some(head), Some(2_000)))
                .unwrap()
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(500));
    w.clock.advance(120);
    parked.join().unwrap();
    assert!(stored(&w, &id).unwrap() > arrived);
}

#[test]
fn what_was_heard_is_kept_across_a_restart() {
    let mut w = agent_world_scanned();
    let id = w.pair("Stayer", RESEARCH).pairing.id;
    let p = w.login(&id);
    poll(&w, &p);
    let first = stored(&w, &id).unwrap();
    // Listening at shutdown, though the last write was under a minute ago.
    w.clock.advance(30);
    poll(&w, &p);
    restart(&mut w);
    let at = stored(&w, &id).unwrap();
    assert!(at > first, "{first} {at}");
    assert_eq!(
        of(&readiness(&w), &id).listening,
        ListenState::Last(at.clone())
    );
    let diagnostics = w.app.ops().agent().diagnostics().unwrap();
    assert_eq!(diagnostics[0].subscription_at, Some(at));
    assert!(!diagnostics[0].subscription_active);
}

#[test]
fn a_restore_skips_the_record_without_failing_the_poll_and_nothing_is_published() {
    let w = agent_world_scanned();
    let id = w.pair("Quiet", RESEARCH).pairing.id;
    let p = w.login(&id);
    let restore = hold_restore(&w.app);
    poll(&w, &p);
    assert_eq!(stored(&w, &id), None);
    drop(restore);
    // The first poll announces that the pairing became active; later ones
    // write and say nothing.
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = seen.clone();
    w.app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |ev: &Event| {
            sink.lock().unwrap().push(format!("{ev:?}"));
            Ok(())
        })
        .name("readiness-events"),
    );
    w.clock.advance(61);
    poll(&w, &p);
    assert!(stored(&w, &id).is_some());
    let seen = seen.lock().unwrap().clone();
    assert!(seen.is_empty(), "{seen:?}");
}

/// The bearer token an honest exchange answers with.
fn token(w: &AgentWorld, pairing: &str) -> String {
    let ops = w.app.ops();
    let agent = ops.agent();
    let hello = agent.hello();
    let secret = musaic_secrets::agent::get_secret(w.store.as_ref(), &config_id(&w.app), pairing)
        .unwrap()
        .unwrap();
    let client_nonce = random_hex(16);
    let proof = client_proof(
        &hex_decode(&secret).unwrap(),
        pairing,
        &hello.instance_id,
        &hello.server_nonce,
        &client_nonce,
    );
    let answer = agent
        .exchange(&ExchangeRequest {
            pairing_id: pairing.to_string(),
            instance_id: hello.instance_id.clone(),
            server_nonce: hello.server_nonce,
            client_nonce,
            client_proof: proof,
        })
        .unwrap();
    answer.token
}

/// Every scope and policy row of every pairing.
fn permissions(w: &AgentWorld) -> Vec<String> {
    let c = musaic_db::open_connection(w.app.db_path()).unwrap();
    let mut stmt = c
        .prepare(
            "SELECT p.id || ' ' || p.name || ' ' || p.scopes FROM agent_pairings p
             UNION ALL
             SELECT pairing_id || ' ' || kind || '=' || decision FROM agent_policies
             ORDER BY 1",
        )
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn pairing_events(w: &AgentWorld) -> Arc<Mutex<Vec<Vec<String>>>> {
    let seen: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let sink = seen.clone();
    w.app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |ev: &Event| {
            if let Event::AgentStateChanged {
                what: AgentWhat::Pairings,
                ids,
            } = ev
            {
                sink.lock().unwrap().push(ids.clone());
            }
            Ok(())
        })
        .name("grant-events"),
    );
    seen
}

fn work_on(w: &AgentWorld, n: u8) -> String {
    let reader = w.login(&w.pair(&format!("seed {n}"), &[K::LibraryRead]).pairing.id);
    let albums = w
        .call(&reader, "musaic_library_list", serde_json::json!({}))
        .unwrap()
        .to_json();
    let album = albums["items"][n as usize]["albumId"].as_str().unwrap();
    w.app
        .ops()
        .jobs()
        .enqueue(album, "metadata", "", false)
        .unwrap()
        .id
}

#[test]
fn a_grant_gives_the_two_rights_and_nothing_else() {
    let w = agent_world_scanned();
    let agent = w.app.ops();
    let agent = agent.agent();
    let narrow = w
        .pair("No submit", &[K::LibraryRead, K::TagsWrite])
        .pairing
        .id;
    let refused = w
        .pair("Refused", &[K::LibraryRead, K::ProposalSubmit])
        .pairing
        .id;
    let neither = w.pair("Neither", &[K::CoversWrite]).pairing.id;
    agent
        .set_policy(&refused, &[(K::ProposalSubmit, Decision::Refuse)])
        .unwrap();
    agent
        .set_policy(&narrow, &[(K::TagsWrite, Decision::Ask)])
        .unwrap();

    for (n, id) in [&narrow, &refused, &neither].into_iter().enumerate() {
        let group = work_on(&w, n as u8);
        let work = w.app.ops().jobs().research_items(&group).unwrap()[0]
            .id
            .clone();
        let others: Vec<String> = permissions(&w)
            .into_iter()
            .filter(|r| !r.starts_with(id.as_str()))
            .collect();
        let before = agent.list_pairings().unwrap();
        let before = before.iter().find(|p| &p.id == id).unwrap();
        let old = w.login(id);
        let old_token = token(&w, id);
        let events = pairing_events(&w);
        let granted = agent.grant_research_rights(id).unwrap();

        let grew =
            !before.scopes.contains(&K::LibraryRead) || !before.scopes.contains(&K::ProposalSubmit);
        for kind in K::ALL {
            let research = matches!(kind, K::LibraryRead | K::ProposalSubmit);
            assert_eq!(
                granted.scopes.contains(&kind),
                research || before.scopes.contains(&kind),
                "{id} {kind}"
            );
            let decision = |p: &[(K, Decision)]| p.iter().find(|(k, _)| *k == kind).unwrap().1;
            let now: Vec<_> = granted.policy.clone().into_iter().collect();
            let was: Vec<_> = before.policy.clone().into_iter().collect();
            if research {
                assert_eq!(decision(&now), Decision::Allow, "{id} {kind}");
            } else {
                assert_eq!(decision(&now), decision(&was), "{id} {kind}");
            }
        }
        assert_eq!(
            permissions(&w)
                .into_iter()
                .filter(|r| !r.starts_with(id.as_str()))
                .collect::<Vec<_>>(),
            others,
            "no other pairing changed"
        );
        assert_eq!(*events.lock().unwrap(), [vec![id.clone()]]);
        // A session open before a scope change exchanges again.
        assert_eq!(agent.authenticate(&old_token).is_err(), grew, "{id}");
        let session = if grew { w.login(id) } else { old };
        w.call(
            &session,
            "musaic_work_claim",
            serde_json::json!({"workId": work, "idempotencyKey": format!("after-grant-{n}")}),
        )
        .unwrap();

        // Again: nothing to change, nothing to say.
        let rows = permissions(&w);
        let token = token(&w, id);
        agent.grant_research_rights(id).unwrap();
        assert_eq!(permissions(&w), rows);
        assert_eq!(events.lock().unwrap().len(), 1);
        assert!(agent.authenticate(&token).is_ok());
    }
}

#[test]
fn a_grant_is_refused_for_nobody_and_during_a_restore_and_is_whole_or_nothing() {
    let w = agent_world_scanned();
    let ops = w.app.ops();
    let agent = ops.agent();
    let id = w.pair("Plain", &[K::LibraryRead]).pairing.id;
    let gone = w.pair("Gone", RESEARCH).pairing.id;
    agent.revoke_pairing(&gone).unwrap();
    for unknown in ["p_nobody", gone.as_str()] {
        let e = agent.grant_research_rights(unknown).unwrap_err();
        assert_eq!(common::agent_err_code(&e), "NOT_FOUND", "{unknown}");
    }
    // The grant has both a scope and a policy to write.
    agent
        .set_policy(&id, &[(K::LibraryRead, Decision::Refuse)])
        .unwrap();
    let before = permissions(&w);
    {
        let _restore = hold_restore(&w.app);
        assert!(agent.grant_research_rights(&id).is_err());
    }
    assert_eq!(permissions(&w), before);
    let c = musaic_db::open_connection(w.app.db_path()).unwrap();
    c.execute_batch(
        "CREATE TRIGGER no_policy BEFORE INSERT ON agent_policies
         BEGIN SELECT RAISE(ABORT,'fault'); END;",
    )
    .unwrap();
    assert!(agent.grant_research_rights(&id).is_err());
    assert_eq!(permissions(&w), before);
}
