//! The collector's consent to research after scans (spec 019), held against
//! what is true now.
//!
//! One lock owns the file (`musaic_services::research_consent`), so a pause
//! and a new consent never overwrite each other. Reading the state computes a
//! pause and writes nothing; [`pause_if_changed`] writes it, and is called
//! whenever what was agreed to may have changed: a pairing or its rights, the
//! library folder, a restore, the app's start, a scan about to be saved.

use std::sync::{Arc, Mutex, MutexGuard};

use musaic_commands::PermissionKind;
use musaic_db::scan_dispatches::{Research, SkipReason};
use musaic_events::{AgentWhat, Event, EventKind, Subscriber, Topic};
use musaic_services::research_consent::{
    self as consent, Binding, Consent, Grant, PausedReason, State, Stored,
};
use sha2::{Digest, Sha256};

mod dispatch;

pub use dispatch::{DispatchHook, DispatchPoint, DispatchTiming};
pub(crate) use dispatch::{Dispatcher, subscribe};

use crate::App;
use crate::agent::Assistant;
use crate::ops::OpError;

/// The name `SettingsChanged` carries for this preference.
pub(crate) const SETTING: &str = "research_after_scan";

/// The lock over the consent file.
#[derive(Debug, Default)]
pub(crate) struct Choice(Mutex<()>);

