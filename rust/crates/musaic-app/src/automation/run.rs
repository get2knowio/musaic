//! Running the rule over what committed scans owe (spec 020), on the
//! dispatcher's thread, one album a pass.
//!
//! Everything is decided from stored state: a run's decisions say what is
//! left, so a restart, a repeated event and a crash at any point all come to
//! the same. An album is evaluated over the background network path with no
//! guard held; a release that fits alone is confirmed under the work gate, the
//! album's slot and the consent lock, after the album is read again. It writes
//! no music file and contacts no assistant.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use musaic_db::automation_runs::{
    self as db, Decision, DecisionRow, Outcome, Run, RunKind, RunState, SkipReason,
};
use musaic_db::release_confirmations::{ConfirmResult, CurrentInputs, RuleConfirmation};
use musaic_db::scan_commits;
use musaic_events::Event;
use musaic_events::context::with_bulk_run;
use musaic_services::automation_consent::{Status, Stored};
use musaic_services::automation_rule::{self, Evaluate, Evaluation};
use musaic_services::production::SharedTransport;
use musaic_services::scan_checks::CheckState;
use rusqlite::Connection;

use crate::app::App;
use crate::ops::OpError;
use crate::research_after_scan::{DispatchPoint, DispatchTiming};

/// How many times an album a lookup fails for is tried.
const TRIES: u32 = 3;

/// What one pass came to.
pub(crate) enum Pass {
    /// No run has anything to do until a wake.
    Idle,
    /// Something was done: look again.
    Progressed,
    /// Something is waited for that can pass.
    Waits(Duration),
    /// The dispatcher was stopped, suspended or told to end.
    Stopped,
}

/// When what failed may be tried again. The tries themselves are stored, so
/// that a restart grants none.
#[derive(Default)]
struct Backoff {
    /// By decision id.
    not_before: HashMap<String, Instant>,
    /// The network did not answer: nothing is tried before this.
    offline_until: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Runner {
    backoff: Mutex<Backoff>,
}

/// What the dispatcher lends the runner for a pass.
pub(crate) struct Host<'a> {
    pub app: &'a App,
    pub conn: &'a Connection,
    /// The configured library folder, and resolved as scans record it.
    pub library: &'a str,
    pub resolved: &'a str,
    /// The background network path.
    pub transport: &'a SharedTransport,
    pub timing: DispatchTiming,
    /// `false` when the hook ends the dispatcher here.
    pub reach: &'a dyn Fn(DispatchPoint) -> bool,
    /// Shut down or suspended.
    pub interrupted: &'a dyn Fn() -> bool,
}

/// What the consent says about a run.
enum Consented {
    Yes,
    /// Paused, or the file cannot be read: the run stays as it is.
    Wait,
    No,
}

fn consented(app: &App, library: &str, run: &Run) -> Result<Consented, OpError> {
    let _lock = app.0.automation.lock();
    let (stored, status) = super::effective(app, Some(library))?;
    Ok(match (stored, status) {
        (Stored::Unreadable, _) => Consented::Wait,
        (Stored::Consent(c), Status::Active) if c.consent_id == run.consent_id => Consented::Yes,
        (Stored::Consent(c), Status::Paused) if c.consent_id == run.consent_id => Consented::Wait,
        _ => Consented::No,
    })
}

fn report(app: &App, run_id: &str) {
    app.bus().publish(&Event::AutomationChanged {
        run_id: run_id.to_owned(),
    });
}

/// One library-wide refresh for what the run confirmed since the last one.
pub(crate) fn refresh(app: &App, conn: &Connection, run_id: &str) -> Result<(), OpError> {
    if db::unrefreshed(conn, run_id)? {
        // Outside a bulk run, or the reruns it asks for would be skipped.
        app.bus().publish(&Event::BulkBatchCompleted);
        db::mark_refreshed(conn, run_id)?;
    }
    Ok(())
}

fn decision<'a>(outcome: Outcome, e: &'a Evaluation) -> Decision<'a> {
    Decision {
        outcome,
        reason: e.reason,
        release_mbid: e.release_mbid.as_deref(),
        release_group_mbid: e.release_group_mbid.as_deref(),
        evidence: e.evidence.as_deref(),
        inputs_digest: e.inputs.as_ref().map(|d| d.inputs.as_str()),
    }
}

/// What a run does with what it finds about an album.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Doing {
    /// A scan's run: confirm the release that fits.
    Confirm,
    /// The collector asked for a list: record, write nothing.
    Propose,
    /// The list is approved: confirm what still is as it was listed.
    Approved,
}

