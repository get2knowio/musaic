//! The `album_saves` operations (spec 014, T034-T037): an approval saves
//! exactly what was shown, once; anything that no longer matches writes
//! nothing; one writer per album. Invented albums, a stub for the catalog.

mod common;
#[path = "../../musaic-services/tests/common/editions.rs"]
mod fixture;
#[path = "../../musaic-services/tests/common/flac.rs"]
mod svc;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use fixture::*;
use musaic_app::ops::OpError;
use musaic_app::ops::album_saves::{Approve, Approved, SaveView};
use musaic_app::ops::editions::{CoverSource, PreviewRequest};
use musaic_app::{App, AppBuilder};
use musaic_events::{Event, Subscriber, Topic};
use musaic_net::{Request, Response, Transport, TransportError};
use musaic_scan::py_resolve;
use musaic_services::album_save::StopAt;
use musaic_services::album_save_record::{Outcome, SaveState, SourceRef};
use musaic_services::change_plan::{Change, ChangeKind, ChangePlan};
use musaic_services::error::Details;
use musaic_services::production::Network;

/// The stub, which can be made to keep the full-size cover waiting: a save
/// then stays running.
struct Gated {
    stub: Arc<Stub>,
    hold: AtomicBool,
    held: AtomicBool,
}

struct Shared(Arc<Gated>);

impl Transport for Shared {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        if request.url().contains("/full/") {
            while self.0.hold.load(Ordering::SeqCst) {
                self.0.held.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        self.0.stub.send(request)
    }
}

struct World {
    app: App,
    net: Arc<Gated>,
    scratch: common::Scratch,
    lib: PathBuf,
    night: String,
    tides: String,
    events: Arc<Mutex<Vec<Event>>>,
}

fn id_of(dir: &Path) -> String {
    musaic_core::album_id(&py_resolve(dir).to_string_lossy())
}

fn settle(app: &App) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.gate().snapshot() != (0, false) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Reruns in the background can take the work gate after it was seen free.
fn when_free<T>(mut op: impl FnMut() -> Result<T, OpError>) -> T {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match op() {
            Ok(v) => return v,
            Err(OpError::Busy { .. }) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => panic!("the operation failed: {e:?}"),
        }
    }
}

fn world_of(albums: &[serde_json::Value], more: impl FnOnce(AppBuilder) -> AppBuilder) -> World {
    let net = Arc::new(Gated {
        stub: Arc::new(Stub::new()),
        hold: AtomicBool::new(false),
        held: AtomicBool::new(false),
    });
    let transport: Arc<dyn Transport + Send + Sync> = Arc::new(Shared(net.clone()));
    let (app, scratch) =
        common::app_quiet_pool(|b| more(b.network(Network::Live(transport.clone()))));
    let lib = py_resolve(scratch.tmp.path()).join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    for a in albums {
        svc::build_album(&lib, a);
    }
    write_tides_cover(&lib);
    app.ops()
        .library()
        .set_library_dir(lib.to_str().unwrap())
        .unwrap();
    assert!(common::scan(&app, false).count() > 0);
    settle(&app);
    common::wait_for_fingerprints(&app);
    let night = id_of(&lib.join(NIGHT_DIR));
    let tides = id_of(&lib.join(TIDES_DIR));
    app.ops().editions().look_up(&night, "").unwrap();
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let log = events.clone();
    app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |e| {
            log.lock().unwrap().push(e.clone());
            Ok(())
        })
        .priority(500)
        .name("album_saves_recorder"),
    );
    World {
        app,
        net,
        scratch,
        lib,
        night,
        tides,
        events,
    }
}

fn world() -> World {
    world_of(&[night_drive(), tides()], |b| b)
}

fn file(i: usize) -> String {
    format!("{:02} - {}.flac", i + 1, NIGHT_TITLES[i])
}

fn original() -> PreviewRequest {
    PreviewRequest {
        release_id: NIGHT_ORIGINAL.into(),
        ..PreviewRequest::default()
    }
}

/// Every file under `dir`: its bytes and modification time.
fn snapshot(dir: &Path) -> BTreeMap<String, (Vec<u8>, SystemTime)> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        out.insert(
            e.file_name().to_string_lossy().into_owned(),
            (
                std::fs::read(e.path()).unwrap(),
                e.metadata().unwrap().modified().unwrap(),
            ),
        );
    }
    out
}

impl World {
    fn night_dir(&self) -> PathBuf {
        self.lib.join(NIGHT_DIR)
    }

    fn conn(&self) -> rusqlite::Connection {
        musaic_db::open_connection(self.app.db_path()).unwrap()
    }

    fn preview(&self, request: &PreviewRequest) -> ChangePlan {
        self.app
            .ops()
            .editions()
            .preview(&self.night, request)
            .unwrap()
    }

    /// A request that leaves only the changes `keep` picks ticked (with the
    /// match they need).
    fn selecting(&self, keep: &dyn Fn(&Change) -> bool) -> PreviewRequest {
        let all = self.preview(&original());
        PreviewRequest {
            unticked: all
                .changes
                .iter()
                .filter(|c| c.ticked && c.kind != ChangeKind::Match && !keep(c))
                .map(|c| c.id.clone())
                .collect(),
            ..original()
        }
    }

    fn approval(&self, key: &str, preview: &PreviewRequest) -> Approve {
        Approve {
            request_key: key.into(),
            preview: preview.clone(),
            approval: self.preview(preview).approval.expect("an approval"),
        }
    }

    fn try_approve(&self, approve: &Approve) -> Result<Approved, OpError> {
        self.app.ops().album_saves().approve(&self.night, approve)
    }

    fn approve(&self, approve: &Approve) -> Approved {
        when_free(|| self.try_approve(approve))
    }

    fn get(&self, save: &str) -> SaveView {
        self.app.ops().album_saves().get(save).unwrap()
    }

