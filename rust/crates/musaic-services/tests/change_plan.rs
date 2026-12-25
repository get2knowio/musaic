//! The change plan (spec 013): what choosing an edition would change, what
//! depends on what, and that it is exactly what an apply then does.

mod common;
#[path = "common/editions.rs"]
mod fixture;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use common::{build_album, connect, flac_bytes, fresh_db};
use fixture::*;
use musaic_events::Bus;
use musaic_resolve::compare::{Art, Edition, EditionTrack};
use musaic_resolve::{AlbumResolution, FieldFact, TrackResolution};
use musaic_scan::{TrackOrder, flacmeta};
use musaic_services::OpError;
use musaic_services::apply::{ApplyEnv, ApplyEvent, ApplyRequest, NoCovers, apply_album_changes};
use musaic_services::change_plan::{
    Approval, Blocked, Certainty, Change, ChangeKind, ChangePlan, EffectKind, Group, Kind, Mark,
    Others, PlanRequest, Reason, Source, derive,
};
use musaic_services::editions::{LookupRequest, StagedArt, look_up};
use rusqlite::Connection;
use serde_json::{Value, json};

struct World {
    _tmp: tempfile::TempDir,
    conn: Connection,
    lib: PathBuf,
    editions: Vec<Edition>,
    ids: Vec<String>,
}

fn editions_of(artist: &str, title: &str) -> Vec<Edition> {
    let request = LookupRequest {
        artist: artist.into(),
        title: title.into(),
        ..LookupRequest::default()
    };
    look_up(&Stub::new(), &request).unwrap().editions
}

fn scan_into(conn: &mut Connection, lib: &Path, dir: &Path) -> String {
    let album = musaic_scan::scan_album(dir, TrackOrder::DiscTrack).unwrap();
    musaic_db::albums::upsert_album(conn, &lib.to_string_lossy(), "2030-01-01T00:00:00Z", &album)
        .unwrap();
    album.id
}

fn world_of(recipes: &[Value], editions: Vec<Edition>) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let lib = musaic_scan::py_resolve(tmp.path()).join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let mut conn = connect(&fresh_db(tmp.path()));
    let mut ids = Vec::new();
    for recipe in recipes {
        build_album(&lib, recipe);
        let dir = lib.join(recipe["dir"].as_str().unwrap());
        ids.push(scan_into(&mut conn, &lib, &dir));
    }
    World {
        _tmp: tmp,
        conn,
        lib,
        editions,
        ids,
    }
}

fn night_world() -> World {
    world_of(&[night_drive()], editions_of("The Invented", "Night Drive"))
}

fn tides_world() -> World {
    let w = world_of(&[tides()], editions_of("Harbour Lights Trio", "Tides"));
    write_tides_cover(&w.lib);
    w
}

#[derive(Default)]
struct Ask {
    unticked: BTreeSet<String>,
    kinds: Option<Vec<Kind>>,
    staged: Option<StagedArt>,
    revision: u64,
    /// Manual mode: nothing is selected but these.
    only: Option<BTreeSet<String>>,
}

impl World {
    fn dir(&self, name: &str) -> PathBuf {
        self.lib.join(name)
    }

    fn try_plan(&self, album: usize, release: &str, ask: &Ask) -> Result<ChangePlan, OpError> {
        let kinds = ask.kinds.clone().unwrap_or_else(|| Kind::ALL.to_vec());
        let request = PlanRequest {
            album_id: &self.ids[album],
            release_id: release,
            others: Default::default(),
            editions: &self.editions,
            unticked: &ask.unticked,
            only: ask.only.as_ref(),
            kinds: &kinds,
            staged: ask.staged.as_ref(),
            held_revision: ask.revision.max(1),
        };
        derive(&self.conn, &self.lib.to_string_lossy(), &[request]).map(|mut p| p.remove(0))
    }

    fn plan(&self, release: &str) -> ChangePlan {
        self.try_plan(0, release, &Ask::default()).unwrap()
    }

    fn plan_with(&self, release: &str, ask: Ask) -> ChangePlan {
        self.try_plan(0, release, &ask).unwrap()
    }

    fn rescan(&mut self, dir: &str) {
        let dir = self.dir(dir);
        scan_into(&mut self.conn, &self.lib.clone(), &dir);
    }
}

fn tag<'a>(p: &'a ChangePlan, file: Option<&str>, field: &str) -> &'a Change {
    p.changes
        .iter()
        .find(|c| {
            c.kind == ChangeKind::Tag
                && c.file.as_deref() == file
                && c.field.as_deref() == Some(field)
        })
        .unwrap_or_else(|| panic!("no {field} change for {file:?}: {:#?}", p.changes))
}

fn of_kind(p: &ChangePlan, kind: ChangeKind) -> Vec<&Change> {
    p.changes.iter().filter(|c| c.kind == kind).collect()
}

fn cover(p: &ChangePlan) -> &Change {
    of_kind(p, ChangeKind::Cover)[0]
}

fn excluded<'a>(p: &'a ChangePlan, reason: &Reason) -> Vec<&'a Change> {
    p.changes
        .iter()
        .filter(|c| c.reason.as_ref() == Some(reason))
        .collect()
}

fn effects(c: &Change, kind: EffectKind) -> Vec<(&str, Option<&str>)> {
    c.effects
        .iter()
        .filter(|e| e.what == kind)
        .map(|e| (e.before.as_str(), e.after.as_deref()))
        .collect()
}

fn night_file(i: usize) -> String {
    format!("{:02} - {}.flac", i + 1, NIGHT_TITLES[i])
}

// ---------- T021 ----------

#[test]
fn every_tag_with_each_files_own_old_value() {
    let w = night_world();
    let p = w.plan(NIGHT_REISSUE);
    assert_eq!(p.folder, NIGHT_DIR);

    let m = of_kind(&p, ChangeKind::Match);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].old, None);
    assert_eq!(m[0].new.as_deref(), Some(NIGHT_REISSUE));
    assert!(m[0].effects.is_empty(), "nothing on disk records it");

    let artist = tag(&p, None, "album_artist");
    assert_eq!(artist.old.as_deref(), Some("Invented"));
    assert_eq!(artist.new.as_deref(), Some("The Invented"));
    assert_eq!(artist.files.len(), 8);
    assert_eq!(artist.marks, [Mark::Overwrite]);
    assert_eq!(artist.source, Source::Edition);
    assert_eq!(effects(artist, EffectKind::Tags).len(), 8);

    // The work's first release year, not the reissue's 2011.
    let year = tag(&p, None, "year");
    assert_eq!(year.new.as_deref(), Some("2001"));
    let files: Vec<(String, Option<String>)> = year
        .files
        .iter()
        .map(|f| (f.file.clone(), f.old.clone()))
        .collect();
    assert_eq!(
        files,
        [
            (night_file(1), Some("1999".to_string())),
            (night_file(2), None),
        ]
    );
    assert_eq!(year.marks, [Mark::Overwrite]);

    // Added where nothing was: no overwrite.
    let sort = tag(&p, None, "album_artist_sort");
    assert_eq!(sort.new.as_deref(), Some("Invented, The"));
    assert!(sort.marks.is_empty());

    let title = tag(&p, Some(&night_file(1)), "title");
    assert_eq!(title.old.as_deref(), Some("Ring road"));
    assert_eq!(title.new.as_deref(), Some("Ring Road"));
    assert_eq!(title.group, Group::Verified);
    // Another edition held matches every file: this one is not the copy.
    assert_eq!(title.certainty, Certainty::Unknown);

    assert!(
        p.changes
            .iter()
            .all(|c| c.field.as_deref() != Some("genre"))
    );
    // The catalog's album title of the work is what the files have already.
    assert!(
        p.changes
            .iter()
            .all(|c| !(c.file.is_none() && c.field.as_deref() == Some("title")))
    );
    // Tracks not on disk are no changes.
    assert!(!format!("{:?}", p.changes).contains("Tail Lights"));
}

