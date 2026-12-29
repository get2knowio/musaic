//! An approved save (spec 014, T031-T033): the record comes first, each write
//! is read back, and anything that cannot be saved says why.

mod common;
#[path = "common/editions.rs"]
mod fixture;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::{build_album, connect, fresh_db, recording_bus};
use fixture::*;
use musaic_events::{Bus, Event, Subscriber, Topic};
use musaic_net::{CoverArtClient, CoverError, CoverImage};
use musaic_resolve::compare::Edition;
use musaic_scan::TrackOrder;
use musaic_services::OpError;
use musaic_services::album_save::{ApproveRequest, Begun, FullCovers, SaveEnv, begin, run};
use musaic_services::album_save_record::{
    Held, Outcome, Reason, SaveRecord, SaveState, SaveStore, StepGroup,
};
use musaic_services::change_plan::{
    Change, ChangeKind, Kind, Others, PlanRequest, derive, release_of,
};
use musaic_services::editions::{LookupRequest, look_up};
use musaic_services::error::Details;
use musaic_services::gate::WorkGate;
use rusqlite::Connection;
use serde_json::{Value, json};

struct Covers(Arc<Stub>);

struct Shared(Arc<Stub>);

impl musaic_net::Transport for Shared {
    fn send(
        &self,
        request: &musaic_net::Request,
    ) -> Result<musaic_net::Response, musaic_net::TransportError> {
        self.0.send(request)
    }
}

impl FullCovers for Covers {
    fn full_front(&self, release_id: &str) -> Result<CoverImage, CoverError> {
        CoverArtClient::new(Shared(self.0.clone())).full_front(release_id)
    }
}

struct World {
    _tmp: tempfile::TempDir,
    conn: Connection,
    lib: PathBuf,
    dir: PathBuf,
    records: PathBuf,
    store: Arc<SaveStore>,
    stub: Arc<Stub>,
    editions: Vec<Edition>,
    bus: Arc<Bus>,
    events: Arc<Mutex<Vec<Event>>>,
    album: String,
    gate: Arc<WorkGate>,
}

fn world_of(recipe: Value) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let base = musaic_scan::py_resolve(tmp.path());
    let lib = base.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let mut conn = connect(&fresh_db(tmp.path()));
    build_album(&lib, &recipe);
    let dir = lib.join(recipe["dir"].as_str().unwrap());
    let album = musaic_scan::scan_album(&dir, TrackOrder::DiscTrack).unwrap();
    musaic_db::albums::upsert_album(
        &mut conn,
        &lib.to_string_lossy(),
        "2030-01-01T00:00:00Z",
        &album,
    )
    .unwrap();
    let stub = Arc::new(Stub::new());
    let editions = look_up(
        &*stub,
        &LookupRequest {
            artist: "The Invented".into(),
            title: "Night Drive".into(),
            ..LookupRequest::default()
        },
    )
    .unwrap()
    .editions;
    let records = base.join("album-saves");
    let (bus, events) = recording_bus();
    World {
        conn,
        lib,
        dir,
        store: SaveStore::open(&records),
        records,
        stub,
        editions,
        bus,
        events,
        album: album.id,
        gate: Arc::default(),
        _tmp: tmp,
    }
}

fn world() -> World {
    world_of(night_drive())
}

/// What a run is given beyond the world.
#[derive(Default)]
struct Seams<'a> {
    before_write: Option<&'a dyn Fn(&str)>,
    scan_running: bool,
}

fn file(i: usize) -> String {
    format!("{:02} - {}.flac", i + 1, NIGHT_TITLES[i])
}