    fn finished(&self, save: &str) -> SaveView {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let view = self.get(save);
            if view.record.state != SaveState::Running {
                settle(&self.app);
                return view;
            }
            assert!(Instant::now() < deadline, "the save did not end");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn save(&self, preview: &PreviewRequest) -> SaveView {
        let started = self.approve(&self.approval("request-0001", preview));
        assert!(!started.repeated);
        self.finished(&started.save.record.save_id)
    }

    /// The rows of every album but Night Drive.
    fn other_rows(&self) -> Vec<String> {
        let c = self.conn();
        let mut s = c
            .prepare("SELECT * FROM albums WHERE id <> ?1 ORDER BY id")
            .unwrap();
        let n = s.column_count();
        s.query_map([&self.night], |r| {
            Ok(format!(
                "{:?}",
                (0..n)
                    .map(|i| r.get::<_, rusqlite::types::Value>(i))
                    .collect::<Result<Vec<_>, _>>()?
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }
}

/// What each FLAC holds: its tags and pictures.
type Held = BTreeMap<String, (BTreeSet<(String, String)>, Vec<Vec<u8>>)>;

fn held(dir: &Path) -> Held {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "flac"))
        .map(|p| {
            let audio = musaic_tags::FlacFile::open(&p).unwrap();
            let mut tags = BTreeSet::new();
            if let Some(t) = audio.tags() {
                for key in [
                    "title",
                    "artist",
                    "albumartist",
                    "albumartistsort",
                    "album",
                    "date",
                    "tracknumber",
                ] {
                    for v in t.values(key) {
                        tags.insert((key.to_string(), v.to_string()));
                    }
                }
            }
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                (
                    tags,
                    audio.pictures().iter().map(|p| p.data.clone()).collect(),
                ),
            )
        })
        .collect()
}

fn key_of(field: &str) -> &str {
    match field {
        "title" => "title",
        "album_artist" => "albumartist",
        "album_artist_sort" => "albumartistsort",
        "year" => "date",
        other => other,
    }
}

/// `before` with exactly the ticked changes of `plan` made.
fn expected(mut before: Held, plan: &ChangePlan, cover: &[u8]) -> Held {
    let mut renames = Vec::new();
    for c in plan.changes.iter().filter(|c| c.ticked) {
        for e in &c.effects {
            use musaic_services::change_plan::EffectKind;
            match e.what {
                EffectKind::Tags => {
                    // An album's title is the `album` tag.
                    let field = c.field.as_deref().unwrap();
                    let key = if c.file.is_none() && field == "title" {
                        "album"
                    } else {
                        key_of(field)
                    };
                    let tags = &mut before.get_mut(&e.before).unwrap().0;
                    tags.retain(|(k, _)| k != key);
                    tags.insert((key.to_string(), c.new.clone().unwrap()));
                }
                EffectKind::EmbedArt => {
                    before.get_mut(&e.before).unwrap().1 = vec![cover.to_vec()];
                }
                EffectKind::Rename => renames.push((e.before.clone(), e.after.clone().unwrap())),
                _ => {}
            }
        }
    }
    for (from, to) in renames {
        let v = before.remove(&from).unwrap();
        before.insert(to, v);
    }
    before
}

/// Night Drive with its fourth track misnamed and unnumbered.
fn misnamed() -> serde_json::Value {
    let mut recipe = night_drive();
    recipe["files"][3]["name"] = serde_json::json!("11 - Overpass.flac");
    recipe["files"][3]["tags"]
        .as_array_mut()
        .unwrap()
        .retain(|t| t[0] != "tracknumber");
    recipe
}

// ---------- T034: exactness (SC-001) ----------

#[test]
fn an_approval_changes_exactly_what_was_selected() {
    let cover = musaic_tags::normalize_to_jpeg(ART_GREEN, 95);
    type Keep = fn(&Change) -> bool;
    let cases: [(&str, serde_json::Value, Keep); 6] = [
        ("all", night_drive(), |_| true),
        ("tags", night_drive(), |c| c.kind == ChangeKind::Tag),
        ("names", misnamed(), |c| {
            c.field.as_deref() == Some("tracknumber")
        }),
        ("cover", night_drive(), |c| c.kind == ChangeKind::Cover),
        ("match", night_drive(), |_| false),
        ("one track", night_drive(), |c| {
            c.field.as_deref() == Some("title") && c.file.is_some()
        }),
    ];
    for (name, recipe, keep) in cases {
        let w = world_of(&[recipe, tides()], |b| b);
        let others = snapshot(&w.lib.join(TIDES_DIR));
        let rows = w.other_rows();
        let before = held(&w.night_dir());
        let listed = snapshot(&w.night_dir());
        let request = w.selecting(&keep);
        let plan = w.preview(&request);
        w.events.lock().unwrap().clear();
        let view = w.save(&request);
        let record = view.record;
        assert_eq!(
            record.state,
            SaveState::Confirmed,
            "{name}: {:#?}",
            record.steps
        );

        assert_eq!(
            held(&w.night_dir()),
            expected(before, &plan, &cover),
            "{name}"
        );
        // A file nothing was selected for keeps its bytes and time.
        let written: BTreeSet<&String> = plan
            .changes
            .iter()
            .filter(|c| c.ticked)
            .flat_map(|c| &c.effects)
            .map(|e| &e.before)
            .collect();
        let now = snapshot(&w.night_dir());
        for (file, was) in &listed {
            if !written.contains(file) {
                assert_eq!(now.get(file), Some(was), "{name}: {file}");
            }
        }
        assert_eq!(
            w.night_dir().join("cover.jpg").exists(),
            plan.effects.beside > 0,
            "{name}"
        );
        assert_eq!(snapshot(&w.lib.join(TIDES_DIR)), others, "{name}");
        assert_eq!(w.other_rows(), rows, "{name}");

        let anchor = musaic_db::mb_anchor::get_album_mb_anchor(&w.conn(), &w.night)
            .unwrap()
            .expect("the match");
        assert_eq!(
            anchor.release_mbid.as_deref(),
            Some(NIGHT_ORIGINAL),
            "{name}"
        );
        assert!(anchor.chosen);

        let seen: BTreeSet<&str> = w.events.lock().unwrap().iter().map(Event::name).collect();
        assert!(seen.contains("AlbumSaveChanged") && seen.contains("AlbumMbAnchorSet"));
        assert_eq!(
            seen.contains("AlbumTagsChanged"),
            name != "match",
            "{name}: {seen:?}"
        );
        assert_eq!(
            seen.contains("AlbumCoverChanged"),
            matches!(name, "all" | "cover"),
            "{name}: {seen:?}"
        );
    }
}

/// Stores a match for the album, which the preview compares against.
fn anchor_group(w: &World) {
    assert!(
        musaic_db::mb_anchor::set_album_mb_anchor(
            &w.conn(),
            &w.night,
            NIGHT_GROUP,
            None,
            100,
            "2030-01-01T00:00:00Z"
        )
        .unwrap()
    );
}

// ---------- T035: mismatches (SC-002) ----------

/// The approval is refused naming `parts`, and nothing changes: no file, no
/// row of the album, no record.
fn refused(w: &World, approve: &Approve, parts: &[&str]) {
    let files = snapshot(&w.night_dir());
    let anchor = musaic_db::mb_anchor::get_album_mb_anchor(&w.conn(), &w.night).unwrap();
    let error = loop {
        match w.try_approve(approve) {
            Err(OpError::Busy { .. }) => std::thread::sleep(Duration::from_millis(20)),
            other => break other.expect_err("refused"),
        }
    };
    let OpError::Conflict {
        details: Some(Details::Stale { changed }),
        ..
    } = error
    else {
        panic!("not stale: {error:?}");
    };
    assert_eq!(changed, parts);
    assert_eq!(snapshot(&w.night_dir()), files);
    assert_eq!(
        musaic_db::mb_anchor::get_album_mb_anchor(&w.conn(), &w.night).unwrap(),
        anchor
    );
    assert!(
        w.app
            .ops()
            .album_saves()
            .list(None, None)
            .unwrap()
            .saves
            .is_empty()
    );
}

/// The same name, size and time; other bytes, another file.
fn replace_keeping_size_and_time(path: &Path) {
    let meta = std::fs::metadata(path).unwrap();
    let mut bytes = std::fs::read(path).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0x01;
    let other = path.with_extension("swap");
    std::fs::write(&other, bytes).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&other)
        .unwrap()
        .set_modified(meta.modified().unwrap())
        .unwrap();
    std::fs::rename(&other, path).unwrap();
}

#[test]
fn a_replaced_file_or_an_edited_tag_is_refused() {
    let w = world();
    let approve = w.approval("request-0001", &original());
    replace_keeping_size_and_time(&w.night_dir().join(file(0)));
    refused(&w, &approve, &["files"]);

    let approve = w.approval("request-0002", &original());
    let path = w.night_dir().join(file(2));
    let mut audio = musaic_tags::FlacFile::open(&path).unwrap();
    audio.tags_mut().set("comment", "mine");
    audio.save().unwrap();
    refused(&w, &approve, &["files"]);
}

#[test]
fn a_new_cover_in_the_folder_is_refused() {
    let w = world();
    let approve = w.approval("request-0001", &w.selecting(&|c| c.kind == ChangeKind::Tag));
    std::fs::write(w.night_dir().join("cover.jpg"), ART_GREEN).unwrap();
    refused(&w, &approve, &["files"]);
}

#[test]
fn a_changed_template_is_refused() {
    let w = world();
    let approve = w.approval("request-0001", &original());
    musaic_db::settings::set_raw(
        &w.conn(),
        "filename_template_single_artist",
        "{number}. {title}",
    )
    .unwrap();
    refused(&w, &approve, &["settings"]);
}

#[test]
fn another_library_and_back_is_refused() {
    let w = world();
    let approve = w.approval("request-0001", &original());
    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    for dir in [other.as_path(), w.lib.as_path()] {
        when_free(|| {
            w.app
                .ops()
                .library()
                .set_library_dir(dir.to_str().unwrap())
                .map(|_| ())
        });
    }
    refused(&w, &approve, &["library", "evidence"]);
}

#[test]
fn a_restored_snapshot_is_refused() {
    let w = world();
    let snapshot = when_free(|| w.app.ops().database().create_snapshot());
    let approve = w.approval("request-0001", &original());
    when_free(|| {
        w.app
            .ops()
            .database()
            .restore_snapshot(&snapshot.filename)
            .map(|_| ())
    });
    settle(&w.app);
    refused(&w, &approve, &["library", "evidence"]);
}

#[test]
fn changed_evidence_or_values_are_refused() {
    let w = world();
    let approve = w.approval("request-0001", &original());
    anchor_group(&w);
    refused(&w, &approve, &["evidence"]);

    let mut approve = w.approval("request-0002", &original());
    // Approved with one change fewer than is now asked for.
    approve.preview = w.selecting(&|c| c.kind != ChangeKind::Cover);
    // Without the cover, fewer files are to be written too.
    refused(&w, &approve, &["files", "selection"]);
}

#[test]
fn an_album_gone_missing_is_refused() {
    let w = world();
    let approve = w.approval("request-0001", &original());
    musaic_db::albums::mark_album_missing(&w.conn(), &w.night, "2030-01-02T00:00:00Z").unwrap();
    let files = snapshot(&w.night_dir());
    assert!(matches!(
        w.try_approve(&approve),
        Err(OpError::Conflict {
            details: Some(Details::AlbumMissing),
            ..
        })
    ));
    assert_eq!(snapshot(&w.night_dir()), files);
}

// ---------- T036: identity (SC-003) ----------

#[test]
fn a_repeat_is_the_first_save_and_writes_nothing() {
    let w = world();
    let approve = w.approval("request-0001", &original());
    w.net.hold.store(true, Ordering::SeqCst);
    let first = w.approve(&approve);
    let id = first.save.record.save_id.clone();
    let while_running = w.try_approve(&approve).unwrap();
    assert!(while_running.repeated);
    assert_eq!(while_running.save.record.save_id, id);
    w.net.hold.store(false, Ordering::SeqCst);
    w.finished(&id);
    let files = snapshot(&w.night_dir());
    let again = w.try_approve(&approve).unwrap();
    assert!(again.repeated);
    assert_eq!(again.save.record.save_id, id);
    assert_eq!(snapshot(&w.night_dir()), files);

    let mut other = approve.clone();
    other.approval.selection = "0".repeat(64);
    assert!(matches!(
        w.try_approve(&other),
        Err(OpError::Conflict {
            details: Some(Details::KeyReused),
            ..
        })
    ));
    assert_eq!(snapshot(&w.night_dir()), files);
}

#[test]
fn two_requests_at_once_make_one_save() {
    let w = world();
    let approve = w.approval("request-0001", &original());
    let ids: Vec<(String, bool)> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..2).map(|_| s.spawn(|| w.approve(&approve))).collect();
        threads
            .into_iter()
            .map(|t| {
                let a = t.join().unwrap();
                (a.save.record.save_id, a.repeated)
            })
            .collect()
    });
    assert_eq!(ids[0].0, ids[1].0);
    assert_ne!(ids[0].1, ids[1].1);
    w.finished(&ids[0].0);
    assert_eq!(
        w.app
            .ops()
            .album_saves()
            .list(None, None)
            .unwrap()
            .saves
            .len(),
        1
    );
}

