//! The cover rule (spec 021): its consent (the status, what activating it
//! would cover, activating, pausing, resuming, withdrawing). No operation here
//! writes a library file: the consent alone writes nothing.

use musaic_db::cover_runs;
use musaic_services::batch_record::BatchState;
use musaic_services::cover_consent::{self as consent, Consent, Status as Consented, Stored};
use musaic_services::cover_eligibility::{self, EligibilityEnv, unfinished_checks};
use musaic_services::cover_images::ImageStore;
use musaic_services::cover_rule::{self as rule, *};
use musaic_services::free_space;
use musaic_services::production::NetCovers;
use musaic_services::settings_patch::CleanupMode;
use sha2::{Digest, Sha256};

pub use musaic_services::cover_eligibility::Assessment;

use crate::App;
use crate::covers::{effective, publish_change};
use crate::ops::{Details, OpError};

/// The rule this build carries out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub id: String,
    pub version: u32,
    pub name: &'static str,
    pub digest: String,
}

fn this_rule() -> Rule {
    let r = rule::rule_ref();
    Rule {
        id: r.id,
        version: r.version,
        name: rule::RULE_NAME,
        digest: r.digest,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleState {
    /// Never activated, or turned off.
    Off,
    Active,
    Paused,
    Lapsed,
    /// Manual is chosen.
    Unavailable,
    /// The consent file says nothing this build can read.
    Unreadable,
}

/// What is kept to restore from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeptRecovery {
    pub bytes: u64,
    pub runs: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub state: RuleState,
    /// `manual` when unavailable; why it lapsed.
    pub reason: Option<&'static str>,
    pub mode: CleanupMode,
    pub rule: Rule,
    /// When the consent in the file was given.
    pub activated_at: Option<String>,
    pub recovery: KeptRecovery,
    /// The lists that wait for an approval.
    pub lists: Vec<String>,
}

/// What activating would cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub rule: Rule,
    /// Of the rule, the library folder and the database.
    pub digest: String,
    pub eligibility: Vec<&'static str>,
    pub evidence: Vec<&'static str>,
    pub effects: Vec<&'static str>,
    pub recovery: Vec<&'static str>,
    pub timing: Vec<&'static str>,
    pub never: Vec<&'static str>,
    pub limits: Vec<&'static str>,
    pub stops: Vec<&'static str>,
    /// Every reason an album is left alone: its code and words.
    pub reasons: Vec<(&'static str, &'static str)>,
    /// The folder under the config dir that recovery information is kept in.
    pub recovery_location: String,
}

/// The folder of the config dir that runs are recorded in.
pub const RECOVERY_DIR: &str = "cover-runs";

fn refused(reason: &'static str, message: &str) -> OpError {
    OpError::Conflict {
        message: message.to_owned(),
        details: Some(Details::CoverRule { reason }),
    }
}

fn internal(e: std::io::Error) -> OpError {
    OpError::internal(e.to_string())
}

fn restoring() -> OpError {
    refused("restore_running", "A restore is running.")
}

fn manual() -> OpError {
    refused("mode_manual", "The rule is not available in Manual mode.")
}

/// The `cover_rule` operations.
pub struct CoverRule<'a> {
    pub(super) app: &'a App,
}