#[test]
fn white_space_differences_and_unknown_values_propose_nothing() {
    let mut w = night_world();
    for e in &mut w.editions {
        e.group_artist = Some("  Invented ".into());
        e.group_artist_sort = None;
        for t in &mut e.tracks {
            t.title = None;
        }
    }
    let p = w.plan(NIGHT_ORIGINAL);
    let fields: Vec<&str> = of_kind(&p, ChangeKind::Tag)
        .iter()
        .filter_map(|c| c.field.as_deref())
        .collect();
    assert_eq!(fields, ["year"]);
}

#[test]
fn an_extra_file_is_left_out_and_never_removed() {
    let mut recipe = night_drive();
    recipe["files"].as_array_mut().unwrap().push(json!({
        "name": "09 - Hidden.flac", "seconds": 12,
        "tags": [["title", "Hidden"], ["artist", "The Invented"],
                 ["albumartist", "Invented"], ["album", "Night Drive"],
                 ["tracknumber", "9"]],
    }));
    let w = world_of(&[recipe], editions_of("The Invented", "Night Drive"));
    let p = w.plan(NIGHT_ORIGINAL);
    let left = excluded(&p, &Reason::ExtraFileUntouched);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].file.as_deref(), Some("09 - Hidden.flac"));
    assert_eq!(left[0].group, Group::Excluded);
    assert!(!left[0].ticked && left[0].effects.is_empty());
    // The album's tags are written to every FLAC, this one too.
    assert!(
        tag(&p, None, "album_artist")
            .files
            .iter()
            .any(|f| f.file == "09 - Hidden.flac")
    );
}

// ---------- T022 ----------

/// Night Drive with `files` in place of the recipe's.
fn night_files(files: &[(&str, Option<&str>, &str, u64)]) -> Value {
    let files: Vec<Value> = files
        .iter()
        .map(|(name, number, title, seconds)| {
            let mut tags = vec![
                json!(["title", title]),
                json!(["artist", "The Invented"]),
                json!(["albumartist", "The Invented"]),
                json!(["albumartistsort", "Invented, The"]),
                json!(["album", "Night Drive"]),
                json!(["date", "2001"]),
            ];
            if let Some(n) = number {
                tags.push(json!(["tracknumber", n]));
            }
            json!({"name": name, "seconds": seconds, "tags": tags})
        })
        .collect();
    json!({"dir": NIGHT_DIR, "files": files})
}

fn files_world(files: &[(&str, Option<&str>, &str, u64)]) -> World {
    world_of(
        &[night_files(files)],
        editions_of("The Invented", "Night Drive"),
    )
}

#[test]
fn a_number_and_its_prefix_are_one_change() {
    let w = files_world(&[
        ("11 - Headlights.flac", None, "Headlights", 31),
        ("Ring Road.flac", None, "Ring Road", 42),
    ]);
    let p = w.plan(NIGHT_ORIGINAL);
    let one = tag(&p, Some("11 - Headlights.flac"), "tracknumber");
    assert_eq!((one.old.as_deref(), one.new.as_deref()), (None, Some("1")));
    assert_eq!(one.inseparable, Some("number_names_the_file"));
    assert_eq!(one.marks, [Mark::Rename]);
    assert_eq!(
        effects(one, EffectKind::Rename),
        [("11 - Headlights.flac", Some("01 - Headlights.flac"))]
    );
    let two = tag(&p, Some("Ring Road.flac"), "tracknumber");
    assert_eq!(two.inseparable, None);
    assert!(effects(two, EffectKind::Rename).is_empty());
}

#[test]
fn a_target_that_exists_is_a_collision_and_the_rest_stands() {
    let w = files_world(&[
        ("11 - Headlights.flac", None, "Headlights", 31),
        ("12 - Ring Road.flac", None, "Ring Road", 42),
    ]);
    // A folder in the way: not a FLAC, but the name is taken.
    std::fs::create_dir(w.dir(NIGHT_DIR).join("01 - Headlights.flac")).unwrap();
    let p = w.plan(NIGHT_ORIGINAL);
    let one = tag(&p, Some("11 - Headlights.flac"), "tracknumber");
    assert_eq!(one.group, Group::Conflict);
    assert_eq!(
        one.reason,
        Some(Reason::RenameCollision("01 - Headlights.flac".into()))
    );
    assert!(!one.ticked);
    let two = tag(&p, Some("12 - Ring Road.flac"), "tracknumber");
    assert_eq!(two.group, Group::Verified);
}

#[test]
fn a_swap_is_no_collision_until_one_side_is_unticked() {
    let w = files_world(&[
        ("01 - Take.flac", None, "Ring Road", 42),
        ("02 - Take.flac", None, "Headlights", 31),
    ]);
    let p = w.plan(NIGHT_ORIGINAL);
    let a = tag(&p, Some("01 - Take.flac"), "tracknumber");
    let b = tag(&p, Some("02 - Take.flac"), "tracknumber");
    assert_eq!((a.group, b.group), (Group::Verified, Group::Verified));
    let p = w.plan_with(
        NIGHT_ORIGINAL,
        Ask {
            unticked: [b.id.clone()].into(),
            ..Ask::default()
        },
    );
    let a = tag(&p, Some("01 - Take.flac"), "tracknumber");
    assert_eq!(a.group, Group::Conflict);
}

