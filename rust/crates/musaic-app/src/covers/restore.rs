//! Putting a written album back (spec 021, FR-022 to FR-024), when the
//! collector asks. Only what the run left unchanged is touched. It needs no
//! consent: the rule may be off.

use std::path::Path;

use musaic_events::Event;
use musaic_services::album_save_record::same_root;
use musaic_services::cover_record::{AlbumRecord, AlbumState, Progress, RunRecord};
use musaic_services::cover_write::{
    FileRestore, Flow, RestorePlan, Restored, refresh_album, restore_planned,
};
use musaic_services::gate::WorkKind;

use super::{CoverPoint, report};
use crate::App;
use crate::ops::OpError;
use crate::ops::cover_rule::{gone, refused, restorable, unknown};

const LOG_TARGET: &str = "musaic.covers";

fn held_now() -> OpError {
    refused(
        "album_held",
        "Another change of this album is not finished.",
    )
}

fn missing() -> OpError {
    refused(
        "album_missing",
        "The album is Missing. Restore it once it is back.",
    )
}

/// No row has the id the record names: the album was removed, or it was
/// renamed in a way nothing stored tells of ([`super::reconcile`]).
fn not_in_library() -> OpError {
    refused(
        "album_missing",
        "The library has no album under the name this run recorded: it was removed, or renamed \
         without the run hearing of it. Nothing was changed.",
    )
}

fn discarded() -> OpError {
    gone(
        "recovery_discarded",
        "Its recovery information was discarded.",
    )
}

/// Where the record lists `album_id`: more than once when discs it wrote were
/// gathered into one album since. The album whose folder it always was comes
/// first, as the cover file there is its own.
fn places_of(record: &RunRecord, album_id: &str) -> Vec<usize> {
    let mut at: Vec<usize> = (0..record.albums.len())
        .filter(|i| record.albums[*i].album_id == album_id)
        .collect();
    at.sort_by_key(|i| record.albums[*i].merged);
    at
}

/// The answer for an album that is restored already.
fn already(album: &AlbumRecord) -> Restored {
    Restored {
        files: album
            .files
            .iter()
            .map(|f| (f.name.clone(), FileRestore::Restored))
            .collect(),
        sidecar: album.sidecar.as_ref().map(|_| FileRestore::Restored),
        damaged: false,
    }
}

/// One answer for all the places of an album.
fn joined(parts: impl IntoIterator<Item = Restored>) -> Restored {
    let mut all = Restored::default();
    for part in parts {
        all.files.extend(part.files);
        all.damaged |= part.damaged;
        // What was left says more than what was done.
        if all.sidecar.is_none_or(|s| s == FileRestore::Restored) {
            all.sidecar = part.sidecar.or(all.sidecar);
        }
    }
    all
}