fn doing(run: &Run) -> Doing {
    match (run.kind, run.state) {
        (RunKind::Scan, _) => Doing::Confirm,
        (RunKind::RunNow, RunState::Evaluating) => Doing::Propose,
        (RunKind::RunNow, _) => Doing::Approved,
    }
}

/// Whether the rule has to stand back for now, whatever it found: a scan or a
/// restore runs, or the library's folder is away (an unmounted drive), so what
/// its files seem to say is no answer.
fn stands_back(host: &Host<'_>) -> bool {
    host.app.scan().is_running()
        || host.app.gate().snapshot().1
        || !Path::new(host.library).is_dir()
}

/// The albums a run has still to look at.
fn left(run: &Run, decisions: Vec<DecisionRow>) -> Vec<DecisionRow> {
    let want = match doing(run) {
        Doing::Approved => Some(Outcome::WouldConfirm),
        _ => None,
    };
    decisions
        .into_iter()
        .filter(|d| d.outcome == want && d.album_id.is_some())
        .collect()
}

/// The album to look at next.
enum Next {
    Album(Box<DecisionRow>, String),
    /// Every one left has to wait.
    Waits(Duration),
}

impl Runner {
    fn backoff(&self) -> MutexGuard<'_, Backoff> {
        self.backoff.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Do the next thing for the runs: those of scans, oldest scan first,
    /// then the one the collector asked for.
    pub(crate) fn pass(&self, host: &Host<'_>) -> Result<Pass, OpError> {
        let (app, conn) = (host.app, host.conn);
        for id in db::skip_gone(conn, host.resolved, &app.now_iso())? {
            refresh(app, conn, &id)?;
            report(app, &id);
        }
        let mut again: Option<Duration> = None;
        let mut runs = db::owed(conn, host.resolved)?;
        runs.retain(|r| r.kind == RunKind::Scan);
        runs.extend(db::open_run_now(conn, host.resolved)?);
        for run in runs {
            if (host.interrupted)() {
                return Ok(Pass::Stopped);
            }
            match self.run(host, &run)? {
                Pass::Idle => {}
                Pass::Waits(d) => again = Some(again.map_or(d, |a| a.min(d))),
                done => return Ok(done),
            }
        }
        Ok(again.map_or(Pass::Idle, Pass::Waits))
    }

    fn end(
        host: &Host<'_>,
        run: &Run,
        to: RunState,
        why: Option<SkipReason>,
    ) -> Result<Pass, OpError> {
        refresh(host.app, host.conn, &run.id)?;
        if db::set_state(host.conn, &run.id, to, why, &host.app.now_iso())? {
            report(host.app, &run.id);
        }
        Ok(Pass::Progressed)
    }

    /// Wait, with what was confirmed so far shown.
    fn pause(host: &Host<'_>, run: &Run, again: Duration) -> Result<Pass, OpError> {
        refresh(host.app, host.conn, &run.id)?;
        Ok(Pass::Waits(again))
    }

    fn run(&self, host: &Host<'_>, run: &Run) -> Result<Pass, OpError> {
        let (app, conn) = (host.app, host.conn);
        let timing = host.timing;
        match consented(app, host.library, run)? {
            Consented::Yes => {}
            // Resuming writes a setting, which wakes.
            Consented::Wait => return Self::pause(host, run, timing.tick),
            Consented::No => {
                super::check(app);
                return Self::end(host, run, RunState::Skipped, Some(SkipReason::Lapsed));
            }
        }
        // Only the collector's answer moves it on.
        if run.state == RunState::AwaitingApproval {
            return Ok(Pass::Idle);
        }
        if stands_back(host) {
            return Ok(Pass::Waits(timing.recheck));
        }
        if run.kind == RunKind::Scan {
            let record = run
                .scan_id
                .as_deref()
                .map(|id| scan_commits::get(conn, id))
                .transpose()?
                .flatten();
            let Some(record) = record else {
                return Self::end(host, run, RunState::Skipped, Some(SkipReason::ScanGone));
            };
            if app.ops().scan().checks_of(conn, &record)?.0.state == CheckState::Running {
                return Ok(Pass::Waits(timing.recheck));
            }
        }
        db::close_removed(conn, &run.id, &app.now_iso())?;
        let decisions = db::decisions(conn, &run.id)?;
        let listed = automation_rule::list_digest(&decisions);
        let pending = left(run, decisions);
        if pending.is_empty() {
            if doing(run) == Doing::Propose {
                if db::await_approval(conn, &run.id, &listed, &app.now_iso())? {
                    report(app, &run.id);
                }
                return Ok(Pass::Progressed);
            }
            return Self::end(host, run, RunState::Done, None);
        }
        // Nothing is decided about an album while the network is away.
        if !app.0.checks_online {
            return Self::pause(host, run, timing.tick);
        }
        let offline_for = self
            .backoff()
            .offline_until
            .map(|at| at.saturating_duration_since(Instant::now()))
            .filter(|left| !left.is_zero());
        if let Some(left) = offline_for {
            return Self::pause(host, run, left);
        }
        if run.state == RunState::Owed
            && db::set_state(conn, &run.id, RunState::Running, None, &app.now_iso())?
        {
            report(app, &run.id);
        }
        match self.next(host, pending)? {
            Next::Waits(d) => Self::pause(host, run, d),
            Next::Album(row, album) => self.album(host, run, &row, &album),
        }
    }

