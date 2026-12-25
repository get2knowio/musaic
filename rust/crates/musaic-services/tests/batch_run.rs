//! Running an approved batch (spec 016, T028-T033). Invented albums, a stub
//! for the covers, no network.

mod common;
#[path = "common/batch.rs"]
mod fixture;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use common::{connect, fresh_db, recording_bus};
use fixture::*;
use musaic_events::{Bus, Event, Subscriber, Topic, in_bulk_run};
use musaic_net::{
    CoverArtClient, CoverError, CoverImage, Request, Response, Transport, TransportError,
};
use musaic_scan::TrackOrder;
use musaic_services::album_save::{FullCovers, SaveEnv, StopAt};
use musaic_services::album_save_record::SaveStore;
use musaic_services::batch_plan::{BatchKind, BatchPlan, PlanInput, change_id, plan, totals};
use musaic_services::batch_record::{
    BatchHeader, BatchRecords, BatchState, MemberOutcome, MemberResult, RecordMember, Scope,
    VERSION,
};
use musaic_services::batch_run::{Job, RunControl, included, run};
use musaic_services::editions::{HeldEditions, LookupRequest, look_up};
use musaic_services::gate::WorkGate;
use rusqlite::{Connection, params};

struct Shared(Arc<Stub>);

impl Transport for Shared {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        self.0.send(request)
    }
}

/// The covers, with a hook called before each fetch.
struct Covers<'a> {
    stub: Arc<Stub>,
    before: &'a dyn Fn(&str),
}

impl FullCovers for Covers<'_> {
    fn full_front(&self, release_id: &str) -> Result<CoverImage, CoverError> {
        (self.before)(release_id);
        CoverArtClient::new(Shared(self.stub.clone())).full_front(release_id)
    }
}

struct World {
    _tmp: tempfile::TempDir,
    base: PathBuf,
    conn: Connection,
    lib: PathBuf,
    stub: Arc<Stub>,
    held: HeldEditions,
    store: Arc<SaveStore>,
    records: Arc<BatchRecords>,
    gate: Arc<WorkGate>,
    bus: Arc<Bus>,
    events: Arc<Mutex<Vec<Event>>>,
    /// Whether each event was published inside a bulk run.
    bulk: Arc<Mutex<Vec<(&'static str, bool)>>>,
}

const NOW: &str = "2030-02-01T00:00:00Z";

fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let base = musaic_scan::py_resolve(tmp.path());
    let lib = base.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let mut conn = connect(&fresh_db(tmp.path()));
    build_library(&lib);
    for (title, _) in ALBUMS {
        let album =
            musaic_scan::scan_album(&album_dir(&lib, title), TrackOrder::DiscTrack).unwrap();
        musaic_db::albums::upsert_album(
            &mut conn,
            &lib.to_string_lossy(),
            "2030-01-01T00:00:00Z",
            &album,
        )
        .unwrap();
    }
    store_matches(&conn, &lib);
    let (bus, events) = recording_bus();
    let bulk: Arc<Mutex<Vec<(&'static str, bool)>>> = Arc::default();
    let log = bulk.clone();
    bus.register(
        Topic::Event,
        Subscriber::from_fn(move |e| {
            log.lock().unwrap().push((e.kind().name(), in_bulk_run()));
            Ok(())
        })
        .priority(10)
        .name("bulk_recorder"),
    );
    let world = World {
        store: SaveStore::open(&base.join("album-saves")),
        records: BatchRecords::open(&base.join("batches"), NOW),
        gate: WorkGate::new(),
        stub: Arc::new(stub()),
        held: HeldEditions::new(),
        _tmp: tmp,
        base,
        conn,
        lib,
        bus,
        events,
        bulk,
    };
    for title in [NIGHT, SUNDAY, TIDES] {
        let found = look_up(
            &*world.stub,
            &LookupRequest {
                artist: artist(title).into(),
                title: title.into(),
                stored_group: Some(group_id(title)),
                ..LookupRequest::default()
            },
        )
        .unwrap();
        let generation = world.held.generation();
        world.held.store(&world.id(title), found, NOW, generation);
    }
    world
}

/// What a run is given beyond the world.
#[derive(Default)]
struct Seams<'a> {
    before_fetch: Option<&'a dyn Fn(&str)>,
    before_write: Option<&'a dyn Fn(&str)>,
    scanning: Option<&'a dyn Fn() -> bool>,
    stop_at: Option<StopAt>,
}

