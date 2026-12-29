//! `AgentStateChanged` reports a change of agent state; like
//! `ChecksRerunFinished` it must never cause a rerun or notify findings, while
//! the relay still carries it to the UI (T018). It never wakes the check sweep:
//! `work` is published for every claim, renewal and progress report (issue
//! #523). What of it a check reads is a `CoverAttemptsChanged` beside it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use musaic_events::{AgentWhat, Bus, Event, Relay, SideEffects, SubscriberError, register_all};

#[derive(Default)]
struct Counting {
    calls: AtomicUsize,
    wakes: AtomicUsize,
}

impl Counting {
    fn hit(&self) -> Result<(), SubscriberError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

impl SideEffects for Counting {
    fn library_dir(&self) -> Option<String> {
        Some("/lib".into())
    }
    fn resolver_invalidate(&self, _: &str) -> Result<(), SubscriberError> {
        self.hit()
    }
    fn delete_thumb(&self, _: &str) -> Result<(), SubscriberError> {
        self.hit()
    }
    fn run_post_scan_checks(&self, _: &str, _: Option<&[String]>) -> Result<(), SubscriberError> {
        self.hit()
    }
    fn run_check_scoped(&self, _: &str, _: &str, _: &[String]) -> Result<(), SubscriberError> {
        self.hit()
    }
    fn notify_findings_changed(&self) -> Result<(), SubscriberError> {
        self.hit()
    }
    fn check_sweep_wake(&self, _: &Event) -> Result<(), SubscriberError> {
        self.wakes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn an_agent_state_change_starts_nothing_and_reaches_the_relay() {
    let bus = Bus::new();
    let relay = Relay::new();
    let fx = Arc::new(Counting::default());
    register_all(&bus, fx.clone(), Some(&relay));
    let conn = relay.connect();

    for what in [
        AgentWhat::Pairings,
        AgentWhat::Approvals,
        AgentWhat::Activity,
        AgentWhat::Changes,
        AgentWhat::Hosts,
    ] {
        bus.publish(&Event::AgentStateChanged {
            what,
            ids: vec!["p_1".into()],
        });
    }
    assert!(bus.wait_background_idle(Duration::from_secs(60)));
    assert_eq!(fx.calls.load(Ordering::SeqCst), 0, "no side effect ran");
    assert_eq!(
        fx.wakes.load(Ordering::SeqCst),
        0,
        "the sweep was not woken"
    );
    for want in ["pairings", "approvals", "activity", "changes", "hosts"] {
        let msg = conn.recv_timeout(Duration::from_secs(30)).expect("relayed");
        assert_eq!(&*msg.name, "AgentStateChanged");
        assert_eq!(
            &*msg.data,
            format!(r#"{{"what": "{want}", "ids": ["p_1"]}}"#)
        );
    }
    assert!(conn.try_recv().is_none());

    bus.publish(&Event::LibraryScanCompleted {
        album_count: 1,
        scan_id: String::new(),
    });
    assert!(bus.wait_background_idle(Duration::from_secs(60)));
    assert_eq!(
        fx.wakes.load(Ordering::SeqCst),
        1,
        "other events still wake it"
    );
}

#[test]
fn of_research_only_the_attempts_to_find_covers_wake_the_sweep() {
    let bus = Bus::new();
    let relay = Relay::new();
    let fx = Arc::new(Counting::default());
    register_all(&bus, fx.clone(), Some(&relay));
    let ids = || vec!["w_1".to_string()];
    let changed = |what| Event::AgentStateChanged { what, ids: ids() };
    let attempts = Event::CoverAttemptsChanged { ids: ids() };
    for (event, wakes) in [
        (changed(AgentWhat::Operations), 0),
        (changed(AgentWhat::Work), 0),
        (attempts.clone(), 1),
    ] {
        bus.publish(&event);
        assert!(bus.wait_background_idle(Duration::from_secs(60)));
        assert_eq!(fx.wakes.load(Ordering::SeqCst), wakes, "{event:?}");
    }
    assert_eq!(fx.calls.load(Ordering::SeqCst), 0, "no side effect ran");

    let conn = relay.connect();
    bus.publish(&attempts);
    let msg = conn.recv_timeout(Duration::from_secs(30)).expect("relayed");
    assert_eq!(&*msg.name, "CoverAttemptsChanged");
    assert_eq!(&*msg.data, r#"{"ids": ["w_1"]}"#);
    assert!(!attempts.kind().is_album_scoped());
    let list = musaic_events::ArgValue::StrList(ids());
    assert_eq!(
        Event::from_fields("CoverAttemptsChanged", [("ids", list)]).unwrap(),
        attempts
    );
}

#[test]
fn the_event_round_trips_through_its_class_name() {
    use musaic_events::{ArgValue, EventKind};
    let ev = Event::from_fields(
        "AgentStateChanged",
        [
            ("what", ArgValue::Str("approvals".into())),
            ("ids", ArgValue::StrList(vec!["ap_1".into()])),
        ],
    )
    .unwrap();
    assert_eq!(ev.kind(), EventKind::AgentStateChanged);
    assert_eq!(ev.album_id(), None);
    assert!(
        Event::from_fields(
            "AgentStateChanged",
            [("what", ArgValue::Str("nope".into()))]
        )
        .is_err()
    );
    assert!(!EventKind::AgentStateChanged.is_album_scoped());
}

#[test]
fn the_hosts_family_parses_and_names_itself() {
    use musaic_events::{ArgValue, EventKind};
    let what = AgentWhat::Hosts;
    assert_eq!(AgentWhat::parse(what.as_str()), Some(what));
    let ev = Event::from_fields(
        "AgentStateChanged",
        [
            ("what", ArgValue::Str(what.as_str().into())),
            ("ids", ArgValue::StrList(vec![])),
        ],
    )
    .unwrap();
    assert_eq!(ev.kind(), EventKind::AgentStateChanged);
    assert_eq!(AgentWhat::Hosts.as_str(), "hosts");
}
