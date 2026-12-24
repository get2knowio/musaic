//! The write list of an approved preview (spec 014): pure. The selected
//! changes of a [`ChangePlan`] as the ordered steps a save carries out, each
//! one change in one file.

use musaic_tags::apply::{FIELD_TO_VORBIS, TRACK_FIELD_TO_VORBIS};
use std::collections::{BTreeMap, BTreeSet};

use crate::change_plan::{Change, ChangeKind, ChangePlan, EffectKind, Source};

/// What a step affects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepGroup {
    Catalog,
    Tags,
    Names,
    Beside,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Match {
        group_id: String,
        release_id: String,
    },
    /// A field, as the plan names it, set to one value.
    Tag {
        field: String,
        /// The Vorbis key: an album's `title` is `album`, a track's `title`.
        key: &'static str,
        value: String,
    },
    /// The cover, embedded.
    Picture,
    Rename {
        to: String,
    },
    /// `cover.jpg`.
    CoverFile,
    /// A competing cover file the apply removes.
    RemoveCoverFile,
    /// The track tags sidecar, re-keyed after renames.
    TagsSidecar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedStep {
    pub id: String,
    pub change_ids: Vec<String>,
    pub group: StepGroup,
    /// The file as it is named before the save.
    pub file: Option<String>,
    pub field: Option<String>,
    pub old: Option<String>,
    pub new: Option<String>,
    /// Steps of one file write share it.
    pub write: Option<String>,
    /// Steps that must have succeeded.
    pub requires: Vec<String>,
    /// A value of the album, written to each of its files.
    pub album_wide: bool,
    pub op: Op,
}

