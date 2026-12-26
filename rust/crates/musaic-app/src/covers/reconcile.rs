//! Reading back what an interrupted run or restore did (spec 021, FR-021). What
//! was done is read from the files, never assumed from the record, and no
//! recorded write is carried out again. No track and no cover image is written
//! or removed here: the one thing removed is a temporary file the interrupted
//! write left beside a track it was rewriting.

use std::path::Path;

use musaic_db::cover_runs::{self, Reason, RunState};
use musaic_services::cover_record::{AlbumRecord, AlbumState, FileState, Progress, RunRecord};
use musaic_services::cover_write::{Found, inspect};
use musaic_tags::add_picture::temporary;

use crate::App;

const LOG_TARGET: &str = "musaic.covers";

/// Remove the temporary files a write of this album may have left.
fn remove_leftovers(album: &AlbumRecord) {
    let dir = Path::new(&album.path);
    for file in &album.files {
        let _ = std::fs::remove_file(temporary(&dir.join(&file.name)));
    }
    let _ = std::fs::remove_file(dir.join(".cover.jpg.musaic-cover.tmp"));
}

/// An album left in between: what its files say now. One whose folder cannot be
/// listed is left as it is: that says nothing about its files.
pub(crate) fn album(album: &mut AlbumRecord) -> bool {
    let writing = album.state == AlbumState::Writing;
    if !writing && album.state != AlbumState::Restoring {
        return false;
    }
    if std::fs::read_dir(&album.path).is_err() {
        return false;
    }
    remove_leftovers(album);
    let seen = inspect(album);
    let ours = seen.sidecar == Some(Found::Written);
    // Something of the write is, or may have been, on the disk.
    let mut wrote = ours;
    let mut as_written = ours;
    // A merged album's cover file says nothing about its tracks.
    let mut all_written = ours || album.merged;
    let mut all_before = !ours && seen.sidecar != Some(Found::Different);
    for (file, (_, found)) in album.files.iter_mut().zip(&seen.files) {
        match found {
            Found::Written => {
                wrote = true;
                as_written = true;
                file.state = FileState::Written;
            }
            Found::NotWritten => {
                file.state = match (writing, &file.lead_sha256) {
                    (false, _) => FileState::Restored,
                    (true, Some(_)) => FileState::RecoveryKept,
                    (true, None) => FileState::Pending,
                };
            }
            Found::Different => {
                wrote |= matches!(file.state, FileState::Staged | FileState::Written);
                file.state = if writing {
                    FileState::Different
                } else {
                    FileState::LeftEdited
                };
            }
        }
        all_written &= *found == Found::Written;
        all_before &= *found == Found::NotWritten;
    }
    if writing && seen.sidecar == Some(Found::NotWritten) {
        // Never created: one that is there later is the collector's.
        album.sidecar = None;
    }
    if let Some(sidecar) = &mut album.sidecar {
        sidecar.state = match seen.sidecar {
            Some(Found::Written) => FileState::Written,
            Some(Found::Different) => FileState::Different,
            _ => FileState::Restored,
        };
    }
    let interrupted = Some(Reason::Interrupted.as_str().to_string());
    (album.state, album.reason) = if writing {
        if all_written {
            (AlbumState::Written, None)
        } else if wrote {
            (AlbumState::PartlyDone, interrupted)
        } else {
            (AlbumState::NotWritten, interrupted)
        }
    } else if all_written {
        // Stopped before it put anything back.
        (AlbumState::Written, None)
    } else if as_written {
        // A restore stopped with something still as it was written.
        (AlbumState::PartlyDone, interrupted)
    } else if all_before {
        (AlbumState::Restored, None)
    } else {
        (AlbumState::PartlyRestored, None)
    };
    true
}

/// Read back one run's albums that are in between, and save what was found.
/// The caller holds the record store's edit lock.
pub(crate) fn albums(app: &App, record: &mut RunRecord, only: Option<&[usize]>) {
    let mut drop = Vec::new();
    let mut changed = false;
    for (i, a) in record.albums.iter_mut().enumerate() {
        if only.is_some_and(|only| !only.contains(&i)) {
            continue;
        }
        let ids = [a.album_id.clone()];
        // Whoever has the album is at work on it.
        let Some(_slot) = app.gate().cover_album_slot(&[&ids[0]]) else {
            continue;
        };
        if album(a) {
            changed = true;
            record.info.refresh_owed = true;
            if matches!(a.state, AlbumState::NotWritten | AlbumState::Restored) {
                drop.push(i);
            }
        }
    }
    if !changed {
        return;
    }
    if let Err(e) = app.0.cover_store.save(record) {
        app.log().error(
            LOG_TARGET,
            &format!("what an interrupted run did could not be recorded: {e}"),
        );
        return;
    }
    for i in drop {
        if let Err(e) = app.0.cover_store.drop_leads(&record.run_id, i) {
            app.log().warn(
                LOG_TARGET,
                &format!("unused recovery information could not be removed: {e}"),
            );
        }
    }
}

/// At start: every run that was under way is interrupted and never continued,
/// and every album left in between is read back.
pub(crate) fn at_start(app: &App) {
    let now = app.now_iso();
    let guard = app.gate().begin_work();
    let conn = musaic_db::open_connection(app.db_path()).ok();
    if let Some(conn) = &conn
        && let Err(e) = cover_runs::interrupt_unfinished(conn, &now)
    {
        app.log().warn(
            LOG_TARGET,
            &format!("interrupted cover lists could not be ended: {e}"),
        );
    }
    let store = app.0.cover_store.clone();
    let _edit = store.edit();
    for mut record in store.runs() {
        if record.info.state == Progress::Running {
            record.info.state = Progress::Interrupted;
            record.info.reason = Some(Reason::Interrupted.as_str().to_string());
            record.info.ended_at = Some(now.clone());
            for a in &mut record.albums {
                if a.state == AlbumState::Pending {
                    a.state = AlbumState::NotWritten;
                    a.reason = record.info.reason.clone();
                }
            }
            if let Err(e) = store.save(&record) {
                app.log().error(
                    LOG_TARGET,
                    &format!("an interrupted cover run could not be recorded: {e}"),
                );
            }
        }
        // An approval cut short left its list waiting beside the record.
        if let Some(conn) = &conn
            && let Err(e) =
                cover_runs::set_state(conn, &record.run_id, RunState::Interrupted, None, &now)
        {
            app.log().warn(
                LOG_TARGET,
                &format!("an interrupted cover list could not be ended: {e}"),
            );
        }
        albums(app, &mut record, None);
        // A stop between saying so and removing the files leaves some behind.
        if record.info.discarded
            && let Err(e) = store.discard(&mut record)
        {
            app.log().warn(
                LOG_TARGET,
                &format!("discarded recovery information could not be removed: {e}"),
            );
        }
    }
    drop(guard);
}
