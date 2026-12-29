//! What the research after a scan (spec 019) asks of the health checks: one
//! rerun for the matches its lookups found, however many (issue #522), and no
//! question from findings a check has still to look at again (issue #525).
//! Invented albums, a stub catalog, no network.

mod common;
#[path = "common/cover_world.rs"]
mod cover;
#[path = "common/dispatch_world.rs"]
mod world;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cover::Covers;
use musaic_app::App;
use musaic_app::app::DispatchPoint;
use musaic_db::scan_dispatches::{State, Waiting};
use musaic_events::{Event, EventKind, Subscriber, Topic};
use musaic_net::{Request, Response, Transport, TransportError};
use musaic_services::fingerprint_pool::{PoolState, PoolStatus};
use musaic_services::gate::WorkKind;
use musaic_services::production::Network;
use serde_json::json;
use world::{Tweak, until};

/// A catalog with one release for each album titled `Drive000` and up.
#[derive(Default)]
struct Catalog {
    /// While set, no request gets an answer.
    away: AtomicBool,
}

const GROUP: &str = "33333333-0000-4000-8000-000000000";

impl Transport for Catalog {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        if self.away.load(Ordering::SeqCst) {
            return Err(TransportError::Dns {
                host: request.host().to_string(),
            });
        }
        let url = request.url();
        let after = |mark: &str| {
            url.split_once(mark)
                .and_then(|(_, rest)| rest.get(..3)?.parse::<u32>().ok())
        };
        let (status, body) = if request.host().contains("coverart") {
            (404, json!({}))
        } else if let Some(n) = after(GROUP) {
            let id = format!("44444444-0000-4000-8000-000000000{n:03}");
            let group = format!("{GROUP}{n:03}");
            let title = format!("Drive{n:03}");
            let tracks = ["Track 1", "Track 2"].map(|t| json!({"title": t, "length": 1000}));
            let release = json!({
                "id": id, "date": "2001-01-01", "title": title,
                "media": [{"track-count": 2, "tracks": tracks}],
            });
            let all = json!({"id": group, "title": title, "releases": [release]});
            (200, all)
        } else if let Some(n) = after("Drive") {
            let group = json!({
                "id": format!("{GROUP}{n:03}"), "score": 100, "title": format!("Drive{n:03}"),
                "first-release-date": "2001-01-01",
                "artist-credit": [{"name": "The Invented"}],
            });
            (200, json!({"release-groups": [group], "count": 1}))
        } else {
            (
                200,
                json!({"release-groups": [], "releases": [], "count": 0}),
            )
        };
        Ok(Response {
            status,
            headers: Vec::new(),
            body: body.to_string().into_bytes(),
        })
    }
}

fn with_catalog() -> (Covers, Arc<Catalog>) {
    let catalog = Arc::new(Catalog::default());
    let held = catalog.clone();
    let tweak: Tweak = Arc::new(move |b| b.network(Network::Live(held.clone())));
    let c = Covers::off_with(tweak);
    c.w.enable();
    (c, catalog)
}

/// The names of the events published from now on, in order.
fn events(app: &App) -> Arc<Mutex<Vec<&'static str>>> {
    let seen: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let held = seen.clone();
    app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |ev| {
            held.lock().unwrap().push(ev.name());
            Ok(())
        })
        // Ahead of the subscribers that act on it.
        .priority(1)
        .name("test_events"),
    );
    seen
}

fn count(of: &Mutex<Vec<&'static str>>, name: &str) -> usize {
    of.lock().unwrap().iter().filter(|e| **e == name).count()
}

/// What the sweep would run now, by check.
fn behind(app: &App) -> Vec<&'static str> {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    let library = app.library_dir().unwrap();
    let library = musaic_scan::py_resolve(std::path::Path::new(&library));
    let env = &app.0.checks_env;
    musaic_checks::inputs::plan_stale(&conn, env, library.to_str().unwrap(), app.now())
        .unwrap()
        .into_iter()
        .map(|w| w.check_id)
        .collect()
}

/// The check runs so far: over listed albums, and over the whole library.
fn runs(c: &Covers) -> (i64, i64) {
    let of = |scope| {
        c.w.count(&format!("SELECT COUNT(*) FROM check_runs WHERE {scope}"))
    };
    (of("scope <> 'all'"), of("scope = 'all'"))
}

fn matched(c: &Covers) -> usize {
    c.w.count("SELECT COUNT(*) FROM albums WHERE mb_release_group_mbid IS NOT NULL") as usize
}

