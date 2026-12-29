//! What follows a lookup leaves no check behind an idle sweep (issue #499):
//! the research asked for once the albums are looked up, and how a request
//! ends. Invented albums, stub services, no network.

mod common;
#[path = "common/cover_world.rs"]
mod cover;
#[path = "common/listener.rs"]
mod listener;
#[path = "common/dispatch_world.rs"]
mod world;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::AgentWorld;
use cover::Covers;
use listener::Listener;
use musaic_app::App;
use musaic_commands::PermissionKind;
use musaic_db::scan_dispatches::State;
use musaic_events::{Subscriber, Topic};
use musaic_secrets::MemoryStore;
use world::until;

/// What the sweep would run now, by check.
fn stale(app: &App) -> Vec<(&'static str, usize)> {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    let library = app.library_dir().unwrap();
    let library = musaic_scan::py_resolve(std::path::Path::new(&library));
    let env = &app.0.checks_env;
    musaic_checks::inputs::plan_stale(&conn, env, library.to_str().unwrap(), app.now())
        .unwrap()
        .into_iter()
        .map(|w| (w.check_id, w.units()))
        .collect()
}

fn check_runs(app: &App) -> i64 {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    conn.query_row("SELECT COUNT(*) FROM check_runs", [], |r| r.get(0))
        .unwrap()
}

/// How often each event is published from now on, by name.
fn counted(app: &App) -> Arc<Mutex<BTreeMap<&'static str, usize>>> {
    let seen: Arc<Mutex<BTreeMap<&'static str, usize>>> = Arc::default();
    let held = seen.clone();
    app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |ev| {
            *held.lock().unwrap().entry(ev.name()).or_default() += 1;
            Ok(())
        })
        .name("test_count"),
    );
    seen
}

// The requests are made after the last event that says anything about the
// albums, and with them every check of the whole library was behind.
#[test]
fn looking_a_scan_up_and_asking_about_it_leaves_every_check_as_it_was() {
    // Few enough that a slow runner fingerprints and checks them well within
    // the waits below, and many more than the one event a page of requests is.
    const ALBUMS: usize = 16;
    let c = Covers::off();
    c.w.enable();
    for i in 0..ALBUMS {
        c.add(&format!("Drive {i:03}"));
    }
    c.w.hold();
    let scan = c.w.scan();
    c.w.checked();
    c.w.quiet();
    assert_eq!(stale(&c.w.app), []);
    let (before, seen) = (check_runs(&c.w.app), counted(&c.w.app));

    c.w.release();
    assert_eq!(c.w.ended(&scan).state, State::Done);
    c.w.quiet();
    assert_eq!(c.w.steps.lookups().len(), ALBUMS);
    let asked = c.w.requests();
    assert!(asked.len() >= ALBUMS, "{} requests", asked.len());
    assert_eq!(stale(&c.w.app), []);
    assert_eq!(check_runs(&c.w.app), before, "no check ran again");
    let seen = seen.lock().unwrap();
    assert!(
        !seen.contains_key("AlbumMbAnchorSet") && !seen.contains_key("BulkBatchCompleted"),
        "{seen:?}"
    );
    // One for each page of requests, not for each album.
    let pages = seen["AgentStateChanged"];
    assert!(pages <= asked.len().div_ceil(128) + 1, "{seen:?}");
}

/// Wait until the sweep and the reruns are over.
fn quiet(app: &App) {
    until("the checks to be over", || {
        let before = check_runs(app);
        let over = !app.pool().is_running()
            && app.bus().wait_background_idle(Duration::from_secs(60))
            && !app.sweeper().is_busy()
            && app.bus().wait_background_idle(Duration::ZERO)
            && !app.pool().is_running();
        (over && check_runs(app) == before).then_some(())
    });
}

/// The albums with an open finding that they have no cover.
fn without_cover(app: &App) -> Vec<String> {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT album_id FROM check_findings WHERE check_id = 'no-cover-art'
                 AND resolved_at IS NULL ORDER BY album_id",
        )
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

