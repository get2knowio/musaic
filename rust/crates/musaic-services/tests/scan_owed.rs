//! What a committed scan says about research (spec 019), through
//! [`ScanService`] with no dispatcher: who started it, and one
//! `scan_dispatches` row, in the record's transaction, for a scan that found
//! new albums.

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::{connect, flac_bytes, fresh_db, recording_bus};
use musaic_db::automation_runs::{self, RunState, ScanRunOwed, SkipReason as RunSkip};
use musaic_db::cover_runs::{self, CoverRunOwed, RunState as CoverState, SkipReason as CoverSkip};
use musaic_db::scan_commits::{self, Origin};
use musaic_db::scan_dispatches::{self, Dispatch, Research, SkipReason, State};
use musaic_events::{Bus, Event};
use musaic_scan::TrackOrder;
use musaic_services::scan::{AlbumHook, ScanDeps, ScanService, StartScan};
use rusqlite::Connection;

fn dir_name(i: usize) -> String {
    format!("Invented Artist {i:02} - Record {i:02} [FLAC]")
}

fn build(lib: &Path, i: usize) {
    let d = lib.join(dir_name(i));
    std::fs::create_dir_all(&d).unwrap();
    let tags = [
        ("ARTIST", "Invented Artist".to_string()),
        ("ALBUM", dir_name(i)),
        ("TITLE", "Track".to_string()),
        ("TRACKNUMBER", "1".to_string()),
    ]
    .map(|(k, v)| (k.to_string(), v));
    std::fs::write(d.join("01 - Track.flac"), flac_bytes(&tags, 2, 0)).unwrap();
}

struct World {
    _td: tempfile::TempDir,
    root: PathBuf,
    lib: PathBuf,
    db: PathBuf,
    bus: Arc<Bus>,
    events: Arc<Mutex<Vec<Event>>>,
    /// What the app's hook would answer now.
    consent: Arc<Mutex<Research>>,
    asked: Arc<AtomicUsize>,
    /// What the rule's hook would answer now.
    rule: Arc<Mutex<Option<ScanRunOwed>>>,
    /// What the cover rule's hook would answer now.
    covers: Arc<Mutex<Option<CoverRunOwed>>>,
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
            consent: Arc::new(Mutex::new(on("c1"))),
            asked: Arc::default(),
            rule: Arc::default(),
            covers: Arc::default(),
        }
    }

    /// A service that asks this world what is owed.
    fn service(&self) -> ScanService {
        let svc = ScanService::new();
        let (consent, asked) = (self.consent.clone(), self.asked.clone());
        let lib = self.lib.to_string_lossy().into_owned();
        svc.set_research_owed(Arc::new(move |dir: &str| {
            assert_eq!(dir, lib);
            asked.fetch_add(1, Ordering::SeqCst);
            consent.lock().unwrap().clone()
        }));
        let rule = self.rule.clone();
        svc.set_automation_owed(Arc::new(move |_| rule.lock().unwrap().clone()));
        let covers = self.covers.clone();
        svc.set_covers_owed(Arc::new(move |_| covers.lock().unwrap().clone()));
        svc
    }

    fn set(&self, research: Research) {
        *self.consent.lock().unwrap() = research;
    }

    fn deps(&self, origin: Origin, on_album: Option<AlbumHook>) -> ScanDeps {
        let db = self.db.clone();
        ScanDeps {
            open_db: Arc::new(move || Ok(connect(&db))),
            bus: Arc::clone(&self.bus),
            clock: Arc::new(|| "2030-01-01T00:00:00Z".to_string()),
            track_order: TrackOrder::DiscTrack,
            after_scan: None,
            on_album,
            on_worker_done: None,
            log: None,
            origin,
        }
    }

    fn run(&self, svc: &ScanService, origin: Origin, on_album: Option<AlbumHook>) -> String {
        let lib = self.lib.to_string_lossy().into_owned();
        let StartScan::Started(_, job) = svc.start_scan(&lib, false, self.deps(origin, on_album))
        else {
            panic!("a scan was already running")
        };
        job.run();
        svc.state().status.as_str().to_string()
    }

    fn scan(&self) {
        let status = self.run(&self.service(), Origin::Desktop, None);
        assert_eq!(status, "done");
    }

    fn conn(&self) -> Connection {
        connect(&self.db)
    }

    fn count(&self, table: &str) -> i64 {
        self.conn()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    /// The newest record's origin and row.
    fn newest(&self) -> (Origin, Option<Dispatch>) {
        let c = self.conn();
        let record = scan_commits::list(&c).unwrap().remove(0);
        let row = scan_dispatches::get(&c, &record.id).unwrap();
        (record.origin, row)
    }

    fn row(&self) -> Option<(State, Option<String>, Option<SkipReason>)> {
        self.newest().1.map(|d| (d.state, d.consent_id, d.reason))
    }
}

