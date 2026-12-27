//! The `scan` group's records (spec 018): what each committed scan found, the
//! summary of the latest one, and the retry of the checks that did not finish
//! on its new albums.
//!
//! A record is **current** while its library is the configured one and no
//! restore or folder change has happened since; one that is not is [`Gone`]
//! (`scan_gone`), and the summary is `None` until a scan commits. The reads
//! take no guard and write, publish and start nothing.
//!
//! [`Gone`]: OpError::Gone

use std::collections::BTreeSet;

use musaic_db::automation_runs::{self, RunState};
use musaic_db::scan_commits;
pub use musaic_db::scan_commits::{Counts as ScanCounts, Kind as ScanKind, ScanRecord};
use musaic_db::scan_dispatches;
pub use musaic_db::scan_dispatches::{
    Dispatch as ScanResearch, LeftOut, SkipReason, State as ResearchState, Waiting,
};
use musaic_services::scan_checks::{self, Conditions};
pub use musaic_services::scan_checks::{CheckReason, CheckState, IncompleteCheck, ScanChecks};
use rusqlite::Connection;

use super::automation::{RunReason, Waiting as RunWaiting, waiting};
use super::cover_rule::of_scan as covers_of;
pub use super::cover_rule::{RunState as CoverRunState, ScanCovers};
use super::error::OpError;
use super::scan::Scan;
use crate::App;

/// The automation rule's run of one scan (spec 020).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanAutomation {
    pub run_id: String,
    pub state: RunState,
    pub confirmed: usize,
    /// Decided, and not confirmed.
    pub not_confirmed: usize,
    /// Why it was skipped.
    pub reason: Option<RunReason>,
    /// What it waits for while unfinished.
    pub waiting: Option<RunWaiting>,
}

fn automation_of(
    app: &App,
    conn: &Connection,
    scan_id: &str,
) -> Result<Option<ScanAutomation>, OpError> {
    let Some(run) = automation_runs::for_scan(conn, scan_id)? else {
        return Ok(None);
    };
    let c = automation_runs::counts(conn, &run.id)?;
    Ok(Some(ScanAutomation {
        waiting: waiting(app, conn, &run)?,
        reason: run.reason,
        run_id: run.id,
        state: run.state,
        confirmed: c.confirmed,
        not_confirmed: c.not_unique
            + c.incomplete
            + c.no_fit
            + c.excluded
            + c.gone
            + c.could_not_evaluate
            + c.changed,
    }))
}

/// The latest current record and how far the checks on its new albums are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanSummary {
    pub record: ScanRecord,
    /// The newest current record: `record`, or a later scan that listed no
    /// album.
    pub latest: ScanRecord,
    pub checks: ScanChecks,
    /// What became of the research after `record`'s scan; `None` when it
    /// lists no new album or is older than the feature.
    pub research: Option<ScanResearch>,
    /// The rule's run of `record`'s scan, if it was owed one.
    pub automation: Option<ScanAutomation>,
    /// The cover rule's list of `record`'s scan, if it was owed one (spec
    /// 021).
    pub cover_rule: Option<ScanCovers>,
}

/// One record of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedScan {
    pub record: ScanRecord,
    pub current: bool,
    /// As [`ScanSummary::research`].
    pub research: Option<ScanResearch>,
    /// As [`ScanSummary::automation`].
    pub automation: Option<ScanAutomation>,
    /// As [`ScanSummary::cover_rule`].
    pub cover_rule: Option<ScanCovers>,
}

/// A current record with the albums it lists, each list in library order. An
/// album removed or merged since is no longer in them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanDetail {
    pub record: ScanRecord,
    /// As [`ScanSummary::research`].
    pub research: Option<ScanResearch>,
    pub new: Vec<String>,
    pub changed: Vec<String>,
    pub returned: Vec<String>,
    pub missing: Vec<String>,
}

impl ScanDetail {
    pub fn albums(&self, kind: ScanKind) -> &[String] {
        match kind {
            ScanKind::New => &self.new,
            ScanKind::Changed => &self.changed,
            ScanKind::Returned => &self.returned,
            ScanKind::Missing => &self.missing,
        }
    }
}

/// What a retry ran, and the state afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckRetry {
    pub ran: Vec<String>,
    pub checks: ScanChecks,
}

fn gone() -> OpError {
    OpError::Gone {
        message: "That scan's results are no longer available. Scan the library again.".into(),
        code: Some("scan_gone"),
    }
}

