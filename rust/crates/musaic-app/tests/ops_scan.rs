//! The `scan` operations with no HTTP in scope: a scan of the synthetic library
//! followed through typed events, replay for a second subscriber, cancel, and
//! the order of the guard and the library check, and `follow`, which never
//! starts a scan.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use musaic_app::App;
use musaic_app::ops::OpError;
use musaic_app::ops::scan::{CancelOutcome, ScanEvent, ScanFollow, ScanStatus};
use musaic_db::scan_commits::Origin;
use musaic_db::scan_dispatches::{SkipReason, State};
use musaic_events::{Event, Subscriber, Topic};
use musaic_services::gate::Busy;

fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

/// The scan thread drops its guard just after the terminal event.
fn guard_released(app: &App) {
    eventually("the work guard released", || {
        app.gate().snapshot() == (0, false)
    });
}

/// An app whose scans park in each album while `park` is set.
fn parking_app() -> (App, common::Scratch, Arc<AtomicBool>) {
    let park = Arc::new(AtomicBool::new(true));
    let p2 = Arc::clone(&park);
    let (app, s) = common::app_quiet_pool(|b| {
        b.on_scan_album(Arc::new(move |_album, _fresh| {
            let deadline = Instant::now() + Duration::from_secs(30);
            while p2.load(Ordering::SeqCst) {
                assert!(Instant::now() < deadline, "the scan was never released");
                std::thread::sleep(Duration::from_millis(2));
            }
        }))
    });
    (app, s, park)
}

fn terminals(events: &[ScanEvent]) -> usize {
    events.iter().filter(|e| e.is_terminal()).count()
}

#[test]
fn a_scan_yields_start_then_albums_then_exactly_one_terminal_event() {
    let (app, s) = common::app_quiet_pool(|b| b);
    common::configure(&app, &s);
    let events: Vec<ScanEvent> = common::scan(&app, false).collect();
    assert!(
        matches!(events.first(), Some(ScanEvent::Start { .. })),
        "{events:?}"
    );
    assert!(events.iter().any(|e| matches!(e, ScanEvent::Album { .. })));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ScanEvent::Progress { .. }))
    );
    assert_eq!(terminals(&events), 1);
    assert!(
        matches!(events.last(), Some(ScanEvent::Done(d)) if d.count > 1),
        "the terminal event is last: {:?}",
        events.last()
    );
    assert_eq!(app.ops().scan().status().status, ScanStatus::Done);
    guard_released(&app);
    // The scan saved its snapshot: the library lists its albums now.
    let list = app.ops().library().list_albums(false).unwrap();
    assert!(list.count() > 1);
}

#[test]
fn a_second_subscriber_replays_the_running_scan_from_its_first_event() {
    let (app, s, park) = parking_app();
    common::configure(&app, &s);
    let first = common::scan(&app, false);
    eventually("the first album", || app.ops().scan().status().scanned >= 1);
    // A scan runs: this one joins it rather than starting another.
    let second = common::scan(&app, false);
    park.store(false, Ordering::SeqCst);
    let a: Vec<ScanEvent> = first.collect();
    let b: Vec<ScanEvent> = second.collect();
    assert_eq!(a, b, "both see the same scan, from its start");
    assert!(matches!(b.first(), Some(ScanEvent::Start { .. })));
    assert_eq!(terminals(&b), 1);
    guard_released(&app);
}

#[test]
fn cancel_during_a_scan_yields_cancelling_then_cancelled_and_saves_nothing() {
    let (app, s, park) = parking_app();
    common::configure(&app, &s);
    let sub = common::scan(&app, false);
    eventually("the first album", || app.ops().scan().status().scanned >= 1);
    let ends = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let e2 = Arc::clone(&ends);
    app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |ev| {
            if let Event::LibraryScanStopped { reason, .. } = ev {
                e2.lock().unwrap().push(reason.clone());
            }
            Ok(())
        }),
    );
    assert!(matches!(
        app.ops().scan().cancel(),
        CancelOutcome::Requested(_)
    ));
    assert_eq!(app.ops().scan().status().status_str(), "cancelling");
    park.store(false, Ordering::SeqCst);
    let events: Vec<ScanEvent> = sub.collect();
    assert_eq!(terminals(&events), 1);
    assert!(
        matches!(events.last(), Some(ScanEvent::Cancelled(_))),
        "{events:?}"
    );
    let at = |f: fn(&ScanEvent) -> bool| events.iter().position(f).expect("event present");
    assert!(
        at(|e| matches!(e, ScanEvent::Cancelling { .. })) < events.len() - 1,
        "cancelling comes before the terminal event"
    );
    assert_eq!(app.ops().scan().status().status, ScanStatus::Cancelled);
    guard_released(&app);
    eventually("the stop published", || !ends.lock().unwrap().is_empty());
    assert_eq!(*ends.lock().unwrap(), ["cancelled"]);
    // No snapshot was written.
    let list = app.ops().library().list_albums(false).unwrap();
    assert_eq!(list.count(), 0);
    assert_eq!(list.scanned_at, "");
}

