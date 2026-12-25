//! The record a committed scan leaves (spec 018), through [`ScanService`]:
//! what the acceptance scan records, that a scan that does not commit records
//! nothing and starts nothing, that completion reported twice adds nothing,
//! and what a held album gets.

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use common::{connect, flac_bytes, fresh_db, recording_bus};
use musaic_events::{Bus, Event};
use musaic_scan::TrackOrder;
use musaic_services::scan::{AlbumHook, HeldAlbums, ScanDeps, ScanService, StartScan};
use rusqlite::Connection;

fn dir_name(i: usize) -> String {
    format!("Invented Artist {i:02} - Record {i:02} [FLAC]")
}

/// Write one two-track album with `genre`, under `lib/name`.
fn write_album(lib: &Path, name: &str, genre: &str) {
    let d = lib.join(name);
    std::fs::create_dir_all(&d).unwrap();
    for t in 1..=2u32 {
        let tags = [
            ("ARTIST", "Invented Artist".to_string()),
            ("ALBUM", name.to_string()),
            ("TITLE", format!("Track {t}")),
            ("TRACKNUMBER", t.to_string()),
            ("GENRE", genre.to_string()),
        ]
        .map(|(k, v)| (k.to_string(), v));
        let file = d.join(format!("0{t} - Track {t}.flac"));
        std::fs::write(&file, flac_bytes(&tags, 2, 0)).unwrap();
        // A rewrite within the clock's resolution must still be seen.
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() + Duration::from_secs(5))
            .unwrap();
    }
}

fn build(lib: &Path, i: usize) {
    write_album(lib, &dir_name(i), "Rock");
}

struct World {
    _td: tempfile::TempDir,
    root: PathBuf,
    lib: PathBuf,
    db: PathBuf,
    bus: Arc<Bus>,
    events: Arc<Mutex<Vec<Event>>>,
    pool_starts: Arc<AtomicUsize>,
}

impl World {
    fn new(albums: usize) -> World {
        let td = tempfile::tempdir().unwrap();
        let root = musaic_testdata::canonical(td.path());
        let lib = root.join("lib");
        std::fs::create_dir(&lib).unwrap();
        for i in 0..albums {
            build(&lib, i);
        }
        let db = fresh_db(&root);
        let (bus, events) = recording_bus();
        World {
            _td: td,
            root,
            lib,
            db,
            bus,
            events,
            pool_starts: Arc::default(),
        }
    }

    fn deps(&self, on_album: Option<AlbumHook>) -> ScanDeps {
        let db = self.db.clone();
        let starts = Arc::clone(&self.pool_starts);
        ScanDeps {
            origin: Default::default(),
            open_db: Arc::new(move || Ok(connect(&db))),
            bus: Arc::clone(&self.bus),
            clock: Arc::new(|| "2030-01-01T00:00:00Z".to_string()),
            track_order: TrackOrder::DiscTrack,
            after_scan: Some(Arc::new(move |_| {
                starts.fetch_add(1, Ordering::SeqCst);
            })),
            on_album,
            on_worker_done: None,
            log: None,
        }
    }

    fn scan_with(&self, svc: &ScanService, force: bool, on_album: Option<AlbumHook>) -> String {
        let lib = self.lib.to_string_lossy().into_owned();
        let StartScan::Started(_, job) = svc.start_scan(&lib, force, self.deps(on_album)) else {
            panic!("a scan was already running")
        };
        job.run();
        svc.state().status.as_str().to_string()
    }

    fn scan(&self) {
        assert_eq!(self.scan_with(&ScanService::new(), false, None), "done");
    }

    fn conn(&self) -> Connection {
        connect(&self.db)
    }