pub(crate) fn restore(app: &App, run_id: &str, album_id: &str) -> Result<Restored, OpError> {
    let _guard = app.gate().begin(WorkKind::AlbumSave)?;
    let store = app.0.cover_store.clone();
    let Some(record) = store.get(run_id) else {
        return Err(unknown(run_id));
    };
    let places = places_of(&record, album_id);
    if places.is_empty() {
        return Err(unknown(run_id));
    }
    let library = app.library_dir();
    if !same_root(&record.library.root, library.as_deref()) {
        return Err(refused(
            "other_library",
            "That run was made in another library.",
        ));
    }
    if record.info.discarded {
        return Err(discarded());
    }
    let conn = musaic_db::open_connection(app.db_path())?;
    if musaic_db::renames::rename_plan_row(&conn, album_id)?.is_none() {
        return Err(not_in_library());
    }
    if musaic_db::albums::missing_since(&conn, album_id)?.is_some_and(|m| !m.is_empty()) {
        return Err(missing());
    }
    // What a conversion, a save or a batch holds, and another cover run's
    // album in between.
    let mut held = musaic_services::multi_disc_convert::held_albums(
        &musaic_services::multi_disc_convert::log_dir(app.config_dir()),
    );
    held.ids.extend(app.0.saves.held(library.as_deref()).ids);
    for batch in app.0.batch_records.list() {
        if batch.header.state == musaic_services::batch_record::BatchState::Running {
            held.ids
                .extend(batch.header.members.iter().map(|m| m.album_id.clone()));
        }
    }
    let other = store.runs().iter().any(|r| {
        r.run_id != run_id
            && r.albums
                .iter()
                .any(|x| x.album_id == album_id && x.state.holds())
    });
    if held.ids.contains(album_id) || other {
        return Err(held_now());
    }
    let Some(slot) = app.gate().cover_album_slot(&[album_id]) else {
        return Err(held_now());
    };
    drop(slot);
    // What an interrupted write or restore left is read back first.
    let edit = store.edit();
    let mut record = store.get(run_id).ok_or_else(|| unknown(run_id))?;
    super::reconcile::albums(app, &mut record, Some(&places));
    drop(edit);
    let _slot = app
        .gate()
        .cover_album_slot(&[album_id])
        .ok_or_else(held_now)?;
    let _db = app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
    let mut conn = musaic_db::open_connection(app.db_path())?;
    let edit = store.edit();
    let mut record = store.get(run_id).ok_or_else(|| unknown(run_id))?;
    if record.info.discarded {
        return Err(discarded());
    }
    // A conversion or a rename between the two readings.
    if places_of(&record, album_id) != places {
        return Err(held_now());
    }
    let state = |a: usize| record.albums[a].state;
    // Those left out need nothing, and nothing of them is touched again.
    let wanted: Vec<usize> = places
        .iter()
        .copied()
        .filter(|a| restorable(state(*a)))
        .collect();
    let done: Vec<usize> = places
        .iter()
        .copied()
        .filter(|a| state(*a) == AlbumState::Restored)
        .collect();
    if wanted.is_empty() {
        if !done.is_empty() {
            return Ok(joined(done.iter().map(|a| already(&record.albums[*a]))));
        }
        let waiting = |a: &usize| matches!(state(*a), AlbumState::Pending | AlbumState::Writing);
        return Err(
            if record.info.state == Progress::Running && places.iter().any(waiting) {
                refused("run_active", "The run is still working.")
            } else {
                refused("nothing_to_restore", "Nothing of this album was written.")
            },
        );
    }
    let before: Vec<_> = wanted
        .iter()
        .map(|a| (*a, state(*a), record.albums[*a].reason.clone()))
        .collect();
    let row = musaic_db::renames::rename_plan_row(&conn, album_id)?.ok_or_else(missing)?;
    let path = row.path.unwrap_or_default();
    if !Path::new(&path).is_dir() {
        return Err(missing());
    }
    if held.paths.contains(&path) {
        return Err(held_now());
    }
    // Recorded before the scan is looked for: one that starts from now on
    // finds the album held.
    for a in &wanted {
        record.albums[*a].path = path.clone();
        record.albums[*a].state = AlbumState::Restoring;
    }
    let internal = |e: std::io::Error| OpError::internal(e.to_string());
    store.save(&record).map_err(internal)?;
    let back = |record: &mut RunRecord| {
        for (a, state, reason) in &before {
            (record.albums[*a].state, record.albums[*a].reason) = (*state, reason.clone());
        }
        store.save(record).map_err(internal)
    };
    if app.scan().is_running() {
        back(&mut record)?;
        return Err(refused("scan_running", "A scan is running."));
    }
    let stopped = std::cell::Cell::new(false);
    let at = |point| match app
        .0
        .cover_hook
        .as_ref()
        .is_none_or(|h| h(&CoverPoint::Restore(album_id.to_owned(), point)))
    {
        true => Flow::Continue,
        false => {
            stopped.set(true);
            Flow::Stop
        }
    };
    let carry_out = |record: &mut RunRecord| -> std::io::Result<Vec<Restored>> {
        // Decided for all of them before the first write.
        let plans = RestorePlan::of(&store, record, &wanted)?;
        if plans.iter().any(RestorePlan::damaged) {
            return Ok(plans.into_iter().map(RestorePlan::given_up).collect());
        }
        for (a, plan) in wanted.iter().zip(&plans) {
            plan.follow_names(&mut record.albums[*a]);
        }
        let mut parts = Vec::new();
        for (a, plan) in wanted.iter().zip(plans) {
            parts.push(restore_planned(&store, record, *a, plan, Some(&at))?);
            if stopped.get() {
                break;
            }
        }
        Ok(parts)
    };
    let parts = match carry_out(&mut record) {
        Ok(parts) => parts,
        Err(e) => {
            // Read back what was done before the failure.
            for a in &wanted {
                super::reconcile::album(&mut record.albums[*a]);
            }
            record.info.refresh_owed = true;
            store.save(&record).map_err(internal)?;
            drop(edit);
            report(app, run_id);
            return Err(internal(e));
        }
    };
    let out = joined(
        done.iter()
            .map(|a| already(&record.albums[*a]))
            .chain(parts),
    );
    if stopped.get() {
        return Ok(out);
    }
    if out.damaged {
        back(&mut record)?;
        return Ok(out);
    }
    for a in &wanted {
        record.albums[*a].reason = None;
    }
    record.info.refresh_owed = true;
    store.save(&record).map_err(internal)?;
    for a in &wanted {
        if record.albums[*a].state == AlbumState::Restored
            && let Err(e) = store.drop_leads(run_id, *a)
        {
            app.log().warn(
                LOG_TARGET,
                &format!("used recovery information could not be removed: {e}"),
            );
        }
    }
    drop(edit);
    if let Err(e) = refresh_album(
        &mut conn,
        app.bus(),
        library.as_deref(),
        app.0.track_order,
        &app.now_iso(),
        album_id,
        Path::new(&path),
    ) {
        app.log().error(
            LOG_TARGET,
            &format!("an album could not be read again after a restore: {e}"),
        );
    }
    app.bus().publish(&Event::BulkBatchCompleted);
    let _edit = store.edit();
    if let Some(mut record) = store.get(run_id)
        // The run's own end still covers what it wrote.
        && record.info.state != Progress::Running
    {
        record.info.refresh_owed = false;
        store.save(&record).map_err(internal)?;
    }
    report(app, run_id);
    Ok(out)
}