impl World {
    fn id(&self, title: &str) -> String {
        musaic_core::album_id(&album_dir(&self.lib, title).to_string_lossy())
    }

    fn title_of(&self, id: &str) -> &'static str {
        ALBUMS.iter().find(|(t, _)| self.id(t) == id).unwrap().0
    }

    fn prepare(&self) -> BatchPlan {
        let none = BTreeSet::new();
        plan(&PlanInput {
            conn: &self.conn,
            library_dir: &self.lib.to_string_lossy(),
            ids: None,
            skipped: &none,
            held: &self.held,
            open_saves: &none,
            conversions: &none,
        })
        .unwrap()
    }

    /// Record the approval of `prepared` without `excluded`, as the app does.
    fn approve(&self, prepared: &BatchPlan, excluded: &BTreeSet<String>) -> Job {
        self.approve_as("batch-key-0001", prepared, excluded)
    }

    fn approve_as(&self, key: &str, prepared: &BatchPlan, excluded: &BTreeSet<String>) -> Job {
        let job = Job {
            batch_id: "batch1".into(),
            request_key: key.into(),
            mode: "assisted".into(),
            members: included(&prepared.members, excluded),
        };
        self.records
            .create(BatchHeader {
                version: VERSION,
                id: job.batch_id.clone(),
                request_key: job.request_key.clone(),
                request_digest: "digest".into(),
                library_epoch: musaic_db::delegated_work::epoch(&self.conn).unwrap(),
                mode: job.mode.clone(),
                scope: Scope {
                    kind: "all".into(),
                    filter: None,
                    label: "All matching".into(),
                },
                totals: totals(&job.batch_id, &prepared.members, excluded),
                started_at: NOW.into(),
                ended_at: None,
                state: BatchState::Running,
                dismissed_at: None,
                members: job
                    .members
                    .iter()
                    .map(|m| RecordMember {
                        album_id: m.member.album_id.clone(),
                        artist: m.member.artist.clone(),
                        title: m.member.title.clone(),
                        changes: m.included.clone(),
                    })
                    .collect(),
                excluded: excluded.iter().cloned().collect(),
                left_out: Vec::new(),
            })
            .unwrap();
        job
    }

    fn run_with(&mut self, job: &Job, stop: &AtomicBool, seams: Seams<'_>) -> BatchState {
        let lib = self.lib.to_string_lossy().into_owned();
        let nothing = |_: &str| {};
        let covers = Covers {
            stub: self.stub.clone(),
            before: seams.before_fetch.unwrap_or(&nothing),
        };
        let now = || NOW.to_string();
        let idle = || false;
        let mut env = SaveEnv {
            conn: &mut self.conn,
            bus: &self.bus,
            library_dir: Some(&lib),
            now: &now,
            track_order: TrackOrder::DiscTrack,
            store: &self.store,
            covers: &covers,
            scan_running: seams.scanning.unwrap_or(&idle),
            stop_at: seams.stop_at,
            before_write: seams.before_write,
        };
        let control = RunControl {
            gate: &self.gate,
            records: &self.records,
            stop,
        };
        run(&mut env, &control, job)
    }

    fn run(&mut self, job: &Job) -> BatchState {
        self.run_with(job, &AtomicBool::new(false), Seams::default())
    }

    fn results(&self) -> Vec<MemberResult> {
        self.records.get("batch1").unwrap().results(&self.store)
    }

    fn outcomes(&self) -> BTreeMap<&'static str, (MemberOutcome, Option<String>)> {
        self.results()
            .into_iter()
            .map(|r| {
                (
                    self.title_of(&r.member.album_id),
                    (r.outcome.expect("an outcome"), r.reason),
                )
            })
            .collect()
    }

    /// Every file of every album: its bytes.
    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        for (title, _) in ALBUMS {
            for e in std::fs::read_dir(album_dir(&self.lib, title)).unwrap() {
                let e = e.unwrap();
                out.insert(
                    format!("{title}/{}", e.file_name().to_string_lossy()),
                    std::fs::read(e.path()).unwrap(),
                );
            }
        }
        out
    }

    fn chosen(&self, title: &str) -> bool {
        musaic_db::mb_anchor::get_album_mb_anchor(&self.conn, &self.id(title))
            .unwrap()
            .is_some_and(|a| a.chosen)
    }

    fn published(&self, name: &str) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.kind().name() == name)
            .count()
    }
}

