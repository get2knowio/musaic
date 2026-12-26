//! The automation rule's consent (spec 020): its status, what activating it
//! would cover, and activating, pausing, resuming and withdrawing it. Nothing
//! here looks anything up or changes an album.

use musaic_services::automation_consent::{self as consent, Consent, Status as Consented, Stored};
use musaic_services::automation_rule::{self, Exclusion};
use musaic_services::settings_patch::CleanupMode;
use sha2::{Digest, Sha256};

pub use musaic_services::automation_consent::LapsedReason;

use crate::App;
use crate::automation::{effective, publish_change};
use crate::ops::{Details, OpError};

/// The rule this build carries out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub id: &'static str,
    pub version: u32,
    pub name: &'static str,
}

const RULE: Rule = Rule {
    id: automation_rule::RULE_ID,
    version: automation_rule::RULE_VERSION,
    name: automation_rule::RULE_NAME,
};

/// Why the rule cannot be offered here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnavailableReason {
    /// What the collector or the rule confirmed cannot be told apart from
    /// what was only looked up.
    IdentityUnclear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleStatus {
    /// Another cleanup mode is chosen.
    Off,
    Unavailable(UnavailableReason),
    NotActivated,
    Active,
    Paused,
    Lapsed(LapsedReason),
    /// The consent file says nothing this build can read.
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub mode: CleanupMode,
    pub rule: Rule,
    pub status: RuleStatus,
    /// When the consent in the file was given.
    pub activated_at: Option<String>,
    /// Research after scans is on: the one way an assistant would be asked
    /// about what the rule leaves.
    pub research_after_scan: bool,
}

/// The albums the rule would not look at, each counted once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Excluded {
    pub confirmed: usize,
    pub rejected: usize,
    pub prior_decision: usize,
    pub open_request: usize,
    pub missing: usize,
    pub held: usize,
}

/// What activating would cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub rule: Rule,
    /// Of the rule, the library and the mode, not of the counts.
    pub digest: String,
    pub eligible: usize,
    pub excluded: Excluded,
    pub timing: Vec<&'static str>,
    pub effects: Vec<&'static str>,
    pub never: Vec<&'static str>,
    pub lookups: Vec<&'static str>,
    pub stops: Vec<&'static str>,
}

fn refused(reason: &'static str, message: &str) -> OpError {
    OpError::Conflict {
        message: message.to_owned(),
        details: Some(Details::Automation { reason }),
    }
}

fn internal(e: std::io::Error) -> OpError {
    OpError::internal(e.to_string())
}

/// The `automation` operations.
pub struct Automation<'a> {
    pub(super) app: &'a App,
}