#[test]
fn cancel_works_while_a_restore_guard_is_held() {
    let (app, _s) = common::app();
    let _restore = common::hold_restore(&app);
    assert!(matches!(
        app.ops().scan().cancel(),
        CancelOutcome::NotRunning(_)
    ));
}

#[test]
fn start_without_a_library_is_no_library() {
    let (app, _s) = common::app();
    let err = app.ops().scan().start(false).unwrap_err();
    assert!(matches!(err, OpError::NoLibrary { .. }), "{err:?}");
}

#[test]
fn a_missing_library_folder_is_no_library() {
    let (app, s) = common::app();
    let lib = common::configure(&app, &s);
    std::fs::remove_dir_all(lib).unwrap();
    let err = app.ops().scan().start(false).unwrap_err();
    assert!(matches!(err, OpError::NoLibrary { .. }), "{err:?}");
}

#[test]
fn scan_operations_during_a_restore_are_busy_before_the_library_is_looked_at() {
    // No library is configured: Busy is still the answer, as the start route's.
    let (app, _s) = common::app();
    let _restore = common::hold_restore(&app);
    let busy = |e: OpError| {
        matches!(
            e,
            OpError::Busy {
                reason: Busy::Restoring,
                ..
            }
        )
    };
    assert!(busy(app.ops().scan().start(false).unwrap_err()));
    assert!(busy(app.ops().scan().rescan().unwrap_err()));
}

#[test]
fn rescan_checks_the_library_after_the_guard_and_starts_a_forced_scan() {
    let (app, s) = common::app_quiet_pool(|b| b);
    let err = app.ops().scan().rescan().unwrap_err();
    assert!(matches!(err, OpError::NoLibrary { .. }), "{err:?}");
    common::configure(&app, &s);
    let started = app.ops().scan().rescan().unwrap();
    assert_eq!(
        Some(started.library_dir),
        app.ops().library().config().library_dir
    );
    let events: Vec<ScanEvent> = following(app.ops().scan().follow());
    assert!(
        matches!(events.first(), Some(ScanEvent::Start { force: true, .. })),
        "{events:?}"
    );
    guard_released(&app);
}

fn following(f: ScanFollow) -> Vec<ScanEvent> {
    match f {
        ScanFollow::Following(sub) => sub.collect(),
        ScanFollow::Idle(s) => panic!("expected a scan to follow, got idle: {s:?}"),
    }
}

#[test]
fn follow_with_no_scan_since_startup_is_idle_and_starts_none() {
    let (app, s) = common::app_quiet_pool(|b| b);
    common::configure(&app, &s);
    match app.ops().scan().follow() {
        ScanFollow::Idle(state) => assert_eq!(state.status, ScanStatus::Idle),
        ScanFollow::Following(_) => panic!("nothing runs: there is nothing to follow"),
    }
    // Asked again a moment later: still nothing started, no guard taken.
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(app.ops().scan().status().status, ScanStatus::Idle);
    assert!(matches!(app.ops().scan().follow(), ScanFollow::Idle(_)));
    assert_eq!(app.gate().snapshot(), (0, false));
    assert_eq!(app.ops().library().list_albums(false).unwrap().count(), 0);
}

#[test]
fn follow_after_a_scan_ended_replays_it_and_starts_no_other() {
    let (app, s) = common::app_quiet_pool(|b| b);
    common::configure(&app, &s);
    let first: Vec<ScanEvent> = common::scan(&app, false).collect();
    guard_released(&app);
    let ended = app.ops().scan().status();
    assert_eq!(ended.status, ScanStatus::Done);
    let completed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c2 = Arc::clone(&completed);
    app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |ev| {
            if let Event::LibraryScanCompleted { .. } = ev {
                c2.fetch_add(1, Ordering::SeqCst);
            }
            Ok(())
        }),
    );
    // The late follower learns how the scan ended, from its own buffer.
    let replay = following(app.ops().scan().follow());
    assert_eq!(replay, first, "the same scan, replayed");
    assert!(matches!(replay.last(), Some(ScanEvent::Done(_))));
    // And no scan was started by following.
    std::thread::sleep(Duration::from_millis(50));
    let after = app.ops().scan().status();
    assert_eq!(after.status, ScanStatus::Done);
    assert_eq!(after.started_at, ended.started_at, "no new scan");
    assert_eq!(completed.load(Ordering::SeqCst), 0, "no new scan");
    assert_eq!(app.gate().snapshot(), (0, false));
}