/// The volume's answer, not the spelling's: where one folder holds both names,
/// the taken name is the other file's own and it is moving away; elsewhere the
/// name is free. No collision on either.
#[test]
fn a_target_another_spelling_of_a_moving_file_is_no_collision() {
    let w = files_world(&[
        ("01 - Take.flac", None, "Ring Road", 42),
        ("02 - TAKE.flac", None, "Headlights", 31),
    ]);
    let p = w.plan(NIGHT_ORIGINAL);
    for name in ["01 - Take.flac", "02 - TAKE.flac"] {
        let c = tag(&p, Some(name), "tracknumber");
        assert_eq!((c.group, &c.reason), (Group::Verified, &None), "{name}");
    }
}

#[test]
fn every_value_an_overwrite_drops_is_shown() {
    let mut recipe = night_files(&[("01 - One.flac", Some("1"), "Mine", 31)]);
    recipe["files"][0]["tags"]
        .as_array_mut()
        .unwrap()
        .push(json!(["title", "Also mine"]));
    let mut w = world_of(&[recipe], Vec::new());
    w.editions = vec![manual(&[(1, 1, "One", 31)])];
    let p = w.plan("manual");
    let c = tag(&p, Some("01 - One.flac"), "title");
    assert_eq!(c.old.as_deref(), Some("Mine; Also mine"));
}

#[test]
fn a_stored_work_that_choosing_replaces_is_an_overwrite() {
    let store = |w: &World, group: &str| {
        musaic_db::mb_anchor::set_album_mb_anchor(
            &w.conn,
            &w.ids[0],
            group,
            None,
            100,
            "2030-01-01T00:00:00Z",
        )
        .unwrap();
    };
    let w = night_world();
    // The same work, without an edition: nothing stored is lost.
    store(&w, NIGHT_GROUP);
    let p = w.plan(NIGHT_ORIGINAL);
    let c = of_kind(&p, ChangeKind::Match)[0];
    assert_eq!((c.old.as_deref(), c.marks.as_slice()), (None, &[][..]));
    store(&w, TIDES_GROUP);
    let p = w.plan(NIGHT_ORIGINAL);
    let c = of_kind(&p, ChangeKind::Match)[0];
    assert_eq!(c.old.as_deref(), Some(TIDES_GROUP));
    assert_eq!(c.marks, [Mark::Overwrite]);
}

#[test]
fn nothing_of_a_declined_edition_stays() {
    let mut w = night_world();
    for e in &mut w.editions {
        e.group_artist = Some("Other Band".into());
        e.art = Art::Unknown { reason: None };
        // Title and length both off: a conflict.
        e.tracks[0].title = Some("Something Else".into());
        e.tracks[0].length_ms = Some(500_000);
    }
    let full = w.plan(NIGHT_ORIGINAL);
    assert!(!excluded(&full, &Reason::FolderRenameSeparate).is_empty());
    let conflicts: Vec<&Change> = full
        .changes
        .iter()
        .filter(|c| c.group == Group::Conflict)
        .collect();
    assert!(conflicts.iter().any(|c| c.kind == ChangeKind::Tag));
    assert!(conflicts.iter().any(|c| c.kind == ChangeKind::Cover));
    let p = w.plan_with(
        NIGHT_ORIGINAL,
        Ask {
            unticked: [match_id(&full)].into(),
            ..Ask::default()
        },
    );
    assert_eq!(
        p.changes.len(),
        1,
        "only the unticked match: {:?}",
        p.changes
    );
    for c in conflicts {
        assert!(p.removed.iter().any(|r| r.id == c.id), "{:?}", c.kind);
    }

    // A name built from one unticked value goes with that value.
    let artist = tag(&full, None, "album_artist").id.clone();
    let p = w.plan_with(
        NIGHT_ORIGINAL,
        Ask {
            unticked: [artist].into(),
            ..Ask::default()
        },
    );
    assert!(
        p.changes
            .iter()
            .all(|c| c.field.as_deref() != Some("folder"))
    );
}

fn manual(tracks: &[(i64, i64, &str, u64)]) -> Edition {
    Edition {
        release_id: "manual".into(),
        group_id: NIGHT_GROUP.into(),
        tracks: tracks
            .iter()
            .enumerate()
            .map(|(i, (disc, number, title, seconds))| EditionTrack {
                disc: *disc,
                number: *number,
                position: i as i64 + 1,
                title: Some(title.to_string()),
                length_ms: Some(*seconds as i64 * 1000),
                artist: None,
            })
            .collect(),
        tracklist_complete: true,
        ..Edition::default()
    }
}

#[test]
fn two_files_taking_one_name_collide() {
    let mut recipe = night_files(&[
        ("11 - Same.flac", None, "One", 31),
        ("12 - Same.flac", None, "Two", 42),
    ]);
    for (i, disc) in ["1", "2"].iter().enumerate() {
        recipe["files"][i]["tags"]
            .as_array_mut()
            .unwrap()
            .push(json!(["discnumber", disc]));
    }
    let mut w = world_of(&[recipe], Vec::new());
    w.editions = vec![manual(&[(1, 1, "One", 31), (2, 1, "Two", 42)])];
    let p = w.plan("manual");
    for name in ["11 - Same.flac", "12 - Same.flac"] {
        let c = tag(&p, Some(name), "tracknumber");
        assert_eq!(c.group, Group::Conflict, "{name}");
        assert!(matches!(c.reason, Some(Reason::RenameCollision(_))));
    }
}

#[test]
fn an_implied_folder_or_template_name_is_separate() {
    let mut w = night_world();
    for e in &mut w.editions {
        e.group_artist = Some("Other Band".into());
        e.tracks[1].title = Some("Ring Road Reprise".into());
    }
    let p = w.plan(NIGHT_ORIGINAL);
    let separate = excluded(&p, &Reason::FolderRenameSeparate);
    let folder = separate
        .iter()
        .find(|c| c.field.as_deref() == Some("folder"))
        .expect("the folder's row");
    assert_eq!(folder.old.as_deref(), Some(NIGHT_DIR));
    assert_eq!(
        folder.new.as_deref(),
        Some("Other Band - Night Drive [FLAC]")
    );
    let file = separate
        .iter()
        .find(|c| c.file.as_deref() == Some(night_file(1).as_str()))
        .expect("the file's row");
    assert_eq!(file.new.as_deref(), Some("02 - Ring Road Reprise.flac"));
    assert!(separate.iter().all(|c| c.effects.is_empty()));
}

// ---------- T023 ----------

#[test]
fn a_file_whose_title_and_length_both_disagree_is_a_conflict() {
    let mut recipe = night_drive();
    recipe["files"][3]["tags"][0] = json!(["title", "Something Else"]);
    recipe["files"][3]["seconds"] = json!(190);
    let w = world_of(&[recipe], editions_of("The Invented", "Night Drive"));
    let p = w.plan(NIGHT_ORIGINAL);
    let c = tag(&p, Some(&night_file(3)), "title");
    assert_eq!(c.group, Group::Conflict);
    assert_eq!(c.reason, Some(Reason::ValueDisagrees));
    assert!(!c.ticked);
    for c in &p.changes {
        assert_eq!(c.group == Group::Verified, c.reason.is_none(), "{c:?}");
        assert!(c.group == Group::Verified || !c.ticked, "{c:?}");
    }
}