fn outcome(o: MemberOutcome, reason: &str) -> (MemberOutcome, Option<String>) {
    (o, (!reason.is_empty()).then(|| reason.to_string()))
}

fn saved() -> (MemberOutcome, Option<String>) {
    outcome(MemberOutcome::Saved, "")
}

fn skipped(reason: &str) -> (MemberOutcome, Option<String>) {
    outcome(MemberOutcome::Skipped, reason)
}

/// The files that differ.
fn changed_files(a: &BTreeMap<String, Vec<u8>>, b: &BTreeMap<String, Vec<u8>>) -> BTreeSet<String> {
    a.keys()
        .chain(b.keys())
        .filter(|k| a.get(*k) != b.get(*k))
        .cloned()
        .collect()
}

fn tracks_of(title: &str) -> Vec<String> {
    (0..TRACKS)
        .map(|i| format!("{title}/{}", file_name(title, i)))
        .collect()
}

/// Tags and audio of every FLAC, by name.
fn tags_and_audio(w: &World) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (title, _) in ALBUMS {
        for i in 0..TRACKS {
            let path = album_dir(&w.lib, title).join(file_name(title, i));
            let meta = musaic_scan::flacmeta::read(&path).unwrap();
            out.insert(
                format!("{title}/{}", file_name(title, i)),
                format!("{:?} {}", meta.tags, meta.info.length()),
            );
        }
    }
    out
}

