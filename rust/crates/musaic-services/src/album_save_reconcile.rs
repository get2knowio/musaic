//! Accounting for a save that stopped (spec 014, D6): for every change without
//! an outcome, read the file and compare it with what the record says was
//! there and what was to be there. Nothing is written to audio, tags or
//! pictures. The one write is finishing, or undoing, a rename caught half-way,
//! and only under the temporary names the record holds (N20).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use musaic_events::Event as BusEvent;
use musaic_fsops::multi_disc::is_rename_temp;

use crate::album_save::{
    SaveEnv, anchor, file_digest, flac, listed, move_rows, name_spare, pictures_digest,
    refresh_row, values,
};
use crate::album_save_names::{
    Landed, exists, holds, land, put_back_blocked, spare_name, spare_warning, sync_dir, take_spare,
    undo_half_move,
};
use crate::album_save_record::{
    Held, Outcome, Reason, RenamePass, SaveRecord, Step, StepGroup, same_root,
};
use crate::error::{Details, OpError, Subject};

const LOG: &str = "musaic.album_saves";

/// What happened to the renames a stop caught.
#[derive(Default)]
struct Caught {
    completed: BTreeSet<String>,
    reversed: BTreeSet<String>,
    /// Under a visible name of their own: neither other name was free.
    spare: BTreeMap<String, String>,
    /// Still at the temporary name, which nothing could be done about.
    stuck: bool,
}

/// Finish each rename the record names as caught under its temporary name, or
/// put it back when the target is taken. A name that neither is, is written
/// to the record before it is used.
fn recover(env: &SaveEnv<'_>, dir: &Path, record: &mut SaveRecord) -> Result<Caught, OpError> {
    let mut caught = Caught::default();
    let pairs = record
        .rename
        .as_ref()
        .map_or(Vec::new(), |r| r.pairs.clone());
    let mut waiting = Vec::new();
    for pair in pairs {
        if !is_rename_temp(&pair.temp) {
            continue;
        }
        if !exists(&dir.join(&pair.temp)) {
            // Moved on before the stop, also to a spare name.
            if let Some(name) = pair.spare.clone().filter(|n| exists(&dir.join(n))) {
                caught.spare.insert(pair.from.clone(), name);
            }
        } else if undo_half_move(dir, &pair) {
            caught.reversed.insert(pair.from.clone());
        } else {
            waiting.push(pair);
        }
    }
    let back = put_back_blocked(dir, &mut waiting);
    caught.reversed.extend(back.into_iter().map(|p| p.from));
    for pair in waiting {
        match land(dir, &pair) {
            Landed::New => {
                caught.completed.insert(pair.from);
            }
            Landed::Back(_) => {
                caught.reversed.insert(pair.from);
            }
            Landed::Neither(_) => {
                let name = pair
                    .spare
                    .clone()
                    .filter(|n| {
                        // Linked there already when the stop came.
                        same_file::is_same_file(dir.join(n), dir.join(&pair.temp)).unwrap_or(false)
                    })
                    .or_else(|| spare_name(dir, &pair.from));
                let Some(name) = name else {
                    caught.stuck = true;
                    continue;
                };
                name_spare(record, &pair, Some(&name));
                env.store.save(record).map_err(not_recorded)?;
                if let Err(e) = take_spare(dir, &pair, &name) {
                    musaic_log::warning(
                        LOG,
                        &format!("A file is left under its temporary name: {e}"),
                    );
                    caught.stuck = true;
                    continue;
                }
                caught.spare.insert(pair.from, name);
            }
        }
    }
    sync_dir(dir);
    Ok(caught)
}

fn not_recorded(e: std::io::Error) -> OpError {
    OpError::Internal {
        message: format!("The result of the save could not be recorded: {e}"),
    }
}

type Verdict = (Outcome, Option<Reason>);

const CONFIRMED: Verdict = (Outcome::Confirmed, None);
const NOT_SAVED: Verdict = (Outcome::Failed, Some(Reason::Interrupted));

