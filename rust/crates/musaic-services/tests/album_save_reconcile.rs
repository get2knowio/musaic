//! A save that stopped (spec 014, T053, T054): every change gets an outcome
//! from what the files hold, nothing is written to audio, tags or pictures,
//! and no track goes missing.

mod common;
#[path = "common/editions.rs"]
mod fixture;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use common::{build_album, connect, fresh_db, recording_bus};
use fixture::*;
use musaic_events::Bus;
use musaic_net::{CoverArtClient, CoverError, CoverImage};
use musaic_scan::TrackOrder;
use musaic_services::OpError;
use musaic_services::album_save::{ApproveRequest, Begun, FullCovers, SaveEnv, StopAt, begin, run};
use musaic_services::album_save_reconcile::reconcile;
use musaic_services::album_save_record::{
    Outcome, Reason, SaveRecord, SaveState, SaveStore, StepGroup,
};
use musaic_services::change_plan::{Kind, PlanRequest, derive};
use musaic_services::editions::{LookupRequest, look_up};
use musaic_services::error::Details;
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
    bus: Arc<Bus>,
    album: String,
    request: ApproveRequest,
}

/// Night Drive, with the third and fourth tracks misnamed and unnumbered when
/// `renames`, and everything the original edition proposes approved.
fn world(renames: bool) -> World {
    let misnamed: &[(usize, &str)] = &[(2, "11 - Sodium.flac"), (3, "12 - Over.flac")];
    world_named(if renames { misnamed } else { &[] }, true, None)
}

fn world_named(
    misnamed: &[(usize, &str)],
    unnumbered: bool,
    numbers_swapped: Option<(usize, usize)>,
) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let base = musaic_scan::py_resolve(tmp.path());
    let lib = base.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let mut conn = connect(&fresh_db(tmp.path()));
    let mut recipe = night_drive();
    for (i, name) in misnamed {
        recipe["files"][*i]["name"] = json!(name);
        if unnumbered {
            recipe["files"][*i]["tags"]
                .as_array_mut()
                .unwrap()
                .retain(|t: &Value| t[0] != "tracknumber");
        }
    }
    if let Some((x, y)) = numbers_swapped {
        for (i, n) in [(x, y), (y, x)] {
            for t in recipe["files"][i]["tags"].as_array_mut().unwrap() {
                if t[0] == "tracknumber" {
                    t[1] = json!((n + 1).to_string());
                }
            }
        }
    }
    build_album(&lib, &recipe);
    let dir = lib.join(NIGHT_DIR);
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
    let none = BTreeSet::new();
    let approval = derive(
        &conn,
        &lib.to_string_lossy(),
        &[PlanRequest {
            album_id: &album.id,
            release_id: NIGHT_ORIGINAL,
            others: Default::default(),
            editions: &editions,
            unticked: &none,
            only: None,
            kinds: &Kind::ALL,
            staged: None,
            held_revision: 1,
        }],
    )
    .unwrap()
    .remove(0)
    .approval
    .unwrap();
    let request = ApproveRequest {
        album_id: album.id.clone(),
        request_key: "request-0001".into(),
        release_id: NIGHT_ORIGINAL.into(),
        stored: None,
        supplied_cover: false,
        file_names: false,
        confirm_match: false,
        editions,
        held_revision: 1,
        unticked: none,
        only: None,
        kinds: Kind::ALL.to_vec(),
        staged: None,
        asked: Vec::new(),
        approval,
        mode: "assisted".into(),
        save: None,
        batch_id: None,
    };
    let records = base.join("album-saves");
    let (bus, _) = recording_bus();
    World {
        conn,
        lib,
        dir,
        store: SaveStore::open(&records),
        records,
        stub,
        bus,
        album: album.id,
        request,
        _tmp: tmp,
    }
}

/// What a file holds: its audio's digest, its tags and its pictures.
type Track = (Vec<u8>, Vec<(String, String)>, Vec<Vec<u8>>);