#[test]
fn a_bad_key_or_nothing_selected_is_invalid() {
    let w = world();
    let mut approve = w.approval("request-0001", &original());
    approve.request_key = "no".into();
    assert!(matches!(
        w.try_approve(&approve),
        Err(OpError::InvalidInput { .. })
    ));
    let mut approve = w.approval("request-0002", &original());
    approve.preview.unticked = w
        .preview(&original())
        .changes
        .iter()
        .map(|c| c.id.clone())
        .collect();
    assert!(matches!(
        w.try_approve(&approve),
        Err(OpError::InvalidInput { .. })
    ));
}

#[test]
fn a_preview_of_another_state_is_stale_and_cannot_be_approved() {
    let w = world();
    let mut request = original();
    request.derived_from = Some("something else".into());
    let plan = w.preview(&request);
    assert_eq!(
        plan.blocked,
        Some(musaic_services::change_plan::Blocked::Stale)
    );
    assert_eq!(plan.approval, None);
}

// ---------- T037: one writer (FR-015) ----------

/// Night Drive's save, kept running at its cover.
fn held_save(w: &World) -> String {
    let approve = w.approval("request-0001", &original());
    w.net.hold.store(true, Ordering::SeqCst);
    let save = w.approve(&approve).save.record.save_id;
    let deadline = Instant::now() + Duration::from_secs(30);
    while !w.net.held.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    save
}