/// Whether the rename of `from` happened.
fn renamed(record: &SaveRecord, dir: &Path, caught: &Caught, from: &str, to: &str) -> Verdict {
    if caught.completed.contains(from) {
        return CONFIRMED;
    }
    if caught.reversed.contains(from) {
        return NOT_SAVED;
    }
    if caught.spare.contains_key(from) {
        return (Outcome::Unverified, Some(Reason::NameTaken));
    }
    let (old, new) = (dir.join(from), dir.join(to));
    // One file under both: the names differ only in spelling, and the folder
    // says which it has.
    if same_file::is_same_file(&old, &new).unwrap_or(false) {
        return if listed(dir, to) == from {
            NOT_SAVED
        } else {
            CONFIRMED
        };
    }
    // Which name holds this very file, when the record can tell.
    let pair = record
        .rename
        .as_ref()
        .and_then(|r| r.pairs.iter().find(|p| p.from == from));
    let at = |name| pair.and_then(|p| holds(dir, p, name));
    match (at(from), at(to)) {
        (Some(true), Some(false)) => return NOT_SAVED,
        (Some(false), Some(true)) => return CONFIRMED,
        _ => {}
    }
    // Never under a temporary name, or moved on from it before the stop.
    // An old name that is free says the file left it, also when an earlier
    // reconcile moved it on and did not get to record that.
    let moved_on = record.rename.as_ref().is_some_and(|r| {
        exists(&new)
            && (!exists(&old)
                // Or another of these files took it.
                || (r.pass == RenamePass::ToFinal && r.pairs.iter().any(|p| p.to == from)))
    });
    if moved_on {
        CONFIRMED
    } else if exists(&old) {
        NOT_SAVED
    } else {
        (Outcome::Unverified, Some(Reason::FileGone))
    }
}

fn compared(now: &Held, step: &Step) -> Verdict {
    if *now == step.intended && step.intended != Held::Unknown {
        CONFIRMED
    } else if *now == step.before {
        NOT_SAVED
    } else {
        (Outcome::Unverified, None)
    }
}

/// What the files hold for one step; `path` is where its file is now.
fn held(
    env: &SaveEnv<'_>,
    album_id: &str,
    dir: &Path,
    step: &Step,
    path: Option<&Path>,
) -> Result<Held, Reason> {
    let read = |p: Option<&Path>| {
        let p = p.filter(|p| exists(p)).ok_or(Reason::FileGone)?;
        flac(p).map_err(|_| Reason::Io)
    };
    let digest = |p: PathBuf| file_digest(&p).map(Held::Digest).map_err(|_| Reason::Io);
    match step.group {
        StepGroup::Catalog => anchor(env.conn, album_id).map_err(|_| Reason::Io),
        StepGroup::Tags => match &step.key {
            Some(key) => Ok(Held::Values(values(&read(path)?, key))),
            None => Ok(Held::Digest(pictures_digest(&read(path)?.pictures()))),
        },
        StepGroup::Beside => {
            let name = step.file.as_deref().ok_or(Reason::Io)?;
            digest(dir.join(name))
        }
        StepGroup::Names => Err(Reason::Io),
    }
}