impl Scan<'_> {
    fn conn(&self) -> Result<Connection, OpError> {
        Ok(musaic_db::open_connection(self.app.db_path())?)
    }

    /// The configured folder as the records hold it; `None` when there is
    /// none (it need not be there now).
    fn resolved_library(&self) -> Option<String> {
        let lib = self.app.library_dir().filter(|l| !l.is_empty())?;
        Some(
            musaic_scan::py_resolve(std::path::Path::new(&lib))
                .to_string_lossy()
                .into_owned(),
        )
    }

    /// The record `id`, if it is current.
    fn current(&self, conn: &Connection, id: &str) -> Result<ScanRecord, OpError> {
        let library = self.resolved_library().ok_or_else(gone)?;
        match scan_commits::get(conn, id)? {
            Some(r) if scan_commits::is_current(conn, &r, &library)? => Ok(r),
            _ => Err(gone()),
        }
    }

    /// The albums a view limited to the scan `id` may name: its new albums,
    /// read on `conn`. Refused as [`Scan::record`] is; `InvalidInput` for an
    /// empty id.
    pub(super) fn new_album_set(
        &self,
        conn: &Connection,
        id: &str,
    ) -> Result<BTreeSet<String>, OpError> {
        if id.is_empty() {
            return Err(OpError::InvalidInput {
                field: "scan".into(),
                message: "Name a scan.".into(),
            });
        }
        self.current(conn, id)?;
        Ok(scan_commits::albums(conn, id, ScanKind::New)?
            .into_iter()
            .collect())
    }

    /// How far the checks on the record's Present new albums are, and those
    /// albums.
    pub(crate) fn checks_of(
        &self,
        conn: &Connection,
        record: &ScanRecord,
    ) -> Result<(ScanChecks, Vec<String>), OpError> {
        let new = scan_commits::present_new_albums(conn, &record.id)?;
        let state = scan_checks::state(
            conn,
            &self.app.0.checks_env.registry,
            &new,
            &Conditions {
                library_path: &record.library_path,
                after_run_id: record.last_check_run_id,
                online: self.app.0.checks_online,
                fingerprints_coming: self.app.0.scan.is_running() || self.app.pool().is_running(),
            },
        )?;
        Ok((state, new))
    }

    /// The latest current record whose scan listed an album (else the latest),
    /// with its check state, so the scan at every launch does not hide what the
    /// one before found; `None` before the first scan of this library, and
    /// after a restore or a change of folder.
    pub fn summary(&self) -> Result<Option<ScanSummary>, OpError> {
        let Some(library) = self.resolved_library() else {
            return Ok(None);
        };
        let conn = self.conn()?;
        let Some(latest) = scan_commits::latest_current(&conn, &library)? else {
            return Ok(None);
        };
        let record = scan_commits::latest_listing_current(&conn, &library)?
            .unwrap_or_else(|| latest.clone());
        let (checks, _) = self.checks_of(&conn, &record)?;
        Ok(Some(ScanSummary {
            research: scan_dispatches::get(&conn, &record.id)?,
            automation: automation_of(self.app, &conn, &record.id)?,
            cover_rule: covers_of(self.app, &conn, &record.id)?,
            record,
            latest,
            checks,
        }))
    }

    /// Every kept record, newest first, of every library.
    pub fn records(&self) -> Result<Vec<ListedScan>, OpError> {
        let conn = self.conn()?;
        let library = self.resolved_library();
        scan_commits::list(&conn)?
            .into_iter()
            .map(|record| {
                let current = match &library {
                    Some(l) => scan_commits::is_current(&conn, &record, l)?,
                    None => false,
                };
                Ok(ListedScan {
                    research: scan_dispatches::get(&conn, &record.id)?,
                    automation: automation_of(self.app, &conn, &record.id)?,
                    cover_rule: covers_of(self.app, &conn, &record.id)?,
                    record,
                    current,
                })
            })
            .collect()
    }

    /// One current record with its four lists.
    pub fn record(&self, id: &str) -> Result<ScanDetail, OpError> {
        let conn = self.conn()?;
        let record = self.current(&conn, id)?;
        let list = |kind| scan_commits::albums(&conn, id, kind);
        Ok(ScanDetail {
            research: scan_dispatches::get(&conn, &record.id)?,
            new: list(ScanKind::New)?,
            changed: list(ScanKind::Changed)?,
            returned: list(ScanKind::Returned)?,
            missing: list(ScanKind::Missing)?,
            record,
        })
    }

    /// Run the incomplete checks of the record `id`, limited to its Present
    /// new albums, one at a time as `checks.run` does. Two checks always look
    /// at the whole library whatever albums they are given (multi-disc layout
    /// and artist sort). Nothing is run when none is incomplete.
    ///
    /// Order: the work guard (`Busy` during a restore), a scan running
    /// (`Conflict`), the record (`Gone`).
    pub fn retry_checks(&self, id: &str) -> Result<CheckRetry, OpError> {
        let _guard = self
            .app
            .gate()
            .begin(musaic_services::gate::WorkKind::CheckRun)?;
        if self.app.0.scan.is_running() {
            return Err(OpError::Conflict {
                message: "A scan is running. Retry when it has finished.".into(),
                details: None,
            });
        }
        let conn = self.conn()?;
        let record = self.current(&conn, id)?;
        let (before, new) = self.checks_of(&conn, &record)?;
        let mut ran = Vec::new();
        if !new.is_empty() {
            for check in before.incomplete {
                self.app
                    .ops()
                    .checks()
                    .run(&check.check, "albums", Some(&new))?;
                ran.push(check.check);
            }
        }
        let (checks, _) = self.checks_of(&conn, &record)?;
        Ok(CheckRetry { ran, checks })
    }
}
