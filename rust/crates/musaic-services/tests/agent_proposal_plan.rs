//! Characterization of `agent_proposal::plan` (spec 013, N15), written before
//! its read-only gathering moved: approvals are bound to its digest and
//! assistants read its diff and messages, so none of them may change.

mod common;
#[path = "common/editions.rs"]
mod fixture;

use std::path::PathBuf;

use common::{build_album, connect, fresh_db};
use fixture::{NIGHT_DIR, night_drive};
use musaic_commands::tools::fix::{Effect, ProposedPatch, TagChange};
use musaic_commands::{PermissionKind, ToolError};
use musaic_events::Bus;
use musaic_scan::TrackOrder;
use musaic_services::agent_proposal::{ProposalPlan, plan, proposal_digest};
use musaic_services::apply::{ApplyEnv, NoCovers};
use rusqlite::Connection;
use serde_json::{Value, json};

struct World {
    _tmp: tempfile::TempDir,
    conn: Connection,
    dir: PathBuf,
    id: String,
}

fn world_of(recipe: Value) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let lib = musaic_scan::py_resolve(tmp.path()).join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    build_album(&lib, &recipe);
    let dir = lib.join(recipe["dir"].as_str().unwrap());
    let mut conn = connect(&fresh_db(tmp.path()));
    let album = musaic_scan::scan_album(&dir, TrackOrder::DiscTrack).unwrap();
    musaic_db::albums::upsert_album(
        &mut conn,
        &lib.to_string_lossy(),
        "2030-01-01T00:00:00Z",
        &album,
    )
    .unwrap();
    World {
        id: album.id.clone(),
        _tmp: tmp,
        conn,
        dir,
    }
}

fn world() -> World {
    world_of(night_drive())
}

impl World {
    fn plan(&mut self, patch: Value) -> Result<ProposalPlan, ToolError> {
        let patch: ProposedPatch = serde_json::from_value(patch).unwrap();
        let row = musaic_services::albums::get_album_by_id(&self.conn, &self.id)
            .unwrap()
            .unwrap();
        let bus = Bus::new();
        let now = || "2030-01-02T00:00:00Z".to_string();
        let mut env = ApplyEnv {
            conn: &mut self.conn,
            bus: &bus,
            covers: &NoCovers,
            now: &now,
            track_order: TrackOrder::DiscTrack,
        };
        plan(&mut env, &row, "rev-1", &patch)
    }

    fn bytes(&self) -> Vec<(String, Vec<u8>)> {
        let mut out: Vec<(String, Vec<u8>)> = std::fs::read_dir(&self.dir)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (
                    e.file_name().to_string_lossy().into_owned(),
                    std::fs::read(e.path()).unwrap(),
                )
            })
            .collect();
        out.sort();
        out
    }
}

fn change(scope: &str, field: &str, before: Option<&str>, after: &str) -> TagChange {
    TagChange {
        scope: scope.into(),
        field: field.into(),
        before: before.map(str::to_string),
        after: Some(after.into()),
    }
}

#[test]
fn the_digest_is_pinned() {
    assert_eq!(
        proposal_digest("{}", "album", "rev-1"),
        "67c73ccdcedf55af24d1b3b3b793f6440c7a8cf4f5c7ea97276d90a45137dab6"
    );
}

#[test]
fn diff_order_the_first_files_before_effects_and_digest() {
    let mut w = world();
    let before = w.bytes();
    let p = w
        .plan(json!({"tags": {
            "album": {"year": "2011", "title": "Night Drives"},
            "tracks": {"02 - Ring Road.flac": {"title": "Ring Road"}},
        }}))
        .unwrap();
    assert_eq!(
        p.diff.tags,
        [
            change("album", "title", Some("Night Drive"), "Night Drives"),
            change("album", "year", Some("2001"), "2011"),
            change(
                "02 - Ring Road.flac",
                "title",
                Some("Ring road"),
                "Ring Road"
            ),
        ]
    );
    assert_eq!(p.effects, [Effect::WritesTags]);
    assert!(p.diff.files.is_empty() && p.diff.folder.is_none() && p.diff.cover.is_none());
    assert_eq!(p.digest, proposal_digest(&p.patch_text, &w.id, "rev-1"));
    assert_eq!(w.bytes(), before, "nothing is written");
}