/// Give every step of the save `save_id` an outcome, from the files. The
/// caller holds the work guard and the album's slot. A save that has ended is
/// returned as it is; one whose folder cannot be read stays unfinished.
pub fn reconcile(env: &mut SaveEnv<'_>, save_id: &str) -> Result<SaveRecord, OpError> {
    let mut record = env.store.get(save_id).ok_or_else(|| OpError::NotFound {
        what: Subject::Save,
        id: save_id.to_string(),
        message: "Save not found".into(),
        details: None,
    })?;
    if !record.state.open() {
        return Ok(record);
    }
    if !same_root(&record.library.root, env.library_dir) {
        return Err(OpError::conflict(Details::OtherLibrary));
    }
    let dir = PathBuf::from(&record.album.path);
    if std::fs::read_dir(&dir).is_err() {
        return Ok(record);
    }
    let album_id = record.album.id.clone();
    let pairs = record.rename.as_ref().map(|r| (r.pass, r.pairs.clone()));
    let caught = match &pairs {
        Some((pass, pairs)) => {
            // Nothing has taken an old name yet: rows a stop left there go
            // with their file.
            if *pass == RenamePass::ToTemp {
                for pair in pairs.iter().filter(|p| exists(&dir.join(&p.temp))) {
                    move_rows(env.conn, &album_id, &pair.from, &pair.temp);
                }
            }
            recover(env, &dir, &mut record)?
        }
        None => Caught::default(),
    };

    // The names first: where each file is now decides what is read.
    let mut verdicts: BTreeMap<usize, Verdict> = BTreeMap::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for (i, step) in record.steps.iter().enumerate() {
        let (StepGroup::Names, Some(from), Some(to)) = (step.group, &step.file, &step.new) else {
            continue;
        };
        let verdict = match step.outcome {
            Some(outcome) => (outcome, step.reason),
            None => {
                let v = renamed(&record, &dir, &caught, from, to);
                verdicts.insert(i, v);
                v
            }
        };
        if verdict.0 == Outcome::Confirmed {
            names.insert(from.clone(), listed(&dir, to));
        } else if let Some(name) = caught.spare.get(from) {
            names.insert(from.clone(), name.clone());
        }
    }
    // Rows waiting under a temporary name go where their file is.
    for pair in pairs.iter().flat_map(|(_, pairs)| pairs) {
        if exists(&dir.join(&pair.temp)) {
            continue;
        }
        let now_at = names.get(&pair.from).unwrap_or(&pair.from);
        move_rows(env.conn, &album_id, &pair.temp, now_at);
    }
    // A track still hidden is no outcome: the save stays to be tried again.
    if caught.stuck {
        return Ok(record);
    }
    for pair in record.rename.iter().flat_map(|r| &r.pairs) {
        if let Some(name) = caught.spare.get(&pair.from) {
            let line = spare_warning(pair, name);
            if !record.warnings.contains(&line) {
                record.warnings.push(line);
            }
        }
    }
    for (i, step) in record.steps.iter().enumerate() {
        if step.outcome.is_some() || step.group == StepGroup::Names {
            continue;
        }
        let path = step
            .file
            .as_ref()
            .map(|f| dir.join(names.get(f).unwrap_or(f)));
        let verdict = match held(env, &album_id, &dir, step, path.as_deref()) {
            Ok(now) => compared(&now, step),
            Err(reason) => (Outcome::Unverified, Some(reason)),
        };
        verdicts.insert(i, verdict);
    }

    let now = (env.now)();
    for (i, (outcome, reason)) in verdicts {
        let step = &mut record.steps[i];
        step.outcome = Some(outcome);
        step.reason = reason;
        step.at = Some(now.clone());
        if outcome == Outcome::Confirmed
            && step.group == StepGroup::Names
            && let Some(from) = &step.file
            && let Some(to) = names.get(from)
        {
            step.intended = Held::Name(to.clone());
        }
    }
    record.state = record.summed();
    record.finished_at = Some(now);
    env.store.save(&record).map_err(not_recorded)?;
    report(env, &record, &dir);
    Ok(record)
}

/// Read the album again and publish what the save turned out to have written.
fn report(env: &mut SaveEnv<'_>, record: &SaveRecord, dir: &Path) {
    let album_id = record.album.id.clone();
    let touched = |s: &&Step| matches!(s.outcome, Some(Outcome::Confirmed | Outcome::Unverified));
    let files = record
        .steps
        .iter()
        .filter(touched)
        .any(|s| s.group != StepGroup::Catalog);
    if files {
        if let Err(e) = refresh_row(env, &album_id, dir) {
            musaic_log::error(
                LOG,
                &format!("Could not refresh the album after a save: {e}"),
            );
        }
        let mut fields: Vec<String> = Vec::new();
        for s in record.steps.iter().filter(touched).filter(|s| s.album_wide) {
            if let Some(f) = &s.field
                && !fields.contains(f)
            {
                fields.push(f.clone());
            }
        }
        env.bus.publish(&BusEvent::AlbumTagsChanged {
            album_id: album_id.clone(),
            fields,
        });
        let art = record
            .steps
            .iter()
            .filter(touched)
            .any(|s| s.field.as_deref() == Some("cover"));
        if art {
            env.bus.publish(&BusEvent::AlbumCoverChanged {
                album_id: album_id.clone(),
            });
        }
    }
    if record
        .steps
        .iter()
        .any(|s| s.group == StepGroup::Catalog && s.outcome == Some(Outcome::Confirmed))
    {
        env.bus.publish(&BusEvent::AlbumMbAnchorSet {
            album_id: album_id.clone(),
            source: "save".into(),
        });
    }
    env.bus.publish(&BusEvent::AlbumSaveChanged {
        save_id: record.save_id.clone(),
        album_id,
    });
}