#[test]
fn each_art_state_gives_its_row_and_leaves_the_others() {
    let mut w = night_world();
    let held = w.plan(NIGHT_ORIGINAL);
    let c = cover(&held);
    assert_eq!(c.group, Group::Verified);
    let new = c.cover.as_ref().unwrap().new.as_ref().unwrap();
    assert_eq!(new.reference, NIGHT_ORIGINAL);
    assert_eq!((new.width, new.height), (None, None));
    assert!(c.marks.is_empty(), "there is no art to replace");
    assert_eq!(effects(c, EffectKind::EmbedArt).len(), 8);
    assert_eq!(effects(c, EffectKind::WriteSidecar).len(), 1);
    let others = held.changes.len() - 1;

    for (art, reason, group) in [
        (Art::None, Reason::NoArtwork, Group::Excluded),
        (
            Art::Unknown {
                reason: Some("HTTP 503".into()),
            },
            Reason::ArtUnavailable("HTTP 503".into()),
            Group::Conflict,
        ),
        (
            Art::Unknown { reason: None },
            Reason::ArtUnavailable("not_asked".into()),
            Group::Conflict,
        ),
    ] {
        for e in &mut w.editions {
            e.art = art.clone();
        }
        let p = w.plan(NIGHT_ORIGINAL);
        let c = cover(&p);
        assert_eq!((c.group, c.reason.clone()), (group, Some(reason)));
        assert!(c.effects.is_empty());
        assert_eq!(p.changes.len() - 1, others);
    }
}

#[test]
fn replaced_art_is_marked_and_competing_sidecars_listed() {
    let w = tides_world();
    let dir = w.dir(TIDES_DIR);
    std::fs::write(dir.join("cover.png"), ART_BLUE).unwrap();
    std::fs::write(dir.join("folder.jpg"), ART_BLUE).unwrap();
    let p = w.plan(TIDES_EDITION);
    let c = cover(&p);
    assert_eq!(c.marks, [Mark::Replacement]);
    let state = c.cover.as_ref().unwrap();
    assert!(!state.embedded);
    assert_eq!(state.sidecars, ["cover.jpg", "cover.png"]);
    assert_eq!(effects(c, EffectKind::RemoveSidecar), [("cover.png", None)]);
    assert!(!format!("{c:?}").contains("folder.jpg"));
}

fn staged() -> StagedArt {
    StagedArt {
        token: "staged-1".into(),
        bytes: ART_BLUE.to_vec().into(),
        mime: "image/jpeg".into(),
        width: 8,
        height: 6,
    }
}

#[test]
fn a_staged_image_is_the_collectors_with_its_dimensions() {
    let w = night_world();
    let p = w.plan_with(
        NIGHT_ORIGINAL,
        Ask {
            staged: Some(staged()),
            ..Ask::default()
        },
    );
    let c = cover(&p);
    assert_eq!(c.source, Source::Collector);
    let new = c.cover.as_ref().unwrap().new.as_ref().unwrap();
    assert_eq!(new.reference, "staged-1");
    assert_eq!((new.width, new.height), (Some(8), Some(6)));
    assert!(c.requires.is_empty());
}

// ---------- T024 ----------

fn match_id(p: &ChangePlan) -> String {
    of_kind(p, ChangeKind::Match)[0].id.clone()
}

#[test]
fn unticking_the_match_takes_what_depends_on_it() {
    let w = tides_world();
    let full = w.plan(TIDES_EDITION);
    let m = match_id(&full);
    assert_eq!(cover(&full).requires, std::slice::from_ref(&m));
    let without = Ask {
        unticked: [m.clone(), "nothing".to_string()].into(),
        ..Ask::default()
    };
    let p = w.plan_with(TIDES_EDITION, without);
    assert!(of_kind(&p, ChangeKind::Cover).is_empty());
    let gone = p
        .removed
        .iter()
        .find(|r| r.kind == ChangeKind::Cover)
        .unwrap();
    assert_eq!(
        (gone.id.as_str(), gone.needed.as_str()),
        (cover(&full).id.as_str(), m.as_str())
    );
    assert!(!of_kind(&p, ChangeKind::Match)[0].ticked);

    let p = w.plan_with(
        TIDES_EDITION,
        Ask {
            unticked: [m].into(),
            staged: Some(staged()),
            ..Ask::default()
        },
    );
    assert!(cover(&p).ticked);
    assert!(p.removed.iter().all(|r| r.kind != ChangeKind::Cover));
}

#[test]
fn a_renumber_needs_the_match_too() {
    let w = files_world(&[("11 - Headlights.flac", None, "Headlights", 31)]);
    let full = w.plan(NIGHT_ORIGINAL);
    let p = w.plan_with(
        NIGHT_ORIGINAL,
        Ask {
            unticked: [match_id(&full)].into(),
            ..Ask::default()
        },
    );
    assert!(p.changes.iter().all(|c| c.kind != ChangeKind::Tag));
    assert!(
        p.removed
            .iter()
            .any(|r| r.field.as_deref() == Some("tracknumber"))
    );
}

#[test]
fn ids_are_stable_and_of_one_edition() {
    let w = night_world();
    let ids =
        |p: &ChangePlan| -> BTreeSet<String> { p.changes.iter().map(|c| c.id.clone()).collect() };
    let a = w.plan(NIGHT_ORIGINAL);
    assert_eq!(ids(&a), ids(&w.plan(NIGHT_ORIGINAL)));
    assert_eq!(ids(&a).len(), a.changes.len());
    assert!(ids(&a).is_disjoint(&ids(&w.plan(NIGHT_REISSUE))));
}

#[test]
fn kinds_limit_the_plan_and_never_grow_it() {
    let w = night_world();
    let p = w.plan_with(
        NIGHT_ORIGINAL,
        Ask {
            kinds: Some(vec![Kind::Cover]),
            ..Ask::default()
        },
    );
    assert_eq!(p.changes.len(), 1, "{:?}", p.changes);
    assert_eq!(
        p.changes[0].reason,
        Some(Reason::NotRequested("match".into()))
    );
    assert!(!p.changes[0].ticked);

    // A number that names the file needs both kinds.
    let w = files_world(&[("11 - Headlights.flac", None, "Headlights", 31)]);
    let p = w.plan_with(
        NIGHT_ORIGINAL,
        Ask {
            kinds: Some(vec![Kind::Match, Kind::Tags]),
            ..Ask::default()
        },
    );
    let c = tag(&p, Some("11 - Headlights.flac"), "tracknumber");
    assert_eq!(c.reason, Some(Reason::NotRequested("files".into())));
}