#[test]
fn a_number_change_renames_the_file_and_needs_that_permission() {
    let mut w = world();
    let p = w
        .plan(json!({"tags": {"tracks": {"01 - Headlights.flac": {"tracknumber": "9"}}}}))
        .unwrap();
    assert_eq!(p.diff.files.len(), 1);
    assert_eq!(p.diff.files[0].from, "01 - Headlights.flac");
    assert_eq!(p.diff.files[0].to, "09 - Headlights.flac");
    assert_eq!(p.effects, [Effect::WritesTags, Effect::RenamesFiles]);
    assert!(p.kinds.contains(&PermissionKind::FilesRename));
}

#[test]
fn the_messages() {
    let mut w = world();
    let message = |r: Result<ProposalPlan, ToolError>| r.unwrap_err().message;
    assert_eq!(
        message(w.plan(json!({"rename": true, "tags": {"tracks": {
            "02 - Ring Road.flac": {"tracknumber": "1", "title": "Headlights"},
        }}}))),
        "two files would get the same name under the templates"
    );
    assert_eq!(
        message(w.plan(json!({"tags": {"album": {"title": "Night Drive"}}}))),
        "the change would not alter any tag"
    );
    assert_eq!(
        message(w.plan(json!({"cover": {"source": "resolution"}}))),
        "the album has no cover candidate from a stored resolution"
    );
    assert_eq!(
        message(w.plan(json!({"cover": {"source": "url", "url": "http://images.example.org/a"}}))),
        "must be an https URL"
    );
    assert!(
        message(w.plan(json!({"cover": {"source": "url", "url": "https://127.0.0.1/a"}})))
            .starts_with("the URL cannot be used: ")
    );
    std::fs::write(w.dir.join("03 - Sodium Lamps.flac"), "not a FLAC").unwrap();
    assert_eq!(
        message(w.plan(json!({"tags": {"album": {"year": "2011"}}}))),
        "the album's files could not be checked; nothing was written"
    );
    for (name, _) in w.bytes() {
        std::fs::remove_file(w.dir.join(name)).unwrap();
    }
    assert_eq!(
        message(w.plan(json!({"rename": true}))),
        "the album's folder has no files"
    );
}

#[test]
fn the_rename_diff_with_and_without_a_folder_title() {
    // The folder names its album: its title stays the folder's, whatever the
    // new tag says.
    let mut w = world();
    let p = w
        .plan(json!({"rename": true, "tags": {"album": {"title": "Night Drives"}}}))
        .unwrap();
    let folder = p.diff.folder.clone().map(|f| (f.from, f.to));
    let titled: Vec<String> = p.diff.files.iter().map(|f| f.to.clone()).collect();
    assert_eq!(
        folder,
        Some((
            NIGHT_DIR.to_string(),
            "Invented - Night Drive [FLAC]".to_string()
        ))
    );
    assert_eq!(titled, ["02 - Ring road.flac"]);

    // No album part in the folder's name: the new title is the folder's.
    let mut recipe = night_drive();
    recipe["dir"] = json!("nightdrive");
    let mut w = world_of(recipe);
    let p = w
        .plan(json!({"rename": true, "tags": {"album": {"title": "Night Drives"}}}))
        .unwrap();
    let folder = p.diff.folder.clone().expect("a folder rename");
    assert_eq!(folder.from, "nightdrive");
    assert!(folder.to.contains("Night Drives"), "{}", folder.to);
    assert!(p.effects.contains(&Effect::RenamesFolder));
}
