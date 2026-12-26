//! Putting a written album back (spec 021, FR-022 to FR-024), when the
//! collector asks. Only what the run left unchanged is touched. It needs no
//! consent: the rule may be off.

use std::path::Path;

use musaic_events::Event;
use musaic_services::album_save_record::same_root;
use musaic_services::cover_record::{AlbumState, Progress};
use musaic_services::cover_write::{FileRestore, Flow, Restored, refresh_album, restore_album};
use musaic_services::gate::WorkKind;

use super::{CoverPoint, report};
use crate::App;
use crate::ops::OpError;
use crate::ops::cover_rule::{gone, refused, unknown};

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

fn discarded() -> OpError {
    gone(
        "recovery_discarded",
        "Its recovery information was discarded.",
    )
}

pub(crate) fn restore(app: &App, run_id: &str, album_id: &str) -> Result<Restored, OpError> {
    let _guard = app.gate().begin(WorkKind::AlbumSave)?;
    let store = app.0.cover_store.clone();
    let Some(record) = store.get(run_id) else {
        return Err(unknown(run_id));
    };
    let Some(a) = record.albums.iter().position(|x| x.album_id == album_id) else {
        return Err(unknown(run_id));
    };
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
    if musaic_db::renames::rename_plan_row(&conn, album_id)?.is_none()
        || musaic_db::albums::missing_since(&conn, album_id)?.is_some_and(|m| !m.is_empty())
    {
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
    super::reconcile::albums(app, &mut record, Some(a));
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
    let album = &record.albums[a];
    let before = (album.state, album.reason.clone());
    match album.state {
        // Nothing left to do, and nothing of it is touched again.
        AlbumState::Restored => {
            return Ok(Restored {
                files: album
                    .files
                    .iter()
                    .map(|f| (f.name.clone(), FileRestore::Restored))
                    .collect(),
                sidecar: album.sidecar.as_ref().map(|_| FileRestore::Restored),
                damaged: false,
            });
        }
        AlbumState::Written
        | AlbumState::PartlyDone
        | AlbumState::PartlyRestored
        | AlbumState::Kept => {}
        AlbumState::Pending | AlbumState::Writing if record.info.state == Progress::Running => {
            return Err(refused("run_active", "The run is still working."));
        }
        _ => {
            return Err(refused(
                "nothing_to_restore",
                "Nothing of this album was written.",
            ));
        }
    }
    let row = musaic_db::renames::rename_plan_row(&conn, album_id)?.ok_or_else(missing)?;
    let path = row.path.unwrap_or_default();
    if !Path::new(&path).is_dir() {
        return Err(missing());
    }
    if held.paths.contains(&path) {
        return Err(held_now());
    }
    record.albums[a].path = path.clone();
    // Recorded before the scan is looked for: one that starts from now on
    // finds the album held.
    record.albums[a].state = AlbumState::Restoring;
    let internal = |e: std::io::Error| OpError::internal(e.to_string());
    store.save(&record).map_err(internal)?;
    let back = |record: &mut musaic_services::cover_record::RunRecord| {
        (record.albums[a].state, record.albums[a].reason) = before.clone();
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
    let out = match restore_album(&store, &mut record, a, Some(&at)) {
        Ok(out) => out,
        Err(e) => {
            // Read back what was done before the failure.
            record.albums[a].state = AlbumState::Restoring;
            super::reconcile::album(&mut record.albums[a]);
            record.info.refresh_owed = true;
            store.save(&record).map_err(internal)?;
            drop(edit);
            report(app, run_id);
            return Err(internal(e));
        }
    };
    if stopped.get() {
        return Ok(out);
    }
    if out.damaged {
        back(&mut record)?;
        return Ok(out);
    }
    record.albums[a].reason = None;
    record.info.refresh_owed = true;
    store.save(&record).map_err(internal)?;
    if record.albums[a].state == AlbumState::Restored
        && let Err(e) = store.drop_leads(run_id, a)
    {
        app.log().warn(
            LOG_TARGET,
            &format!("used recovery information could not be removed: {e}"),
        );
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
