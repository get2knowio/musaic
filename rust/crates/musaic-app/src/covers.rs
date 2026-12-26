//! The consent to the cover rule, held against what holds now (spec 021). The
//! file and its states are `musaic_services::cover_consent`; here are the lock
//! over it and the lapses the app writes: a restore, another library folder, a
//! change to Manual, a change of the rule.
//!
//! Lock order, for whoever takes more than one: the work gate, an album's
//! slot, this lock. It is never held together with the automation rule's, and
//! never over a lookup, a download or a publication.

use std::sync::{Mutex, MutexGuard};

use musaic_events::Event;
use musaic_services::cover_consent::{
    self as consent, Binding, LapsedReason, State, Status, Stored,
};
use musaic_services::cover_rule;
use musaic_services::settings_patch::CleanupMode;

use crate::App;
use crate::ops::OpError;

/// The name `SettingsChanged` carries for a change of the consent.
pub(crate) const SETTING: &str = "cover_rule";
const LOG_TARGET: &str = "musaic.covers";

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
        publish_change(app);
    }
    Ok(())
}

/// Write the lapse a consent is due, against the configured folder. A failure
/// is only logged: every read of the status computes the same again.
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
        Ok(true) => publish_change(app),
        Ok(false) => {}
        Err(e) => app.log().error(
            LOG_TARGET,
            &format!("the cover rule's consent could not be checked: {e:?}"),
        ),
    }
}
