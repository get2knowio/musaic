//! The automation rule (spec 020): its consent (the status, what activating it
//! would cover, activating, pausing, resuming, withdrawing), the runs and what
//! each decided, and Run now: a list evaluated for a scope, which changes
//! nothing until it is approved. Nothing here looks anything up or changes an
//! album: the dispatcher's thread does both.

use std::collections::BTreeSet;

use musaic_db::automation_runs::{self as runs, DecisionRow, Run};
use musaic_events::Event;
use musaic_services::automation_consent::{self as consent, Consent, Status as Consented, Stored};
use musaic_services::automation_rule::{self, Exclusion};
use musaic_services::settings_patch::CleanupMode;
use sha2::{Digest, Sha256};

pub use musaic_db::automation_runs::{
    Counts as RunCounts, Outcome as RunOutcome, RunKind, RunState, SkipReason as RunReason,
};
pub use musaic_services::automation_consent::LapsedReason;
pub use musaic_services::automation_rule::Evidence;
use musaic_services::error::Subject;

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

/// What an unfinished run waits for. Derived when read, from what the runner
/// itself looks at; a catalog that stops answering while the app is online is
/// not among them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waiting {
    Paused,
    /// The consent file says nothing this build can read.
    Unreadable,
    /// The library folder is not there.
    NoLibrary,
    Scan,
    Restore,
    /// The checks on the scan's new albums are still running.
    Checks,
    Offline,
}

impl Waiting {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Paused => "paused",
            Self::Unreadable => "unreadable",
            Self::NoLibrary => "no_library",
            Self::Scan => "scan",
            Self::Restore => "restore",
            Self::Checks => "checks",
            Self::Offline => "offline",
        }
    }
}

pub(crate) fn waiting(
    app: &App,
    conn: &rusqlite::Connection,
    run: &Run,
) -> Result<Option<Waiting>, OpError> {
    if !matches!(
        run.state,
        RunState::Owed | RunState::Running | RunState::Evaluating
    ) {
        return Ok(None);
    }
    let library = app.library_dir();
    match effective(app, library.as_deref())?.1 {
        Consented::Paused => return Ok(Some(Waiting::Paused)),
        Consented::Unreadable => return Ok(Some(Waiting::Unreadable)),
        _ => {}
    }
    if musaic_services::library_ops::configured_library(library).is_err() {
        return Ok(Some(Waiting::NoLibrary));
    }
    if app.scan().is_running() {
        return Ok(Some(Waiting::Scan));
    }
    if app.gate().snapshot().1 {
        return Ok(Some(Waiting::Restore));
    }
    if run.kind == RunKind::Scan
        && let Some(id) = run.scan_id.as_deref()
        && let Some(record) = musaic_db::scan_commits::get(conn, id)?
        && app.ops().scan().checks_of(conn, &record)?.0.state
            == musaic_services::scan_checks::CheckState::Running
    {
        return Ok(Some(Waiting::Checks));
    }
    Ok((!app.0.checks_online).then_some(Waiting::Offline))
}

/// One run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    pub id: String,
    pub kind: RunKind,
    pub scan_id: Option<String>,
    /// For Run now: `library`, `scan:<id>` or `albums`.
    pub scope: Option<String>,
    pub state: RunState,
    pub reason: Option<RunReason>,
    pub waiting: Option<Waiting>,
    pub counts: RunCounts,
    pub created_at: String,
    pub ended_at: Option<String>,
}

/// What a run decided about one album, or has still to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAlbum {
    /// `None` once the album is removed.
    pub album_id: Option<String>,
    pub title: String,
    pub artist: String,
    /// `None` while pending.
    pub outcome: Option<RunOutcome>,
    pub reason: Option<String>,
    /// The release that fits, when one does.
    pub release_mbid: Option<String>,
    pub evidence: Option<Evidence>,
    pub decided_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunDetail {
    pub run: RunSummary,
    /// Of the list as shown, while it waits to be approved.
    pub digest: Option<String>,
    pub albums: Vec<RunAlbum>,
}

/// The albums Run now looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunScope {
    Library,
    /// The new albums of one scan.
    Scan(String),
    Albums(Vec<String>),
}