#[test]
fn two_albums_give_the_plans_each_gives_alone() {
    let mut editions = editions_of("The Invented", "Night Drive");
    editions.extend(editions_of("Harbour Lights Trio", "Tides"));
    let w = world_of(&[night_drive(), tides()], editions);
    let night = w.try_plan(0, NIGHT_ORIGINAL, &Ask::default()).unwrap();
    let sea = w.try_plan(1, TIDES_EDITION, &Ask::default()).unwrap();
    let none = BTreeSet::new();
    let request = |album: usize, release: &'static str| PlanRequest {
        album_id: &w.ids[album],
        release_id: release,
        others: Default::default(),
        editions: &w.editions,
        unticked: &none,
        only: None,
        kinds: &Kind::ALL,
        staged: None,
        held_revision: 1,
    };
    let both = derive(
        &w.conn,
        &w.lib.to_string_lossy(),
        &[request(0, NIGHT_ORIGINAL), request(1, TIDES_EDITION)],
    )
    .unwrap();
    assert_eq!(both, [night, sea]);
}

// ---------- T025 ----------

#[test]
fn derived_from_follows_the_state_read_and_nothing_else() {
    let mut w = night_world();
    let base = w.plan(NIGHT_ORIGINAL).derived_from;
    assert_eq!(w.plan(NIGHT_ORIGINAL).derived_from, base);
    let ticked = w.plan_with(
        NIGHT_ORIGINAL,
        Ask {
            unticked: [match_id(&w.plan(NIGHT_ORIGINAL))].into(),
            staged: Some(staged()),
            ..Ask::default()
        },
    );
    assert_eq!(ticked.derived_from, base);

    let mut last = base;
    let mut moved = |w: &World, what: &str, ask: Ask| {
        let now = w.plan_with(NIGHT_ORIGINAL, ask).derived_from;
        assert_ne!(now, last, "{what}");
        last = now;
    };
    let dir = w.dir(NIGHT_DIR);
    let first = dir.join(night_file(0));
    let bytes = std::fs::read(&first).unwrap();
    std::fs::write(&first, [bytes.clone(), vec![0]].concat()).unwrap();
    moved(&w, "bytes", Ask::default());
    let file = std::fs::File::options().write(true).open(&first).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000))
        .unwrap();
    drop(file);
    moved(&w, "time", Ask::default());
    std::fs::rename(&first, dir.join("01 - Renamed.flac")).unwrap();
    moved(&w, "name", Ask::default());
    std::fs::write(dir.join("notes.txt"), "x").unwrap();
    moved(&w, "an added file", Ask::default());
    std::fs::remove_file(dir.join("notes.txt")).unwrap();
    std::fs::remove_file(dir.join("01 - Renamed.flac")).unwrap();
    moved(&w, "a removed file", Ask::default());
    w.conn
        .execute(
            "UPDATE albums SET genre = 'Jazz' WHERE id = ?1",
            [&w.ids[0]],
        )
        .unwrap();
    moved(&w, "the row's tags", Ask::default());
    musaic_db::mb_anchor::set_album_mb_anchor(
        &w.conn,
        &w.ids[0],
        NIGHT_GROUP,
        Some(NIGHT_ORIGINAL),
        100,
        "2030-01-01T00:00:00Z",
    )
    .unwrap();
    moved(&w, "the stored match", Ask::default());
    moved(
        &w,
        "the held revision",
        Ask {
            revision: 2,
            ..Ask::default()
        },
    );
    musaic_db::settings::set_raw(
        &w.conn,
        "filename_template_single_artist",
        "{number}. {title}",
    )
    .unwrap();
    moved(&w, "the file name pattern", Ask::default());
    w.rescan(NIGHT_DIR);
}

#[test]
fn a_stored_match_that_is_the_edition_is_only_marked_as_the_choice() {
    let w = night_world();
    musaic_db::mb_anchor::set_album_mb_anchor(
        &w.conn,
        &w.ids[0],
        NIGHT_GROUP,
        Some(NIGHT_ORIGINAL),
        100,
        "2030-01-01T00:00:00Z",
    )
    .unwrap();
    let p = w.plan(NIGHT_ORIGINAL);
    let m = of_kind(&p, ChangeKind::Match);
    assert_eq!(m.len(), 1, "approving makes it the collector's");
    assert_eq!(m[0].old, m[0].new);
    assert!(m[0].marks.is_empty(), "{:?}", m[0].marks);
    let title = tag(&p, Some(&night_file(1)), "title");
    assert_eq!(title.source, Source::StoredMatch);
    assert!(title.requires.is_empty());
    assert_eq!(title.certainty, Certainty::Verified, "a complete copy");
    // Marked already: nothing about it is left to write.
    musaic_db::mb_anchor::set_chosen_mb_anchor(
        &w.conn,
        &w.ids[0],
        NIGHT_GROUP,
        NIGHT_ORIGINAL,
        "2030-01-01T00:00:00Z",
    )
    .unwrap();
    assert!(of_kind(&w.plan(NIGHT_ORIGINAL), ChangeKind::Match).is_empty());
}

#[test]
fn a_missing_album_has_the_exclusion_and_no_change() {
    let w = night_world();
    musaic_db::albums::mark_album_missing(&w.conn, &w.ids[0], "2030-01-02T00:00:00Z").unwrap();
    let p = w.plan(NIGHT_ORIGINAL);
    assert!(p.missing);
    assert_eq!(p.changes.len(), 1);
    assert_eq!(p.changes[0].reason, Some(Reason::AlbumMissing));
}

#[test]
fn a_folder_gone_without_a_scan_is_no_plan_of_removals() {
    let w = night_world();
    std::fs::remove_dir_all(w.dir(NIGHT_DIR)).unwrap();
    assert!(matches!(
        w.try_plan(0, NIGHT_ORIGINAL, &Ask::default()),
        Err(OpError::Conflict { .. })
    ));
}

#[test]
fn an_unheld_release_is_gone() {
    let w = night_world();
    assert!(matches!(
        w.try_plan(0, TIDES_EDITION, &Ask::default()),
        Err(OpError::Gone { .. })
    ));
}

// ---------- T026 ----------

type Tags = BTreeMap<String, Vec<(String, String)>>;
/// Tags by file, other files' bytes, and pictures by file.
type Folder = (
    Tags,
    BTreeMap<String, Vec<u8>>,
    BTreeMap<String, Vec<Vec<u8>>>,
);