impl World {
    /// An approval of the original edition with `keep` of its changes (all
    /// when `None`), as a preview would issue it.
    fn approve(&self, keep: Option<&dyn Fn(&Change) -> bool>) -> ApproveRequest {
        let none = BTreeSet::new();
        let derive_with = |only: Option<&BTreeSet<String>>| {
            derive(
                &self.conn,
                &self.lib.to_string_lossy(),
                &[PlanRequest {
                    album_id: &self.album,
                    release_id: NIGHT_ORIGINAL,
                    others: Default::default(),
                    editions: &self.editions,
                    unticked: &none,
                    only,
                    kinds: &Kind::ALL,
                    staged: None,
                    held_revision: 1,
                }],
            )
            .unwrap()
            .remove(0)
        };
        let full = derive_with(None);
        let only = keep.map(|keep| {
            full.changes
                .iter()
                .filter(|c| c.ticked && keep(c))
                .map(|c| c.id.clone())
                .collect::<BTreeSet<_>>()
        });
        let plan = derive_with(only.as_ref());
        ApproveRequest {
            album_id: self.album.clone(),
            request_key: "request-0001".into(),
            release_id: NIGHT_ORIGINAL.into(),
            stored: None,
            supplied_cover: false,
            file_names: false,
            confirm_match: false,
            editions: self.editions.clone(),
            held_revision: 1,
            unticked: none,
            only,
            kinds: Kind::ALL.to_vec(),
            staged: None,
            asked: Vec::new(),
            approval: plan.approval.expect("an approval"),
            mode: "assisted".into(),
            save: None,
            batch_id: None,
        }
    }

    fn save_with(
        &mut self,
        request: &ApproveRequest,
        seams: Seams<'_>,
    ) -> Result<SaveRecord, OpError> {
        let lib = self.lib.to_string_lossy().into_owned();
        let covers = Covers(self.stub.clone());
        let now = || "2030-02-01T00:00:00Z".to_string();
        let scanning = seams.scan_running;
        let scan = move || scanning;
        let mut slot = self.gate.album_slot(&[&self.album]);
        let mut env = SaveEnv {
            conn: &mut self.conn,
            bus: &self.bus,
            library_dir: Some(&lib),
            now: &now,
            track_order: TrackOrder::DiscTrack,
            store: &self.store,
            covers: &covers,
            scan_running: &scan,
            stop_at: None,
            before_write: seams.before_write,
        };
        Ok(match begin(&mut env, request)? {
            Begun::Existing(r) => *r,
            Begun::New(p) => run(&mut env, p, &mut slot),
        })
    }

    fn save(&mut self, request: &ApproveRequest) -> SaveRecord {
        self.save_with(request, Seams::default()).unwrap()
    }

    fn tags(&self, name: &str, key: &str) -> Vec<String> {
        let audio = musaic_tags::FlacFile::open(&self.dir.join(name)).unwrap();
        audio
            .tags()
            .map(|t| t.values(key).map(str::to_string).collect())
            .unwrap_or_default()
    }

    fn pictures(&self, name: &str) -> Vec<Vec<u8>> {
        musaic_tags::FlacFile::open(&self.dir.join(name))
            .unwrap()
            .pictures()
            .iter()
            .map(|p| p.data.clone())
            .collect()
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.dir.join(name)).unwrap()
    }

    fn on_disk(&self, save_id: &str) -> Value {
        serde_json::from_slice(
            &std::fs::read(self.records.join(format!("{save_id}.json"))).unwrap(),
        )
        .unwrap()
    }
}

fn step<'a>(
    r: &'a SaveRecord,
    file: Option<&str>,
    field: &str,
) -> &'a musaic_services::album_save_record::Step {
    r.steps
        .iter()
        .find(|s| s.file.as_deref() == file && s.field.as_deref() == Some(field))
        .unwrap_or_else(|| panic!("no {field} step for {file:?}: {:#?}", r.steps))
}

fn outcomes(r: &SaveRecord) -> BTreeSet<String> {
    r.steps
        .iter()
        .map(|s| s.outcome.map_or("none", Outcome::code).to_string())
        .collect()
}

fn tags_only(c: &Change) -> bool {
    matches!(c.kind, ChangeKind::Tag | ChangeKind::Match)
}

// ---------- T031: record and outcomes ----------

