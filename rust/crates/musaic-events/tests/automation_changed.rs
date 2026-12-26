//! `AutomationChanged` reports that a run of the automation rule moved on
//! (spec 020): the run's id only. It starts no rerun, wakes no sweep and
//! notifies of no findings; the relay carries it to the UI.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use musaic_events::{
    ArgValue, Bus, Event, EventKind, Relay, SideEffects, SubscriberError, register_all,
};

#[derive(Default)]
struct Counting {
    calls: AtomicUsize,
    wakes: AtomicUsize,
    memos: AtomicUsize,
    reruns: AtomicUsize,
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
        self.memos.fetch_add(1, Ordering::SeqCst);
        self.hit()
    }
    fn delete_thumb(&self, _: &str) -> Result<(), SubscriberError> {
        self.hit()
    }
    fn run_post_scan_checks(&self, _: &str, _: Option<&[String]>) -> Result<(), SubscriberError> {
        self.reruns.fetch_add(1, Ordering::SeqCst);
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

fn changed() -> Event {
    Event::AutomationChanged {
        run_id: "r1".into(),
    }
}

#[test]
fn a_run_report_starts_nothing_and_reaches_the_relay() {
    let bus = Bus::new();
    let relay = Relay::new();
    let fx = Arc::new(Counting::default());
    register_all(&bus, fx.clone(), Some(&relay));
    let conn = relay.connect();
    bus.publish(&changed());
    assert!(bus.wait_background_idle(Duration::from_secs(60)));
    assert_eq!(fx.calls.load(Ordering::SeqCst), 0, "no side effect ran");
    assert_eq!(
        fx.wakes.load(Ordering::SeqCst),
        0,
        "the sweep was not woken"
    );
    let msg = conn.recv_timeout(Duration::from_secs(30)).expect("relayed");
    assert_eq!(&*msg.name, "AutomationChanged");
    assert_eq!(&*msg.data, r#"{"run_id": "r1"}"#);
    assert!(conn.try_recv().is_none());
}

#[test]
fn the_report_is_not_album_scoped_and_round_trips() {
    // Album-scoped subscribers would rerun checks and drop memos for it.
    assert!(!EventKind::AutomationChanged.is_album_scoped());
    assert_eq!(changed().album_id(), None);
    let ev = Event::from_fields(
        "AutomationChanged",
        [("run_id", ArgValue::Str("r1".into()))],
    )
    .unwrap();
    assert_eq!(ev, changed());
}

/// A rule's confirmation is an ordinary anchor event: the resolver's memo of
/// the album is dropped like for any other source.
#[test]
fn a_confirmation_by_the_rule_drops_the_resolvers_memo() {
    let bus = Bus::new();
    let fx = Arc::new(Counting::default());
    register_all(&bus, fx.clone(), None);
    musaic_events::context::with_bulk_run(|| {
        bus.publish(&Event::AlbumMbAnchorSet {
            album_id: "a".into(),
            source: "rule".into(),
        });
    });
    assert!(bus.wait_background_idle(Duration::from_secs(60)));
    assert_eq!(fx.memos.load(Ordering::SeqCst), 1);
    assert_eq!(fx.reruns.load(Ordering::SeqCst), 0, "inside a bulk run");
}
