//! Reading back what an interrupted run or restore did (spec 021, FR-021). What
//! was done is read from the files, never assumed from the record, and no
//! recorded write is carried out again. No track and no cover image is written
//! or removed here: the one thing removed is a temporary file the interrupted
//! write left beside a track it was rewriting.

use std::collections::BTreeMap;
use std::path::Path;

use musaic_db::cover_runs::{self, Reason, RunState};
use musaic_db::renames::rename_plan_row;
use musaic_fsops::conversion_log::{self, Record};
use musaic_services::cover_record::{AlbumRecord, AlbumState, FileState, Progress, RunRecord};
use musaic_services::cover_write::{Found, inspect, inspect_restore};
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

/// The album at `a`, left in between: what its files say now. One whose folder
/// cannot be listed is left as it is: that says nothing about its files.
pub(crate) fn album(record: &mut RunRecord, a: usize) -> bool {
    let album = &record.albums[a];
    let writing = album.state == AlbumState::Writing;
    if !writing && album.state != AlbumState::Restoring {
        return false;
    }
    if std::fs::read_dir(&album.path).is_err() {
        return false;
    }
    remove_leftovers(album);
    let seen = if writing {
        inspect(album)
    } else {
        inspect_restore(record, a)
    };
    let album = &mut record.albums[a];
    let ours = seen.sidecar == Some(Found::Written);
    // Something of the write is, or may have been, on the disk.
    let mut wrote = ours;
    let mut as_written = ours;
    // A merged album's cover file says nothing about its tracks.
    let mut all_written = ours || album.merged;
    let mut all_before = !ours && seen.sidecar != Some(Found::Different);
    for (file, (name, found)) in album.files.iter_mut().zip(&seen.files) {
        file.name.clone_from(name);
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
            Found::Missing => file.state = FileState::LeftMissing,
            Found::Copies => file.state = FileState::LeftCopies,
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
    for i in 0..record.albums.len() {
        if only.is_some_and(|only| !only.contains(&i)) {
            continue;
        }
        let ids = [record.albums[i].album_id.clone()];
        // Whoever has the album is at work on it.
        let Some(_slot) = app.gate().cover_album_slot(&[&ids[0]]) else {
            continue;
        };
        if album(record, i) {
            changed = true;
            record.info.refresh_owed = true;
            if matches!(
                record.albums[i].state,
                AlbumState::NotWritten | AlbumState::Restored
            ) {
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

/// Where an album of a record is now.
#[derive(Clone)]
struct Whereabouts {
    id: String,
    path: String,
    merged: bool,
}

/// Whether every file the conversion lists for the member is in the
/// destination and none is in the member's folder: what the fold of the rows
/// asks for before it is done.
fn all_gathered(log: &Record, member: &str, destination: &Path) -> bool {
    let mut files = log.files.iter().filter(|f| f.album_id == member).peekable();
    files.peek().is_some()
        && files.all(|f| destination.join(&f.new_name).is_file())
        && log
            .members
            .iter()
            .filter(|m| m.album_id == member)
            .all(|m| musaic_scan::list_flacs(Path::new(&m.folder)).is_empty())
}

/// Which album the entry at `a` is, when the record names another than what is
/// stored says: the process ended between a rename or a merge and its event.
/// `None` when they agree or when it cannot be told.
fn moved_unheard(
    conn: &rusqlite::Connection,
    logs: &Path,
    record: &RunRecord,
    a: &AlbumRecord,
) -> musaic_db::Result<Option<Whereabouts>> {
    let path_of = |id: &str| -> musaic_db::Result<Option<String>> {
        Ok(rename_plan_row(conn, id)?.and_then(|r| r.path))
    };
    let gathered = conversion_log::last_gathering(logs, &a.album_id, &record.info.approved_at);
    // The run's own row of the album moved in the transaction of the rename.
    let listed = match a.position {
        None => None,
        Some(at) => cover_runs::albums(conn, &record.run_id)?
            .into_iter()
            .find(|row| row.position == at)
            .and_then(|row| row.album_id),
    };
    if let Some(id) = listed {
        if id == a.album_id {
            return Ok(None);
        }
        let Some(path) = path_of(&id)? else {
            return Ok(None);
        };
        // Rows a restore of the database brought back can be older than the
        // record: then the folders have to say the same.
        let same_database = musaic_db::delegated_work::epoch(conn)? == record.library.epoch;
        let certain = same_database
            || (path_of(&a.album_id)?.is_none()
                && Path::new(&path).is_dir()
                && (!Path::new(&a.path).exists()
                    || same_file::is_same_file(&path, &a.path).unwrap_or(false)));
        return Ok(certain.then_some(Whereabouts {
            id,
            path,
            merged: gathered
                .is_some_and(|log| log.finished_at.is_none() || log.folded(&a.album_id)),
        }));
    }
    // A merge leaves the row without an album when the run lists the survivor
    // too, as a removal does: the conversion's record tells them apart.
    let Some(log) = gathered else {
        return Ok(None);
    };
    if path_of(&a.album_id)?.is_some() {
        return Ok(None);
    }
    let mut ids = vec![log.album_id_before.clone(), log.album_id_expected.clone()];
    ids.extend(log.album_id_after.clone());
    ids.sort();
    ids.dedup();
    let mut found = Vec::new();
    for id in ids {
        if let Some(path) = path_of(&id)? {
            found.push((id, path));
        }
    }
    // Neither name, or both: not known.
    let [(id, path)] = &found[..] else {
        return Ok(None);
    };
    let certain = log.folded(&a.album_id)
        || (log.finished_at.is_none() && all_gathered(&log, &a.album_id, Path::new(path)));
    Ok(certain.then(|| Whereabouts {
        id: id.clone(),
        path: path.clone(),
        merged: true,
    }))
}

/// Have the record name its albums as the library does. The events of renames
/// and merges do this as they happen; what a stop kept from being announced is
/// settled here, from stored state alone, so that doing it again changes
/// nothing. An album that cannot be told stays as it is, and a restore of it
/// says that the library has no such album.
fn follow_unheard(app: &App, conn: &rusqlite::Connection, record: &mut RunRecord) {
    let logs = musaic_services::multi_disc_convert::log_dir(app.config_dir());
    // By the id the record has: the discs merged into an album follow it,
    // whether or not a row of their own says so.
    let mut now = BTreeMap::new();
    for a in &record.albums {
        match moved_unheard(conn, &logs, record, a) {
            Ok(Some(found)) => {
                now.insert(a.album_id.clone(), found);
            }
            Ok(None) => {}
            Err(e) => app.log().warn(
                LOG_TARGET,
                &format!("an album of a cover run could not be looked up: {e}"),
            ),
        }
    }
    if now.is_empty() {
        return;
    }
    for a in &mut record.albums {
        if let Some(found) = now.get(&a.album_id).cloned() {
            a.follow(&found.id, &found.path, found.merged);
        }
    }
    if let Err(e) = app.0.cover_store.save(record) {
        app.log().error(
            LOG_TARGET,
            &format!("a cover run record could not follow its albums: {e}"),
        );
    }
}

/// At start: every run that was under way is interrupted and never continued,
/// and every album left in between is read back. First each record is made to
/// name its albums as the library does.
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
        // First: what is read back below is read in the album's folder.
        if let Some(conn) = &conn {
            follow_unheard(app, conn, &mut record);
        }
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
