//! The consent to the cover rule, held against what holds now (spec 021). The
//! file and its states are `musaic_services::cover_consent`; here are the lock
//! over it and the lapses the app writes: a restore, another library folder, a
//! change to Manual, a change of the rule.
//!
//! Lock order, for whoever takes more than one: the work gate, an album's
//! slot and the database file's lock (in either order: a slot is never waited
//! for), the record store's edit lock, this lock. A restore takes this lock
//! while it holds the file's for writing, so nobody waits for the file with
//! this one held. It is never held together
//! with the automation rule's, and never over a lookup, a download or a
//! publication. The approved run holds it over one album's write, so that once
//! a pause, a withdrawal or a lapse has returned, nothing more is written.

pub(crate) mod prepare;
pub(crate) mod reconcile;
pub(crate) mod restore;
pub(crate) mod run;

use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use musaic_db::cover_runs::{self, CoverRunOwed, RunState, SkipReason};
use musaic_events::Event;
use musaic_services::cover_consent::{
    self as consent, Binding, LapsedReason, State, Status, Stored,
};
use musaic_services::cover_rule;
use musaic_services::cover_write::Point;
use musaic_services::settings_patch::CleanupMode;

use crate::App;
use crate::ops::OpError;

/// The name `SettingsChanged` carries for a change of the consent.
pub(crate) const SETTING: &str = "cover_rule";
const LOG_TARGET: &str = "musaic.covers";

/// Where an approved run or a restore is, for a test to look or to stop it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverPoint {
    /// About to take the next album of a run.
    Turn(String),
    /// A recorded point of an album's write.
    Write(String, Point),
    /// An album's write is recorded and not yet announced.
    Written(String),
    /// A recorded point of a restore.
    Restore(String, Point),
}

/// Called at each [`CoverPoint`]; `false` stops there, as a process that died
/// would.
pub type CoverHook = Arc<dyn Fn(&CoverPoint) -> bool + Send + Sync>;

/// Reads the free space of the volume a folder is on.
pub type FreeSpace = Arc<dyn Fn(&std::path::Path) -> std::io::Result<u64> + Send + Sync>;

/// The lock over the consent file.
#[derive(Debug, Default)]
pub(crate) struct Choice(Mutex<()>);

impl Choice {
    pub(crate) fn lock(&self) -> MutexGuard<'_, ()> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn same_folder(a: &str, b: &str) -> bool {
    same_file::is_same_file(a, b).unwrap_or(a == b)
}

fn binding(app: &App, library: Option<&str>) -> Result<Binding, OpError> {
    let conn = musaic_db::open_connection(app.db_path())?;
    Ok(Binding {
        epoch: musaic_db::delegated_work::epoch(&conn)?,
        library_path: library.map(str::to_owned),
        intelligent: consent::mode_allows(CleanupMode::read(&conn)?),
        rule: cover_rule::rule_ref(),
    })
}

/// The file, and what it counts as now. Writes nothing.
pub(crate) fn effective(app: &App, library: Option<&str>) -> Result<(Stored, Status), OpError> {
    let stored = consent::load(app.config_dir());
    let status = consent::effective(&stored, &binding(app, library)?, same_folder);
    Ok((stored, status))
}

pub(crate) fn publish_change(app: &App) {
    app.bus().publish(&Event::SettingsChanged {
        keys: vec![SETTING.to_owned()],
    });
}

fn internal(e: std::io::Error) -> OpError {
    OpError::internal(e.to_string())
}

/// Lapse the consent because Manual is being chosen.
pub(crate) fn lapse_for_mode(app: &App) -> Result<(), OpError> {
    let lapsed = {
        let _lock = app.0.covers.lock();
        consent::lapse(app.config_dir(), LapsedReason::ModeChanged).map_err(internal)?
    };
    if lapsed {
        end_lists(app);
        publish_change(app);
    }
    Ok(())
}

/// The run `run_id` moved.
pub(crate) fn report(app: &App, run_id: &str) {
    app.bus().publish(&Event::CoverRuleChanged {
        run_id: run_id.to_owned(),
    });
}

/// End the lists not yet approved whose consent is gone, and say so. An
/// approved run is ended by its own thread.
pub(crate) fn end_lists(app: &App) {
    end_waiting(app).iter().for_each(|id| report(app, id));
}