impl CoverRule<'_> {
    fn conn(&self) -> Result<rusqlite::Connection, OpError> {
        Ok(musaic_db::open_connection(self.app.db_path())?)
    }

    fn library(&self) -> Result<String, OpError> {
        musaic_services::library_ops::configured_library(self.app.library_dir())
            .map_err(|_| refused("no_library", "No library folder is available."))
    }

    /// Where the rule stands. Writes nothing.
    pub fn status(&self) -> Result<Status, OpError> {
        let app = self.app;
        let conn = self.conn()?;
        let mode = CleanupMode::read(&conn)?;
        let library = app.library_dir();
        let (stored, consented) = effective(app, library.as_deref())?;
        let (state, reason) = if !consent::mode_allows(mode) {
            (RuleState::Unavailable, Some("manual"))
        } else {
            match consented {
                Consented::NotActivated => (RuleState::Off, None),
                Consented::Active => (RuleState::Active, None),
                Consented::Paused => (RuleState::Paused, None),
                Consented::Lapsed(why) => (RuleState::Lapsed, Some(lapsed_code(why))),
                Consented::Unreadable => (RuleState::Unreadable, None),
            }
        };
        let activated_at = match stored {
            Stored::Consent(c) if state != RuleState::Unavailable => Some(c.activated_at),
            _ => None,
        };
        let lists = match library.as_deref() {
            Some(library) => {
                let resolved = musaic_scan::py_resolve(std::path::Path::new(library))
                    .to_string_lossy()
                    .into_owned();
                cover_runs::waiting(&conn, &resolved)?
                    .into_iter()
                    .map(|r| r.id)
                    .collect()
            }
            None => Vec::new(),
        };
        Ok(Status {
            state,
            reason,
            mode,
            rule: this_rule(),
            activated_at,
            recovery: KeptRecovery::default(),
            lists,
        })
    }

    fn digest(&self, library: &str) -> Result<String, OpError> {
        let text = format!(
            "{}\n{library}\n{}",
            rule::rule_ref().digest,
            musaic_db::delegated_work::epoch(&self.conn()?)?,
        );
        Ok(Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }

    /// What activating would cover. Nothing is written and nothing looked up.
    pub fn preview(&self) -> Result<Preview, OpError> {
        let library = self.library()?;
        Ok(Preview {
            rule: this_rule(),
            digest: self.digest(&library)?,
            eligibility: Eligibility::CODES.to_vec(),
            evidence: Evidence::CODES.to_vec(),
            effects: Effect::CODES.to_vec(),
            recovery: Recovery::CODES.to_vec(),
            timing: Timing::CODES.to_vec(),
            never: Never::CODES.to_vec(),
            limits: Limit::CODES.to_vec(),
            stops: Stop::CODES.to_vec(),
            reasons: rule::reasons(),
            recovery_location: self
                .app
                .config_dir()
                .join(RECOVERY_DIR)
                .to_string_lossy()
                .into_owned(),
        })
    }

    /// Whether `album_id` qualifies now, or why not. Reads the files and may
    /// ask the Cover Art Archive for the release's front image, which it
    /// keeps; writes nothing to the library or the catalog.
    pub fn assess(&self, album_id: &str) -> Result<Assessment, OpError> {
        let app = self.app;
        let conn = self.conn()?;
        let library = self.library()?;
        let resolved = musaic_scan::py_resolve(std::path::Path::new(&library))
            .to_string_lossy()
            .into_owned();
        let mut held = crate::app::held(
            &musaic_services::multi_disc_convert::log_dir(app.config_dir()),
            &app.0.saves,
            Some(&library),
        );
        // A running batch writes its members one at a time.
        for batch in app.0.batch_records.list() {
            if batch.header.state == BatchState::Running {
                held.ids
                    .extend(batch.header.members.iter().map(|m| m.album_id.clone()));
            }
        }
        let checks = unfinished_checks(&conn, &app.0.checks_env, &resolved, (app.0.clock)())
            .map_err(|e| OpError::internal(e.to_string()))?;
        let finished = |id: &str| checks.finished(id);
        let images = ImageStore::new(app.config_dir());
        let covers = NetCovers {
            transport: app.0.transport.clone(),
        };
        let env = EligibilityEnv {
            held: &held,
            checks_finished: &finished,
            images: &images,
            covers: &covers,
            config_dir: app.config_dir(),
            space: &free_space::available,
            open_for_write: &cover_eligibility::open_for_write,
        };
        Ok(cover_eligibility::assess(&conn, album_id, &env)?)
    }

    /// Agree to the rule as the preview with `digest` showed it. Refused
    /// while a restore runs, in Manual, without a library folder, and when the
    /// rule or the library is not the one previewed. Changes no album, writes
    /// no library file and looks nothing up.
    pub fn activate(&self, digest: &str) -> Result<Status, OpError> {
        let app = self.app;
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
        {
            let _lock = app.0.covers.lock();
            let conn = self.conn()?;
            if !consent::mode_allows(CleanupMode::read(&conn)?) {
                return Err(manual());
            }
            let library = self.library()?;
            if self.digest(&library)? != digest {
                return Err(refused(
                    "rule_changed",
                    "What would be activated has changed. Look at it again.",
                ));
            }
            let agreed = Consent::new(
                crate::agent::delegation::uuid(),
                app.now_iso(),
                library,
                musaic_db::delegated_work::epoch(&conn)?,
                rule::rule_ref(),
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
            let _lock = app.0.covers.lock();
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
            let _lock = self.app.0.covers.lock();
            consent::delete(self.app.config_dir()).map_err(internal)?
        };
        if removed {
            publish_change(self.app);
        }
        self.status()
    }
}

fn lapsed_code(reason: consent::LapsedReason) -> &'static str {
    use consent::LapsedReason as R;
    match reason {
        R::Restored => "restored",
        R::LibraryChanged => "library_changed",
        R::ModeChanged => "mode_changed",
        R::RuleChanged => "rule_changed",
    }
}