fn on(consent_id: &str) -> Research {
    Research::Owed {
        consent_id: consent_id.into(),
    }
}

fn owed(consent_id: &str) -> Option<(State, Option<String>, Option<SkipReason>)> {
    Some((State::Owed, Some(consent_id.into()), None))
}

fn skipped(reason: SkipReason) -> Option<(State, Option<String>, Option<SkipReason>)> {
    Some((State::Skipped, None, Some(reason)))
}

#[test]
fn a_desktop_scan_with_new_albums_owes_one_row_under_the_consent() {
    let w = World::new(3);
    let svc = w.service();
    assert_eq!(w.run(&svc, Origin::Desktop, None), "done");
    assert_eq!(w.newest().0, Origin::Desktop);
    assert_eq!(w.row(), owed("c1"));
    assert_eq!(w.count("scan_dispatches"), 1);

    // Following the scan again and hearing of it twice add nothing.
    for _ in 0..2 {
        assert!(svc.subscribe(0).count() > 0);
    }
    let again = w.events.lock().unwrap().last().cloned().unwrap();
    assert!(matches!(again, Event::LibraryScanCompleted { .. }));
    w.bus.publish(&again);
    w.bus.publish(&again);
    assert_eq!(
        (w.count("scan_commits"), w.count("scan_dispatches")),
        (1, 1)
    );

    // A scan that finds nothing new has a record and no row.
    w.scan();
    assert_eq!((w.newest().1, w.count("scan_commits")), (None, 2));
    assert_eq!(w.count("scan_dispatches"), 1);
}

#[test]
fn a_save_that_fails_inside_the_row_leaves_neither() {
    let w = World::new(2);
    w.scan();
    build(&w.lib, 5);
    w.conn()
        .execute_batch(
            "CREATE TRIGGER stop BEFORE INSERT ON scan_dispatches
             BEGIN SELECT RAISE(ABORT, 'injected'); END",
        )
        .unwrap();
    assert_eq!(w.run(&w.service(), Origin::Desktop, None), "error");
    assert_eq!(w.count("albums"), 2);
    assert_eq!(
        (w.count("scan_commits"), w.count("scan_dispatches")),
        (1, 1)
    );
}