impl Automation<'_> {
    fn conn(&self) -> Result<rusqlite::Connection, OpError> {
        Ok(musaic_db::open_connection(self.app.db_path())?)
    }

    /// Where the rule stands. Writes nothing.
    pub fn status(&self) -> Result<Status, OpError> {
        let app = self.app;
        let conn = self.conn()?;
        let mode = CleanupMode::read(&conn)?;
        let library = app.library_dir();
        let research_after_scan = {
            let held = crate::research_after_scan::effective(app, library.as_deref())?;
            matches!(&held.stored,
                musaic_services::research_consent::Stored::Consent(c)
                    if c.state == musaic_services::research_consent::State::On)
                && held.lapsed.is_none()
        };
        let (stored, consented) = effective(app, library.as_deref())?;
        let status = if mode != CleanupMode::Intelligent {
            RuleStatus::Off
        } else if !musaic_db::release_confirmations::consistent(&conn).unwrap_or(false) {
            RuleStatus::Unavailable(UnavailableReason::IdentityUnclear)
        } else {
            match consented {
                Consented::NotActivated => RuleStatus::NotActivated,
                Consented::Active => RuleStatus::Active,
                Consented::Paused => RuleStatus::Paused,
                Consented::Lapsed(reason) => RuleStatus::Lapsed(reason),
                Consented::Unreadable => RuleStatus::Unreadable,
            }
        };
        let activated_at = match stored {
            Stored::Consent(c) if status != RuleStatus::Off => Some(c.activated_at),
            _ => None,
        };
        Ok(Status {
            mode,
            rule: RULE,
            status,
            activated_at,
            research_after_scan,
        })
    }

    fn digest(&self, library: &str) -> Result<String, OpError> {
        let conn = self.conn()?;
        let text = format!(
            "{}\n{library}\n{}\n{}",
            automation_rule::rule_ref().digest,
            musaic_db::delegated_work::epoch(&conn)?,
            CleanupMode::read(&conn)?.code(),
        );
        Ok(Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }

    /// What activating would cover. Reads the database and the records of
    /// unfinished work; no lookup, nothing written.
    pub fn preview(&self) -> Result<Preview, OpError> {
        let app = self.app;
        let library = musaic_services::library_ops::configured_library(app.library_dir())?;
        let held = crate::app::held(
            &musaic_services::multi_disc_convert::log_dir(app.config_dir()),
            &app.0.saves,
            Some(&library),
        );
        let albums =
            automation_rule::exclusions(&self.conn()?, &library, None, &held, &app.now_iso())?;
        let mut eligible = 0;
        let mut excluded = Excluded::default();
        for why in albums.into_values() {
            let count = match why {
                None => &mut eligible,
                Some(Exclusion::CollectorChoice | Exclusion::EarlierConfirmation) => {
                    &mut excluded.confirmed
                }
                Some(Exclusion::Rejected) => &mut excluded.rejected,
                Some(Exclusion::PriorDecision) => &mut excluded.prior_decision,
                Some(Exclusion::OpenRequest | Exclusion::AwaitingApproval) => {
                    &mut excluded.open_request
                }
                Some(Exclusion::Missing) => &mut excluded.missing,
                Some(Exclusion::Held) => &mut excluded.held,
            };
            *count += 1;
        }
        Ok(Preview {
            rule: RULE,
            digest: self.digest(&library)?,
            eligible,
            excluded,
            timing: automation_rule::TIMING.to_vec(),
            effects: automation_rule::EFFECTS.to_vec(),
            never: automation_rule::NEVER.to_vec(),
            lookups: automation_rule::LOOKUPS.to_vec(),
            stops: automation_rule::STOPS.to_vec(),
        })
    }

    /// Agree to the rule as the preview with `digest` showed it. Refused
    /// while a restore runs, outside the mode, without a library folder, when
    /// the rule is unavailable, and when the rule or the library is not the
    /// one previewed. Changes no album and looks nothing up.
    pub fn activate(&self, digest: &str) -> Result<Status, OpError> {
        let app = self.app;
        let _guard = app
            .gate()
            .begin_work()
            .map_err(|_| refused("restore_running", "A restore is running."))?;
        {
            let _lock = app.0.automation.lock();
            let conn = self.conn()?;
            if CleanupMode::read(&conn)? != CleanupMode::Intelligent {
                return Err(refused(
                    "not_intelligent_mode",
                    "Choose Intelligent automation first.",
                ));
            }
            let library = musaic_services::library_ops::configured_library(app.library_dir())
                .map_err(|_| refused("no_library", "No library folder is available."))?;
            if !musaic_db::release_confirmations::consistent(&conn).unwrap_or(false) {
                return Err(refused(
                    "unavailable",
                    "The rule cannot be offered for this library.",
                ));
            }
            if self.digest(&library)? != digest {
                return Err(refused(
                    "preview_changed",
                    "What would be activated has changed. Look at it again.",
                ));
            }
            let agreed = Consent::new(
                crate::agent::delegation::uuid(),
                app.now_iso(),
                library,
                musaic_db::delegated_work::epoch(&conn)?,
                automation_rule::rule_ref(),
            );
            consent::save(app.config_dir(), &agreed).map_err(internal)?;
        }
        publish_change(app);
        self.status()
    }

    /// Change the consent under its lock, if it counts as `from` now.
    fn change(
        &self,
        from: Consented,
        refusal: (&'static str, &str),
        change: fn(&std::path::Path) -> std::io::Result<bool>,
    ) -> Result<Status, OpError> {
        let app = self.app;
        {
            let _lock = app.0.automation.lock();
            let (_, status) = effective(app, app.library_dir().as_deref())?;
            if status != from || !change(app.config_dir()).map_err(internal)? {
                return Err(refused(refusal.0, refusal.1));
            }
        }
        publish_change(app);
        self.status()
    }

    pub fn pause(&self) -> Result<Status, OpError> {
        self.change(
            Consented::Active,
            ("not_active", "The rule is not active."),
            consent::pause,
        )
    }

    /// A paused consent only: a lapsed one needs activating again.
    pub fn resume(&self) -> Result<Status, OpError> {
        self.change(
            Consented::Paused,
            ("not_paused", "The rule is not paused."),
            consent::resume,
        )
    }

    /// Withdraw the consent, whatever state it is in.
    pub fn deactivate(&self) -> Result<Status, OpError> {
        let removed = {
            let _lock = self.app.0.automation.lock();
            consent::delete(self.app.config_dir()).map_err(internal)?
        };
        if removed {
            publish_change(self.app);
        }
        self.status()
    }
}