#[test]
fn the_record_is_written_before_the_first_write_and_after_each_step() {
    let mut w = world();
    let request = w.approve(None);
    let seen = RefCell::new(Vec::<(String, Value)>::new());
    let records = w.records.clone();
    let before = w.bytes(&file(0));
    let dir = w.dir.clone();
    let hook = |name: &str| {
        let path = std::fs::read_dir(&records)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "json"))
            .expect("a record on disk");
        let record = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        if seen.borrow().is_empty() {
            assert_eq!(std::fs::read(dir.join(file(0))).unwrap(), before);
        }
        seen.borrow_mut().push((name.to_string(), record));
    };
    let record = w
        .save_with(
            &request,
            Seams {
                before_write: Some(&hook),
                ..Seams::default()
            },
        )
        .unwrap();
    let seen = seen.into_inner();
    assert_eq!(seen[0].0, file(0));
    let first = &seen[0].1;
    assert_eq!(first["state"], "running");
    assert!(
        first["steps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["outcome"].is_null())
    );
    // When the second file is about to be written, the first is accounted for.
    let second = &seen[1].1;
    for s in second["steps"].as_array().unwrap() {
        assert_eq!(s["outcome"].is_null(), s["write"] != json!(file(0)), "{s}");
    }
    assert_eq!(record.state, SaveState::Confirmed);
    assert_eq!(outcomes(&record), BTreeSet::from(["confirmed".to_string()]));
    assert_eq!(w.on_disk(&record.save_id)["state"], "confirmed");
    assert_eq!(w.tags(&file(0), "albumartist"), ["The Invented"]);
    // The match is stored as chosen.
    let anchor = musaic_db::mb_anchor::get_album_mb_anchor(&w.conn, &w.album)
        .unwrap()
        .unwrap();
    assert_eq!(anchor.release_mbid.as_deref(), Some(NIGHT_ORIGINAL));
    assert!(anchor.chosen);
    let names: BTreeSet<&str> = w.events.lock().unwrap().iter().map(Event::name).collect();
    assert_eq!(
        names,
        BTreeSet::from([
            "AlbumSaveChanged",
            "AlbumTagsChanged",
            "AlbumCoverChanged",
            "AlbumMbAnchorSet"
        ])
    );
}

#[test]
fn a_record_that_cannot_be_written_means_no_write() {
    let mut w = world();
    let request = w.approve(None);
    let before: Vec<Vec<u8>> = (0..8).map(|i| w.bytes(&file(i))).collect();
    std::fs::write(&w.records, "in the way").unwrap();
    assert!(matches!(
        w.save_with(&request, Seams::default()),
        Err(OpError::Internal { .. })
    ));
    for (i, bytes) in before.iter().enumerate() {
        assert_eq!(&w.bytes(&file(i)), bytes);
    }
    assert!(!w.dir.join("cover.jpg").exists());
    assert!(w.store.list(None).0.is_empty());
}

/// The UI accounts for an unfinished save as soon as it reads that it is one.
#[test]
fn whoever_hears_that_a_save_ended_can_have_the_album() {
    for record_fails in [false, true] {
        let mut w = world();
        let seen: Arc<Mutex<Vec<(SaveState, bool)>>> = Arc::default();
        let (store, gate, log) = (w.store.clone(), w.gate.clone(), seen.clone());
        w.bus.register(
            Topic::Event,
            Subscriber::from_fn(move |e| {
                if let Event::AlbumSaveChanged { save_id, album_id } = e {
                    let state = store.get(save_id).unwrap().state;
                    let free = gate.album_slot(&[album_id]).is_some();
                    log.lock().unwrap().push((state, free));
                }
                Ok(())
            })
            .name("asks_for_the_album"),
        );
        let request = w.approve(Some(&tags_only));
        let records = w.records.clone();
        let hook = |_: &str| {
            if record_fails && records.is_dir() {
                std::fs::remove_dir_all(&records).unwrap();
                std::fs::write(&records, "in the way").unwrap();
            }
        };
        let seams = Seams {
            before_write: Some(&hook),
            ..Seams::default()
        };
        let state = w.save_with(&request, seams).unwrap().state;
        let want = if record_fails {
            SaveState::Unfinished
        } else {
            SaveState::Confirmed
        };
        assert_eq!(state, want);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.last(), Some(&(want, true)));
        for (state, free) in seen.iter() {
            assert_eq!(*free, *state != SaveState::Running, "{state:?}");
        }
    }
}

