//! `AlbumMatchRefreshed` says that a lookup renewed the time or score of the
//! match an album has (issue #499). The checks read that row, so it wakes the
//! check sweep; the match is the same, so it drops no memo, starts no rerun and
//! notifies of no findings.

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

fn refreshed() -> Event {
    Event::AlbumMatchRefreshed {
        album_id: "a1".into(),
    }
}

#[test]
fn a_refreshed_match_only_wakes_the_sweep_and_reaches_the_relay() {
    let bus = Bus::new();
    let relay = Relay::new();
    let fx = Arc::new(Counting::default());
    register_all(&bus, fx.clone(), Some(&relay));
    let conn = relay.connect();
    bus.publish(&refreshed());
    assert!(bus.wait_background_idle(Duration::from_secs(60)));
    assert_eq!(fx.calls.load(Ordering::SeqCst), 0, "no side effect ran");
    assert_eq!(fx.wakes.load(Ordering::SeqCst), 1, "the sweep was woken");
    let msg = conn.recv_timeout(Duration::from_secs(30)).expect("relayed");
    assert_eq!(&*msg.name, "AlbumMatchRefreshed");
    assert_eq!(&*msg.data, r#"{"album_id": "a1"}"#);
    assert!(conn.try_recv().is_none());
}

#[test]
fn the_event_is_not_album_scoped_and_round_trips() {
    // Album-scoped subscribers would rerun checks and drop memos for it.
    assert!(!EventKind::AlbumMatchRefreshed.is_album_scoped());
    assert_eq!(refreshed().album_id(), None);
    let ev = Event::from_fields(
        "AlbumMatchRefreshed",
        [("album_id", ArgValue::Str("a1".into()))],
    )
    .unwrap();
    assert_eq!(ev, refreshed());
}