fn busy_album<T: std::fmt::Debug>(what: &str, result: Result<T, OpError>) {
    assert!(
        matches!(
            &result,
            Err(OpError::Conflict {
                details: Some(Details::AlbumBusy { unfinished: None }),
                ..
            })
        ),
        "{what}: {result:?}"
    );
}

#[test]
fn every_writer_of_the_album_is_refused_while_a_save_runs() {
    let w = world();
    let save = held_save(&w);
    let files = snapshot(&w.night_dir());
    let ops = w.app.ops();
    let changes = musaic_app::ops::apply::ApplyChanges {
        suggestions: vec![("title".into(), "Other".into())],
        ..Default::default()
    };
    busy_album(
        "apply",
        ops.apply().prepare_changes(&w.night, &changes).map(|_| ()),
    );
    busy_album(
        "cover upload",
        ops.apply()
            .prepare_upload(&w.night, Some("image/jpeg"), ART_BLUE.to_vec())
            .map(|_| ()),
    );
    busy_album(
        "analysis",
        ops.analyze()
            .prepare(&w.night, musaic_services::analyze::AnalysisKind::Bpm)
            .map(|_| ()),
    );
    busy_album("removal", ops.library().remove_album(&w.night));
    busy_album(
        "track tags",
        ops.tags().add_album_tag(&w.night, "mine", None),
    );
    let finding = w.finding("filename-mismatch");
    let entry = musaic_fsops::rename::PlanEntry {
        old: NIGHT_DIR.into(),
        new: "Other folder".into(),
    };
    busy_album(
        "folder rename",
        ops.fixes()
            .apply_filename_rename(finding, &[], Some(&entry)),
    );
    let finding = w.finding("duplicate-tracks");
    busy_album(
        "duplicate",
        ops.fixes().delete_duplicate_file(finding, &file(0)),
    );
    // The artist-sort apply writes the other albums of a cluster only.
    let cluster = w.finding("inconsistent-artist-sort");
    w.conn()
        .execute(
            "UPDATE check_findings SET detail_json = ?1 WHERE id = ?2",
            rusqlite::params![
                serde_json::json!({"members": [{"kind": "album", "album_id": w.night, "sort": ""}]})
                    .to_string(),
                cluster
            ],
        )
        .unwrap();
    let sorted = ops
        .fixes()
        .apply_cluster_sort(cluster, "Other, The")
        .unwrap();
    assert_eq!(sorted.applied, 0);
    // Nor is its set of discs converted.
    let set = w.finding("multi-disc-layout");
    let refused = ops.fixes().convert_multi_disc(set, "0", None);
    assert!(format!("{refused:?}").contains("album_busy"), "{refused:?}");

    // A run over several albums leaves it and says so.
    let mut said = Vec::new();
    w.finding("no-cover-art");
    ops.fixes()
        .quick_fix_all(
            "no-cover-art",
            musaic_app::ops::fixes::BulkRun {
                research: false,
                confirmed: 1,
            },
            &mut |e| {
                if let musaic_services::check_fixes::QuickFixEvent::Progress { message, .. } = &e {
                    said.push(message.clone());
                }
                musaic_app::ops::Listening::Yes
            },
        )
        .unwrap();
    assert_eq!(said, ["This album is being saved, so it was skipped."]);
    assert_eq!(snapshot(&w.night_dir()), files);

    // Another album is not blocked.
    when_free(|| ops.apply().prepare_changes(&w.tides, &changes).map(|_| ()));
    // A scan cannot start reading it: the album is held, so its row is left
    // as it is, while another album's is read again.
    for id in [&w.night, &w.tides] {
        w.conn()
            .execute(
                "UPDATE albums SET album_artist = 'marker' WHERE id = ?1",
                [id],
            )
            .unwrap();
    }
    common::scan(&w.app, true).count();
    assert_eq!(w.artist_of(&w.night), "marker");
    assert_ne!(w.artist_of(&w.tides), "marker");

    w.net.hold.store(false, Ordering::SeqCst);
    assert_eq!(w.finished(&save).record.state, SaveState::Confirmed);
}