impl World {
    fn env<R>(&mut self, stop_at: Option<StopAt>, f: impl FnOnce(&mut SaveEnv<'_>) -> R) -> R {
        let lib = self.lib.to_string_lossy().into_owned();
        let covers = Covers(self.stub.clone());
        let now = || "2030-02-01T00:00:00Z".to_string();
        let scan = || false;
        let mut env = SaveEnv {
            conn: &mut self.conn,
            bus: &self.bus,
            library_dir: Some(&lib),
            now: &now,
            track_order: TrackOrder::DiscTrack,
            store: &self.store,
            covers: &covers,
            scan_running: &scan,
            stop_at,
            before_write: None,
        };
        f(&mut env)
    }

    /// Save, stopping at `at` as a process that died there would, then open
    /// the records as the next start does.
    fn stopped(&mut self, at: StopAt) -> String {
        let request = self.request.clone();
        let id = self.env(Some(at), |env| match begin(env, &request).unwrap() {
            Begun::New(p) => run(env, p, &mut None).save_id,
            Begun::Existing(_) => panic!("a new key"),
        });
        self.store = SaveStore::open(&self.records);
        id
    }

    fn reconcile(&mut self, id: &str) -> Result<SaveRecord, OpError> {
        self.env(None, |env| reconcile(env, id))
    }

    /// The approval of what a preview shows now.
    fn reapprove(&mut self) {
        let r = &self.request;
        let plan = derive(
            &self.conn,
            &self.lib.to_string_lossy(),
            &[PlanRequest {
                album_id: &r.album_id,
                release_id: &r.release_id,
                others: Default::default(),
                editions: &r.editions,
                unticked: &r.unticked,
                only: None,
                kinds: &Kind::ALL,
                staged: None,
                held_revision: 1,
            }],
        )
        .unwrap()
        .remove(0);
        self.request.approval = plan.approval.unwrap();
    }

    /// Every FLAC by name.
    fn tracks(&self) -> BTreeMap<String, Track> {
        std::fs::read_dir(&self.dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".flac") || n.ends_with(".tmp"))
            .map(|n| {
                let audio = musaic_tags::FlacFile::open(&self.dir.join(&n)).unwrap();
                let bytes = std::fs::read(self.dir.join(&n)).unwrap();
                let tags = audio
                    .tags()
                    .map(|t| {
                        t.comments
                            .iter()
                            .map(|(k, v)| (k.to_string(), v.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                let pictures = audio.pictures().iter().map(|p| p.data.clone()).collect();
                let tail = bytes[bytes.len().saturating_sub(64)..].to_vec();
                (n, (tail, tags, pictures))
            })
            .collect()
    }

    /// The tracks regardless of name, sorted: what reconciling must not change.
    fn contents(&self) -> Vec<Track> {
        let mut all: Vec<Track> = self.tracks().into_values().collect();
        all.sort();
        all
    }
}

const STOPS: [StopAt; 9] = [
    StopAt::BeforeFirstWrite,
    StopAt::AfterWriteBeforeRecord,
    StopAt::AfterFirstFile,
    StopAt::AfterCoverFile,
    StopAt::InFirstPass(1),
    StopAt::BetweenPasses,
    StopAt::InSecondPass(1),
    StopAt::BeforeMatch,
    StopAt::BeforeRefresh,
];

// ---------- T053: stops ----------

#[test]
fn every_stop_is_accounted_for_and_no_track_goes_missing() {
    for at in STOPS {
        let mut w = world(true);
        let id = w.stopped(at);
        let stopped = w.store.get(&id).unwrap();
        assert_eq!(stopped.state, SaveState::Unfinished, "{at:?}");
        let before = w.contents();
        let beside = std::fs::read(w.dir.join("cover.jpg")).ok();
        assert_eq!(before.len(), 8, "{at:?}");

        let done = w.reconcile(&id).unwrap();
        assert!(
            done.steps.iter().all(|s| s.outcome.is_some()),
            "{at:?}: {:#?}",
            done.steps
        );
        assert!(!done.state.open(), "{at:?}");
        assert!(done.finished_at.is_some(), "{at:?}");
        assert_eq!(w.contents(), before, "{at:?}: nothing is written");
        assert_eq!(
            std::fs::read(w.dir.join("cover.jpg")).ok(),
            beside,
            "{at:?}"
        );
        // Every track under the name it had or the one it was to get.
        let names = w.tracks();
        assert_eq!(names.len(), 8, "{at:?}: {:?}", names.keys());
        assert!(
            names.keys().all(|n| n.ends_with(".flac")),
            "{at:?}: {:?}",
            names.keys()
        );
        // What the record says holds.
        for s in &done.steps {
            if s.outcome == Some(Outcome::Confirmed) && s.group == StepGroup::Names {
                let to = s.new.clone().unwrap();
                assert!(names.contains_key(&to), "{at:?}: {to}");
            }
            if s.outcome == Some(Outcome::Failed) {
                assert_eq!(s.reason, Some(Reason::Interrupted), "{at:?}: {s:?}");
            }
            assert_ne!(s.outcome, Some(Outcome::Unverified), "{at:?}: {s:?}");
        }
        let expected = match at {
            StopAt::BeforeFirstWrite => SaveState::Failed,
            StopAt::BeforeRefresh => SaveState::Confirmed,
            _ => SaveState::PartlySaved,
        };
        assert_eq!(done.state, expected, "{at:?}: {:#?}", done.steps);
        // The catalog row follows the files.
        let row = musaic_db::renames::rename_plan_row(&w.conn, &w.album)
            .unwrap()
            .unwrap();
        if at == StopAt::BeforeRefresh {
            assert_eq!(row.album_artist.as_deref(), Some("The Invented"));
        }
    }
}

/// Two files under each other's names, each with the collector's own tag.
#[test]
fn a_tracks_own_tags_follow_its_file_through_a_swap() {
    for at in [
        None,
        Some(StopAt::InFirstPass(1)),
        Some(StopAt::BetweenPasses),
        Some(StopAt::InSecondPass(1)),
    ] {
        // Under each other's names, which differ only in the number.
        let (a, b) = ("03 - Same.flac", "04 - Same.flac");
        let mut w = world_named(&[(2, b), (3, a)], true, None);
        for (name, tag) in [(b, "third"), (a, "fourth")] {
            w.conn
                .execute(
                    "INSERT INTO track_tags (album_id, filename, tag, created_at) \
                     VALUES (?1, ?2, ?3, '2030-01-01T00:00:00Z')",
                    [w.album.as_str(), name, tag],
                )
                .unwrap();
        }
        w.reapprove();
        match at {
            Some(at) => {
                let id = w.stopped(at);
                w.reconcile(&id).unwrap();
            }
            None => {
                let request = w.request.clone();
                w.env(None, |env| match begin(env, &request).unwrap() {
                    Begun::New(p) => run(env, p, &mut None),
                    Begun::Existing(_) => panic!("a new key"),
                });
            }
        }
        if at.is_none() {
            let done = w.store.list(None).0.remove(0);
            let names = done
                .steps
                .iter()
                .filter(|s| s.group == StepGroup::Names && s.outcome == Some(Outcome::Confirmed))
                .count();
            assert_eq!(names, 2, "{:#?}", done.steps);
        }
        // Each tag is on the file that holds the audio it was put on.
        let titles = w.tracks();
        let mut tags = w
            .conn
            .prepare("SELECT tag, filename FROM track_tags WHERE album_id = ?1")
            .unwrap();
        let rows: Vec<(String, String)> = tags
            .query_map([&w.album], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(rows.len(), 2, "{at:?}: {rows:?}");
        for (tag, name) in rows {
            let title = if tag == "third" {
                NIGHT_TITLES[2]
            } else {
                NIGHT_TITLES[3]
            };
            let held = titles[&name]
                .1
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("title"))
                .unwrap()
                .1
                .clone();
            assert_eq!(
                held.to_lowercase(),
                title.to_lowercase(),
                "{at:?}: {tag} on {name}"
            );
        }
    }
}

// ---------- T054: what reconciling leaves alone ----------

fn file(i: usize) -> String {
    format!("{:02} - {}.flac", i + 1, NIGHT_TITLES[i])
}

#[test]
fn a_value_that_is_neither_is_unverified_and_left() {
    let mut w = world(false);
    let id = w.stopped(StopAt::AfterFirstFile);
    let path = w.dir.join(file(1));
    let mut audio = musaic_tags::FlacFile::open(&path).unwrap();
    audio.tags_mut().set("albumartist", "Somebody Else");
    audio.save().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let done = w.reconcile(&id).unwrap();
    let step = done
        .steps
        .iter()
        .find(|s| {
            s.file.as_deref() == Some(file(1).as_str())
                && s.field.as_deref() == Some("album_artist")
        })
        .unwrap();
    assert_eq!(step.outcome, Some(Outcome::Unverified), "{step:?}");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(done.state, SaveState::PartlySaved);
}

#[test]
fn a_folder_that_cannot_be_read_leaves_the_save_unfinished() {
    let mut w = world(false);
    let id = w.stopped(StopAt::AfterFirstFile);
    let away = w.dir.with_file_name("away");
    std::fs::rename(&w.dir, &away).unwrap();
    let record = w.reconcile(&id).unwrap();
    assert_eq!(record.state, SaveState::Unfinished);
    assert!(
        record
            .steps
            .iter()
            .all(|s| s.outcome != Some(Outcome::Unverified))
    );
    std::fs::rename(&away, &w.dir).unwrap();
    assert!(!w.reconcile(&id).unwrap().state.open());
}

#[test]
fn a_caught_rename_is_reversed_when_the_target_is_taken() {
    let mut w = world(true);
    let id = w.stopped(StopAt::BetweenPasses);
    let pairs = w.store.get(&id).unwrap().rename.unwrap().pairs;
    assert_eq!(pairs.len(), 2);
    std::fs::write(w.dir.join(&pairs[0].to), "another file").unwrap();
    // Not a name the record holds.
    let stranger = w.dir.join(".stranger.flac.renaming.tmp");
    std::fs::write(&stranger, "not ours").unwrap();
    let done = w.reconcile(&id).unwrap();
    assert!(w.dir.join(&pairs[0].from).exists(), "reversed");
    assert!(w.dir.join(&pairs[1].to).exists(), "completed");
    assert_eq!(std::fs::read(&stranger).unwrap(), b"not ours");
    assert_eq!(
        std::fs::read(w.dir.join(&pairs[0].to)).unwrap(),
        b"another file"
    );
    let renamed: Vec<_> = done
        .steps
        .iter()
        .filter(|s| s.group == StepGroup::Names)
        .collect();
    let of = |from: &str| {
        renamed
            .iter()
            .find(|s| s.file.as_deref() == Some(from))
            .unwrap()
            .outcome
    };
    assert_eq!(of(&pairs[0].from), Some(Outcome::Failed));
    assert_eq!(of(&pairs[1].from), Some(Outcome::Confirmed));
}

#[test]
fn reconciling_twice_changes_nothing_more() {
    let mut w = world(true);
    let id = w.stopped(StopAt::InSecondPass(1));
    let first = w.reconcile(&id).unwrap();
    let files = w.tracks();
    assert_eq!(w.reconcile(&id).unwrap(), first);
    assert_eq!(w.tracks(), files);
}

#[test]
fn another_librarys_save_is_left_alone() {
    let mut w = world(true);
    let id = w.stopped(StopAt::BetweenPasses);
    let files = w.tracks();
    let other = w.lib.with_file_name("other");
    std::fs::create_dir_all(&other).unwrap();
    let lib = std::mem::replace(&mut w.lib, other);
    assert!(matches!(
        w.reconcile(&id),
        Err(OpError::Conflict {
            details: Some(Details::OtherLibrary),
            ..
        })
    ));
    assert_eq!(w.tracks(), files);
    w.lib = lib;
    assert!(!w.reconcile(&id).unwrap().state.open());
}

// ---------- renames caught in between ----------

/// A move is a link and then an unlink. A stop between them leaves one track
/// under two names; accounting for it leaves one.
#[test]
fn a_stop_between_the_link_and_the_unlink_leaves_one_name() {
    // On the way to the temporary name, and on the way from it.
    for to_final in [false, true] {
        let mut w = world(true);
        let id = w.stopped(StopAt::BetweenPasses);
        let pairs = w.store.get(&id).unwrap().rename.unwrap().pairs;
        let other = if to_final {
            &pairs[0].to
        } else {
            &pairs[0].from
        };
        std::fs::hard_link(w.dir.join(&pairs[0].temp), w.dir.join(other)).unwrap();
        let done = w.reconcile(&id).unwrap();
        let names = w.tracks();
        assert_eq!(names.len(), 8, "{to_final}: {:?}", names.keys());
        assert!(names.contains_key(other), "{to_final}: {:?}", names.keys());
        let step = done
            .steps
            .iter()
            .find(|s| s.group == StepGroup::Names && s.file.as_ref() == Some(&pairs[0].from))
            .unwrap();
        let expected = if to_final {
            Outcome::Confirmed
        } else {
            Outcome::Failed
        };
        assert_eq!(step.outcome, Some(expected), "{to_final}");
    }
}

/// Neither name of a caught track is free: it gets a visible one, which the
/// record and its rows name.
#[test]
fn a_caught_track_that_can_have_neither_name_gets_a_visible_one() {
    let mut w = world(true);
    let id = w.stopped(StopAt::BetweenPasses);
    let pairs = w.store.get(&id).unwrap().rename.unwrap().pairs;
    std::fs::write(w.dir.join(&pairs[0].to), "one").unwrap();
    std::fs::write(w.dir.join(&pairs[0].from), "two").unwrap();
    let done = w.reconcile(&id).unwrap();
    let spare = "11 - Sodium (recovered).flac";
    assert!(w.dir.join(spare).exists());
    assert!(!w.dir.join(&pairs[0].temp).exists());
    assert_eq!(done.state, SaveState::PartlySaved);
    assert!(
        done.warnings.iter().any(|l| l.contains(spare)),
        "{:?}",
        done.warnings
    );
    let step = done
        .steps
        .iter()
        .find(|s| s.group == StepGroup::Names && s.file.as_ref() == Some(&pairs[0].from))
        .unwrap();
    assert_eq!(
        (step.outcome, step.reason),
        (Some(Outcome::Unverified), Some(Reason::NameTaken))
    );
}

/// The record tells the moved file from another one that has its name.
#[test]
fn a_track_put_back_beside_a_stranger_is_not_taken_for_renamed() {
    let mut w = world(true);
    let id = w.stopped(StopAt::BetweenPasses);
    let pairs = w.store.get(&id).unwrap().rename.unwrap().pairs;
    // Put back by a stop's own work, which was not recorded, while another
    // file has the new name.
    std::fs::rename(w.dir.join(&pairs[0].temp), w.dir.join(&pairs[0].from)).unwrap();
    std::fs::copy(w.dir.join(file(0)), w.dir.join(&pairs[0].to)).unwrap();
    let done = w.reconcile(&id).unwrap();
    let step = done
        .steps
        .iter()
        .find(|s| s.group == StepGroup::Names && s.file.as_ref() == Some(&pairs[0].from))
        .unwrap();
    assert_eq!(step.outcome, Some(Outcome::Failed));
}

/// The folder cannot be read again after the save: only a scan says Missing.
#[test]
fn a_save_never_marks_its_album_missing() {
    let mut w = world(false);
    let id = w.stopped(StopAt::BeforeRefresh);
    for e in std::fs::read_dir(&w.dir).unwrap().flatten() {
        if e.path().extension().is_some_and(|e| e == "flac") {
            std::fs::remove_file(e.path()).unwrap();
        }
    }
    w.reconcile(&id).unwrap();
    let since = musaic_db::albums::missing_since(&w.conn, &w.album).unwrap();
    assert_eq!(since.filter(|s| !s.is_empty()), None);
}