/// Every file's name and tags, with how many pictures it holds; and every
/// other name in the folder with its bytes.
fn on_disk(dir: &Path) -> Folder {
    let mut tags = Tags::new();
    let mut other = BTreeMap::new();
    let mut art = BTreeMap::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.ends_with(".flac") {
            let m = flacmeta::read(&e.path()).unwrap();
            let mut t: Vec<(String, String)> = [
                "title",
                "artist",
                "albumartist",
                "albumartistsort",
                "album",
                "date",
                "tracknumber",
            ]
            .iter()
            .filter_map(|k| m.values(k).next().map(|v| (k.to_string(), v.to_string())))
            .collect();
            t.sort();
            tags.insert(name.clone(), t);
            let f = musaic_tags::FlacFile::open(&e.path()).unwrap();
            art.insert(name, f.pictures().iter().map(|p| p.data.clone()).collect());
        } else {
            other.insert(name, std::fs::read(e.path()).unwrap());
        }
    }
    (tags, other, art)
}

fn vorbis(field: &str) -> &str {
    match field {
        "album_artist" => "albumartist",
        "album_artist_sort" => "albumartistsort",
        "year" => "date",
        "title_of_album" => "album",
        other => other,
    }
}

fn apply_plan(w: &mut World, dir: &str, p: &ChangePlan, cover: Option<&StagedArt>) {
    let mut req = ApplyRequest {
        album_id: w.ids[0].clone(),
        album_path: w.dir(dir).to_string_lossy().into_owned(),
        cover_bytes: cover.map(|c| c.bytes.to_vec()),
        cover_mime: cover.map(|c| c.mime.clone()),
        ..ApplyRequest::default()
    };
    for c in p
        .changes
        .iter()
        .filter(|c| c.ticked && c.kind == ChangeKind::Tag)
    {
        let pair = (c.field.clone().unwrap(), c.new.clone());
        match &c.file {
            None => req.suggestions.push(pair),
            Some(f) => match req.track_suggestions.iter_mut().find(|(n, _)| n == f) {
                Some((_, s)) => s.push(pair),
                None => req.track_suggestions.push((f.clone(), vec![pair])),
            },
        }
    }
    let bus = Bus::new();
    let now = || "2030-01-02T00:00:00Z".to_string();
    let mut env = ApplyEnv {
        conn: &mut w.conn,
        bus: &bus,
        covers: &NoCovers,
        now: &now,
        track_order: TrackOrder::DiscTrack,
    };
    apply_album_changes(&mut env, &req, &mut |ev| {
        if let ApplyEvent::Error { detail } = ev {
            panic!("{detail}");
        }
        ControlFlow::Continue(())
    });
}

/// Apply the verified changes of a plan made with a staged image and compare
/// the whole folder with what the plan said.
fn truth(mut w: World, dir: &str, release: &str) {
    let image = staged();
    let p = w.plan_with(
        release,
        Ask {
            staged: Some(image.clone()),
            ..Ask::default()
        },
    );
    let (mut tags, mut other, _) = on_disk(&w.dir(dir));
    apply_plan(&mut w, dir, &p, Some(&image));
    let (after_tags, after_other, after_art) = on_disk(&w.dir(dir));

    let mut renames = Vec::new();
    let mut art_files = BTreeSet::new();
    for c in p.changes.iter().filter(|c| c.ticked) {
        let field = match (c.kind, c.file.is_none(), c.field.as_deref()) {
            (ChangeKind::Tag, true, Some("title")) => "title_of_album",
            (ChangeKind::Tag, _, Some(f)) => f,
            _ => "",
        };
        if c.kind == ChangeKind::Tag {
            let names: Vec<String> = match &c.file {
                Some(f) => vec![f.clone()],
                None => c.files.iter().map(|f| f.file.clone()).collect(),
            };
            for name in names {
                let t = tags.get_mut(&name).unwrap();
                let key = vorbis(field).to_string();
                t.retain(|(k, _)| k != &key);
                t.push((key, c.new.clone().unwrap()));
                t.sort();
            }
        }
        for e in &c.effects {
            match e.what {
                EffectKind::Rename => renames.push((e.before.clone(), e.after.clone().unwrap())),
                EffectKind::EmbedArt => {
                    art_files.insert(e.before.clone());
                }
                EffectKind::WriteSidecar => {
                    other.insert(e.before.clone(), after_other[&e.before].clone());
                }
                EffectKind::RemoveSidecar => {
                    other.remove(&e.before);
                }
                _ => {}
            }
        }
    }
    let moved: Vec<(String, Vec<(String, String)>)> = renames
        .iter()
        .map(|(from, to)| (to.clone(), tags.remove(from).unwrap()))
        .collect();
    tags.extend(moved);
    assert_eq!(after_tags, tags);
    assert_eq!(after_other, other);
    let with_art: BTreeSet<String> = after_art
        .iter()
        .filter(|(_, pics)| !pics.is_empty())
        .map(|(n, _)| {
            renames
                .iter()
                .find(|(_, to)| to == n)
                .map_or(n.clone(), |(from, _)| from.clone())
        })
        .collect();
    assert_eq!(with_art, art_files);
}

#[test]
fn the_plan_is_what_an_apply_does() {
    truth(night_world(), NIGHT_DIR, NIGHT_REISSUE);
    let w = tides_world();
    std::fs::write(w.dir(TIDES_DIR).join("cover.png"), ART_BLUE).unwrap();
    truth(w, TIDES_DIR, TIDES_EDITION);
    truth(
        files_world(&[
            ("11 - Headlights.flac", None, "Headlights", 31),
            ("01 - Take.flac", None, "Ring Road", 42),
            ("02 - Take.flac", None, "Sodium Lamps", 53),
        ]),
        NIGHT_DIR,
        NIGHT_ORIGINAL,
    );
    let _ = flac_bytes;
}

// Spec 014: in Manual nothing is selected until it is named.
#[test]
fn manual_ticks_only_what_is_named_and_lists_everything() {
    let w = night_world();
    let assisted = w.plan(NIGHT_REISSUE);
    let none = w.plan_with(
        NIGHT_REISSUE,
        Ask {
            only: Some(BTreeSet::new()),
            ..Ask::default()
        },
    );
    assert!(
        none.changes.iter().all(|c| !c.ticked),
        "{:#?}",
        none.changes
    );
    assert!(none.removed.is_empty());
    let ids = |p: &ChangePlan| {
        p.changes
            .iter()
            .map(|c| c.id.clone())
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(ids(&none), ids(&assisted));

    let artist = tag(&assisted, None, "album_artist").id.clone();
    let named = |only: BTreeSet<String>| {
        w.plan_with(
            NIGHT_REISSUE,
            Ask {
                only: Some(only),
                ..Ask::default()
            },
        )
    };
    // Without the change it needs, a named change is not selected.
    let alone = named([artist.clone()].into());
    assert!(!tag(&alone, None, "album_artist").ticked);
    let both = named([artist.clone(), match_id(&assisted)].into());
    assert!(tag(&both, None, "album_artist").ticked);
    assert_eq!(
        both.changes.iter().filter(|c| c.ticked).count(),
        2,
        "{:#?}",
        both.changes
    );
}

// ---------- spec 014: the approval a preview is bound by (T029) ----------

impl World {
    fn approval(&self, ask: &Ask) -> Approval {
        self.try_plan(0, NIGHT_ORIGINAL, ask)
            .unwrap()
            .approval
            .expect("an approval")
    }
}

/// Only the title of the second track ("Ring road") is selected.
fn one_track(w: &World) -> Ask {
    let p = w.plan(NIGHT_ORIGINAL);
    let keep = tag(&p, Some(&night_file(1)), "title").id.clone();
    let needed = of_kind(&p, ChangeKind::Match)[0].id.clone();
    Ask {
        only: Some(BTreeSet::from([keep, needed])),
        ..Ask::default()
    }
}

/// Put another file at `path`: same name, size and time, other bytes.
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
    assert_eq!(std::fs::metadata(path).unwrap().len(), meta.len());
}