#[test]
fn the_matches_of_a_scan_start_one_rerun() {
    const ALBUMS: usize = 12;
    let (c, _) = with_catalog();
    for i in 0..ALBUMS {
        c.add(&format!("Drive{i:03}"));
    }
    c.w.hold();
    let scan = c.w.scan();
    c.w.checked();
    c.w.quiet();
    let (seen, before) = (events(&c.w.app), runs(&c));
    let alone = Arc::new(Mutex::new(0));
    let held = alone.clone();
    c.w.app.bus().register(
        Topic::Kind(EventKind::AlbumMbAnchorSet),
        Subscriber::from_fn(move |_| {
            *held.lock().unwrap() += usize::from(!musaic_events::in_bulk_run());
            Ok(())
        })
        .name("test_alone"),
    );
    c.w.release();
    assert_eq!(c.w.ended(&scan).state, State::Done);
    c.w.quiet();
    assert_eq!(matched(&c), ALBUMS);
    let after = runs(&c);
    println!(
        "{} matches, {} of them asking for a rerun each, {} batches; check runs over albums {}, \
         over the library {}",
        count(&seen, "AlbumMbAnchorSet"),
        alone.lock().unwrap(),
        count(&seen, "BulkBatchCompleted"),
        after.0 - before.0,
        after.1 - before.1,
    );
    assert_eq!(count(&seen, "AlbumMbAnchorSet"), ALBUMS);
    assert_eq!(count(&seen, "BulkBatchCompleted"), 1);
    let last = |name| seen.lock().unwrap().iter().rposition(|e| *e == name);
    assert!(last("BulkBatchCompleted") > last("AlbumMbAnchorSet"));
    assert_eq!(*alone.lock().unwrap(), 0, "no rerun of one album");
    assert_eq!(behind(&c.w.app), [""; 0]);
}

// The catalog goes away after some matches: what was found is not kept back
// until it answers again.
#[test]
fn matches_found_before_a_wait_are_announced_when_it_begins() {
    let (c, catalog) = with_catalog();
    for i in 0..4 {
        c.add(&format!("Drive{i:03}"));
    }
    c.w.hold();
    let scan = c.w.scan();
    c.w.checked();
    c.w.quiet();
    let seen = events(&c.w.app);
    let mut looked = 0;
    let away = catalog.clone();
    c.w.steps.then(move |point| {
        if matches!(point, DispatchPoint::Lookup(_)) {
            looked += 1;
            if looked == 3 {
                away.away.store(true, Ordering::SeqCst);
            }
        }
        true
    });
    c.w.release();
    c.w.waiting(&scan, Waiting::LookupsIncomplete);
    until("the matches to be announced", || {
        (count(&seen, "BulkBatchCompleted") > 0).then_some(())
    });
    assert_eq!(matched(&c), 2);
    // Each further try without a match has nothing to announce.
    c.w.passes();
    assert_eq!(count(&seen, "BulkBatchCompleted"), 1);
    catalog.away.store(false, Ordering::SeqCst);
    assert_eq!(c.w.ended(&scan).state, State::Done);
    assert_eq!(matched(&c), 4);
    assert_eq!(count(&seen, "BulkBatchCompleted"), 2);
}

/// Stopping is a wait too: the app closes, or a restore keeps the dispatcher
/// out.
#[test]
fn matches_found_before_a_stop_are_announced() {
    let (c, _) = with_catalog();
    for i in 0..3 {
        c.add(&format!("Drive{i:03}"));
    }
    c.w.hold();
    c.w.scan();
    c.w.checked();
    c.w.quiet();
    let seen = events(&c.w.app);
    let mut looked = 0;
    c.w.steps.then(move |point| {
        looked += usize::from(matches!(point, DispatchPoint::Lookup(_)));
        looked < 3
    });
    c.w.release();
    until("the matches to be announced", || {
        (count(&seen, "BulkBatchCompleted") > 0).then_some(())
    });
    assert_eq!(count(&seen, "AlbumMbAnchorSet"), 2);
    c.w.quiet();
    assert_eq!(behind(&c.w.app), [""; 0]);
}

/// [`world::World::passes`] by an event that wakes no sweep.
fn passes(c: &Covers) {
    let looks = || c.w.steps.looks.load(Ordering::SeqCst);
    let seen = looks();
    until("further passes", || {
        c.w.app.bus().publish(&Event::AlbumBatchChanged {
            batch_id: "test".into(),
        });
        (looks() >= seen + 3).then_some(())
    });
}

/// What can still bring the checks to an album while the sweep is idle.
#[derive(Debug, Clone, Copy, PartialEq)]
enum StillToCome {
    /// The pool stored an album's fingerprints and is yet to announce them.
    Pool,
    /// A rerun, or a writer yet to announce what it wrote, has the work gate.
    Gate,
    /// A background subscriber has not got as far as the gate.
    Subscriber,
    /// A write was committed and is announced a moment later.
    Announcement,
}

