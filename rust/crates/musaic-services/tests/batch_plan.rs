//! Eligibility, folders and totals of a batch (spec 016, T004-T006).

mod common;
#[path = "common/batch.rs"]
mod fixture;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use common::{connect, fresh_db};
use fixture::*;
use musaic_scan::TrackOrder;
use musaic_services::batch_plan::{
    BatchKind, BatchPlan, LeftOut, Member, PlanInput, change_id, plan, totals,
};
use musaic_services::editions::{HeldEditions, LookupRequest, look_up};
use rusqlite::{Connection, params};

struct World {
    _tmp: tempfile::TempDir,
    conn: Connection,
    lib: PathBuf,
    held: HeldEditions,
    stub: Stub,
    open_saves: BTreeSet<String>,
    conversions: BTreeSet<String>,
}

fn id(lib: &Path, title: &str) -> String {
    musaic_core::album_id(&album_dir(lib, title).to_string_lossy())
}

fn scan_into(conn: &mut Connection, lib: &Path, dir: &Path) {
    let album = musaic_scan::scan_album(dir, TrackOrder::DiscTrack).unwrap();
    musaic_db::albums::upsert_album(conn, &lib.to_string_lossy(), "2030-01-01T00:00:00Z", &album)
        .unwrap();
}

fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let base = musaic_scan::py_resolve(tmp.path());
    let lib = base.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let mut conn = connect(&fresh_db(tmp.path()));
    build_library(&lib);
    for (title, _) in ALBUMS {
        scan_into(&mut conn, &lib, &album_dir(&lib, title));
    }
    store_matches(&conn, &lib);
    let world = World {
        _tmp: tmp,
        conn,
        lib,
        held: HeldEditions::new(),
        stub: stub(),
        open_saves: BTreeSet::new(),
        conversions: BTreeSet::new(),
    };
    for title in [NIGHT, SUNDAY, TIDES] {
        world.look_up(title);
    }
    world
}

impl World {
    fn id(&self, title: &str) -> String {
        id(&self.lib, title)
    }

    fn dir(&self, title: &str) -> PathBuf {
        album_dir(&self.lib, title)
    }

    fn look_up(&self, title: &str) {
        let found = look_up(
            &self.stub,
            &LookupRequest {
                artist: artist(title).into(),
                title: title.into(),
                stored_group: Some(group_id(title)),
                ..LookupRequest::default()
            },
        )
        .unwrap();
        let generation = self.held.generation();
        self.held
            .store(&self.id(title), found, "2030-01-01T00:00:00Z", generation);
    }

    fn plan_of(&self, ids: Option<&[String]>) -> BatchPlan {
        plan(&PlanInput {
            conn: &self.conn,
            library_dir: &self.lib.to_string_lossy(),
            ids,
            skipped: &BTreeSet::new(),
            held: &self.held,
            open_saves: &self.open_saves,
            conversions: &self.conversions,
        })
        .unwrap()
    }

    fn plan(&self) -> BatchPlan {
        self.plan_of(None)
    }

    fn set(&self, sql: &str, title: &str) {
        let n = self
            .conn
            .execute(
                &format!("UPDATE albums SET {sql} WHERE id = ?1"),
                params![self.id(title)],
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    /// The member for `title`, if it is one.
    fn member<'a>(&self, plan: &'a BatchPlan, title: &str) -> Option<&'a Member> {
        let id = self.id(title);
        plan.members.iter().find(|m| m.album_id == id)
    }

    fn changes(&self, title: &str) -> Vec<BatchKind> {
        let plan = self.plan();
        self.member(&plan, title)
            .map(|m| m.changes.clone())
            .unwrap_or_default()
    }

    fn reason(&self, plan: &BatchPlan, title: &str) -> Option<LeftOut> {
        let id = self.id(title);
        plan.left_out
            .iter()
            .find(|l| l.album_id == id)
            .map(|l| l.reason)
    }
}

use BatchKind::{Cover, Match};

fn numbers(p: &BatchPlan, excluded: &[String]) -> (usize, usize, usize, usize) {
    let t = totals("batch", &p.members, &excluded.iter().cloned().collect());
    (t.albums, t.changes, t.music_files, t.cover_files)
}