// no-cover-art stays silent about an album whose research failed lately. The
// failure is all that happens: no event names the album.
#[test]
fn a_cover_request_that_fails_is_seen_by_the_check_that_reads_it() {
    let clock = common::FakeClock::new();
    let store = Arc::new(MemoryStore::new());
    let (wall, secrets) = (clock.wall(), store.clone());
    let (app, scratch) = common::app_quiet_pool(move |b| {
        b.clock(wall)
            .agent_secrets(secrets)
            .subscribers(true)
            .check_sweep(true)
            .sweep_settle(Duration::from_millis(20))
    });
    let w = AgentWorld {
        app,
        scratch,
        clock,
        store,
    };
    common::configure(&w.app, &w.scratch);
    assert!(common::scan(&w.app, false).count() > 2);
    common::wait_for_fingerprints(&w.app);
    quiet(&w.app);
    let open = without_cover(&w.app);
    let album = open.first().expect("an album without a cover").clone();
    let runs = check_runs(&w.app);

    let pairing = w.pair(
        "Listener",
        &[PermissionKind::LibraryRead, PermissionKind::ProposalSubmit],
    );
    let ops = w.app.ops();
    let group = ops.jobs().enqueue(&album, "cover", "", false).unwrap();
    let work = ops.jobs().research_items(&group.id).unwrap().remove(0).id;
    let mut l = Listener::new(&w, &pairing.pairing.id);
    let asked = wakes(&w.app);
    l.claim(&work).unwrap();
    l.progress(&work).unwrap();
    l.renew(&work).unwrap();
    l.progress(&work).unwrap();
    quiet(&w.app);
    assert_eq!(check_runs(&w.app), runs, "asked and claimed: no check ran");
    assert_eq!(wakes(&w.app), asked, "nothing a check reads has changed");

    l.fail(&work, false).unwrap();
    until("the finding to go", || {
        (!without_cover(&w.app).contains(&album)).then_some(())
    });
    quiet(&w.app);
    assert_eq!(without_cover(&w.app), open[1..]);

    // Asked again, the failure is no longer there to keep the check silent.
    let failed = ops.jobs().research_items(&group.id).unwrap().remove(0);
    ops.jobs()
        .research_decide(&work, failed.revision, None, "retry", None)
        .unwrap();
    until("the finding to come back", || {
        without_cover(&w.app).contains(&album).then_some(())
    });
}

/// How often the sweep was asked for a pass, once it is at rest.
fn wakes(app: &App) -> u64 {
    until("the sweep to rest", || app.sweeper().at_rest())
}

// An old job's record is no request, so its removal is announced by itself.
#[test]
fn removing_an_old_research_record_is_seen_by_the_check_that_reads_it() {
    let (app, scratch) = common::app_quiet_pool(|b| {
        b.subscribers(true)
            .check_sweep(true)
            .sweep_settle(Duration::from_millis(20))
    });
    common::configure(&app, &scratch);
    common::scan(&app, false).count();
    common::wait_for_fingerprints(&app);
    quiet(&app);
    let open = without_cover(&app);
    let album = open.first().expect("an album without a cover").clone();
    for bulk in [false, true] {
        {
            let conn = musaic_db::open_connection(app.db_path()).unwrap();
            conn.execute(
                "INSERT INTO research_history
                     (id, album_id, album_path, album_title, job_type, hint, status, created_at,
                      attach_cover, migrated_at)
                 VALUES ('old', ?1, '', 'T', 'cover', '', 'failed',
                         strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), 1, 0)",
                [&album],
            )
            .unwrap();
        }
        app.sweeper().wake();
        until("the finding to go", || {
            (!without_cover(&app).contains(&album)).then_some(())
        });
        quiet(&app);

        let seen = counted(&app);
        if bulk {
            let removed = app.ops().jobs().delete_many(&["failed".into()]).unwrap();
            assert_eq!(removed.count, 1);
        } else {
            app.ops().jobs().delete("old").unwrap();
        }
        until("the finding to come back", || {
            without_cover(&app).contains(&album).then_some(())
        });
        assert!(seen.lock().unwrap().contains_key("AgentStateChanged"));
        quiet(&app);
        assert_eq!(without_cover(&app), open, "bulk: {bulk}");
    }
}