fn summary(app: &App, conn: &rusqlite::Connection, run: Run) -> Result<RunSummary, OpError> {
    Ok(RunSummary {
        waiting: waiting(app, conn, &run)?,
        counts: runs::counts(conn, &run.id)?,
        id: run.id,
        kind: run.kind,
        scan_id: run.scan_id,
        scope: run.scope,
        state: run.state,
        reason: run.reason,
        created_at: run.created_at,
        ended_at: run.ended_at,
    })
}

fn album(row: DecisionRow) -> RunAlbum {
    RunAlbum {
        evidence: row
            .evidence
            .as_deref()
            .and_then(automation_rule::read_evidence),
        album_id: row.album_id,
        title: row.title,
        artist: row.artist,
        outcome: row.outcome,
        reason: row.reason,
        release_mbid: row.release_mbid,
        decided_at: row.decided_at,
    }
}

fn existing(conn: &rusqlite::Connection, id: &str) -> Result<Run, OpError> {
    runs::get(conn, id)?.ok_or_else(|| OpError::NotFound {
        what: Subject::AutomationRun,
        id: id.to_owned(),
        message: "That run is no longer kept.".into(),
        details: Some(Details::Automation { reason: "run_gone" }),
    })
}

fn restoring() -> OpError {
    refused("restore_running", "A restore is running.")
}

fn inactive() -> OpError {
    refused("not_active", "The rule is not active.")
}

