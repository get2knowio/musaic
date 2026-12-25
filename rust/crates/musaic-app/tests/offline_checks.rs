//! What the checks do, and what `review.snapshot` says of them, while the app
//! is offline: "Tags don't match canonical" judges the albums with no
//! MusicBrainz match, leaves the matched ones as they are, says how many those
//! are, and looks at them once the app is online again.

mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use musaic_app::ops::review::ReviewSnapshot;
use musaic_app::{App, AppBuilder};
use musaic_checks::{Resolution, ResolutionSource};
use musaic_db::findings;
use musaic_services::production::Network;
use rusqlite::Connection;

const CHECK: &str = "tags-out-of-sync";
/// Its artist starts with an article and it has no sort tags.
const UNMATCHED: &str = "The Lanterns - Porchlight [FLAC]";
const MATCHED: &str = "Mono Harbor - Sorted [FLAC]";
/// What an earlier run found from MusicBrainz.
const HELD: &str = "1 canonical drift";

/// The albums it was asked about; MusicBrainz cannot be reached unless `online`.
#[derive(Default)]
struct Asked {
    online: bool,
    ids: Mutex<Vec<String>>,
}

impl ResolutionSource for Asked {
    fn resolve(&self, _: &Connection, album_id: &str) -> Result<Resolution, String> {
        self.ids.lock().unwrap().push(album_id.to_string());
        Ok(Resolution {
            network_failed: !self.online,
            ..Resolution::default()
        })
    }
}

struct World {
    app: App,
    scratch: common::Scratch,
    matched: String,
    unmatched: String,
}

/// Two scanned albums, one of them matched and with a finding that came from
/// MusicBrainz. No check has run.
fn world() -> World {
    let (app, scratch) = common::app_quiet_pool(|b| b);
    let lib = scratch.tmp.path().join("lib");
    for name in [UNMATCHED, MATCHED] {
        copy(
            &musaic_testdata::synthetic_library().join(name),
            &lib.join(name),
        );
    }
    app.ops()
        .library()
        .set_library_dir(lib.to_str().unwrap())
        .unwrap();
    assert!(common::scan(&app, false).count() > 0);
    common::wait_for_fingerprints(&app);
    let c = conn(&app);
    let id = |name: &str| -> String {
        c.query_row("SELECT id FROM albums WHERE dir_name = ?1", [name], |r| {
            r.get(0)
        })
        .unwrap()
    };
    let (matched, unmatched) = (id(MATCHED), id(UNMATCHED));
    c.execute(
        "UPDATE albums SET mb_release_group_mbid = '11111111-1111-4111-8111-111111111111' \
         WHERE id = ?1",
        [&matched],
    )
    .unwrap();
    findings::upsert_finding(&c, CHECK, Some(&matched), "warn", HELD, None, "t").unwrap();
    World {
        app,
        scratch,
        matched,
        unmatched,
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
    }
}

fn conn(app: &App) -> Connection {
    musaic_db::open_connection(app.db_path()).unwrap()
}

/// The same library in a new app with the background sweep on.
fn restart(w: World, more: impl FnOnce(AppBuilder) -> AppBuilder) -> World {
    w.app.shutdown();
    let builder = App::builder(&w.scratch.config)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Offline)
        .auto_snapshot(false)
        .check_sweep(true)
        .sweep_settle(Duration::from_millis(10));
    let app = more(builder).build().unwrap();
    World { app, ..w }
}