#[test]
fn nothing_is_asked_while_a_check_has_still_to_come() {
    for held_by in [
        StillToCome::Pool,
        StillToCome::Gate,
        StillToCome::Subscriber,
        StillToCome::Announcement,
    ] {
        // Long enough between two looks to say something in.
        let c = Covers::off_with(Arc::new(move |b| match held_by {
            StillToCome::Announcement => b.dispatch_timing(musaic_app::app::DispatchTiming {
                recheck: Duration::from_secs(2),
                tick: Duration::from_secs(5),
                retry: Duration::from_secs(5),
            }),
            _ => b,
        }));
        c.w.enable();
        c.add("Undecided");
        let app = &c.w.app;
        let go_on = Arc::new(AtomicBool::new(false));
        let mut guard = None;
        // What was behind when the questions were made.
        let asked_behind = Arc::new(Mutex::new(None));
        let (held, asker) = (asked_behind.clone(), app.clone());
        let looked_up = Arc::new(AtomicBool::new(false));
        let announce = looked_up.clone();
        c.w.steps.then(move |point| {
            if *point == DispatchPoint::BatchStored {
                *held.lock().unwrap() = Some(behind(&asker));
            }
            announce.fetch_or(*point == DispatchPoint::Look, Ordering::SeqCst);
            true
        });
        let scan = c.w.scan_then(|w| {
            w.looked_up(&cover::folder("Undecided"));
            w.checked();
            w.quiet();
            match held_by {
                StillToCome::Pool => app.pool().set_state(PoolState {
                    status: PoolStatus::Running,
                    ..PoolState::default()
                }),
                StillToCome::Gate => guard = Some(app.gate().begin(WorkKind::CheckRun).unwrap()),
                StillToCome::Subscriber => {
                    let go_on = go_on.clone();
                    let waits = Subscriber::from_fn(move |_| {
                        until("the test to go on", || {
                            go_on.load(Ordering::SeqCst).then_some(())
                        });
                        Ok(())
                    });
                    // A report, which wakes no sweep.
                    app.bus().register(
                        Topic::Kind(EventKind::ChecksRerunFinished),
                        waits.background(true).name("test_waits"),
                    );
                    app.bus().publish(&Event::ChecksRerunFinished {
                        checks: Vec::new(),
                        failed: Vec::new(),
                        album_ids: Vec::new(),
                    });
                }
                StillToCome::Announcement => {}
            }
            let stored = w
                .conn()
                .execute("UPDATE track_fingerprints SET acoustid_score = 0.5", [])
                .unwrap();
            assert!(stored > 0);
            looked_up.store(false, Ordering::SeqCst);
        });
        if held_by == StillToCome::Announcement {
            until("a look", || looked_up.load(Ordering::SeqCst).then_some(()));
        } else {
            passes(&c);
            passes(&c);
            assert_eq!(c.w.asked(), [""; 0], "{held_by:?}");
            assert!(!app.sweeper().is_busy(), "{held_by:?}: the sweep was idle");
            // It says what it waits for.
            c.w.waiting(&scan, Waiting::ChecksIncomplete);
        }

        app.bus().publish(&Event::TrackFingerprinted {
            album_id: c.id("Undecided"),
            filenames: vec![cover::TRACKS[0].into()],
        });
        go_on.store(true, Ordering::SeqCst);
        if held_by == StillToCome::Pool {
            app.pool().set_state(PoolState::default());
        }
        drop(guard);
        assert_eq!(c.w.ended(&scan).state, State::Done, "{held_by:?}");
        assert_eq!(c.w.asked(), [cover::folder("Undecided")], "{held_by:?}");
        assert_eq!(*asked_behind.lock().unwrap(), Some(vec![]), "{held_by:?}");
    }
}

// An album read before disc numbers were stored leaves the check of the whole
// library behind for good. Nothing more comes, so no question waits for it.
#[test]
fn a_check_that_cannot_look_at_some_album_holds_no_question_back() {
    let c = Covers::off();
    c.w.enable();
    c.add("Night Drive");
    let first =
        c.w.scan_then(|w| w.looked_up(&cover::folder("Night Drive")));
    c.w.ended(&first);
    c.add("Undecided");
    let app = &c.w.app;
    let stuck = Arc::new(Mutex::new(None));
    let (seen, asker) = (stuck.clone(), app.clone());
    c.w.steps.then(move |point| {
        if *point == DispatchPoint::BatchStored {
            *seen.lock().unwrap() = Some(behind(&asker));
        }
        true
    });
    let scan = c.w.scan_then(|w| {
        w.looked_up(&cover::folder("Undecided"));
        w.checked();
        w.quiet();
        w.sql(&format!(
            "UPDATE albums SET track_discs_json = NULL, track_numbers_json = '[1, 1]'
             WHERE id = '{}'",
            c.id("Night Drive")
        ));
        app.sweeper().wake();
        w.quiet();
        assert_eq!(behind(app), ["multi-disc-layout"]);
    });
    let row = c.w.ended(&scan);
    assert_eq!((row.state, row.queued), (State::Done, 1), "{row:?}");
    let left = stuck.lock().unwrap().clone();
    assert_eq!(left, Some(vec!["multi-disc-layout"]));
}