impl World {
    /// An open finding of `check` for Night Drive.
    fn finding(&self, check: &str) -> i64 {
        let c = self.conn();
        c.execute(
            "INSERT INTO check_findings \
             (check_id, album_id, summary, first_seen_at, last_seen_at) \
             VALUES (?1, ?2, 'invented', 'now', 'now')",
            [check, &self.night],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn artist_of(&self, album: &str) -> String {
        self.conn()
            .query_row(
                "SELECT ifnull(album_artist,'') FROM albums WHERE id = ?1",
                [album],
                |r| r.get(0),
            )
            .unwrap()
    }
}

#[test]
fn a_save_is_listed_read_and_its_album_has_it_as_current() {
    let w = world();
    let save = held_save(&w);
    let ops = w.app.ops();
    let current = ops
        .album_saves()
        .current(&w.night)
        .unwrap()
        .expect("current");
    assert_eq!(current.record.save_id, save);
    assert!(!current.other_library);
    assert!(ops.album_saves().current(&w.tides).unwrap().is_none());
    w.net.hold.store(false, Ordering::SeqCst);
    let done = w.finished(&save);
    assert_eq!(done.record.state, SaveState::Confirmed);
    assert!(
        done.record
            .steps
            .iter()
            .all(|s| s.outcome == Some(Outcome::Confirmed))
    );
    let listed = ops.album_saves().list(Some(&w.night), None).unwrap();
    assert_eq!(listed.saves.len(), 1);
    assert!(listed.revision > 0);
    assert!(
        ops.album_saves()
            .list(Some(&w.tides), None)
            .unwrap()
            .saves
            .is_empty()
    );
    assert!(matches!(
        ops.album_saves().get("s_nothing"),
        Err(OpError::NotFound { .. })
    ));
}

#[test]
fn shutting_down_waits_for_the_running_save() {
    let w = world();
    let save = held_save(&w);
    let net = w.net.clone();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        net.hold.store(false, Ordering::SeqCst);
    });
    w.app.shutdown();
    assert_eq!(w.get(&save).record.state, SaveState::Confirmed);
    release.join().unwrap();
}

// ---------- T055, T056: interruption (slice 4) ----------

/// A world whose saves die after `at`, as a process would, with the save left
/// unfinished.
fn cut(at: StopAt) -> (World, String) {
    let w = world_of(&[night_drive(), tides()], |b| b.save_stop_at(at));
    let save = w
        .approve(&w.approval("request-0001", &original()))
        .save
        .record
        .save_id;
    let deadline = Instant::now() + Duration::from_secs(60);
    while w.get(&save).record.state != SaveState::Unfinished {
        assert!(Instant::now() < deadline, "the save did not stop");
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&w.app);
    (w, save)
}

/// The app started again on the same config folder.
fn restarted(w: World) -> World {
    w.app.shutdown();
    let World {
        app,
        net,
        scratch,
        lib,
        night,
        tides,
        events,
    } = w;
    drop(app);
    let transport: Arc<dyn Transport + Send + Sync> = Arc::new(Shared(net.clone()));
    let app = App::builder(&scratch.config)
        .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
        .network(Network::Live(transport))
        .subscribers(false)
        .auto_snapshot(false)
        .check_sweep(false)
        .fingerprinting(musaic_services::production::Fingerprinting::Local(
            Arc::new(common::Fixed),
        ))
        .pool_sleeper(Arc::new(common::NoSleep))
        .build()
        .unwrap();
    World {
        app,
        net,
        scratch,
        lib,
        night,
        tides,
        events,
    }
}