/// [`end_lists`] without the reports: the ids. Decided from the stored lists
/// and the consent file alone, so that whatever kept it from being done, the
/// next [`check`] does it. A failure is only logged: an approval checks the
/// consent again.
pub(crate) fn end_waiting(app: &App) -> Vec<String> {
    let ended = || -> Result<Vec<String>, OpError> {
        let conn = musaic_db::open_connection(app.db_path())?;
        let runs = cover_runs::list(&conn)?;
        // Read after the lists: one prepared under the consent that holds now
        // (given while this one's end was on its way) is not ended.
        let current = match consent::load(app.config_dir()) {
            Stored::Consent(c) if c.state != State::Lapsed => Some(c.consent_id),
            // Not known is not withdrawn.
            Stored::Unreadable => return Ok(Vec::new()),
            _ => None,
        };
        let mut ended = Vec::new();
        for run in runs {
            if current.as_deref() == Some(run.consent_id.as_str()) {
                continue;
            }
            if matches!(
                run.state,
                RunState::Owed | RunState::Evaluating | RunState::AwaitingApproval
            ) && cover_runs::set_state(
                &conn,
                &run.id,
                RunState::Skipped,
                Some(SkipReason::Lapsed),
                &app.now_iso(),
            )? {
                ended.push(run.id);
            }
        }
        Ok(ended)
    };
    ended().unwrap_or_else(|e| {
        app.log().error(
            LOG_TARGET,
            &format!("the waiting cover lists could not be ended: {e:?}"),
        );
        Vec::new()
    })
}

/// Write the lapse a consent is due, against the configured folder, and end
/// the lists whose consent is gone, also those a withdrawal left when the
/// process ended before it had ended them. A failure is only logged: every
/// read of the status computes the same again.
pub(crate) fn check(app: &App) {
    let lapsed = || -> Result<bool, OpError> {
        let _lock = app.0.covers.lock();
        let (stored, status) = effective(app, app.library_dir().as_deref())?;
        match (stored, status) {
            (Stored::Consent(c), Status::Lapsed(reason)) if c.state != State::Lapsed => {
                consent::lapse(app.config_dir(), reason).map_err(internal)
            }
            _ => Ok(false),
        }
    };
    match lapsed() {
        Ok(true) => {
            end_lists(app);
            publish_change(app);
        }
        Ok(false) => end_lists(app),
        Err(e) => app.log().error(
            LOG_TARGET,
            &format!("the cover rule's consent could not be checked: {e:?}"),
        ),
    }
}

/// Whether a scan of `library` that commits now is owed a list.
fn owed(app: &App, library: &str) -> Option<CoverRunOwed> {
    check(app);
    let _lock = app.0.covers.lock();
    let (stored, status) = effective(app, Some(library)).ok()?;
    let Stored::Consent(consent) = stored else {
        return None;
    };
    let skipped = match status {
        Status::Active => None,
        Status::Paused => Some(SkipReason::Paused),
        _ => return None,
    };
    Some(CoverRunOwed {
        consent_id: consent.consent_id,
        skipped,
    })
}

/// Have every desktop scan record the list it owes.
pub(crate) fn wire(app: &App) {
    let weak = Arc::downgrade(&app.0);
    app.0.scan.set_covers_owed(Arc::new(move |library| {
        weak.upgrade().and_then(|inner| owed(&App(inner), library))
    }));
}

/// The library folder as runs hold it in the database.
pub(crate) fn resolved(library: &str) -> String {
    musaic_scan::py_resolve(std::path::Path::new(library))
        .to_string_lossy()
        .into_owned()
}

/// The albums nothing else may be done with now: what a conversion, a save or
/// an unfinished cover write holds, and the members of a running batch, which
/// it writes one at a time.
pub(crate) fn held_with_batches(app: &App) -> musaic_services::scan::HeldAlbums {
    let mut held = app.held_albums();
    for batch in app.0.batch_records.list() {
        if batch.header.state == musaic_services::batch_record::BatchState::Running {
            held.ids
                .extend(batch.header.members.iter().map(|m| m.album_id.clone()));
        }
    }
    held
}

/// Remove the kept images that no list and no record names any more. While
/// one is being fetched this does nothing: it is not named yet, and what is
/// left is removed the next time.
pub(crate) fn clean_images(app: &App, conn: &rusqlite::Connection) {
    let _images = match app.0.cover_preparer.images.try_lock() {
        Ok(images) => images,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    let cleaned = || -> Result<(), OpError> {
        let mut keep = std::collections::BTreeSet::new();
        for run in cover_runs::list(conn)? {
            keep.extend(
                cover_runs::albums(conn, &run.id)?
                    .into_iter()
                    .filter_map(|a| a.image_sha256),
            );
        }
        for record in app.0.cover_store.runs() {
            keep.extend(record.albums.into_iter().map(|a| a.image_sha256));
        }
        musaic_services::cover_images::ImageStore::new(app.config_dir())
            .remove_unreferenced(&keep)
            .map_err(internal)?;
        Ok(())
    };
    if let Err(e) = cleaned() {
        app.log().warn(
            LOG_TARGET,
            &format!("unused cover images could not be removed: {e:?}"),
        );
    }
}