#[test]
fn the_acceptance_albums_give_five_changes_on_four() {
    let w = world();
    let sent = w.stub.sent().len();
    let p = w.plan();
    let members: BTreeSet<&str> = p.members.iter().map(|m| m.title.as_str()).collect();
    assert_eq!(members, BTreeSet::from([SUNDAY, TIDES, BURN, HORIZON]));
    assert_eq!(w.changes(TIDES), [Match, Cover]);
    assert_eq!(w.changes(SUNDAY), [Cover]);
    assert_eq!(w.changes(BURN), [Match]);
    assert_eq!(w.changes(HORIZON), [Match]);
    // By artist: Ada Vale, Copper Field, Harbour Lights Trio, Lantern Row.
    let order: Vec<&str> = p.members.iter().map(|m| m.title.as_str()).collect();
    assert_eq!(order, [SUNDAY, BURN, TIDES, HORIZON]);
    assert_eq!(numbers(&p, &[]), (4, 5, 16, 2));

    let sunday = w.id(SUNDAY);
    let without = |kinds: &[(&str, BatchKind)]| -> Vec<String> {
        kinds.iter().map(|(t, k)| change_id(&w.id(t), *k)).collect()
    };
    assert_eq!(
        numbers(&p, &[change_id(&sunday, Cover)]),
        (3, 4, 8, 1),
        "without Sunday"
    );
    assert_eq!(numbers(&p, &without(&[(TIDES, Cover)])), (4, 4, 8, 1));
    assert_eq!(numbers(&p, &without(&[(TIDES, Match)])), (4, 4, 16, 2));
    let all: Vec<String> = p
        .members
        .iter()
        .flat_map(|m| m.changes.iter().map(|k| change_id(&m.album_id, *k)))
        .collect();
    assert_eq!(numbers(&p, &all), (0, 0, 0, 0));
    assert_eq!(w.stub.sent().len(), sent, "nothing was asked of anyone");

    // The digest binds what is included, not only the numbers.
    let digest = |excluded: &[String]| {
        totals("batch", &p.members, &excluded.iter().cloned().collect()).digest
    };
    let burn = without(&[(BURN, Match)]);
    let horizon = without(&[(HORIZON, Match)]);
    assert_eq!(numbers(&p, &burn), numbers(&p, &horizon));
    assert_ne!(digest(&burn), digest(&horizon));
    assert_ne!(
        digest(&[]),
        totals("other", &p.members, &BTreeSet::new()).digest
    );
}

#[test]
fn a_weak_unknown_or_settled_match_is_not_offered() {
    for sql in [
        "mb_match_score = 87",
        "mb_match_score = NULL",
        "mb_release_mbid = NULL",
        "mb_anchor_chosen = 1",
    ] {
        let w = world();
        w.set(sql, HORIZON);
        assert!(w.changes(HORIZON).is_empty(), "{sql}");
    }
    // A blocked group is no match.
    let w = world();
    musaic_db::mb_anchor::add_blocked_mb_release_group(
        &w.conn,
        &w.id(HORIZON),
        &group_id(HORIZON),
        "2030-01-01T00:00:00Z",
    )
    .unwrap();
    assert!(w.changes(HORIZON).is_empty());
}

#[test]
fn what_is_looked_up_counts_and_what_is_not_is_said() {
    let w = world();
    let p = w.plan();
    // Night Drive's two releases cannot be told apart, and it has artwork.
    assert!(w.member(&p, NIGHT).is_none());
    assert!(!w.member(&p, HORIZON).unwrap().editions_compared);
    assert!(w.member(&p, TIDES).unwrap().editions_compared);
    assert!(w.member(&p, SUNDAY).unwrap().cover.is_some());
}

#[test]
fn art_there_already_or_not_held_is_no_cover_change() {
    // A picture in a track other than the one the scanner reads.
    let w = world();
    add_picture(&w.dir(TIDES).join(file_name(TIDES, 5)), ART_BLUE);
    assert_eq!(w.changes(TIDES), [Match]);
    // A cover file beside the music, whatever its spelling.
    for name in ["cover.jpg", "folder.jpg", "Cover.PNG"] {
        let w = world();
        std::fs::write(w.dir(TIDES).join(name), ART_BLUE).unwrap();
        assert_eq!(w.changes(TIDES), [Match], "{name}");
    }
    // Never looked up.
    let w = world();
    w.held.remove(&w.id(TIDES));
    assert_eq!(w.changes(TIDES), [Match]);
    // A match that is neither eligible nor chosen takes the cover with it.
    let w = world();
    w.set("mb_match_score = 40", TIDES);
    assert!(w.changes(TIDES).is_empty());
    let w = world();
    w.set("mb_anchor_chosen = 0, mb_match_score = 40", SUNDAY);
    assert!(w.changes(SUNDAY).is_empty());
}

#[test]
fn an_album_in_the_middle_of_something_is_left_out_with_why() {
    type Arrange = fn(&mut World);
    let cases: [(LeftOut, Arrange); 4] = [
        (LeftOut::Missing, |w| {
            w.set("missing_since = '2030-01-01T00:00:00Z'", HORIZON)
        }),
        (LeftOut::UnfinishedSave, |w| {
            let id = w.id(HORIZON);
            w.open_saves.insert(id);
        }),
        (LeftOut::ConversionUnfinished, |w| {
            let id = w.id(HORIZON);
            w.conversions.insert(id);
        }),
        (LeftOut::ProposalWaiting, |w| {
            request(w, HORIZON, "awaiting_review")
        }),
    ];
    for (reason, arrange) in cases {
        let mut w = world();
        arrange(&mut w);
        let p = w.plan();
        assert!(w.member(&p, HORIZON).is_none(), "{reason:?}");
        assert_eq!(w.reason(&p, HORIZON), Some(reason));
    }
    // A request that only waits to be taken leaves the album eligible.
    let w = world();
    request(&w, HORIZON, "queued");
    assert_eq!(w.changes(HORIZON), [Match]);
}