/// Until the sweep has nothing planned or running for a while.
fn settle(app: &App) {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut since = Instant::now();
    while since.elapsed() < Duration::from_millis(200) {
        assert!(Instant::now() < deadline, "the sweep never went quiet");
        if app.sweeper().is_busy() || app.sweep_should_wait() {
            since = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn snapshot(w: &World) -> ReviewSnapshot {
    w.app.ops().review().snapshot().unwrap()
}

fn needs_network(w: &World) -> Vec<(String, u64)> {
    let s = snapshot(w);
    assert!(s.incomplete.is_empty(), "{:?}", s.incomplete);
    let list = s.needs_network.into_iter();
    list.map(|n| (n.check_id, n.albums)).collect()
}

/// The open findings of the check on `album`.
fn open(w: &World, album: &str) -> Vec<String> {
    findings::all_findings(&conn(&w.app))
        .unwrap()
        .into_iter()
        .filter(|f| f.check_id == CHECK && f.album_id.as_deref() == Some(album))
        .filter(|f| f.resolved_at.is_none())
        .map(|f| f.summary)
        .collect()
}

/// The albums the check is recorded as having looked at.
fn recorded(w: &World) -> Vec<String> {
    let library = w.app.library_dir().unwrap();
    musaic_db::check_inputs::rows_for_library(&conn(&w.app), &library)
        .unwrap()
        .into_iter()
        .filter(|r| r.check_id == CHECK)
        .map(|r| r.album_id)
        .collect()
}

#[test]
fn offline_the_sweep_judges_unmatched_albums_and_leaves_matched_ones() {
    let asked = Arc::new(Asked::default());
    let w = restart(world(), |b| b.checks_resolution(asked.clone()));
    settle(&w.app);

    let found = open(&w, &w.unmatched);
    assert!(
        found.len() == 1 && found[0].contains("sort tag"),
        "{found:?}"
    );
    assert_eq!(open(&w, &w.matched), [HELD]);
    assert_eq!(recorded(&w), [w.unmatched.as_str()]);
    // Unmatched, so MusicBrainz is not asked; matched, so it is not even tried.
    assert!(asked.ids.lock().unwrap().is_empty());
    assert_eq!(needs_network(&w), [(CHECK.to_string(), 1)]);
    let s = snapshot(&w);
    // The line about it is not a row, and the check did run here.
    assert_eq!(s.counts.albums as usize, s.albums.len() + s.groups.len());
    assert!(s.checks_failed.is_empty(), "{:?}", s.checks_failed);

    // Online again, the matched album is looked at and the count goes.
    let online = Arc::new(Asked {
        online: true,
        ..Asked::default()
    });
    let w = restart(w, |b| {
        b.sweep_network(true).checks_resolution(online.clone())
    });
    settle(&w.app);
    assert_eq!(*online.ids.lock().unwrap(), [w.matched.as_str()]);
    assert!(open(&w, &w.matched).is_empty());
    assert_eq!(recorded(&w).len(), 2);
    assert!(needs_network(&w).is_empty());

    // Offline, a matched album that changed has not been checked as it is now.
    let w = restart(w, |b| b);
    settle(&w.app);
    assert!(needs_network(&w).is_empty(), "checked, and unchanged since");
    conn(&w.app)
        .execute(
            "UPDATE albums SET title = 'New' WHERE id = ?1",
            [&w.matched],
        )
        .unwrap();
    w.app.sweeper().wake();
    settle(&w.app);
    assert_eq!(needs_network(&w), [(CHECK.to_string(), 1)]);
    w.app.shutdown();
}

/// Offline only what can be judged counts as still to run.
#[test]
fn the_count_is_of_present_matched_albums_not_yet_looked_at() {
    let w = world();
    assert_eq!(needs_network(&w), [(CHECK.to_string(), 1)]);
    // Named for that, not as a check that failed.
    assert!(!snapshot(&w).checks_failed.contains(&CHECK.to_string()));
    let set = |sql: &str| conn(&w.app).execute(sql, [&w.matched]).unwrap();
    set("UPDATE albums SET missing_since = 't' WHERE id = ?1");
    assert!(needs_network(&w).is_empty());
    // Unmatched, it waits only for the sweep.
    set("UPDATE albums SET missing_since = NULL, mb_release_group_mbid = '' WHERE id = ?1");
    assert!(needs_network(&w).is_empty());
    assert!(snapshot(&w).checks_failed.contains(&CHECK.to_string()));
}

/// The collector's own run, with the resolver the app uses: a matched album
/// is not recorded as looked at, and keeps its finding.
#[test]
fn a_user_run_offline_records_nothing_for_a_matched_album() {
    let w = world();
    for (scope, ids) in [("all", None), ("albums", Some([w.matched.clone()]))] {
        let ids = ids.as_ref().map(|i| i.as_slice());
        let run = w.app.ops().checks().run(CHECK, scope, ids).unwrap();
        assert_eq!(run.status, "completed");
        assert_eq!(open(&w, &w.matched), [HELD]);
        assert_eq!(recorded(&w), [w.unmatched.as_str()]);
        assert_eq!(needs_network(&w), [(CHECK.to_string(), 1)]);
    }
    assert_eq!(open(&w, &w.unmatched).len(), 1);
}