#[test]
fn a_file_changed_just_before_its_write_is_left_alone() {
    let mut w = world();
    let request = w.approve(Some(&tags_only));
    let changed = file(1);
    let path = w.dir.join(&changed);
    let left = RefCell::new(Vec::new());
    let hook = |name: &str| {
        if name == changed {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes.push(0);
            std::fs::write(&path, &bytes).unwrap();
            *left.borrow_mut() = bytes;
        }
    };
    let record = w
        .save_with(
            &request,
            Seams {
                before_write: Some(&hook),
                ..Seams::default()
            },
        )
        .unwrap();
    assert_eq!(w.bytes(&changed), left.into_inner());
    let s = step(&record, Some(&changed), "title");
    assert_eq!(
        (s.outcome, s.reason),
        (Some(Outcome::Failed), Some(Reason::FileChanged))
    );
    let other = step(&record, Some(&file(0)), "album_artist");
    assert_eq!(other.outcome, Some(Outcome::Confirmed));
    assert_eq!(record.state, SaveState::PartlySaved);
}

#[test]
fn a_write_that_fails_says_so_and_the_others_are_saved() {
    let mut w = world();
    let request = w.approve(None);
    // The new file's temporary name is taken. (Permissions cannot stop a
    // write as root.)
    std::fs::create_dir(w.dir.join(format!(".{}.musaic-tags.tmp", file(2)))).unwrap();
    let before = w.bytes(&file(2));
    let record = w.save(&request);
    assert_eq!(w.bytes(&file(2)), before);
    for s in record
        .steps
        .iter()
        .filter(|s| s.write.as_deref() == Some(&*file(2)))
    {
        assert_eq!(s.outcome, Some(Outcome::Failed), "{s:?}");
        assert!(s.reason.is_some());
    }
    assert_eq!(record.state, SaveState::PartlySaved);
    assert_eq!(w.tags(&file(3), "albumartist"), ["The Invented"]);
}

#[test]
fn a_save_is_refused_while_a_scan_runs_and_leaves_no_record() {
    let mut w = world();
    let request = w.approve(None);
    let before = w.bytes(&file(0));
    let refused = w.save_with(
        &request,
        Seams {
            scan_running: true,
            ..Seams::default()
        },
    );
    assert!(
        matches!(refused, Err(OpError::Conflict { .. })),
        "{refused:?}"
    );
    assert_eq!(w.bytes(&file(0)), before);
    assert!(w.store.list(None).0.is_empty());
    assert!(SaveStore::open(&w.records).list(None).0.is_empty());
}

#[test]
fn a_repeated_key_is_the_same_save_and_other_content_is_refused() {
    let mut w = world();
    let request = w.approve(Some(&tags_only));
    let first = w.save(&request);
    let bytes = w.bytes(&file(0));
    assert_eq!(w.save(&request).save_id, first.save_id);
    assert_eq!(w.bytes(&file(0)), bytes);
    let mut other = request.clone();
    other.approval.selection = "0".repeat(64);
    assert!(matches!(
        w.save_with(&other, Seams::default()),
        Err(OpError::Conflict {
            details: Some(Details::KeyReused),
            ..
        })
    ));
}

// ---------- T032: covers ----------

#[test]
fn the_full_size_image_of_the_shown_artwork_is_saved() {
    let mut w = world();
    let request = w.approve(None);
    let thumbnails = w.stub.count("/front-500");
    let record = w.save(&request);
    let saved = w.bytes("cover.jpg");
    assert_eq!(saved, musaic_tags::normalize_to_jpeg(ART_GREEN, 95));
    assert_eq!(w.pictures(&file(0)), std::slice::from_ref(&saved));
    assert_eq!(w.stub.count("/front-500"), thumbnails, "no thumbnail again");
    let kept = w
        .records
        .join(format!("{}.files/cover.jpg", record.save_id));
    assert_eq!(std::fs::read(kept).unwrap(), saved);
}