fn request(w: &World, title: &str, state: &str) {
    let epoch = musaic_db::delegated_work::epoch(&w.conn).unwrap();
    w.conn
        .execute_batch("PRAGMA foreign_keys = OFF; PRAGMA ignore_check_constraints = ON;")
        .unwrap();
    let columns: Vec<(String, bool, String)> = w
        .conn
        .prepare("PRAGMA table_info(delegated_work)")
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(1)?,
                r.get::<_, bool>(3)?,
                r.get::<_, String>(2)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut names = Vec::new();
    let mut values = Vec::new();
    for (name, required, kind) in columns {
        let value = match name.as_str() {
            "id" | "group_id" => "w1".to_string(),
            "album_id" => w.id(title),
            "kind" => "metadata.research".to_string(),
            "state" => state.to_string(),
            "library_epoch" => epoch.clone(),
            _ if !required => continue,
            _ if kind.contains("INT") => "0".to_string(),
            _ => "x".to_string(),
        };
        names.push(name);
        values.push(value);
    }
    let marks = vec!["?"; values.len()].join(",");
    w.conn
        .execute(
            &format!(
                "INSERT INTO delegated_work ({}) VALUES ({marks})",
                names.join(",")
            ),
            rusqlite::params_from_iter(values),
        )
        .unwrap();
}

#[test]
fn asked_for_albums_are_members_or_said_why_not() {
    let w = world();
    let ids = [
        w.id(WEST),
        w.id(HORIZON),
        "0000000000000000".to_string(),
        w.id(NIGHT),
    ];
    let p = w.plan_of(Some(&ids));
    assert_eq!(p.members.len(), 1);
    assert_eq!(p.members[0].title, HORIZON);
    assert_eq!(w.reason(&p, WEST), Some(LeftOut::NothingEligible));
    assert_eq!(w.reason(&p, NIGHT), Some(LeftOut::NothingEligible));
    assert_eq!(p.left_out.len(), 2, "an unknown id is nothing");
    // Of the whole library only what had something to approve is said.
    assert!(w.plan().left_out.is_empty());
}

/// A second row for `title`'s match at `dir`.
fn row_at(w: &mut World, id: &str, dir: &Path) {
    w.conn
        .execute(
            "INSERT INTO albums (id, library_path, path, dir_name, title, artist, track_count, \
             mb_release_group_mbid, mb_release_mbid, mb_match_score) \
             VALUES (?1, ?2, ?3, ?1, ?1, 'Twin', 8, ?4, ?5, 90)",
            params![
                id,
                w.lib.to_string_lossy(),
                dir.to_string_lossy(),
                group_id(HORIZON),
                release_id(HORIZON)
            ],
        )
        .unwrap();
}

fn shared(w: &World, p: &BatchPlan) -> Vec<String> {
    let _ = w;
    let mut ids: Vec<String> = p
        .left_out
        .iter()
        .filter(|l| l.reason == LeftOut::SharedFolder)
        .map(|l| l.title.clone())
        .collect();
    ids.sort();
    ids
}

#[test]
fn folders_that_are_one_or_lie_one_inside_the_other_are_left_out() {
    // Inside another.
    let mut w = world();
    let inner = w.dir(HORIZON).join("inner");
    std::fs::create_dir(&inner).unwrap();
    row_at(&mut w, "inside", &inner);
    let p = w.plan();
    assert_eq!(shared(&w, &p), [HORIZON, "inside"]);
    assert!(w.member(&p, HORIZON).is_none());

    // Names that share a beginning are only siblings.
    let mut w = world();
    let sibling = w.lib.join(format!("{} II", dir_name(HORIZON)));
    std::fs::create_dir(&sibling).unwrap();
    row_at(&mut w, "sibling", &sibling);
    let p = w.plan();
    assert!(shared(&w, &p).is_empty());
    assert!(w.member(&p, HORIZON).is_some());

    // The same folder under another spelling, where the volume folds case.
    let mut w = world();
    let upper = w.lib.join(dir_name(HORIZON).to_uppercase());
    if same_file::is_same_file(&upper, w.dir(HORIZON)).unwrap_or(false) {
        row_at(&mut w, "spelled", &upper);
        assert_eq!(shared(&w, &w.plan()), [HORIZON, "spelled"]);
    }
}

#[cfg(unix)]
#[test]
fn a_folder_reached_through_a_link_is_the_same_folder() {
    let mut w = world();
    let link = w.lib.join("linked");
    std::os::unix::fs::symlink(w.dir(HORIZON), &link).unwrap();
    row_at(&mut w, "linked", &link);
    let p = w.plan();
    assert_eq!(shared(&w, &p), [HORIZON, "linked"]);
    assert!(w.member(&p, HORIZON).is_none());
    assert!(w.member(&p, BURN).is_some());
}