fn rows(w: &World) -> BTreeMap<String, String> {
    let mut stmt = w.conn.prepare("SELECT * FROM albums").unwrap();
    let n = stmt.column_count();
    stmt.query_map([], |r| {
        let id: String = r.get("id")?;
        let values: rusqlite::Result<Vec<rusqlite::types::Value>> =
            (0..n).map(|i| r.get(i)).collect();
        Ok((id, format!("{:?}", values?)))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

#[test]
fn approving_everything_writes_exactly_the_five_changes() {
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    let (files, meta, before) = (w.files(), tags_and_audio(&w), rows(&w));
    assert_eq!(w.run(&job), BatchState::Finished);

    let mut expected: BTreeSet<String> = tracks_of(SUNDAY)
        .into_iter()
        .chain(tracks_of(TIDES))
        .collect();
    expected.insert(format!("{SUNDAY}/cover.jpg"));
    expected.insert(format!("{TIDES}/cover.jpg"));
    assert_eq!(changed_files(&files, &w.files()), expected);
    assert_eq!(tags_and_audio(&w), meta, "no tag, name or audio changed");
    for title in [TIDES, BURN, HORIZON, SUNDAY] {
        assert!(w.chosen(title), "{title}");
    }
    assert!(!w.chosen(NIGHT));
    let after = rows(&w);
    for title in [NIGHT, WEST, MIRROR, MORNING] {
        assert_eq!(after[&w.id(title)], before[&w.id(title)], "{title}");
    }
    let (saves, _) = w.store.list(None);
    assert_eq!(saves.len(), 4);
    assert!(
        saves
            .iter()
            .all(|s| s.batch_id.as_deref() == Some("batch1"))
    );
    assert_eq!(
        w.outcomes(),
        BTreeMap::from([
            (SUNDAY, saved()),
            (BURN, saved()),
            (TIDES, saved()),
            (HORIZON, saved())
        ])
    );
}

#[test]
fn what_was_left_out_is_not_touched() {
    let mut w = world();
    let prepared = w.prepare();
    let excluded = BTreeSet::from([
        change_id(&w.id(SUNDAY), BatchKind::Cover),
        change_id(&w.id(TIDES), BatchKind::Cover),
    ]);
    let job = w.approve(&prepared, &excluded);
    let files = w.files();
    let before = rows(&w);
    assert_eq!(w.run(&job), BatchState::Finished);
    assert!(changed_files(&files, &w.files()).is_empty());
    assert!(w.chosen(TIDES) && w.chosen(BURN) && w.chosen(HORIZON));
    assert_eq!(rows(&w)[&w.id(SUNDAY)], before[&w.id(SUNDAY)]);
    assert_eq!(w.outcomes().len(), 3);

    // The match left out and the cover kept.
    let mut w = world();
    let prepared = w.prepare();
    let excluded = BTreeSet::from([change_id(&w.id(TIDES), BatchKind::Match)]);
    let job = w.approve(&prepared, &excluded);
    let files = w.files();
    assert_eq!(w.run(&job), BatchState::Finished);
    assert!(!w.chosen(TIDES), "the match was left out");
    assert!(changed_files(&files, &w.files()).contains(&format!("{TIDES}/cover.jpg")));
}

/// What happened, to which album, and how.
type Case<'a> = (&'a str, &'a str, &'a dyn Fn(&mut World));

#[test]
fn a_member_that_changed_since_the_preview_is_skipped() {
    let cases: &[Case] = &[
        ("a tag the batch does not write", TIDES, &|w| {
            let path = album_dir(&w.lib, TIDES).join(file_name(TIDES, 2));
            let mut bytes = std::fs::read(&path).unwrap();
            bytes.extend_from_slice(b"edit");
            std::fs::write(path, bytes).unwrap();
        }),
        ("a cover file added", TIDES, &|w| {
            std::fs::write(album_dir(&w.lib, TIDES).join("folder.jpg"), ART_BLUE).unwrap();
        }),
        ("its match changed", BURN, &|w| {
            w.conn
                .execute(
                    "UPDATE albums SET mb_release_mbid = 'another' WHERE id = ?1",
                    [w.id(BURN)],
                )
                .unwrap();
        }),
        ("its match blocked", BURN, &|w| {
            musaic_db::mb_anchor::add_blocked_mb_release_group(
                &w.conn,
                &w.id(BURN),
                &group_id(BURN),
                NOW,
            )
            .unwrap();
        }),
        ("saved on its own", HORIZON, &|w| {
            musaic_db::mb_anchor::set_chosen_mb_anchor(
                &w.conn,
                &w.id(HORIZON),
                &group_id(HORIZON),
                &release_id(HORIZON),
                NOW,
            )
            .unwrap();
        }),
    ];
    for (what, title, change) in cases {
        let mut w = world();
        let prepared = w.prepare();
        let job = w.approve(&prepared, &BTreeSet::new());
        change(&mut w);
        let files = w.files();
        assert_eq!(w.run(&job), BatchState::FinishedWithProblems, "{what}");
        let outcomes = w.outcomes();
        assert_eq!(outcomes[title], skipped("changed"), "{what}");
        for (other, got) in &outcomes {
            if other != title {
                assert_eq!(*got, saved(), "{what}: {other}");
            }
        }
        for name in changed_files(&files, &w.files()) {
            assert!(!name.starts_with(title), "{what}: {name}");
        }
        assert_eq!(w.store.list(None).0.len(), 3, "{what}");
    }

    // An unrelated file and a rescan that changes nothing are no change.
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    std::fs::write(album_dir(&w.lib, TIDES).join("notes.txt"), "x").unwrap();
    let album = musaic_scan::scan_album(&album_dir(&w.lib, TIDES), TrackOrder::DiscTrack).unwrap();
    let lib = w.lib.to_string_lossy().into_owned();
    musaic_db::albums::upsert_album(&mut w.conn, &lib, NOW, &album).unwrap();
    assert_eq!(w.run(&job), BatchState::Finished);
}

/// A folder can come to lie inside another member's without a scan, with files
/// that read the same by name, size and time: it is not the folder previewed.
#[cfg(unix)]
#[test]
fn a_folder_replaced_by_one_inside_another_member_is_skipped() {
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    let tides = album_dir(&w.lib, TIDES);
    let inside = album_dir(&w.lib, BURN).join("inner");
    let done = Cell::new(false);
    let swap = |_: &str| {
        if done.replace(true) {
            return;
        }
        std::fs::create_dir(&inside).unwrap();
        for e in std::fs::read_dir(&tides).unwrap() {
            let e = e.unwrap();
            let to = inside.join(e.file_name());
            std::fs::copy(e.path(), &to).unwrap();
            let time = e.metadata().unwrap().modified().unwrap();
            let copy = std::fs::File::options().write(true).open(&to).unwrap();
            copy.set_modified(time).unwrap();
        }
        std::fs::remove_dir_all(&tides).unwrap();
        std::os::unix::fs::symlink(&inside, &tides).unwrap();
    };
    let state = w.run_with(
        &job,
        &AtomicBool::new(false),
        Seams {
            before_write: Some(&swap),
            ..Seams::default()
        },
    );

    assert!(done.get());
    assert_eq!(state, BatchState::FinishedWithProblems);
    assert_eq!(w.outcomes()[TIDES], skipped("changed"));
    assert!(
        !inside.join("cover.jpg").exists(),
        "nothing of it was written"
    );
}

#[test]
fn a_member_that_cannot_be_saved_is_skipped_and_the_run_goes_on() {
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    // Sunday's writer is taken, Burn is Missing, Horizon's folder is shared.
    let gate = w.gate.clone();
    let sunday = w.id(SUNDAY);
    let _slot = gate.album_slot(&[&sunday]).unwrap();
    w.conn
        .execute(
            "UPDATE albums SET missing_since = ?1 WHERE id = ?2",
            params![NOW, w.id(BURN)],
        )
        .unwrap();
    let inner = album_dir(&w.lib, HORIZON).join("inner");
    std::fs::create_dir(&inner).unwrap();
    w.conn
        .execute(
            "INSERT INTO albums (id, library_path, path, dir_name, track_count) \
             VALUES ('inner', ?1, ?2, 'inner', 0)",
            params![w.lib.to_string_lossy(), inner.to_string_lossy()],
        )
        .unwrap();
    assert_eq!(w.run(&job), BatchState::FinishedWithProblems);
    let outcomes = w.outcomes();
    assert_eq!(outcomes[SUNDAY], skipped("busy"));
    assert_eq!(outcomes[BURN], skipped("missing"));
    assert_eq!(outcomes[HORIZON], skipped("shared_folder"));
    assert_eq!(outcomes[TIDES], saved());
}

#[test]
fn a_member_with_an_unfinished_save_is_skipped() {
    let mut w = world();
    let prepared = w.prepare();
    let only = |w: &World, title: &str| -> BTreeSet<String> {
        prepared
            .members
            .iter()
            .filter(|m| m.album_id != w.id(title))
            .flat_map(|m| m.changes.iter().map(|k| change_id(&m.album_id, *k)))
            .collect()
    };
    // A save of Horizon that stopped before its match.
    let first = only(&w, HORIZON);
    let job = w.approve(&prepared, &first);
    w.run_with(
        &job,
        &AtomicBool::new(false),
        Seams {
            stop_at: Some(StopAt::BeforeMatch),
            ..Seams::default()
        },
    );
    assert!(w.store.open_save(&w.id(HORIZON)).is_some());
    w.records = BatchRecords::open(&w.base.join("batches-2"), NOW);
    let job = w.approve_as("batch-key-0002", &prepared, &BTreeSet::new());
    assert_eq!(w.run(&job), BatchState::FinishedWithProblems);
    let outcomes = w.outcomes();
    assert_eq!(outcomes[HORIZON], skipped("unfinished_save"));
    assert_eq!(outcomes[SUNDAY], saved());
}

#[test]
fn offline_matches_are_saved_and_covers_are_not() {
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    let files = w.files();
    w.stub.set_offline(true);
    assert_eq!(w.run(&job), BatchState::FinishedWithProblems);
    let outcomes = w.outcomes();
    assert_eq!(outcomes[BURN], saved());
    assert_eq!(outcomes[HORIZON], saved());
    assert_eq!(
        outcomes[TIDES],
        outcome(MemberOutcome::PartlySaved, "offline")
    );
    assert_eq!(outcomes[SUNDAY], outcome(MemberOutcome::Failed, "offline"));
    assert!(changed_files(&files, &w.files()).is_empty());
}

#[test]
fn stop_lets_the_album_in_hand_end_and_starts_no_other() {
    // While Tides, the third, is fetching its cover.
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    let files = w.files();
    let stop = AtomicBool::new(false);
    let press = |release: &str| {
        if release == release_id(TIDES) {
            stop.store(true, Ordering::SeqCst);
            stop.store(true, Ordering::SeqCst);
        }
    };
    let state = w.run_with(
        &job,
        &stop,
        Seams {
            before_fetch: Some(&press),
            ..Seams::default()
        },
    );
    assert_eq!(state, BatchState::Stopped);
    let outcomes = w.outcomes();
    assert_eq!(outcomes[TIDES], saved());
    assert_eq!(outcomes[HORIZON], outcome(MemberOutcome::NotReached, ""));
    assert!(w.chosen(TIDES) && !w.chosen(HORIZON));
    assert!(
        changed_files(&files, &w.files())
            .iter()
            .all(|f| f.starts_with(SUNDAY) || f.starts_with(TIDES))
    );

    // Before the first member: nothing is written.
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    let files = w.files();
    let before = rows(&w);
    let state = w.run_with(&job, &AtomicBool::new(true), Seams::default());
    assert_eq!(state, BatchState::Stopped);
    assert!(changed_files(&files, &w.files()).is_empty());
    assert_eq!(rows(&w), before);
    assert!(w.store.list(None).0.is_empty());
    assert_eq!(w.published("BulkBatchCompleted"), 0, "nothing was saved");

    // After the last member: it finished.
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    let stop = Arc::new(AtomicBool::new(false));
    let (flag, last) = (stop.clone(), w.id(HORIZON));
    w.bus.register(
        Topic::Event,
        Subscriber::from_fn(move |e| {
            if e.album_id() == Some(&last) {
                flag.store(true, Ordering::SeqCst);
            }
            Ok(())
        })
        .priority(500)
        .name("stopper"),
    );
    assert_eq!(
        w.run_with(&job, &stop, Seams::default()),
        BatchState::Finished
    );
}

#[test]
fn a_run_waits_for_a_scan_and_stop_works_while_it_waits() {
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    // A scan that runs for the first few looks.
    let looks = Cell::new(0);
    let scanning = || {
        looks.set(looks.get() + 1);
        looks.get() < 4
    };
    let state = w.run_with(
        &job,
        &AtomicBool::new(false),
        Seams {
            scanning: Some(&scanning),
            ..Seams::default()
        },
    );
    assert_eq!(state, BatchState::Finished, "waited, skipped nothing");
    assert!(looks.get() >= 4);

    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    let stop = AtomicBool::new(false);
    let scanning = || {
        stop.store(true, Ordering::SeqCst);
        true
    };
    let state = w.run_with(
        &job,
        &stop,
        Seams {
            scanning: Some(&scanning),
            ..Seams::default()
        },
    );
    assert_eq!(state, BatchState::Stopped);
    assert!(w.store.list(None).0.is_empty());
}

/// A scan seen only by the look `begin` takes at the end of accepting a save,
/// and gone by the next one.
#[test]
fn a_scan_as_brief_as_one_look_passes_no_album_over() {
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    let store = w.store.clone();
    let seen = Cell::new(false);
    let scanning = || {
        let accepting = store.list(None).0.iter().any(|s| s.state.open());
        accepting && !seen.replace(true)
    };
    let state = w.run_with(
        &job,
        &AtomicBool::new(false),
        Seams {
            scanning: Some(&scanning),
            ..Seams::default()
        },
    );
    assert!(seen.get());
    assert_eq!(state, BatchState::Finished, "{:?}", w.outcomes());
}

#[test]
fn a_run_takes_no_other_path() {
    let mut w = world();
    let prepared = w.prepare();
    let job = w.approve(&prepared, &BTreeSet::new());
    let written = RefCell::new(Vec::new());
    let hook = |name: &str| written.borrow_mut().push(name.to_string());
    w.run_with(
        &job,
        &AtomicBool::new(false),
        Seams {
            before_write: Some(&hook),
            ..Seams::default()
        },
    );
    let research: i64 = w
        .conn
        .query_row("SELECT COUNT(*) FROM delegated_work", [], |r| r.get(0))
        .unwrap();
    assert_eq!(research, 0);
    assert_eq!(w.published("BulkBatchCompleted"), 1);
    let bulk = w.bulk.lock().unwrap().clone();
    let last_save = bulk
        .iter()
        .rposition(|(n, _)| *n == "AlbumSaveChanged")
        .unwrap();
    let done = bulk
        .iter()
        .position(|(n, _)| *n == "BulkBatchCompleted")
        .unwrap();
    assert!(done > last_save, "after the last save");
    for (name, in_bulk) in &bulk {
        if name.starts_with("Album") && *name != "AlbumBatchChanged" {
            assert!(*in_bulk, "{name} would start a rerun of its own");
        }
    }
    assert!(w.published("AlbumBatchChanged") >= 2);
}