    /// The first album that may be looked at: one an unfinished save or
    /// conversion holds comes after the others, which may release it.
    fn next(&self, host: &Host<'_>, pending: Vec<DecisionRow>) -> Result<Next, OpError> {
        let held = host.app.held_albums();
        let mut waits: Option<Duration> = None;
        let mut last: Option<(DecisionRow, String)> = None;
        let mut free_left = false;
        for row in pending {
            let Some(album) = row.album_id.clone() else {
                continue;
            };
            let path = musaic_db::renames::rename_plan_row(host.conn, &album)?
                .and_then(|r| r.path)
                .unwrap_or_default();
            if held.ids.contains(&album) || held.paths.contains(&path) {
                last.get_or_insert((row, album));
                continue;
            }
            free_left = true;
            let not_before = self.backoff().not_before.get(&row.id).copied();
            let wait = not_before
                .map(|at| at.saturating_duration_since(Instant::now()))
                .filter(|left| !left.is_zero())
                .or_else(|| {
                    host.app
                        .gate()
                        .has_writer(&[&album])
                        .then_some(host.timing.recheck)
                });
            match wait {
                Some(d) => waits = Some(waits.map_or(d, |w| w.min(d))),
                None => return Ok(Next::Album(Box::new(row), album)),
            }
        }
        Ok(match last {
            Some((row, album)) if !free_left => Next::Album(Box::new(row), album),
            _ => Next::Waits(waits.unwrap_or(host.timing.recheck)),
        })
    }

    /// Evaluate one album and record what comes of it.
    fn album(
        &self,
        host: &Host<'_>,
        run: &Run,
        row: &DecisionRow,
        album: &str,
    ) -> Result<Pass, OpError> {
        let (app, conn) = (host.app, host.conn);
        if !(host.reach)(DispatchPoint::RuleLookup(album.to_owned())) {
            return Ok(Pass::Stopped);
        }
        let held = app.held_albums();
        let request = Evaluate {
            library_path: host.resolved,
            album_id: album,
            held: &held,
            now_iso: &app.now_iso(),
        };
        let found = automation_rule::evaluate(conn, host.transport.as_ref(), &request)?;
        if (host.interrupted)() {
            return Ok(Pass::Stopped);
        }
        // The lookup took its time: what allowed it may have changed, and so
        // may what it was about.
        if !matches!(consented(app, host.library, run)?, Consented::Yes) {
            return Ok(Pass::Progressed);
        }
        if stands_back(host) {
            return Ok(Pass::Waits(host.timing.recheck));
        }
        let now = db::decision(conn, &row.id)?;
        let unchanged =
            now.is_some_and(|d| d.outcome == row.outcome && d.album_id.as_deref() == Some(album));
        if !unchanged {
            return Ok(Pass::Progressed);
        }
        let doing = doing(run);
        match found.outcome {
            // Once approved, only the release that was listed.
            Outcome::WouldConfirm
                if doing == Doing::Confirm
                    || (doing == Doing::Approved && found.release_mbid == row.release_mbid) =>
            {
                return self.confirm(host, run, album, &found);
            }
            Outcome::CouldNotEvaluate if found.reason == Some("offline") => {
                let pause = host.timing.retry;
                self.backoff().offline_until = Some(Instant::now() + pause);
                return Self::pause(host, run, pause);
            }
            Outcome::CouldNotEvaluate => {
                let tries = db::count_try(conn, &run.id, album)?;
                if tries < TRIES {
                    let at = Instant::now() + host.timing.retry * 4u32.pow(tries - 1);
                    self.backoff().not_before.insert(row.id.clone(), at);
                    return Ok(Pass::Progressed);
                }
            }
            _ => {}
        }
        self.backoff().not_before.remove(&row.id);
        let mut record = decision(found.outcome, &found);
        if doing == Doing::Approved {
            // Listed as to be confirmed; say why it no longer is.
            let changed = match found.outcome {
                Outcome::WouldConfirm => Some("another_release"),
                Outcome::Excluded | Outcome::Gone | Outcome::CouldNotEvaluate => None,
                _ => Some("inputs_changed"),
            };
            if let Some(why) = changed {
                record = Decision {
                    outcome: Outcome::Changed,
                    reason: Some(why),
                    release_mbid: None,
                    release_group_mbid: None,
                    evidence: None,
                    inputs_digest: record.inputs_digest,
                };
            }
        }
        if db::decide(conn, &run.id, album, &record, &app.now_iso())? {
            report(app, &run.id);
        }
        Ok(Pass::Progressed)
    }