    fn column(&self, sql: &str) -> Vec<String> {
        let c = self.conn();
        let mut st = c.prepare(sql).unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn records(&self) -> usize {
        self.column("SELECT id FROM scan_commits").len()
    }

    /// The folder names the newest record lists under `kind`, sorted.
    fn listed(&self, kind: &str) -> Vec<String> {
        self.column(&format!(
            "SELECT a.dir_name FROM scan_commit_albums s JOIN albums a ON a.id = s.album_id \
             WHERE s.kind = '{kind}' AND s.scan_id = \
             (SELECT id FROM scan_commits ORDER BY seq DESC LIMIT 1) ORDER BY 1"
        ))
    }

    fn lists(&self) -> [Vec<String>; 4] {
        ["new", "changed", "returned", "missing"].map(|k| self.listed(k))
    }

    fn missing(&self) -> Vec<String> {
        self.column("SELECT dir_name FROM albums WHERE missing_since IS NOT NULL")
    }

    fn completions(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, Event::LibraryScanCompleted { .. }))
            .count()
    }
}

fn names(range: std::ops::Range<usize>) -> Vec<String> {
    range.map(dir_name).collect()
}

/// An older backlog; three new albums, one existing album changed, two known
/// folders reconnected.
#[test]
fn the_acceptance_scan_records_exactly_what_it_found() {
    let w = World::new(8);
    w.scan();
    let away = w.root.join("away");
    std::fs::create_dir(&away).unwrap();
    for i in [6, 7] {
        std::fs::rename(w.lib.join(dir_name(i)), away.join(dir_name(i))).unwrap();
    }
    w.scan();
    assert_eq!(w.listed("missing"), names(6..8));

    for i in [6, 7] {
        std::fs::rename(away.join(dir_name(i)), w.lib.join(dir_name(i))).unwrap();
    }
    for i in 8..11 {
        build(&w.lib, i);
    }
    write_album(&w.lib, &dir_name(2), "Jazz");
    w.scan();
    assert_eq!(
        w.lists(),
        [names(8..11), names(2..3), names(6..8), Vec::new()]
    );

    // The same scan again, and a Rescan of the unchanged library.
    w.scan();
    assert_eq!(w.lists(), <[Vec<String>; 4]>::default());
    assert_eq!(w.scan_with(&ScanService::new(), true, None), "done");
    assert_eq!(w.lists(), <[Vec<String>; 4]>::default());
}

/// Nothing recorded, nothing Missing, no completion, no check run, no
/// fingerprint pool.
fn assert_nothing_followed(w: &World, records: usize, pool_starts: usize, what: &str) {
    assert_eq!(w.records(), records, "{what}: records");
    assert_eq!(w.missing(), Vec::<String>::new(), "{what}: missing");
    assert_eq!(w.completions(), 0, "{what}: completed");
    assert_eq!(
        w.column("SELECT check_id FROM check_runs").len(),
        0,
        "{what}: runs"
    );
    assert_eq!(
        w.pool_starts.load(Ordering::SeqCst),
        pool_starts,
        "{what}: pool"
    );
}

/// A world with twelve scanned albums, its events forgotten.
fn scanned() -> World {
    let w = World::new(12);
    w.scan();
    w.events.lock().unwrap().clear();
    w
}

#[test]
fn a_scan_the_sanity_check_aborts_records_nothing() {
    let w = scanned();
    for i in 0..6 {
        std::fs::remove_dir_all(w.lib.join(dir_name(i))).unwrap();
    }
    build(&w.lib, 20);
    assert_eq!(w.scan_with(&ScanService::new(), false, None), "aborted");
    assert_nothing_followed(&w, 1, 1, "sanity check");
}

#[test]
fn a_scan_whose_folder_goes_away_records_nothing() {
    let w = scanned();
    build(&w.lib, 20);
    let (lib, gone) = (w.lib.clone(), w.root.join("gone"));
    let seen = Arc::new(AtomicUsize::new(0));
    let hook: AlbumHook = Arc::new(move |_, _| {
        if seen.fetch_add(1, Ordering::SeqCst) == 12 {
            std::fs::rename(&lib, &gone).unwrap();
        }
    });
    assert_eq!(
        w.scan_with(&ScanService::new(), false, Some(hook)),
        "aborted"
    );
    assert_nothing_followed(&w, 1, 1, "folder gone");
}