#[test]
fn a_supplied_cover_is_saved_as_supplied() {
    let mut w = world();
    let staged = musaic_services::editions::StagedArt {
        token: "staged-1".into(),
        bytes: ART_ORANGE.into(),
        mime: "image/jpeg".into(),
        width: 8,
        height: 8,
    };
    let mut request = w.approve(None);
    request.staged = Some(staged);
    let plan = derive(
        &w.conn,
        &w.lib.to_string_lossy(),
        &[PlanRequest {
            album_id: &w.album,
            release_id: NIGHT_ORIGINAL,
            others: Default::default(),
            editions: &w.editions,
            unticked: &request.unticked,
            only: None,
            kinds: &Kind::ALL,
            staged: request.staged.as_ref(),
            held_revision: 1,
        }],
    )
    .unwrap()
    .remove(0);
    request.approval = plan.approval.unwrap();
    let before = w.stub.sent().len();
    let record = w.save(&request);
    assert_eq!(record.state, SaveState::Confirmed);
    assert_eq!(w.bytes("cover.jpg"), ART_ORANGE);
    assert_eq!(w.stub.sent().len(), before, "nothing was fetched");
}

#[test]
fn a_cover_that_cannot_be_had_fails_with_its_reason_and_skips_what_needs_it() {
    type Break = fn(&Stub);
    let cases: [(Reason, Break); 4] = [
        (Reason::CoverNotPublic, |stub| {
            stub.answer(
                &full_art_request(NIGHT_ORIGINAL),
                musaic_net::Response {
                    status: 307,
                    headers: vec![("location".into(), "https://127.0.0.1/x.jpg".into())],
                    body: Vec::new(),
                },
            );
        }),
        (Reason::CoverFetchFailed, |stub| stub.fail("/release/")),
        (Reason::Offline, |stub| stub.set_offline(true)),
        (Reason::CoverTooLarge, |stub| {
            let mut big = vec![0xff, 0xd8, 0xff, 0xe0];
            big.resize(8 * 1024 * 1024 + 2, 0);
            stub.answer(&full_art_request(NIGHT_ORIGINAL), image_response(&big));
        }),
    ];
    for (reason, break_it) in cases {
        let mut w = world();
        let request = w.approve(None);
        break_it(&w.stub);
        let record = w.save(&request);
        let embed = step(&record, Some(&file(0)), "cover");
        assert_eq!(
            (embed.outcome, embed.reason),
            (Some(Outcome::Skipped), Some(reason)),
            "{reason:?}"
        );
        let beside = step(&record, Some("cover.jpg"), "cover");
        assert_eq!(
            (beside.outcome, beside.reason),
            (Some(Outcome::Failed), Some(reason))
        );
        assert!(!w.dir.join("cover.jpg").exists(), "{reason:?}");
        assert!(w.pictures(&file(0)).is_empty());
        // The tags were still saved.
        assert_eq!(w.tags(&file(0), "albumartist"), ["The Invented"]);
        assert_eq!(record.state, SaveState::PartlySaved);
    }
}

#[test]
fn the_cover_is_fetched_before_any_file_is_written() {
    let mut w = world();
    let request = w.approve(None);
    let fetched_at_first_write = RefCell::new(None);
    let stub = w.stub.clone();
    let hook = |_: &str| {
        fetched_at_first_write
            .borrow_mut()
            .get_or_insert(stub.count("/full/"));
    };
    w.save_with(
        &request,
        Seams {
            before_write: Some(&hook),
            ..Seams::default()
        },
    )
    .unwrap();
    assert_eq!(fetched_at_first_write.into_inner(), Some(1));
}

// ---------- T033: names ----------