/// Where the cover's bytes come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverFrom {
    /// The full-size front of this release.
    Edition { release_id: String },
    /// The collector's image, staged under this token.
    Supplied { token: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteList {
    pub cover: Option<CoverFrom>,
    /// In the order they are carried out.
    pub steps: Vec<PlannedStep>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    NothingSelected,
    /// A selected change needs one that is not selected.
    Inconsistent,
}

/// The steps of `plan`'s selected changes: each file's one write (tags and
/// picture), then the renames, then the files beside the music, then the
/// match. `group_id` is the chosen edition's work.
pub fn write_list(plan: &ChangePlan, group_id: &str) -> Result<WriteList, Refused> {
    let selected: Vec<&Change> = plan.changes.iter().filter(|c| c.ticked).collect();
    if selected.is_empty() {
        return Err(Refused::NothingSelected);
    }
    let ids: BTreeSet<&str> = selected.iter().map(|c| c.id.as_str()).collect();
    if selected
        .iter()
        .any(|c| c.requires.iter().any(|r| !ids.contains(r.as_str())))
    {
        return Err(Refused::Inconsistent);
    }

    let mut tags: BTreeMap<&str, Vec<PlannedStep>> = BTreeMap::new();
    let mut pictures: BTreeMap<&str, PlannedStep> = BTreeMap::new();
    let mut renames: Vec<(PlannedStep, &str)> = Vec::new();
    let mut beside: Vec<PlannedStep> = Vec::new();
    let mut removals: Vec<PlannedStep> = Vec::new();
    let mut sidecar: Option<PlannedStep> = None;
    let mut matched: Option<PlannedStep> = None;
    let mut cover = None;

    for c in &selected {
        if c.kind == ChangeKind::Match {
            let mut s = step(
                c,
                StepGroup::Catalog,
                None,
                Op::Match {
                    group_id: group_id.to_string(),
                    release_id: plan.release_id.clone(),
                },
            );
            s.old.clone_from(&c.old);
            s.new.clone_from(&c.new);
            matched = Some(s);
        }
        if let Some(new) = c.cover.as_ref().and_then(|s| s.new.as_ref()) {
            cover = Some(if c.source == Source::Collector {
                CoverFrom::Supplied {
                    token: new.reference.clone(),
                }
            } else {
                CoverFrom::Edition {
                    release_id: new.reference.clone(),
                }
            });
        }
        for e in &c.effects {
            let file = e.before.as_str();
            match e.what {
                EffectKind::Tags => {
                    let (Some(field), Some(value)) = (&c.field, &c.new) else {
                        continue;
                    };
                    let names: &[(&str, &str)] = if c.file.is_some() {
                        &TRACK_FIELD_TO_VORBIS
                    } else {
                        &FIELD_TO_VORBIS
                    };
                    let Some((_, key)) = names.iter().find(|(f, _)| f == field) else {
                        return Err(Refused::Inconsistent);
                    };
                    let mut s = step(
                        c,
                        StepGroup::Tags,
                        Some(file),
                        Op::Tag {
                            field: field.clone(),
                            key,
                            value: value.clone(),
                        },
                    );
                    s.old = if c.file.is_some() {
                        c.old.clone()
                    } else {
                        c.files
                            .iter()
                            .find(|v| v.file == file)
                            .and_then(|v| v.old.clone())
                    };
                    s.new = Some(value.clone());
                    tags.entry(file).or_default().push(s);
                }
                EffectKind::EmbedArt => {
                    let s = step(c, StepGroup::Tags, Some(file), Op::Picture);
                    pictures.insert(file, s);
                }
                EffectKind::Rename => {
                    let to = e.after.clone().unwrap_or_default();
                    let mut s = step(
                        c,
                        StepGroup::Names,
                        Some(file),
                        Op::Rename { to: to.clone() },
                    );
                    s.old = Some(file.to_string());
                    s.new = Some(to);
                    renames.push((s, file));
                }
                EffectKind::WriteSidecar => {
                    beside.push(step(c, StepGroup::Beside, Some(file), Op::CoverFile));
                }
                EffectKind::RemoveSidecar => {
                    removals.push(step(c, StepGroup::Beside, Some(file), Op::RemoveCoverFile));
                }
                EffectKind::TagsSidecar => {
                    let s = sidecar.get_or_insert_with(|| {
                        let mut s = step(c, StepGroup::Beside, Some(file), Op::TagsSidecar);
                        s.change_ids.clear();
                        s
                    });
                    s.change_ids.push(c.id.clone());
                }
            }
        }
    }

    let mut steps: Vec<PlannedStep> = Vec::new();
    let mut next = 0;
    let mut add = |steps: &mut Vec<PlannedStep>, mut s: PlannedStep| {
        next += 1;
        s.id = format!("s{next}");
        steps.push(s);
    };
    let files: BTreeSet<&str> = tags.keys().chain(pictures.keys()).copied().collect();
    for file in files {
        let of_file = tags.remove(file).into_iter().flatten();
        for mut s in of_file.chain(pictures.remove(file)) {
            s.write = Some(file.to_string());
            add(&mut steps, s);
        }
    }
    for (mut s, file) in renames {
        // The number that names the file.
        s.requires = steps
            .iter()
            .filter(|t| t.file.as_deref() == Some(file) && s.change_ids == t.change_ids)
            .map(|t| t.id.clone())
            .collect();
        add(&mut steps, s);
    }
    let cover_file = beside.first().map(|_| format!("s{}", steps.len() + 1));
    for s in beside {
        add(&mut steps, s);
    }
    for mut s in removals {
        s.requires = cover_file.clone().into_iter().collect();
        add(&mut steps, s);
    }
    for s in sidecar.into_iter().chain(matched) {
        add(&mut steps, s);
    }
    Ok(WriteList { cover, steps })
}

fn step(c: &Change, group: StepGroup, file: Option<&str>, op: Op) -> PlannedStep {
    PlannedStep {
        id: String::new(),
        change_ids: vec![c.id.clone()],
        group,
        file: file.map(str::to_string),
        field: match (&op, &c.field) {
            (Op::Picture | Op::CoverFile | Op::RemoveCoverFile, _) => Some("cover".into()),
            (Op::Match { .. }, _) => Some("match".into()),
            (_, field) => field.clone(),
        },
        old: None,
        new: None,
        write: None,
        requires: Vec::new(),
        album_wide: group == StepGroup::Tags && c.file.is_none() && matches!(op, Op::Tag { .. }),
        op,
    }
}
