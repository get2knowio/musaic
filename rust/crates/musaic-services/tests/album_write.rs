//! The write list of an approved preview (spec 014, T030): the selected
//! changes as ordered steps, and nothing else.

mod common;
#[path = "common/editions.rs"]
mod fixture;

use std::collections::{BTreeMap, BTreeSet};

use common::{build_album, connect, fresh_db};
use fixture::*;
use musaic_scan::TrackOrder;
use musaic_services::album_write::{Op, Refused, StepGroup, WriteList, write_list};
use musaic_services::change_plan::{ChangeKind, ChangePlan, Kind, PlanRequest, derive};
use musaic_services::editions::{LookupRequest, look_up};
use serde_json::{Value, json};

/// The plan of the original Night Drive over `recipe`, with `only` selected.
fn plan(recipe: &Value, only: Option<&[(Option<&str>, &str)]>) -> ChangePlan {
    let tmp = tempfile::tempdir().unwrap();
    let lib = musaic_scan::py_resolve(tmp.path()).join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let mut conn = connect(&fresh_db(tmp.path()));
    build_album(&lib, recipe);
    let album = musaic_scan::scan_album(
        &lib.join(recipe["dir"].as_str().unwrap()),
        TrackOrder::DiscTrack,
    )
    .unwrap();
    musaic_db::albums::upsert_album(
        &mut conn,
        &lib.to_string_lossy(),
        "2030-01-01T00:00:00Z",
        &album,
    )
    .unwrap();
    let editions = look_up(
        &Stub::new(),
        &LookupRequest {
            artist: "The Invented".into(),
            title: "Night Drive".into(),
            ..LookupRequest::default()
        },
    )
    .unwrap()
    .editions;
    let none = BTreeSet::new();
    let derive_with = |only: Option<&BTreeSet<String>>| {
        derive(
            &conn,
            &lib.to_string_lossy(),
            &[PlanRequest {
                album_id: &album.id,
                release_id: NIGHT_ORIGINAL,
                others: Default::default(),
                editions: &editions,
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
    let Some(only) = only else {
        return full;
    };
    let ids = full
        .changes
        .iter()
        .filter(|c| {
            c.kind == ChangeKind::Match
                || only.iter().any(|(file, field)| {
                    c.file.as_deref() == *file && c.field.as_deref() == Some(*field)
                })
        })
        .map(|c| c.id.clone())
        .collect();
    derive_with(Some(&ids))
}

fn file(i: usize) -> String {
    format!("{:02} - {}.flac", i + 1, NIGHT_TITLES[i])
}

/// (file, field) -> value of every tag step.
fn tags(list: &WriteList) -> BTreeMap<(String, String), String> {
    list.steps
        .iter()
        .filter_map(|s| match &s.op {
            Op::Tag { field, value, .. } => {
                Some(((s.file.clone().unwrap(), field.clone()), value.clone()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_list_holds_the_selected_changes_and_nothing_else() {
    let second = file(1);
    let p = plan(&night_drive(), Some(&[(Some(&second), "title")]));
    let list = write_list(&p, NIGHT_GROUP).unwrap();
    assert_eq!(
        tags(&list),
        BTreeMap::from([(
            (second.clone(), "title".to_string()),
            "Ring Road".to_string()
        )])
    );
    assert_eq!(list.cover, None);
    let groups: Vec<StepGroup> = list.steps.iter().map(|s| s.group).collect();
    assert_eq!(groups, [StepGroup::Tags, StepGroup::Catalog]);
    assert!(matches!(
        list.steps[1].op,
        Op::Match { ref release_id, .. } if release_id == NIGHT_ORIGINAL
    ));
}

#[test]
fn what_the_preview_does_not_count_as_a_difference_is_not_written() {
    let mut recipe = night_drive();
    // Inner spaces, and a longer date of the same year.
    let tags_of = recipe["files"][2]["tags"].as_array_mut().unwrap();
    tags_of.retain(|t| t[0] != "title");
    tags_of.push(json!(["title", "Sodium   Lamps"]));
    tags_of.push(json!(["date", "2001-05-04"]));
    let list = write_list(&plan(&recipe, None), NIGHT_GROUP).unwrap();
    let third = file(2);
    let written = tags(&list);
    assert!(!written.contains_key(&(third.clone(), "title".to_string())));
    assert!(!written.contains_key(&(third.clone(), "year".to_string())));
    assert!(written.contains_key(&(third, "album_artist".to_string())));
}

#[test]
fn a_cover_is_embedded_in_each_file_and_written_beside_them() {
    let list = write_list(&plan(&night_drive(), None), NIGHT_GROUP).unwrap();
    assert!(list.cover.is_some());
    let pictures = list
        .steps
        .iter()
        .filter(|s| matches!(s.op, Op::Picture))
        .count();
    assert_eq!(pictures, 8);
    assert!(list.steps.iter().any(|s| matches!(s.op, Op::CoverFile)));
    // One write per file holds its tags and its picture.
    let first = file(0);
    let writes: BTreeSet<&str> = list
        .steps
        .iter()
        .filter(|s| s.group == StepGroup::Tags && s.file.as_deref() == Some(first.as_str()))
        .map(|s| s.write.as_deref().unwrap())
        .collect();
    assert_eq!(writes.len(), 1);
}

#[test]
fn a_rename_requires_the_number_that_names_the_file() {
    let mut recipe = night_drive();
    // The fourth track has no number and a name it should not.
    recipe["files"][3]["name"] = json!("11 - Overpass.flac");
    let t = recipe["files"][3]["tags"].as_array_mut().unwrap();
    t.retain(|t| t[0] != "tracknumber");
    let list = write_list(&plan(&recipe, None), NIGHT_GROUP).unwrap();
    let rename = list
        .steps
        .iter()
        .find(|s| matches!(s.op, Op::Rename { .. }))
        .unwrap();
    assert_eq!(rename.file.as_deref(), Some("11 - Overpass.flac"));
    assert!(matches!(&rename.op, Op::Rename { to } if *to == file(3)));
    let needed = list
        .steps
        .iter()
        .find(|s| s.id == rename.requires[0])
        .unwrap();
    assert!(matches!(&needed.op, Op::Tag { field, .. } if field == "tracknumber"));
    let position = |id: &str| list.steps.iter().position(|s| s.id == id).unwrap();
    assert!(position(&needed.id) < position(&rename.id));
}

#[test]
fn an_empty_or_inconsistent_selection_is_refused() {
    let mut p = plan(&night_drive(), None);
    for c in &mut p.changes {
        if c.kind == ChangeKind::Match {
            c.ticked = false;
        }
    }
    assert_eq!(
        write_list(&p, NIGHT_GROUP).err(),
        Some(Refused::Inconsistent)
    );
    for c in &mut p.changes {
        c.ticked = false;
    }
    assert_eq!(
        write_list(&p, NIGHT_GROUP).err(),
        Some(Refused::NothingSelected)
    );
}

#[test]
fn a_tracks_title_is_written_as_title_and_the_albums_as_album() {
    let mut recipe = night_drive();
    for f in recipe["files"].as_array_mut().unwrap() {
        let tags_of = f["tags"].as_array_mut().unwrap();
        tags_of.retain(|t| t[0] != "album");
    }
    let list = write_list(&plan(&recipe, None), NIGHT_GROUP).unwrap();
    let keys: BTreeSet<(&str, &str)> = list
        .steps
        .iter()
        .filter_map(|s| match &s.op {
            Op::Tag { field, key, .. } if field == "title" => {
                Some((if *key == "album" { "album" } else { "track" }, *key))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        keys,
        BTreeSet::from([("album", "album"), ("track", "title")])
    );
}