/// The fourth track has no number and a name it should not.
fn misnamed(name: &str) -> Value {
    let mut recipe = night_drive();
    recipe["files"][3]["name"] = json!(name);
    let tags = recipe["files"][3]["tags"].as_array_mut().unwrap();
    tags.retain(|t| t[0] != "tracknumber");
    recipe
}

fn numbers_only(c: &Change) -> bool {
    c.kind == ChangeKind::Match || c.field.as_deref() == Some("tracknumber")
}

fn listed(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_rename_records_the_name_the_folder_lists() {
    let old = "11 - Overpass.flac";
    let mut w = world_of(misnamed(old));
    let request = w.approve(Some(&numbers_only));
    let record = w.save(&request);
    assert_eq!(record.state, SaveState::Confirmed, "{:#?}", record.steps);
    let names = listed(&w.dir);
    assert!(
        names.contains(&file(3)) && !names.contains(old),
        "{names:?}"
    );
    let s = record
        .steps
        .iter()
        .find(|s| s.group == StepGroup::Names)
        .unwrap();
    assert_eq!(s.intended, Held::Name(file(3)));
    let pair = &record.rename.as_ref().unwrap().pairs[0];
    assert_eq!(
        (pair.from.as_str(), pair.to.as_str()),
        (old, file(3).as_str())
    );
    assert!(!names.contains(&pair.temp));
}

#[test]
fn two_spellings_of_one_file_are_not_a_collision() {
    let old = "04 - overpass.FLAC";
    let mut recipe = misnamed(old);
    // A number that changes the name's prefix only.
    recipe["files"][3]["name"] = json!("4 - Overpass.flac");
    let mut w = world_of(recipe);
    let request = w.approve(Some(&numbers_only));
    let record = w.save(&request);
    assert_eq!(record.state, SaveState::Confirmed, "{:#?}", record.steps);
    assert!(listed(&w.dir).contains(&file(3)));
}

#[test]
fn a_target_that_is_another_file_keeps_the_track_under_its_name() {
    let old = "11 - Overpass.flac";
    let mut w = world_of(misnamed(old));
    let request = w.approve(Some(&numbers_only));
    let target = w.dir.join(file(3));
    let hook = |name: &str| {
        if name == old && !target.exists() {
            // Another file takes the name after the approval was compared.
            std::fs::write(&target, "someone else's").unwrap();
        }
    };
    let record = w
        .save_with(
            &request,
            Seams {
                before_write: Some(&hook),
                ..Seams::default()
            },
        )
        .unwrap();
    let s = record
        .steps
        .iter()
        .find(|s| s.group == StepGroup::Names)
        .unwrap();
    assert_eq!(
        (s.outcome, s.reason),
        (Some(Outcome::Failed), Some(Reason::NameTaken))
    );
    assert!(w.dir.join(old).exists());
    assert_eq!(std::fs::read(&target).unwrap(), b"someone else's");
}

/// What a rewritten file could not keep is part of the save, not only of the
/// log. Unix only: a hard link is not detected on Windows
/// (`musaic-tags/src/preserve.rs`).
#[cfg(unix)]
#[test]
fn a_hard_link_a_rewrite_cannot_keep_is_reported() {
    let mut w = world();
    let name = file(0);
    std::fs::hard_link(w.dir.join(&name), w.records.with_file_name("linked.flac")).unwrap();
    let request = w.approve(None);
    let record = w.save(&request);
    assert_eq!(record.state.code(), "confirmed");
    assert!(
        record.warnings.iter().any(|x| x.contains(&name)),
        "{:?}",
        record.warnings
    );
    assert!(w.on_disk(&record.save_id)["warnings"].is_array());
}

// ---------- renames that cannot be finished ----------

/// The first four tracks unnumbered and under `names`.
fn unnumbered(names: [&str; 4]) -> Value {
    let mut recipe = night_drive();
    for (i, name) in names.into_iter().enumerate() {
        recipe["files"][i]["name"] = json!(name);
        let tags = recipe["files"][i]["tags"].as_array_mut().unwrap();
        tags.retain(|t| t[0] != "tracknumber");
    }
    recipe
}

fn hidden(dir: &Path) -> Vec<String> {
    listed(dir)
        .into_iter()
        .filter(|n| n.ends_with(".tmp"))
        .collect()
}

fn flacs(dir: &Path) -> usize {
    listed(dir).iter().filter(|n| n.ends_with(".flac")).count()
}

fn names_of(r: &SaveRecord) -> Vec<(String, Option<Outcome>, Option<Reason>)> {
    r.steps
        .iter()
        .filter(|s| s.group == StepGroup::Names)
        .map(|s| (s.file.clone().unwrap(), s.outcome, s.reason))
        .collect()
}

/// One name of a chain is taken: every track that then cannot get its new
/// name goes back to its old one before any other takes it.
#[test]
fn a_chain_of_renames_with_one_name_taken_leaves_no_track_hidden() {
    // The names they are to get.
    let mut plain = world_of(unnumbered([
        "51 - Same.flac",
        "52 - Same.flac",
        "53 - Same.flac",
        "54 - Same.flac",
    ]));
    let request = plain.approve(Some(&numbers_only));
    let to: Vec<String> = plain
        .save(&request)
        .steps
        .iter()
        .filter(|s| s.group == StepGroup::Names)
        .map(|s| s.new.clone().unwrap())
        .collect();
    // Each under the next one's: without the first name none can move, and
    // without the last only the last cannot.
    for (taken, renamed) in [(0, 0), (3, 3)] {
        let mut w = world_of(unnumbered([&to[1], &to[2], &to[3], "54 - Same.flac"]));
        let request = w.approve(Some(&numbers_only));
        let before = w.dir.join(&to[taken]);
        let count = flacs(&w.dir);
        let hook = |name: &str| {
            // Another file takes it while the tracks are on their way.
            if name.ends_with(".flac") && !before.exists() {
                std::fs::write(&before, "someone else's").unwrap();
            }
        };
        let record = w
            .save_with(
                &request,
                Seams {
                    before_write: Some(&hook),
                    ..Seams::default()
                },
            )
            .unwrap();
        let names = names_of(&record);
        assert_eq!(names.len(), 4, "{names:?}");
        assert_eq!(hidden(&w.dir), Vec::<String>::new(), "{taken}");
        assert_eq!(flacs(&w.dir), count + 1, "{taken}: {:?}", listed(&w.dir));
        assert_eq!(std::fs::read(&before).unwrap(), b"someone else's");
        let done = names
            .iter()
            .filter(|n| n.1 == Some(Outcome::Confirmed))
            .count();
        assert_eq!(done, renamed, "{taken}: {names:?}");
        assert!(!record.state.open());
    }
}

/// Both names of a track taken while it is on its way: it gets a visible name
/// of its own, and the collector is told.
#[test]
fn a_track_that_can_have_neither_name_is_not_left_hidden() {
    let old = "11 - Overpass.flac";
    let mut w = world_of(misnamed(old));
    w.conn
        .execute(
            "INSERT INTO track_tags (album_id, filename, tag, created_at) \
             VALUES (?1, ?2, 'mine', '2030-01-01T00:00:00Z')",
            [w.album.as_str(), old],
        )
        .unwrap();
    let request = w.approve(Some(&numbers_only));
    let (dir, count) = (w.dir.clone(), flacs(&w.dir));
    let hook = |name: &str| {
        if name.ends_with(".tmp") {
            std::fs::write(dir.join(file(3)), "one").unwrap();
            std::fs::write(dir.join(old), "two").unwrap();
        }
    };
    let record = w
        .save_with(
            &request,
            Seams {
                before_write: Some(&hook),
                ..Seams::default()
            },
        )
        .unwrap();
    let spare = "11 - Overpass (recovered).flac";
    assert!(w.dir.join(spare).exists(), "{:?}", listed(&w.dir));
    assert_eq!(hidden(&w.dir), Vec::<String>::new());
    assert_eq!(flacs(&w.dir), count + 2);
    assert_eq!(
        names_of(&record),
        [(
            old.to_string(),
            Some(Outcome::Unverified),
            Some(Reason::NameTaken)
        )]
    );
    assert_eq!(record.state, SaveState::PartlySaved);
    assert!(
        record.warnings.iter().any(|l| l.contains(spare)),
        "{:?}",
        record.warnings
    );
    let tagged: String = w
        .conn
        .query_row(
            "SELECT filename FROM track_tags WHERE tag = 'mine'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tagged, spare);
}

/// The record and the track's own rows hold a name the folder lists (FR-041).
/// A filesystem that stores another spelling than it was given is not to be
/// had here: `musaic-scan` tests the reading back of one.
#[test]
fn a_save_records_the_listed_name_and_its_rows_follow() {
    let recipe = misnamed("11 - Overpass.flac");
    let mut w = world_of(recipe);
    w.conn
        .execute(
            "INSERT INTO track_tags (album_id, filename, tag, created_at) \
             VALUES (?1, '11 - Overpass.flac', 'mine', '2030-01-01T00:00:00Z')",
            [&w.album],
        )
        .unwrap();
    let request = w.approve(Some(&numbers_only));
    let record = w.save(&request);
    assert_eq!(record.state, SaveState::Confirmed, "{:#?}", record.steps);
    let s = record
        .steps
        .iter()
        .find(|s| s.group == StepGroup::Names)
        .unwrap();
    let Held::Name(name) = &s.intended else {
        panic!("{s:?}")
    };
    assert!(listed(&w.dir).contains(name), "{name:?}");
    let row: String = w
        .conn
        .query_row("SELECT filename FROM track_tags", [], |r| r.get(0))
        .unwrap();
    assert!(listed(&w.dir).contains(&row), "{row:?}");
}

#[test]
fn confirming_the_stored_match_records_it_and_writes_no_file() {
    let mut w = world();
    let group = w.editions[0].group_id.clone();
    musaic_db::mb_anchor::set_album_mb_anchor(
        &w.conn,
        &w.album,
        &group,
        Some(NIGHT_ORIGINAL),
        90,
        "2030-01-01T00:00:00Z",
    )
    .unwrap();
    let mut request = w.approve(None);
    request.confirm_match = true;
    request.release_id = String::new();
    request.editions = Vec::new();
    request.only = None;
    let none = BTreeSet::new();
    let lib = w.lib.to_string_lossy().into_owned();
    let plan = derive(
        &w.conn,
        &lib,
        &[PlanRequest {
            album_id: &w.album,
            release_id: "",
            others: Others {
                confirm_match: true,
                ..Others::default()
            },
            editions: &[],
            unticked: &none,
            only: None,
            kinds: &Kind::ALL,
            staged: None,
            held_revision: 1,
        }],
    )
    .unwrap()
    .remove(0);
    request.approval = plan.approval.expect("an approval");

    let stamp = |w: &World| -> Vec<(Vec<u8>, std::time::SystemTime)> {
        (0..8)
            .map(|i| {
                let m = std::fs::metadata(w.dir.join(file(i))).unwrap();
                (w.bytes(&file(i)), m.modified().unwrap())
            })
            .collect()
    };
    let before = stamp(&w);
    let record = w.save(&request);
    assert_eq!(record.state, SaveState::Confirmed, "{record:?}");
    assert_eq!(stamp(&w), before);
    let anchor = musaic_db::mb_anchor::get_album_mb_anchor(&w.conn, &w.album)
        .unwrap()
        .unwrap();
    assert_eq!(anchor.release_group_mbid, group);
    assert_eq!(anchor.release_mbid.as_deref(), Some(NIGHT_ORIGINAL));
    assert!(anchor.chosen);
    assert_eq!(release_of(&record), Some(NIGHT_ORIGINAL));
    let events = w.events.lock().unwrap();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::AlbumMbAnchorSet { .. }))
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::AlbumTagsChanged { .. }))
    );
}