impl Choice {
    fn lock(&self) -> MutexGuard<'_, ()> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The file, and whether it still holds.
pub(crate) struct Effective {
    pub stored: Stored,
    /// Why a consent that is on no longer holds; the file may not say so yet.
    pub lapsed: Option<PausedReason>,
    /// The assistants that may take research now, by id.
    pub eligible: Vec<Assistant>,
}

fn eligible(app: &App) -> Result<(String, Vec<Assistant>), OpError> {
    let conn = musaic_db::open_connection(app.db_path())?;
    let mut all = crate::agent::assistants(app, &conn)?;
    all.retain(|a| a.may_take_work);
    all.sort_by(|a, b| a.pairing_id.cmp(&b.pairing_id));
    Ok((musaic_db::delegated_work::epoch(&conn)?, all))
}

/// What the collector saw when they agreed: the eligible set, as one string.
pub(crate) fn fingerprint(eligible: &[Assistant]) -> String {
    let ids: Vec<&str> = eligible.iter().map(|a| a.pairing_id.as_str()).collect();
    Sha256::digest(ids.join("\n"))
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn same_folder(a: &str, b: &str) -> bool {
    same_file::is_same_file(a, b).unwrap_or(a == b)
}

/// The consent held against the library folder `library` and the assistants
/// of now. Writes nothing.
pub(crate) fn effective(app: &App, library: Option<&str>) -> Result<Effective, OpError> {
    let stored = consent::load(app.config_dir());
    let (epoch, eligible) = eligible(app)?;
    let lapsed = match &stored {
        Stored::Consent(c) if c.state == State::On => consent::difference(
            c,
            &Binding {
                epoch,
                library_path: library.map(str::to_owned),
                assistants: eligible.iter().map(|a| a.pairing_id.clone()).collect(),
            },
            same_folder,
        ),
        _ => None,
    };
    Ok(Effective {
        stored,
        lapsed,
        eligible,
    })
}

/// Write the pause a consent is due, and say that it changed. The answer is
/// what holds afterwards.
pub(crate) fn pause_if_changed(app: &App, library: Option<&str>) -> Result<Effective, OpError> {
    let (now, paused) = {
        let _lock = app.0.research_choice.lock();
        let mut now = effective(app, library)?;
        let paused = match now.lapsed {
            Some(reason) => {
                let written = consent::pause(app.config_dir(), reason, &app.now_iso())
                    .map_err(|e| OpError::internal(e.to_string()))?;
                now.stored = consent::load(app.config_dir());
                now.lapsed = None;
                written
            }
            None => false,
        };
        (now, paused)
    };
    // After the lock: a subscriber may read the preference.
    if paused {
        publish_change(app);
    }
    Ok(now)
}

pub(crate) fn publish_change(app: &App) {
    app.bus().publish(&Event::SettingsChanged {
        keys: vec![SETTING.to_owned()],
    });
}

/// Record `eligible` as agreed for `library`, unless the consent in force is
/// for exactly that. `true` when it wrote.
pub(crate) fn agree(app: &App, library: &str, eligible: &[Assistant]) -> Result<bool, OpError> {
    let _lock = app.0.research_choice.lock();
    let held = effective(app, Some(library))?;
    if matches!(&held.stored, Stored::Consent(c) if c.state == State::On) && held.lapsed.is_none() {
        return Ok(false);
    }
    let (epoch, _) = self::eligible(app)?;
    let rights: Vec<String> = [PermissionKind::LibraryRead, PermissionKind::ProposalSubmit]
        .iter()
        .map(|k| k.as_str().to_owned())
        .collect();
    let assistants = eligible
        .iter()
        .map(|a| Grant {
            pairing_id: a.pairing_id.clone(),
            rights: rights.clone(),
        })
        .collect();
    let agreed = Consent::new(
        crate::agent::delegation::uuid(),
        app.now_iso(),
        library.to_owned(),
        epoch,
        assistants,
    );
    consent::save(app.config_dir(), &agreed).map_err(|e| OpError::internal(e.to_string()))?;
    Ok(true)
}

/// Turn it off. `true` when there was something to remove.
pub(crate) fn withdraw(app: &App) -> Result<bool, OpError> {
    let _lock = app.0.research_choice.lock();
    let was = consent::load(app.config_dir());
    consent::delete(app.config_dir()).map_err(|e| OpError::internal(e.to_string()))?;
    Ok(was != Stored::Off)
}

/// What a scan about to save `library` records for its new albums. Any
/// failure to tell counts as off: nothing is owed on a guess.
fn owed(app: &App, library: &str) -> Research {
    match pause_if_changed(app, Some(library)) {
        Ok(Effective {
            stored: Stored::Consent(c),
            ..
        }) => match c.state {
            State::On => Research::Owed {
                consent_id: c.consent_id,
            },
            State::Paused => Research::Skipped(SkipReason::Paused),
        },
        Ok(_) => Research::Skipped(SkipReason::Off),
        Err(e) => {
            app.log().error(
                LOG_TARGET,
                &format!("research after scans could not be read: {e:?}"),
            );
            Research::Skipped(SkipReason::Off)
        }
    }
}

const LOG_TARGET: &str = "musaic.research_after_scan";

/// [`pause_if_changed`] against the configured folder, a failure only logged:
/// the status read and the next scan compute the same again.
pub(crate) fn check(app: &App) {
    if let Err(e) = pause_if_changed(app, app.library_dir().as_deref()) {
        app.log().error(
            LOG_TARGET,
            &format!("research after scans could not be checked: {e:?}"),
        );
    }
}

/// Watch for changed assistants, answer each scan before it saves, and find
/// what changed while the app was closed. Called while the app is built,
/// before anything can start a scan.
pub(crate) fn wire(app: &App) {
    let weak = Arc::downgrade(&app.0);
    app.0.bus.register(
        Topic::Kind(EventKind::AgentStateChanged),
        Subscriber::from_fn(move |event| {
            if let (
                Some(inner),
                Event::AgentStateChanged {
                    what: AgentWhat::Pairings,
                    ..
                },
            ) = (weak.upgrade(), event)
            {
                check(&App(inner));
            }
            Ok(())
        })
        .name("research_after_scan"),
    );
    let weak = Arc::downgrade(&app.0);
    app.0.scan.set_research_owed(Arc::new(move |library| {
        weak.upgrade()
            .map_or(Research::Skipped(SkipReason::Off), |inner| {
                owed(&App(inner), library)
            })
    }));
    check(app);
}