#[test]
fn follow_joins_a_running_scan_from_its_first_event() {
    let (app, s, park) = parking_app();
    common::configure(&app, &s);
    let first = common::scan(&app, false);
    eventually("the first album", || app.ops().scan().status().scanned >= 1);
    let follower = app.ops().scan().follow();
    park.store(false, Ordering::SeqCst);
    let a: Vec<ScanEvent> = first.collect();
    let b = following(follower);
    assert_eq!(a, b, "the follower sees the running scan, from its start");
    assert_eq!(terminals(&b), 1);
    guard_released(&app);
}

#[test]
fn follow_is_not_refused_while_a_restore_guard_is_held() {
    let (app, _s) = common::app();
    let _restore = common::hold_restore(&app);
    assert!(matches!(app.ops().scan().follow(), ScanFollow::Idle(_)));
}

/// Two `start` calls while a scan is parked are one scan. This pins behaviour
/// that is already right (the service returns the running state unchanged);
/// the route that starts scans relies on it.
#[test]
fn a_second_start_while_a_scan_runs_is_the_same_scan() {
    let (app, s, park) = parking_app();
    common::configure(&app, &s);
    let completed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c2 = Arc::clone(&completed);
    app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |ev| {
            if let Event::LibraryScanCompleted { .. } = ev {
                c2.fetch_add(1, Ordering::SeqCst);
            }
            Ok(())
        }),
    );
    let first = app.ops().scan().start(false).unwrap();
    assert_eq!(first.status, ScanStatus::Running);
    eventually("the first album", || app.ops().scan().status().scanned >= 1);
    let second = app.ops().scan().start(false).unwrap();
    assert_eq!(second.status, ScanStatus::Running);
    assert_eq!(second.started_at, first.started_at, "no new scan");
    let follower = app.ops().scan().follow();
    park.store(false, Ordering::SeqCst);
    let events = following(follower);
    assert_eq!(terminals(&events), 1);
    guard_released(&app);
    assert!(app.bus().wait_background_idle(Duration::from_secs(30)));
    assert_eq!(completed.load(Ordering::SeqCst), 1);
}

// ------------------------------------------------ a folder that goes away

/// What a scan must not change when it does not save: each row's presence and
/// match, and its fingerprints and tags.
#[derive(Debug, Clone, PartialEq)]
struct Rows {
    albums: Vec<(String, Option<String>, Option<String>)>,
    fingerprints: i64,
    tags: i64,
}

fn rows(app: &App) -> Rows {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    let mut q = conn
        .prepare("SELECT id, missing_since, mb_release_group_mbid FROM albums ORDER BY id")
        .unwrap();
    let albums = q
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let count = |table: &str| -> i64 {
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    };
    Rows {
        albums,
        fingerprints: count("track_fingerprints"),
        tags: count("track_tags"),
    }
}

/// An app with the synthetic library scanned, one album matched and tagged, and
/// every album fingerprinted. Parking is off.
fn settled_library() -> (App, common::Scratch, std::path::PathBuf, Arc<AtomicBool>) {
    let (app, s, park) = parking_app();
    park.store(false, Ordering::SeqCst);
    let lib = common::configure(&app, &s);
    let events: Vec<ScanEvent> = common::scan(&app, false).collect();
    assert!(matches!(events.last(), Some(ScanEvent::Done(_))));
    common::wait_for_fingerprints(&app);
    guard_released(&app);
    let id = app.ops().library().list_albums(false).unwrap().albums[0]
        .id()
        .to_string();
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    assert!(
        musaic_db::mb_anchor::set_album_mb_anchor(&conn, &id, "rg-1", None, 90, "2026-01-01")
            .unwrap()
    );
    app.ops()
        .tags()
        .add_album_tag(&id, "Cocktail Hour", None)
        .unwrap();
    guard_released(&app);
    (app, s, lib, park)
}

fn stops(app: &App) -> Arc<std::sync::Mutex<Vec<String>>> {
    let ends = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let e2 = Arc::clone(&ends);
    app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |ev| {
            match ev {
                Event::LibraryScanStopped { reason, .. } => {
                    e2.lock().unwrap().push(reason.clone());
                }
                Event::AlbumMarkedMissing { .. } => {
                    e2.lock().unwrap().push("marked_missing".into());
                }
                _ => {}
            }
            Ok(())
        }),
    );
    ends
}