#[test]
fn a_cancelled_scan_records_nothing_in_either_phase() {
    let w = scanned();
    std::fs::remove_dir_all(w.lib.join(dir_name(0))).unwrap();

    // While looking for folders.
    let svc = ScanService::new();
    let lib = w.lib.to_string_lossy().into_owned();
    let StartScan::Started(_, job) = svc.start_scan(&lib, false, w.deps(None)) else {
        panic!()
    };
    svc.cancel();
    job.run();
    assert_eq!(svc.state().status.as_str(), "cancelled");
    assert_nothing_followed(&w, 1, 1, "cancelled in discovery");

    // While reading albums.
    let svc = Arc::new(ScanService::new());
    let canceller = Arc::clone(&svc);
    let hook: AlbumHook = Arc::new(move |_, _| {
        canceller.cancel();
    });
    assert_eq!(w.scan_with(&svc, false, Some(hook)), "cancelled");
    assert_nothing_followed(&w, 1, 1, "cancelled among albums");
}

#[test]
fn a_scan_whose_save_fails_records_nothing() {
    let w = scanned();
    std::fs::remove_dir_all(w.lib.join(dir_name(0))).unwrap();
    build(&w.lib, 20);
    w.conn()
        .execute_batch(
            "CREATE TRIGGER stop BEFORE INSERT ON scan_commit_albums
             BEGIN SELECT RAISE(ABORT, 'injected'); END",
        )
        .unwrap();
    assert_eq!(w.scan_with(&ScanService::new(), false, None), "error");
    assert_nothing_followed(&w, 1, 1, "failed save");
    assert_eq!(w.column("SELECT id FROM albums").len(), 12);
}

#[test]
fn a_completion_reported_again_adds_nothing() {
    let w = World::new(3);
    let svc = ScanService::new();
    assert_eq!(w.scan_with(&svc, false, None), "done");
    let lists = w.lists();
    assert_eq!(lists[0], names(0..3));

    // A client follows the finished scan again, twice.
    for _ in 0..2 {
        assert!(svc.subscribe(0).count() > 0);
    }
    // The completion is published again, and the post-scan checks rerun.
    let again = w.events.lock().unwrap().last().cloned().unwrap();
    assert!(matches!(again, Event::LibraryScanCompleted { .. }));
    w.bus.publish(&again);
    let env = musaic_checks::CheckEnv::new(Arc::new(musaic_checks::NoResolver));
    let runs = musaic_checks::post_scan_sweep(&w.conn(), &env, &w.lib.to_string_lossy(), None);
    assert!(runs.iter().all(|r| r.result.is_ok()));
    assert_eq!((w.records(), w.lists()), (1, lists));
}

/// A held album gets no kind, and a held folder without a row is new in the
/// scan that first records it.
#[test]
fn held_albums_get_no_kind_until_a_scan_records_them() {
    let w = World::new(2);
    w.scan();
    let held_id = w.column(&format!(
        "SELECT id FROM albums WHERE dir_name = '{}'",
        dir_name(0)
    ))[0]
        .clone();
    write_album(&w.lib, &dir_name(0), "Jazz");
    build(&w.lib, 5);
    let svc = ScanService::new();
    let held_path = w.lib.join(dir_name(5)).to_string_lossy().into_owned();
    svc.set_held(Arc::new(move || {
        let mut h = HeldAlbums::default();
        h.ids.insert(held_id.clone());
        h.paths.insert(held_path.clone());
        h
    }));
    assert_eq!(w.scan_with(&svc, false, None), "done");
    assert_eq!(w.lists(), <[Vec<String>; 4]>::default());

    // The hold has ended.
    w.scan();
    assert_eq!(
        w.lists(),
        [names(5..6), names(0..1), Vec::new(), Vec::new()]
    );
}