#[test]
fn the_five_digests_are_stable_and_hex() {
    let w = night_world();
    let a = w.approval(&Ask::default());
    let b = w.approval(&Ask::default());
    assert_eq!(a, b);
    for d in [a.library, a.files, a.settings, a.evidence, a.selection] {
        assert_eq!(d.len(), 64, "{d}");
        assert!(d.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')), "{d}");
    }
}

#[test]
fn each_input_changes_its_own_part_only() {
    let w = night_world();
    let ask = one_track(&w);
    let before = w.approval(&ask);
    let differing = |w: &World, ask: &Ask| before.differing(&w.approval(ask));

    musaic_db::settings::set_raw(
        &w.conn,
        "filename_template_single_artist",
        "{number}. {title}",
    )
    .unwrap();
    assert_eq!(differing(&w, &ask), ["settings"]);
    w.conn
        .execute(
            "DELETE FROM settings WHERE key = 'filename_template_single_artist'",
            [],
        )
        .unwrap();

    let held = Ask {
        only: ask.only.clone(),
        revision: 2,
        ..Ask::default()
    };
    assert_eq!(differing(&w, &held), ["evidence"]);

    let path = w.dir(NIGHT_DIR).join(night_file(1));
    replace_keeping_size_and_time(&path);
    assert_eq!(differing(&w, &ask), ["files"]);
}

#[test]
fn another_library_changes_the_library_part_only() {
    let w = night_world();
    let before = w.approval(&Ask::default());
    musaic_db::delegated_work::rotate_epoch(&w.conn, None, 100).unwrap();
    assert_eq!(before.differing(&w.approval(&Ask::default())), ["library"]);
}

#[test]
fn a_cover_beside_the_music_is_part_of_the_files() {
    let w = night_world();
    let ask = one_track(&w);
    let before = w.approval(&ask);
    std::fs::write(w.dir(NIGHT_DIR).join("cover.jpg"), ART_GREEN).unwrap();
    assert_eq!(before.differing(&w.approval(&ask)), ["files"]);
}

#[test]
fn unticking_changes_the_selection_and_an_unticked_file_is_not_bound() {
    let w = night_world();
    let ask = one_track(&w);
    let all = w.approval(&Ask::default());
    let one = w.approval(&ask);
    assert_eq!(all.differing(&one), ["files", "selection"]);
    // The first track is not written, so it may change under the approval.
    replace_keeping_size_and_time(&w.dir(NIGHT_DIR).join(night_file(0)));
    assert_eq!(one, w.approval(&ask));
    assert_eq!(all.differing(&w.approval(&Ask::default())), ["files"]);
}

#[test]
fn a_supplied_cover_is_part_of_the_selection() {
    let w = night_world();
    let staged = |bytes: &[u8]| Ask {
        staged: Some(StagedArt {
            token: "one".into(),
            bytes: bytes.into(),
            mime: "image/jpeg".into(),
            width: 8,
            height: 8,
        }),
        ..Ask::default()
    };
    let a = w.approval(&staged(ART_BLUE));
    assert_eq!(a.differing(&w.approval(&staged(ART_GREEN))), ["selection"]);
}

#[test]
fn a_plan_says_why_it_cannot_be_approved_and_what_it_affects() {
    let w = night_world();
    let p = w.plan(NIGHT_ORIGINAL);
    assert_eq!(p.blocked, None);
    let e = p.effects;
    assert_eq!((e.catalog, e.tags, e.names, e.beside), (1, 8, 0, 1));
    let none = w.plan_with(
        NIGHT_ORIGINAL,
        Ask {
            only: Some(BTreeSet::new()),
            ..Ask::default()
        },
    );
    assert_eq!(none.blocked, Some(Blocked::NothingSelected));
    assert_eq!(none.approval, None);
    musaic_db::albums::mark_album_missing(&w.conn, &w.ids[0], "2030-01-02T00:00:00Z").unwrap();
    let p = w.plan(NIGHT_ORIGINAL);
    assert_eq!(p.blocked, Some(Blocked::AlbumMissing));
    assert_eq!(p.approval, None);
}

// ---------- T075: the other sources (spec 014) ----------

fn fact(v: &str, confidence: f64) -> Option<FieldFact> {
    Some(FieldFact::new(v, "musicbrainz", confidence))
}

fn stored_for(w: &World) -> AlbumResolution {
    let mut r = AlbumResolution::new(&w.ids[0]);
    r.canonical_album_artist = fact("The Invented", 0.95);
    r.canonical_year = fact("2001", 0.95);
    r.canonical_genre = fact("Electronic", 0.55);
    r.tracks = vec![TrackResolution {
        filename: night_file(1),
        recording_mbid: None,
        fingerprint_score: None,
        fingerprinted: false,
        canonical_title: fact("Ring Road", 0.95),
        canonical_artist: fact("The Invented", 0.95),
        canonical_tracknumber: fact("2", 0.95),
        canonical_duration_s: None,
    }];
    r
}

fn from_others(
    w: &World,
    release: &str,
    others: Others<'_>,
    ticked: Option<&BTreeSet<String>>,
    staged: Option<&StagedArt>,
) -> ChangePlan {
    let none = BTreeSet::new();
    let request = PlanRequest {
        album_id: &w.ids[0],
        release_id: release,
        others,
        editions: &w.editions,
        unticked: &none,
        only: ticked,
        kinds: &Kind::ALL,
        staged,
        held_revision: 1,
    };
    derive(&w.conn, &w.lib.to_string_lossy(), &[request])
        .unwrap()
        .remove(0)
}

#[test]
fn the_stored_match_gives_old_and_new_and_genre_starts_unticked() {
    let w = night_world();
    let stored = stored_for(&w);
    let others = Others {
        confirm_match: false,
        stored: Some(&stored),
        ..Others::default()
    };
    let p = from_others(&w, "", others, None, None);
    assert!(of_kind(&p, ChangeKind::Match).is_empty(), "stored already");
    assert!(of_kind(&p, ChangeKind::Cover).is_empty());

    let artist = tag(&p, None, "album_artist");
    assert_eq!(artist.old.as_deref(), Some("Invented"));
    assert_eq!(artist.new.as_deref(), Some("The Invented"));
    assert_eq!(artist.files.len(), 8);
    assert_eq!(artist.source, Source::StoredMatch);
    let title = tag(&p, Some(&night_file(1)), "title");
    assert_eq!(title.old.as_deref(), Some("Ring road"));
    assert_eq!(title.new.as_deref(), Some("Ring Road"));
    let genre = tag(&p, None, "genre");
    assert!(!genre.ticked && title.ticked && artist.ticked);
    assert!(p.approval.is_some());

    // Ticked by naming it, with everything else that is wanted.
    let wanted: BTreeSet<String> = p.changes.iter().map(|c| c.id.clone()).collect();
    let all = from_others(&w, "", others, Some(&wanted), None);
    assert!(tag(&all, None, "genre").ticked);
    // In Manual nothing is ticked, genre included.
    let manual = from_others(&w, "", others, Some(&BTreeSet::new()), None);
    assert!(manual.changes.iter().all(|c| !c.ticked));
}

#[test]
fn a_source_has_its_own_ids_and_edition_ids_are_unchanged() {
    let w = night_world();
    let stored = stored_for(&w);
    let edition = w.plan(NIGHT_REISSUE);
    let others = Others {
        confirm_match: false,
        stored: Some(&stored),
        ..Others::default()
    };
    let alone = from_others(&w, "", others, None, None);
    let id = |p: &ChangePlan| tag(p, None, "album_artist").id.clone();
    assert_ne!(id(&edition), id(&alone));

    // One value from two sources is one change, under the edition's id.
    let both = from_others(&w, NIGHT_REISSUE, others, None, None);
    assert_eq!(id(&both), id(&edition));
    assert_eq!(
        of_kind(&both, ChangeKind::Tag)
            .iter()
            .filter(|c| c.field.as_deref() == Some("album_artist"))
            .count(),
        1
    );
}

#[test]
fn two_values_for_one_field_are_a_conflict() {
    let w = night_world();
    let mut stored = stored_for(&w);
    stored.canonical_album_artist = fact("Invented, The", 0.95);
    let others = Others {
        confirm_match: false,
        stored: Some(&stored),
        ..Others::default()
    };
    let p = from_others(&w, NIGHT_REISSUE, others, None, None);
    let artist = tag(&p, None, "album_artist");
    assert_eq!(artist.group, Group::Conflict);
    assert_eq!(artist.reason, Some(Reason::SourcesDisagree));
    assert!(!artist.ticked && artist.effects.is_empty());
}

#[test]
fn a_supplied_cover_needs_no_edition() {
    let w = night_world();
    let staged = StagedArt {
        token: "staged-1".into(),
        bytes: fixture::ART_BLUE.to_vec().into(),
        mime: "image/jpeg".into(),
        width: 4,
        height: 4,
    };
    let others = Others {
        confirm_match: false,
        supplied_cover: true,
        ..Others::default()
    };
    let p = from_others(&w, "", others, None, Some(&staged));
    assert_eq!(p.changes.len(), 1, "{:#?}", p.changes);
    let c = cover(&p);
    assert_eq!(c.source, Source::Collector);
    assert_eq!(p.effects.tags, 8);
    assert!(c.requires.is_empty());
    assert!(p.approval.is_some());
}

#[test]
fn file_names_are_the_templates_without_the_folder() {
    let w = night_world();
    let others = Others {
        confirm_match: false,
        file_names: true,
        ..Others::default()
    };
    let p = from_others(&w, "", others, None, None);
    let derived = musaic_fsops::plan::derive_plan(&w.conn, &w.ids[0])
        .unwrap()
        .unwrap();
    let expected: Vec<(String, String)> = derived
        .renames
        .iter()
        .map(|r| (r.filename.clone(), r.expected.clone()))
        .collect();
    assert!(!expected.is_empty());
    let shown: Vec<(String, String)> = p
        .changes
        .iter()
        .map(|c| (c.old.clone().unwrap(), c.new.clone().unwrap()))
        .collect();
    assert_eq!(shown, expected);
    assert!(
        p.changes
            .iter()
            .all(|c| c.kind == ChangeKind::File && c.source == Source::Files && c.ticked)
    );
    assert_eq!(p.effects.names, expected.len());
}

fn set_match(w: &World, release: &str, chosen: bool) {
    musaic_db::mb_anchor::set_album_mb_anchor(
        &w.conn,
        &w.ids[0],
        "stored-group",
        Some(release),
        90,
        "2030-01-01T00:00:00Z",
    )
    .unwrap();
    w.conn
        .execute(
            "UPDATE albums SET mb_anchor_chosen = ?1 WHERE id = ?2",
            rusqlite::params![chosen, w.ids[0]],
        )
        .unwrap();
}

fn confirm(w: &World) -> ChangePlan {
    let none = BTreeSet::new();
    let request = PlanRequest {
        album_id: &w.ids[0],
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
        held_revision: 0,
    };
    derive(&w.conn, &w.lib.to_string_lossy(), &[request])
        .unwrap()
        .remove(0)
}

#[test]
fn confirming_the_stored_match_is_one_row_and_writes_no_file() {
    let w = night_world();
    set_match(&w, NIGHT_ORIGINAL, false);
    let p = confirm(&w);
    let [row] = p.changes.as_slice() else {
        panic!("one row: {:?}", p.changes)
    };
    assert_eq!(row.kind, ChangeKind::Match);
    assert!(row.ticked);
    assert_eq!(row.old.as_deref(), Some(NIGHT_ORIGINAL));
    assert_eq!(row.new.as_deref(), Some(NIGHT_ORIGINAL));
    assert!(row.effects.is_empty() && row.requires.is_empty());
    assert_eq!(p.release_id, NIGHT_ORIGINAL);
    assert!(p.approval.is_some());
    assert!(
        p.touched
            .iter()
            .all(|f| f.to_lowercase().starts_with("cover.")),
        "{:?}",
        p.touched
    );

    set_match(&w, NIGHT_ORIGINAL, true);
    let p = confirm(&w);
    assert!(p.changes.is_empty());
    assert!(p.approval.is_none());
}

#[test]
fn a_cover_of_the_stored_release_brings_no_tag_or_name_row() {
    let w = night_world();
    set_match(&w, NIGHT_ORIGINAL, false);
    let p = w.plan_with(
        NIGHT_ORIGINAL,
        Ask {
            kinds: Some(vec![Kind::Match, Kind::Cover]),
            ..Ask::default()
        },
    );
    let kinds: Vec<ChangeKind> = p.changes.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ChangeKind::Match, ChangeKind::Cover]);
}