fn reconciled(w: &World, save: &str) -> SaveView {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let view = w.get(save);
        if !view.record.state.open() {
            settle(&w.app);
            return view;
        }
        assert!(Instant::now() < deadline, "the save was not reconciled");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn outstanding(save: &str) -> PreviewRequest {
    PreviewRequest {
        save: Some(save.into()),
        ..PreviewRequest::default()
    }
}

#[test]
fn opening_the_album_accounts_for_the_save_first() {
    let (w, save) = cut(StopAt::AfterFirstFile);
    let files = held(&w.night_dir());
    let plan = w.preview(&outstanding(&save));
    assert_eq!(w.get(&save).record.state, SaveState::PartlySaved);
    assert_eq!(held(&w.night_dir()), files, "nothing is written");
    assert_eq!(plan.unfinished_save, None);
    assert!(plan.approval.is_some(), "{:?}", plan.blocked);
}

#[test]
fn no_preview_can_be_approved_while_a_save_cannot_be_accounted_for() {
    let (w, save) = cut(StopAt::AfterFirstFile);
    // The folder cannot be read.
    let away = w.night_dir().with_file_name("away");
    std::fs::rename(w.night_dir(), &away).unwrap();
    let unreadable = w.app.ops().editions().preview(&w.night, &original());
    match unreadable {
        Ok(plan) => {
            assert_eq!(plan.blocked.map(|b| b.code()), Some("save_unfinished"));
            assert_eq!(plan.unfinished_save.as_deref(), Some(save.as_str()));
            assert_eq!(plan.approval, None);
        }
        Err(e) => assert!(matches!(e, OpError::Conflict { .. }), "{e:?}"),
    }
    assert_eq!(w.get(&save).record.state, SaveState::Unfinished);
}

#[test]
fn after_a_restart_only_the_outstanding_changes_are_offered_and_written() {
    let (w, save) = {
        // One track's title is left out of what is approved.
        let w = world_of(&[night_drive(), tides()], |b| {
            b.save_stop_at(StopAt::AfterFirstFile)
        });
        let request = w.selecting(&|c| !(c.field.as_deref() == Some("title") && c.file.is_some()));
        let save = w
            .approve(&w.approval("request-0001", &request))
            .save
            .record
            .save_id;
        let deadline = Instant::now() + Duration::from_secs(60);
        while w.get(&save).record.state != SaveState::Unfinished {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        settle(&w.app);
        (w, save)
    };
    let w = restarted(w);
    let first = reconciled(&w, &save);
    assert_eq!(first.record.state, SaveState::PartlySaved);
    let saved = snapshot(&w.night_dir());

    let plan = w.preview(&outstanding(&save));
    let ticked: Vec<&Change> = plan.changes.iter().filter(|c| c.ticked).collect();
    assert!(!ticked.is_empty());
    // Nothing that is saved, and nothing that was unticked.
    assert!(
        ticked.iter().all(|c| c
            .effects
            .iter()
            .all(|e| e.before != file(0) || c.kind == ChangeKind::Cover)),
        "{ticked:#?}"
    );
    assert!(
        ticked
            .iter()
            .all(|c| !(c.field.as_deref() == Some("title") && c.file.is_some())),
        "{ticked:#?}"
    );

    // The first approval is not one of this.
    let started = w.approve(&w.approval("request-0002", &outstanding(&save)));
    let done = w.finished(&started.save.record.save_id);
    assert_eq!(
        done.record.state,
        SaveState::Confirmed,
        "{:#?}",
        done.record.steps
    );
    assert_eq!(snapshot(&w.night_dir()).get(&file(0)), saved.get(&file(0)));
    // The second track keeps the title that was left out.
    assert!(
        held(&w.night_dir())[&file(1)]
            .0
            .contains(&("title".into(), "Ring road".into()))
    );
    assert!(
        held(&w.night_dir())[&file(7)]
            .0
            .contains(&("albumartist".into(), "The Invented".into()))
    );
}

#[test]
fn a_save_of_another_library_waits_for_it() {
    let (w, save) = cut(StopAt::AfterFirstFile);
    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let choose = |dir: &Path| {
        when_free(|| {
            w.app
                .ops()
                .library()
                .set_library_dir(dir.to_str().unwrap())
                .map(|_| ())
        })
    };
    choose(&other);
    assert!(w.get(&save).other_library);
    assert!(matches!(
        w.app.ops().album_saves().reconcile(&save),
        Err(OpError::Conflict {
            details: Some(Details::OtherLibrary),
            ..
        })
    ));
    assert_eq!(w.get(&save).record.state, SaveState::Unfinished);
    choose(&w.lib);
    assert!(!w.get(&save).other_library);
    let done = when_free(|| w.app.ops().album_saves().reconcile(&save));
    assert_eq!(done.record.state, SaveState::PartlySaved);
}

#[test]
fn after_a_restore_the_save_is_still_checked_against_the_files() {
    let (w, save) = cut(StopAt::AfterFirstFile);
    let taken = when_free(|| w.app.ops().database().create_snapshot());
    when_free(|| {
        w.app
            .ops()
            .database()
            .restore_snapshot(&taken.filename)
            .map(|_| ())
    });
    settle(&w.app);
    let done = when_free(|| w.app.ops().album_saves().reconcile(&save));
    assert_eq!(done.record.state, SaveState::PartlySaved);
}

#[test]
fn a_renamed_albums_record_follows_it() {
    let w = world();
    let done = w.save(&original());
    let moved = w.lib.join("moved");
    std::fs::rename(w.night_dir(), &moved).unwrap();
    let new_id = id_of(&moved);
    musaic_db::renames::rename_album_directory(
        &mut w.conn(),
        &w.night,
        &new_id,
        &py_resolve(&moved).to_string_lossy(),
        "moved",
    )
    .unwrap();
    w.app.bus().publish(&Event::AlbumRenamed {
        old_album_id: w.night.clone(),
        new_album_id: new_id.clone(),
    });
    assert_eq!(w.get(&done.record.save_id).record.album.id, new_id);
    assert_eq!(
        w.app
            .ops()
            .album_saves()
            .list(Some(&new_id), None)
            .unwrap()
            .saves
            .len(),
        1
    );
}

#[test]
fn an_ended_save_is_dismissed_and_an_unfinished_one_is_not() {
    let (w, save) = cut(StopAt::AfterFirstFile);
    let ops = w.app.ops();
    assert!(matches!(
        ops.album_saves().dismiss(&save),
        Err(OpError::Conflict { .. })
    ));
    when_free(|| ops.album_saves().reconcile(&save));
    assert!(
        ops.album_saves()
            .dismiss(&save)
            .unwrap()
            .record
            .dismissed_at
            .is_some()
    );
    assert!(matches!(
        ops.album_saves().dismiss("s_nothing"),
        Err(OpError::NotFound { .. })
    ));
}

// ---------- T057: the scan's hold ----------

/// An unfinished multi-disc conversion of `dir`, as its record holds it.
fn unfinished_conversion(w: &World, album: &str, dir: &Path) {
    let logs = musaic_services::multi_disc_convert::log_dir(&w.scratch.config);
    std::fs::create_dir_all(&logs).unwrap();
    let folder = py_resolve(dir).to_string_lossy().into_owned();
    musaic_fsops::conversion_log::Record {
        path: logs.join("invented.json"),
        kind: "folder".into(),
        started_at: "2030-01-01T00:00:00Z".into(),
        finished_at: None,
        library_path: w.lib.to_string_lossy().into_owned(),
        album_id_before: album.into(),
        album_id_expected: album.into(),
        album_id_after: None,
        folder_before: folder,
        folder_name_before: "x".into(),
        folder_name_after: "x".into(),
        template: String::new(),
        dir_template: String::new(),
        track_total: 0,
        files: Vec::new(),
        attempts: Vec::new(),
        members: Vec::new(),
        folders: Vec::new(),
        orphan_rows: Vec::new(),
        abandoned_at: None,
    }
    .save()
    .unwrap();
}

#[test]
fn a_scan_leaves_the_albums_of_unfinished_work_alone_until_it_is_accounted_for() {
    let (w, save) = cut(StopAt::AfterFirstFile);
    unfinished_conversion(&w, &w.tides, &w.lib.join(TIDES_DIR));
    for id in [&w.night, &w.tides] {
        w.conn()
            .execute(
                "UPDATE albums SET album_artist = 'marker' WHERE id = ?1",
                [id],
            )
            .unwrap();
    }
    let count = || {
        let c = w.conn();
        c.query_row("SELECT COUNT(*) FROM albums", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let rows = count();
    common::scan(&w.app, true).count();
    settle(&w.app);
    assert_eq!(w.artist_of(&w.night), "marker");
    assert_eq!(w.artist_of(&w.tides), "marker");
    assert_eq!(count(), rows);

    when_free(|| w.app.ops().album_saves().reconcile(&save));
    w.conn()
        .execute(
            "UPDATE albums SET album_artist = 'marker' WHERE id = ?1",
            [&w.night],
        )
        .unwrap();
    common::scan(&w.app, true).count();
    settle(&w.app);
    assert_ne!(w.artist_of(&w.night), "marker", "the hold ends");
    assert_eq!(w.artist_of(&w.tides), "marker", "the conversion's stays");
}

// ---------- T077: approving each of the other sources ----------

#[test]
fn a_supplied_cover_is_saved_once_approved() {
    let w = world();
    let staged = w
        .app
        .ops()
        .editions()
        .stage_cover(&w.night, CoverSource::Bytes(ART_BLUE.to_vec()))
        .unwrap();
    let request = PreviewRequest {
        supplied_cover: true,
        staged_art: Some(staged.token),
        ..PreviewRequest::default()
    };
    let view = w.save(&request);
    assert_eq!(view.record.state, SaveState::Confirmed);
    assert_eq!(
        std::fs::read(w.night_dir().join("cover.jpg")).unwrap(),
        ART_BLUE
    );
    assert_eq!(view.record.sources, [SourceRef::SuppliedCover]);
}

#[test]
fn file_names_are_saved_once_approved_and_the_folder_keeps_its_name() {
    let w = world();
    let request = PreviewRequest {
        file_names: true,
        ..PreviewRequest::default()
    };
    let plan = w.preview(&request);
    let view = w.save(&request);
    assert_eq!(view.record.state, SaveState::Confirmed);
    for c in &plan.changes {
        assert!(w.night_dir().join(c.new.as_ref().unwrap()).is_file());
    }
    assert!(w.night_dir().is_dir());
    assert_eq!(view.record.sources, [SourceRef::FileNames]);
}

#[test]
fn the_stored_match_is_saved_and_a_changed_one_is_refused() {
    let w = world_of(&[night_drive(), tides()], |b| b.subscribers(true));
    let request = PreviewRequest {
        stored_match: true,
        ..PreviewRequest::default()
    };
    answer_listing(&w.net.stub);
    look_up_match(&w.app, &w.night);
    let approve = w.approval("request-0002", &request);

    // What is held for the album is no longer what was shown.
    w.app.bus().publish(&Event::AlbumTagsChanged {
        album_id: w.night.clone(),
        fields: vec!["genre".into()],
    });
    settle(&w.app);
    let refused = w.try_approve(&approve);
    assert!(
        matches!(&refused, Err(OpError::Conflict { details: Some(Details::Stale { changed }), .. })
            if changed == &["evidence".to_string()]),
        "{refused:?}"
    );

    look_up_match(&w.app, &w.night);
    let approve = w.approval("request-0003", &request);
    let view = w.finished(&w.approve(&approve).save.record.save_id);
    assert_eq!(view.record.state, SaveState::Confirmed);
    assert_eq!(view.record.sources, [SourceRef::StoredMatch]);

    // Asked again, as after a lost answer: the save itself dropped what was
    // held, and the request is still the same one.
    let again = w.approve(&approve);
    assert!(again.repeated);
    assert_eq!(again.save.record.save_id, view.record.save_id);
}

/// The key names one selection, not only one state of the files.
#[test]
fn a_key_with_other_ticks_is_another_request() {
    let w = world();
    let approve = w.approval("request-0001", &original());
    let save = w.approve(&approve).save.record.save_id;
    w.finished(&save);
    assert!(w.approve(&approve).repeated);
    let mut other = approve.clone();
    other.preview.unticked = vec!["something".into()];
    assert!(matches!(
        w.try_approve(&other),
        Err(OpError::Conflict {
            details: Some(Details::KeyReused),
            ..
        })
    ));
}

/// The collector's own image is not lost with the process that held it.
#[test]
fn a_supplied_cover_survives_a_stop_before_it_is_written() {
    let w = world_of(&[night_drive(), tides()], |b| {
        b.save_stop_at(StopAt::BeforeFirstWrite)
    });
    let staged = w
        .app
        .ops()
        .editions()
        .stage_cover(&w.night, CoverSource::Bytes(ART_BLUE.to_vec()))
        .unwrap();
    let request = PreviewRequest {
        supplied_cover: true,
        staged_art: Some(staged.token),
        ..PreviewRequest::default()
    };
    let save = w
        .approve(&w.approval("request-0001", &request))
        .save
        .record
        .save_id;
    let deadline = Instant::now() + Duration::from_secs(60);
    while w.get(&save).record.state != SaveState::Unfinished {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&w.app);
    let w = restarted(w);
    assert_eq!(reconciled(&w, &save).record.state, SaveState::Failed);
    let started = w.approve(&w.approval("request-0002", &outstanding(&save)));
    let done = w.finished(&started.save.record.save_id);
    assert_eq!(done.record.state, SaveState::Confirmed);
    assert_eq!(
        std::fs::read(w.night_dir().join("cover.jpg")).unwrap(),
        ART_BLUE
    );
}

/// Removing an album whose save was never accounted for ends the save, so
/// the folder is not left out of every later scan.
#[test]
fn removing_an_album_ends_its_unfinished_save() {
    let (w, save) = cut(StopAt::AfterFirstFile);
    let away = w.night_dir().with_file_name("away");
    std::fs::rename(w.night_dir(), &away).unwrap();
    when_free(|| w.app.ops().library().remove_album(&w.night).map(|_| ()));
    let record = w.get(&save).record;
    assert_eq!(record.state, SaveState::PartlySaved);
    assert!(record.dismissed_at.is_some());
    std::fs::rename(&away, w.night_dir()).unwrap();
    common::scan(&w.app, false).count();
    settle(&w.app);
    let c = w.conn();
    let rows: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM albums WHERE id = ?1",
            [&w.night],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rows, 1, "found again");
}

/// A folder that is gone has no files to protect from a scan, which alone can
/// say that its album is Missing.
#[test]
fn an_unfinished_save_does_not_hide_that_its_folder_is_gone() {
    let (w, save) = cut(StopAt::AfterFirstFile);
    let away = w.scratch.tmp.path().join("away");
    std::fs::rename(w.night_dir(), &away).unwrap();
    let missing = || {
        musaic_db::albums::missing_since(&w.conn(), &w.night)
            .unwrap()
            .is_some_and(|s| !s.is_empty())
    };
    common::scan(&w.app, false).count();
    settle(&w.app);
    assert!(missing());
    // Back again: the save is accounted for from the files, then the scan
    // finds the album as it is.
    std::fs::rename(&away, w.night_dir()).unwrap();
    let done = when_free(|| w.app.ops().album_saves().reconcile(&save));
    assert_eq!(done.record.state, SaveState::PartlySaved);
    common::scan(&w.app, false).count();
    settle(&w.app);
    assert!(!missing());
}

/// Changing the vocabulary rewrites the tag files of many albums, but not
/// one that is being saved.
#[test]
fn a_vocabulary_change_leaves_the_tag_file_of_an_album_being_saved() {
    let w = world();
    when_free(|| {
        w.app
            .ops()
            .tags()
            .add_album_tag(&w.night, "mine", None)
            .map(|_| ())
    });
    let approve = w.approval("request-0001", &original());
    w.net.hold.store(true, Ordering::SeqCst);
    let save = w.approve(&approve).save.record.save_id;
    let files = snapshot(&w.night_dir());
    let renamed = when_free(|| w.app.ops().tags().rename_vocabulary_entry("mine", "ours"));
    assert_eq!(
        renamed.renamed.sidecars_not_written,
        std::slice::from_ref(&w.night)
    );
    assert_eq!(snapshot(&w.night_dir()), files);
    w.net.hold.store(false, Ordering::SeqCst);
    w.finished(&save);
}

/// The resolver's own release listing, which the editions stub does not hold.
fn answer_listing(stub: &Stub) {
    stub.answer(
        &musaic_net::MusicBrainzClient::<musaic_net::ReplayTransport>::browse_request(NIGHT_GROUP),
        json_response(&serde_json::json!({"releases": night_releases()})),
    );
}

/// The first lookup of an album stores its match, which drops what it just
/// resolved; the next one is held.
fn look_up_match(app: &App, id: &str) {
    for _ in 0..2 {
        when_free(|| app.ops().library().resolution(id, false, ""));
        settle(app);
    }
}

/// The cover rule never activated, active, and paused.
fn set_cover_rule(app: &App, state: &str) {
    if state == "off" {
        return;
    }
    let ops = app.ops();
    let rule = ops.cover_rule();
    let digest = rule.preview().unwrap().digest;
    when_free(|| rule.activate(&digest));
    if state == "paused" {
        rule.pause().unwrap();
    }
}

#[test]
fn one_albums_cover_approval_is_the_same_in_every_state_of_the_rule() {
    let mut first = None;
    for state in ["off", "active", "paused"] {
        let w = world();
        set_cover_rule(&w.app, state);
        let preview = w.selecting(&|c| c.kind == ChangeKind::Cover);
        assert_eq!(
            w.save(&preview).record.state,
            SaveState::Confirmed,
            "{state}"
        );
        let written: BTreeMap<String, Vec<u8>> = snapshot(&w.night_dir())
            .into_iter()
            .map(|(name, (bytes, _))| (name, bytes))
            .collect();
        assert!(written.contains_key("cover.jpg"), "{state}");
        match &first {
            None => first = Some(written),
            Some(off) => assert!(off == &written, "{state} wrote otherwise"),
        }
    }
}