fn not_waiting() -> OpError {
    refused(
        "not_awaiting_approval",
        "That list is not waiting for approval.",
    )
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
            &app.0.cover_store,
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
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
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

    /// Change the consent under its lock, if it counts as `from` now. While a
    /// restore has the database that cannot be told, and the change does not
    /// wait for it: the file alone decides, and whoever acts on the consent
    /// compares it with the database again.
    fn change(
        &self,
        from: Consented,
        refusal: (&'static str, &str),
        change: fn(&std::path::Path) -> std::io::Result<bool>,
    ) -> Result<Status, OpError> {
        let app = self.app;
        {
            // Taken before the consent lock, and never waited for.
            let db = app.database_now();
            let _lock = app.0.automation.lock();
            let holds = match db {
                Some(_) => effective(app, app.library_dir().as_deref())?.1 == from,
                None => true,
            };
            if !holds || !change(app.config_dir()).map_err(internal)? {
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

    /// Every kept run, newest first. Writes nothing.
    pub fn runs(&self) -> Result<Vec<RunSummary>, OpError> {
        let conn = self.conn()?;
        runs::list(&conn)?
            .into_iter()
            .map(|run| summary(self.app, &conn, run))
            .collect()
    }

    /// One run and what it decided about each album. Writes nothing.
    pub fn run(&self, id: &str) -> Result<RunDetail, OpError> {
        let conn = self.conn()?;
        let run = existing(&conn, id)?;
        let digest = run
            .list_digest
            .clone()
            .filter(|_| run.state == RunState::AwaitingApproval);
        let albums = runs::decisions(&conn, id)?.into_iter().map(album).collect();
        Ok(RunDetail {
            digest,
            albums,
            run: summary(self.app, &conn, run)?,
        })
    }

    /// The consent, when the rule is active: its id and the library folder as
    /// runs hold it. Under the consent lock, which the caller holds.
    fn active(&self, conn: &rusqlite::Connection) -> Result<(String, String), OpError> {
        let library = self.app.library_dir();
        let (stored, status) = effective(self.app, library.as_deref())?;
        let (Stored::Consent(c), Consented::Active) = (stored, status) else {
            return Err(inactive());
        };
        if CleanupMode::read(conn)? != CleanupMode::Intelligent
            || !musaic_db::release_confirmations::consistent(conn).unwrap_or(false)
        {
            return Err(inactive());
        }
        let library = library.ok_or_else(inactive)?;
        let resolved = musaic_scan::py_resolve(std::path::Path::new(&library))
            .to_string_lossy()
            .into_owned();
        Ok((c.consent_id, resolved))
    }

    /// Tell the UI the run moved, and the dispatcher that there may be work.
    fn moved(&self, run_id: &str) {
        self.app.bus().publish(&Event::AutomationChanged {
            run_id: run_id.to_owned(),
        });
        self.app.0.dispatcher.wake();
    }

    /// Have the albums of `scope` evaluated; returns the run's id. Nothing in
    /// the catalog changes: the run ends waiting for
    /// [`Self::run_now_approve`]. Refused unless the rule is active, and while
    /// another such run is not finished.
    pub fn run_now_prepare(&self, scope: &RunScope) -> Result<String, OpError> {
        let app = self.app;
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
        let conn = self.conn()?;
        // Read before the lock, which is never held over another operation.
        let of_scan = match scope {
            RunScope::Scan(id) => Some(app.ops().scan().new_album_set(&conn, id)?),
            _ => None,
        };
        let id = {
            let _lock = app.0.automation.lock();
            let (consent_id, library) = self.active(&conn)?;
            let tx = musaic_db::immediate(&conn)?;
            if runs::open_run_now(&tx, &library)?.is_some() {
                return Err(refused(
                    "run_now_open",
                    "A list is already being worked on.",
                ));
            }
            let in_library: BTreeSet<String> =
                runs::album_facts(&tx, &library, None, &app.now_iso())?
                    .into_iter()
                    .map(|a| a.id)
                    .collect();
            let (label, asked): (String, Vec<&String>) = match scope {
                RunScope::Library => ("library".into(), in_library.iter().collect()),
                RunScope::Scan(id) => (format!("scan:{id}"), of_scan.iter().flatten().collect()),
                RunScope::Albums(ids) => ("albums".into(), ids.iter().collect()),
            };
            let mut named = BTreeSet::new();
            let albums: Vec<&str> = asked
                .into_iter()
                // An album named twice is listed once.
                .filter(|a| in_library.contains(*a) && named.insert(*a))
                .map(String::as_str)
                .collect();
            let id = runs::insert_run_now(
                &tx,
                &label,
                &consent_id,
                &automation_rule::stored_rule_id(),
                &library,
                &app.now_iso(),
            )?;
            runs::add_pending(&tx, &id, &albums)?;
            tx.commit().map_err(musaic_db::Error::from)?;
            id
        };
        self.moved(&id);
        Ok(id)
    }

    /// Confirm what the list with `digest` showed. Each album is evaluated
    /// again at its turn and confirmed only if the same release still fits.
    pub fn run_now_approve(&self, id: &str, digest: &str) -> Result<RunSummary, OpError> {
        let app = self.app;
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
        let conn = self.conn()?;
        {
            let _lock = app.0.automation.lock();
            let run = existing(&conn, id)?;
            if run.kind != RunKind::RunNow || run.state != RunState::AwaitingApproval {
                return Err(not_waiting());
            }
            let (consent_id, library) = self.active(&conn)?;
            if run.consent_id != consent_id || run.library_path != library {
                return Err(inactive());
            }
            if run.list_digest.as_deref() != Some(digest) {
                return Err(refused(
                    "list_changed",
                    "The list has changed. Look at it again.",
                ));
            }
            let tx = musaic_db::immediate(&conn)?;
            if !runs::set_state(&tx, id, RunState::Running, None, &app.now_iso())? {
                return Err(not_waiting());
            }
            runs::forget_tries(&tx, id)?;
            tx.commit().map_err(musaic_db::Error::from)?;
        }
        self.moved(id);
        summary(self.app, &conn, existing(&conn, id)?)
    }

    /// End a run that was asked for. What it already confirmed stays; a
    /// finished run is answered as it is.
    pub fn run_now_cancel(&self, id: &str) -> Result<RunSummary, OpError> {
        let app = self.app;
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
        let conn = self.conn()?;
        if existing(&conn, id)?.kind != RunKind::RunNow {
            return Err(refused(
                "not_run_now",
                "Only a list you asked for can be cancelled.",
            ));
        }
        if runs::set_state(&conn, id, RunState::Cancelled, None, &app.now_iso())? {
            crate::automation::refresh(app, &conn, id)?;
            self.moved(id);
        }
        summary(self.app, &conn, existing(&conn, id)?)
    }
}