fn move_albums(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        std::fs::rename(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

/// The scan ended without saving: `aborted`, one `LibraryScanStopped`, and no
/// row changed.
fn assert_saved_nothing(
    app: &App,
    events: &[ScanEvent],
    before: &Rows,
    ends: &Arc<std::sync::Mutex<Vec<String>>>,
) {
    assert!(
        matches!(events.last(), Some(ScanEvent::Aborted(_))),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, ScanEvent::MarkedMissing { .. })),
        "{events:?}"
    );
    assert_eq!(app.ops().scan().status().status, ScanStatus::Aborted);
    guard_released(app);
    eventually("the stop published", || !ends.lock().unwrap().is_empty());
    assert!(app.bus().wait_background_idle(Duration::from_secs(30)));
    assert_eq!(*ends.lock().unwrap(), ["vanish_ratio_exceeded"]);
    assert_eq!(&rows(app), before);
}

/// The folder is back: a scan leaves every album Present, with what was
/// recorded about it.
fn assert_back(app: &App, before: &Rows) {
    let events: Vec<ScanEvent> = common::scan(app, false).collect();
    assert!(
        matches!(events.last(), Some(ScanEvent::Done(d)) if d.marked_missing_count == 0),
        "{events:?}"
    );
    guard_released(app);
    common::wait_for_fingerprints(app);
    let after = rows(app);
    assert_eq!(&after, before);
    assert!(
        after
            .albums
            .iter()
            .all(|a| a.1.as_deref().unwrap_or("").is_empty())
    );
}

/// A guard that passes without the fix: the sanity check already catches this.
#[test]
fn album_folders_that_vanish_before_an_incremental_scan_abort_it() {
    let (app, s, lib, _park) = settled_library();
    let before = rows(&app);
    assert_eq!(before.albums.len(), 13);
    let away = s.tmp.path().join("away");
    move_albums(&lib, &away);
    let ends = stops(&app);
    let events: Vec<ScanEvent> = common::scan(&app, false).collect();
    assert_saved_nothing(&app, &events, &before, &ends);
    move_albums(&away, &lib);
    assert_back(&app, &before);
}

#[test]
fn a_library_that_goes_away_after_discovery_saves_nothing() {
    let (app, s, lib, park) = settled_library();
    let before = rows(&app);
    let ends = stops(&app);
    park.store(true, Ordering::SeqCst);
    let sub = common::scan(&app, false);
    eventually("the first album", || app.ops().scan().status().scanned >= 1);
    let away = s.tmp.path().join("library-away");
    std::fs::rename(&lib, &away).unwrap();
    park.store(false, Ordering::SeqCst);
    let events: Vec<ScanEvent> = sub.collect();
    assert_saved_nothing(&app, &events, &before, &ends);
    std::fs::rename(&away, &lib).unwrap();
    assert_back(&app, &before);
}

#[test]
fn a_full_rescan_of_a_library_that_is_gone_saves_nothing() {
    let (app, s, lib, _park) = settled_library();
    let before = rows(&app);
    let ends = stops(&app);
    let away = s.tmp.path().join("library-away");
    std::fs::rename(&lib, &away).unwrap();
    app.ops().scan().rescan().unwrap();
    let events = following(app.ops().scan().follow());
    assert_saved_nothing(&app, &events, &before, &ends);
    std::fs::rename(&away, &lib).unwrap();
    assert_back(&app, &before);
}

#[test]
fn a_full_rescan_of_an_emptied_library_saves_nothing() {
    let (app, s, lib, _park) = settled_library();
    let before = rows(&app);
    let ends = stops(&app);
    let away = s.tmp.path().join("away");
    move_albums(&lib, &away);
    app.ops().scan().rescan().unwrap();
    let events = following(app.ops().scan().follow());
    assert_saved_nothing(&app, &events, &before, &ends);
    move_albums(&away, &lib);
    assert_back(&app, &before);
}

/// Each record's origin and its `scan_dispatches` row, newest first.
type Row = Option<(State, Option<SkipReason>)>;

fn records(app: &App) -> Vec<(Origin, Row)> {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    musaic_db::scan_commits::list(&conn)
        .unwrap()
        .into_iter()
        .map(|r| {
            let row = musaic_db::scan_dispatches::get(&conn, &r.id).unwrap();
            (r.origin, row.map(|d| (d.state, d.reason)))
        })
        .collect()
}

/// Spec 019: a scan the desktop starts says so; nothing has been agreed, so
/// the one that finds albums records why nothing is sent.
#[test]
fn start_and_rescan_record_a_desktop_scan() {
    let (app, s) = common::app_quiet_pool(|b| b);
    common::configure(&app, &s);
    assert!(common::scan(&app, false).count() > 2);
    guard_released(&app);
    let off = Some((State::Skipped, Some(SkipReason::Off)));
    assert_eq!(records(&app), [(Origin::Desktop, off)]);
    app.ops().scan().rescan().unwrap();
    assert!(following(app.ops().scan().follow()).len() > 2);
    guard_released(&app);
    assert_eq!(
        records(&app),
        [(Origin::Desktop, None), (Origin::Desktop, off)]
    );
}