    /// Write the one release that fits, unless anything it was read from has
    /// changed.
    fn confirm(
        &self,
        host: &Host<'_>,
        run: &Run,
        album: &str,
        found: &Evaluation,
    ) -> Result<Pass, OpError> {
        let (app, conn) = (host.app, host.conn);
        let (Some(release), Some(group), Some(evidence), Some(inputs)) = (
            found.release_mbid.as_deref(),
            found.release_group_mbid.as_deref(),
            found.evidence.as_deref(),
            found.inputs.as_ref(),
        ) else {
            return Err(OpError::internal("a confirmation without its release"));
        };
        if !(host.reach)(DispatchPoint::RuleEffect(album.to_owned())) {
            return Ok(Pass::Stopped);
        }
        let again = Pass::Waits(host.timing.recheck);
        // Refused only while a restore runs.
        let Ok(guard) = app.gate().begin_work() else {
            return Ok(again);
        };
        let Some(slot) = app.gate().album_slot(&[album]) else {
            return Ok(again);
        };
        if stands_back(host) {
            return Ok(again);
        }
        // The files as they are now, with no other writer on them. A folder
        // that cannot be read has not changed: evaluated again, it is counted
        // as tried.
        let now = automation_rule::digests(conn, album)?;
        if now.as_ref().is_some_and(|now| !now.files_readable()) {
            return Ok(again);
        }
        let files_changed = now.is_some_and(|now| now.files != inputs.files);
        let held = app.held_albums();
        let now_iso = app.now_iso();
        let written = {
            let _lock = app.0.automation.lock();
            let (stored, status) = super::effective(app, Some(host.library))?;
            let holds = matches!((stored, status), (Stored::Consent(c), Status::Active)
                if c.consent_id == run.consent_id);
            if !holds {
                return Ok(Pass::Progressed);
            }
            musaic_db::release_confirmations::confirm_by_rule(
                conn,
                &RuleConfirmation {
                    run_id: &run.id,
                    album_id: album,
                    release_mbid: release,
                    release_group_mbid: group,
                    rule_id: &run.rule_id,
                    evidence,
                    inputs_digest: &inputs.inputs,
                    database_digest: &inputs.database,
                },
                &now_iso,
                |tx| {
                    let database = match files_changed {
                        // No digest of the database equals this.
                        true => None,
                        false => automation_rule::database_digest(tx, album)?,
                    };
                    let excluded = automation_rule::exclusions(
                        tx,
                        host.resolved,
                        Some(album),
                        &held,
                        &now_iso,
                    )?;
                    Ok(CurrentInputs {
                        database_digest: database.unwrap_or_default(),
                        question_digest: musaic_services::attempt::question_digest(tx, album)?,
                        excluded: excluded
                            .get(album)
                            .copied()
                            .flatten()
                            .map(|why| why.code().to_owned()),
                    })
                },
            )?
        };
        drop(slot);
        drop(guard);
        match written {
            ConfirmResult::Written { .. } => {
                if !(host.reach)(DispatchPoint::RuleCommitted(album.to_owned())) {
                    return Ok(Pass::Stopped);
                }
                // One refresh for the whole run, at its end.
                with_bulk_run(|| {
                    app.bus().publish(&Event::AlbumMbAnchorSet {
                        album_id: album.to_owned(),
                        source: "rule".into(),
                    });
                });
            }
            ConfirmResult::Refused { .. } => {}
            ConfirmResult::NotWritten(_) => return Ok(again),
        }
        report(app, &run.id);
        Ok(Pass::Progressed)
    }
}