#[test]
fn without_consent_in_force_the_row_says_why_and_is_never_owed() {
    // No hook at all.
    let w = World::new(1);
    assert_eq!(w.run(&ScanService::new(), Origin::Desktop, None), "done");
    assert_eq!(w.row(), skipped(SkipReason::Off));
    for (n, reason) in [(2, SkipReason::Off), (3, SkipReason::Paused)] {
        build(&w.lib, n);
        w.set(Research::Skipped(reason));
        w.scan();
        assert_eq!(w.row(), skipped(reason));
    }
    // Consent given afterwards changes no row.
    w.set(on("later"));
    w.scan();
    assert_eq!(w.count("scan_dispatches"), 3);
    assert!(
        scan_dispatches::owed(&w.conn(), &w.lib.to_string_lossy())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_assistants_scan_owes_nothing_whoever_joins_it() {
    let w = World::new(1);
    assert_eq!(w.run(&w.service(), Origin::Assistant, None), "done");
    assert_eq!(w.newest().0, Origin::Assistant);
    assert_eq!(w.row(), skipped(SkipReason::AssistantScan));
    assert_eq!(w.asked.load(Ordering::SeqCst), 0);

    // Whoever starts a scan fixes its origin; a second caller only joins.
    for (first, second, want) in [
        (
            Origin::Assistant,
            Origin::Desktop,
            skipped(SkipReason::AssistantScan),
        ),
        (Origin::Desktop, Origin::Assistant, owed("c1")),
    ] {
        build(&w.lib, w.count("albums") as usize);
        let svc = w.service();
        let lib = w.lib.to_string_lossy().into_owned();
        let StartScan::Started(_, job) = svc.start_scan(&lib, false, w.deps(first, None)) else {
            panic!("a scan was already running")
        };
        assert!(matches!(
            svc.start_scan(&lib, false, w.deps(second, None)),
            StartScan::AlreadyRunning(_)
        ));
        job.run();
        assert_eq!(w.newest().0, first);
        assert_eq!(w.row(), want);
    }
}

#[test]
fn a_scan_that_does_not_commit_leaves_no_row() {
    // Twelve albums, and one more that would be new.
    let scanned = || {
        let w = World::new(12);
        w.scan();
        build(&w.lib, 20);
        w
    };
    let unchanged = |w: &World, what: &str| {
        assert_eq!(
            (w.count("scan_commits"), w.count("scan_dispatches")),
            (1, 1),
            "{what}"
        );
    };

    let w = scanned();
    let svc = w.service();
    let lib = w.lib.to_string_lossy().into_owned();
    let StartScan::Started(_, job) = svc.start_scan(&lib, false, w.deps(Origin::Desktop, None))
    else {
        panic!()
    };
    svc.cancel();
    job.run();
    assert_eq!(svc.state().status.as_str(), "cancelled");
    unchanged(&w, "cancelled in discovery");

    let svc = Arc::new(w.service());
    let canceller = Arc::clone(&svc);
    let hook: AlbumHook = Arc::new(move |_, _| {
        canceller.cancel();
    });
    assert_eq!(w.run(&svc, Origin::Desktop, Some(hook)), "cancelled");
    unchanged(&w, "cancelled among albums");

    w.conn()
        .execute_batch(
            "CREATE TRIGGER stop BEFORE INSERT ON scan_commit_albums
             BEGIN SELECT RAISE(ABORT, 'injected'); END",
        )
        .unwrap();
    assert_eq!(w.run(&w.service(), Origin::Desktop, None), "error");
    unchanged(&w, "failed save");

    let w = scanned();
    for i in 0..6 {
        std::fs::remove_dir_all(w.lib.join(dir_name(i))).unwrap();
    }
    assert_eq!(w.run(&w.service(), Origin::Desktop, None), "aborted");
    unchanged(&w, "sanity check");

    let w = scanned();
    let (lib, gone) = (w.lib.clone(), w.root.join("gone"));
    let seen = Arc::new(AtomicUsize::new(0));
    let hook: AlbumHook = Arc::new(move |_, _| {
        if seen.fetch_add(1, Ordering::SeqCst) == 12 {
            std::fs::rename(&lib, &gone).unwrap();
        }
    });
    assert_eq!(w.run(&w.service(), Origin::Desktop, Some(hook)), "aborted");
    unchanged(&w, "folder gone");
}

#[test]
fn what_is_owed_is_asked_once_just_before_the_save() {
    for (before, during, want) in [
        (
            Research::Skipped(SkipReason::Off),
            on("given"),
            owed("given"),
        ),
        (
            on("withdrawn"),
            Research::Skipped(SkipReason::Off),
            skipped(SkipReason::Off),
        ),
    ] {
        let w = World::new(3);
        w.set(before);
        let consent = w.consent.clone();
        let hook: AlbumHook = Arc::new(move |_, _| {
            *consent.lock().unwrap() = during.clone();
        });
        assert_eq!(w.run(&w.service(), Origin::Desktop, Some(hook)), "done");
        assert_eq!(w.row(), want);
        assert_eq!(w.asked.load(Ordering::SeqCst), 1);
    }
}

fn rule(paused: bool) -> Option<ScanRunOwed> {
    Some(ScanRunOwed {
        consent_id: "r1".into(),
        rule_id: "rule@1".into(),
        skipped: paused.then_some(RunSkip::Paused),
    })
}

impl World {
    fn set_rule(&self, rule: Option<ScanRunOwed>) {
        *self.rule.lock().unwrap() = rule;
    }

    /// The newest record's run: state, reason and how many albums it lists
    /// undecided.
    fn run_of_newest(&self) -> Option<(RunState, Option<RunSkip>, usize)> {
        let c = self.conn();
        let record = scan_commits::list(&c).unwrap().remove(0);
        let run = automation_runs::for_scan(&c, &record.id).unwrap()?;
        let pending = automation_runs::decisions(&c, &run.id)
            .unwrap()
            .iter()
            .filter(|d| d.outcome.is_none() && d.album_id.is_some())
            .count();
        Some((run.state, run.reason, pending))
    }
}

#[test]
fn an_active_rule_is_owed_a_run_in_the_snapshot_save() {
    let w = World::new(3);
    w.set_rule(rule(false));
    w.scan();
    assert_eq!(w.run_of_newest(), Some((RunState::Owed, None, 3)));
    let c = w.conn();
    let run = automation_runs::for_scan(&c, &scan_commits::list(&c).unwrap()[0].id)
        .unwrap()
        .unwrap();
    assert_eq!(
        (run.consent_id.as_str(), run.rule_id.as_str()),
        ("r1", "rule@1")
    );
    assert_eq!(run.library_path, w.lib.to_string_lossy());

    // The run and its albums are written with the record, or nothing is.
    build(&w.lib, 5);
    c.execute_batch(
        "CREATE TRIGGER stop BEFORE INSERT ON automation_decisions
         BEGIN SELECT RAISE(ABORT, 'injected'); END",
    )
    .unwrap();
    assert_eq!(w.run(&w.service(), Origin::Desktop, None), "error");
    assert_eq!(
        (w.count("scan_commits"), w.count("automation_runs")),
        (1, 1)
    );
}

#[test]
fn a_scan_without_new_albums_owes_none() {
    let w = World::new(2);
    w.scan();
    w.set_rule(rule(false));
    w.scan();
    assert_eq!(w.count("automation_runs"), 0);
}

#[test]
fn an_aborted_scan_owes_none() {
    let w = World::new(12);
    w.scan();
    build(&w.lib, 20);
    w.set_rule(rule(false));
    for i in 0..6 {
        std::fs::remove_dir_all(w.lib.join(dir_name(i))).unwrap();
    }
    assert_eq!(w.run(&w.service(), Origin::Desktop, None), "aborted");
    assert_eq!(w.count("automation_runs"), 0);
}

#[test]
fn an_assistants_scan_owes_no_run() {
    let w = World::new(1);
    w.set_rule(rule(false));
    assert_eq!(w.run(&w.service(), Origin::Assistant, None), "done");
    assert_eq!(w.count("automation_runs"), 0);
}

#[test]
fn an_inactive_or_lapsed_rule_owes_none() {
    let w = World::new(2);
    w.set_rule(None);
    w.scan();
    assert_eq!(w.count("automation_runs"), 0);
    // No hook at all.
    build(&w.lib, 5);
    assert_eq!(w.run(&ScanService::new(), Origin::Desktop, None), "done");
    assert_eq!(w.count("automation_runs"), 0);
}

#[test]
fn a_scan_during_a_pause_is_recorded_as_skipped() {
    let w = World::new(2);
    w.set_rule(rule(true));
    w.scan();
    assert_eq!(
        w.run_of_newest(),
        Some((RunState::Skipped, Some(RunSkip::Paused), 0))
    );
}

#[test]
fn the_run_is_owed_whatever_research_says() {
    let w = World::new(1);
    w.set_rule(rule(false));
    w.set(Research::Skipped(SkipReason::Off));
    w.scan();
    assert_eq!(w.row(), skipped(SkipReason::Off));
    assert_eq!(w.run_of_newest(), Some((RunState::Owed, None, 1)));
}

// -- the cover rule (spec 021) -------------------------------------------

fn covers(paused: bool) -> Option<CoverRunOwed> {
    Some(CoverRunOwed {
        consent_id: "k1".into(),
        skipped: paused.then_some(CoverSkip::Paused),
    })
}

impl World {
    fn set_covers(&self, covers: Option<CoverRunOwed>) {
        *self.covers.lock().unwrap() = covers;
    }

    /// The newest record's cover run: state, reason and how many albums it
    /// lists undecided.
    fn cover_run_of_newest(&self) -> Option<(CoverState, Option<CoverSkip>, usize)> {
        let c = self.conn();
        let record = scan_commits::list(&c).unwrap().remove(0);
        let run = cover_runs::for_scan(&c, &record.id).unwrap()?;
        let pending = cover_runs::albums(&c, &run.id)
            .unwrap()
            .iter()
            .filter(|a| a.outcome.is_none() && a.album_id.is_some())
            .count();
        Some((run.state, run.reason, pending))
    }
}

#[test]
fn an_active_cover_rule_owes_one_run_for_a_scan_with_new_albums() {
    let w = World::new(3);
    w.set_covers(covers(false));
    w.scan();
    assert_eq!(w.cover_run_of_newest(), Some((CoverState::Owed, None, 3)));
    assert_eq!(w.count("cover_runs"), 1);
    assert_eq!(w.count("automation_runs"), 0);

    // The run and its albums are written with the record, or nothing is.
    build(&w.lib, 5);
    w.conn()
        .execute_batch(
            "CREATE TRIGGER stop BEFORE INSERT ON cover_run_albums
             BEGIN SELECT RAISE(ABORT, 'injected'); END",
        )
        .unwrap();
    assert_eq!(w.run(&w.service(), Origin::Desktop, None), "error");
    assert_eq!((w.count("scan_commits"), w.count("cover_runs")), (1, 1));
}

#[test]
fn a_scan_without_new_albums_owes_no_cover_run() {
    let w = World::new(2);
    w.scan();
    w.set_covers(covers(false));
    w.scan();
    assert_eq!(w.count("cover_runs"), 0);
}

#[test]
fn a_paused_cover_rule_records_the_run_as_skipped() {
    let w = World::new(2);
    w.set_covers(covers(true));
    w.scan();
    assert_eq!(
        w.cover_run_of_newest(),
        Some((CoverState::Skipped, Some(CoverSkip::Paused), 0))
    );
}

#[test]
fn an_interrupted_scan_owes_no_cover_run() {
    let w = World::new(12);
    w.scan();
    build(&w.lib, 20);
    w.set_covers(covers(false));
    for i in 0..6 {
        std::fs::remove_dir_all(w.lib.join(dir_name(i))).unwrap();
    }
    assert_eq!(w.run(&w.service(), Origin::Desktop, None), "aborted");
    assert_eq!(w.count("cover_runs"), 0);
}

#[test]
fn an_assistants_scan_owes_no_cover_run() {
    let w = World::new(1);
    w.set_covers(covers(false));
    assert_eq!(w.run(&w.service(), Origin::Assistant, None), "done");
    assert_eq!(w.count("cover_runs"), 0);
}

#[test]
fn both_rules_owe_their_own_run() {
    let w = World::new(2);
    w.set_rule(rule(false));
    w.set_covers(covers(false));
    w.scan();
    assert_eq!((w.count("automation_runs"), w.count("cover_runs")), (1, 1));
    assert_eq!(w.run_of_newest(), Some((RunState::Owed, None, 2)));
    assert_eq!(w.cover_run_of_newest(), Some((CoverState::Owed, None, 2)));
}
