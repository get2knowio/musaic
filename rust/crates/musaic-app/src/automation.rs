//! The consent to the automation rule, held against what holds now (spec 020).
//! The file and its states are `musaic_services::automation_consent`; here are
//! the lock over it and the lapses the app writes: a restore, another library
//! folder, leaving the mode, a change of the rule.
//!
//! Lock order, for whoever takes more than one: the work gate, an album's
//! slot, this lock. It is never held over a lookup or a publication.

mod run;

use std::sync::{Arc, Mutex, MutexGuard};

use musaic_db::automation_runs::{ScanRunOwed, SkipReason};

use musaic_events::Event;
use musaic_services::automation_consent::{self as consent, Binding, State, Status, Stored};
use musaic_services::automation_rule;
use musaic_services::settings_patch::CleanupMode;

use crate::App;
use crate::ops::OpError;
pub(crate) use run::{Host, Pass, Runner, refresh};

/// The name `SettingsChanged` carries for a change of the consent.
pub(crate) const SETTING: &str = "automation";
const LOG_TARGET: &str = "musaic.automation";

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
        intelligent: CleanupMode::read(&conn)? == CleanupMode::Intelligent,
        rule: automation_rule::rule_ref(),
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

/// Write the lapse a consent is due, against the configured folder. A failure
/// is only logged: every read of the status computes the same again.
pub(crate) fn check(app: &App) {
    let lapsed = || -> Result<bool, OpError> {
        let _lock = app.0.automation.lock();
        let (stored, status) = effective(app, app.library_dir().as_deref())?;
        match (stored, status) {
            (Stored::Consent(c), Status::Lapsed(reason)) if c.state != State::Lapsed => {
                consent::lapse(app.config_dir(), reason)
                    .map_err(|e| OpError::internal(e.to_string()))
            }
            _ => Ok(false),
        }
    };
    match lapsed() {
        Ok(true) => publish_change(app),
        Ok(false) => {}
        Err(e) => app.log().error(
            LOG_TARGET,
            &format!("the automation consent could not be checked: {e:?}"),
        ),
    }
}

/// Whether a scan of `library` that commits now is owed a run of the rule.
fn owed(app: &App, library: &str) -> Option<ScanRunOwed> {
    check(app);
    let _lock = app.0.automation.lock();
    let (stored, status) = effective(app, Some(library)).ok()?;
    let Stored::Consent(consent) = stored else {
        return None;
    };
    let skipped = match status {
        Status::Active => None,
        Status::Paused => Some(SkipReason::Paused),
        _ => return None,
    };
    Some(ScanRunOwed {
        consent_id: consent.consent_id,
        rule_id: automation_rule::stored_rule_id(),
        skipped,
    })
}

/// Have every desktop scan record the run it owes.
pub(crate) fn wire(app: &App) {
    let weak = Arc::downgrade(&app.0);
    app.0.scan.set_automation_owed(Arc::new(move |library| {
        weak.upgrade().and_then(|inner| owed(&App(inner), library))
    }));
}
