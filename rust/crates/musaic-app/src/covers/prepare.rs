//! Preparing the lists that are owed or asked for (spec 021), on the after-scan
//! dispatcher's thread, one album a pass.
//!
//! Everything is decided from stored state: a run's rows say what is left, so a
//! restart, a repeated event and a crash all come to the same. Preparing reads
//! the files and may ask the Cover Art Archive for a release's front image,
//! which it keeps in the config dir. It writes nothing to the library or the
//! catalog.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use musaic_db::automation_runs::{self, RunState as RuleRunState};
use musaic_db::cover_runs::{
    self as db, AlbumRow, Answer, Outcome, Reason, Run, RunKind, RunState, SkipReason,
};
use musaic_db::scan_commits;
use musaic_net::{CoverError, CoverImage};
use musaic_services::album_save::FullCovers;
use musaic_services::automation_consent::{Status as RuleStatus, Stored as RuleStored};
use musaic_services::cover_consent::{Status, Stored};
use musaic_services::cover_eligibility::{
    self, Assessment, EligibilityEnv, Unfinished, unfinished_checks,
};
use musaic_services::cover_images::ImageStore;
use musaic_services::production::{NetCovers, SharedTransport};
use musaic_services::scan::HeldAlbums;
use musaic_services::scan_checks::CheckState;
use rusqlite::Connection;

use super::{effective, report};
use crate::App;
use crate::automation::{Host, Pass};
use crate::ops::OpError;
use crate::research_after_scan::DispatchPoint;

/// How many times an album whose image the archive fails to serve is asked
/// for.
const TRIES: u32 = 3;

/// The archive as it is asked, noting whether it answered at all: a failed
/// answer counts as a try, no answer does not.
struct Noting {
    inner: NetCovers,
    answered: Cell<bool>,
}

impl FullCovers for Noting {
    fn full_front(&self, release_id: &str) -> Result<CoverImage, CoverError> {
        let got = self.inner.full_front(release_id);
        self.answered
            .set(!matches!(got, Err(CoverError::Transport(_))));
        got
    }
}

/// Whether `album_id` qualifies now, or why not; and, with no answer, whether
/// the archive itself failed the request.
pub(crate) fn assess(
    app: &App,
    conn: &Connection,
    album_id: &str,
    transport: &SharedTransport,
    held: &HeldAlbums,
    checks: &Unfinished,
) -> Result<(Assessment, bool), musaic_db::Error> {
    let finished = |id: &str| checks.finished(id);
    let images = ImageStore::new(app.config_dir());
    let covers = Noting {
        inner: NetCovers {
            transport: transport.clone(),
        },
        answered: Cell::new(false),
    };
    let env = EligibilityEnv {
        held,
        checks_finished: &finished,
        images: &images,
        covers: &covers,
        config_dir: app.config_dir(),
        space: &*app.0.free_space,
        open_for_write: &cover_eligibility::open_for_write,
    };
    let found = cover_eligibility::assess(conn, album_id, &env)?;
    Ok((found, covers.answered.get()))
}

/// The albums the health checks have not finished with, now.
pub(crate) fn unfinished(
    app: &App,
    conn: &Connection,
    resolved: &str,
) -> Result<Unfinished, OpError> {
    unfinished_checks(conn, &app.0.checks_env, resolved, (app.0.clock)())
        .map_err(|e| OpError::internal(e.to_string()))
}

#[derive(Default)]
struct State {
    /// By run and album: when it may be looked at again.
    not_before: HashMap<(String, String), Instant>,
    /// The network did not answer: nothing is tried before this.
    offline_until: Option<Instant>,
    /// What the checks had not finished with, and when that was read: reading
    /// it goes over the whole library.
    checks: Option<(Instant, std::sync::Arc<Unfinished>)>,
    /// By run and album: when a check was first read to be behind with the
    /// sweep idle.
    behind: HashMap<(String, String), Instant>,
}

#[derive(Default)]
pub(crate) struct Preparer {
    state: Mutex<State>,
    /// Held from before an image is fetched until the list names it, so that
    /// it is not removed as one nothing names.
    pub(super) images: Mutex<()>,
}

/// What the consent says about a list being prepared.
enum Consented {
    Yes,
    /// Paused, or the file cannot be read: the list stays as it is.
    Wait,
    No,
}

fn consented(app: &App, library: &str, run: &Run) -> Result<Consented, OpError> {
    let _lock = app.0.covers.lock();
    let (stored, status) = effective(app, Some(library))?;
    Ok(match (stored, status) {
        (Stored::Unreadable, _) => Consented::Wait,
        (Stored::Consent(c), Status::Active) if c.consent_id == run.consent_id => Consented::Yes,
        (Stored::Consent(c), Status::Paused) if c.consent_id == run.consent_id => Consented::Wait,
        _ => Consented::No,
    })
}

fn stands_back(host: &Host<'_>) -> bool {
    host.app.scan().is_running()
        || host.app.gate().snapshot().1
        || !Path::new(host.library).is_dir()
}

/// The release rule's run of this scan is still to finish, under a consent
/// that lets it: what it confirms can be on this list. A paused or lapsed rule
/// holds nothing back.
fn rule_first(host: &Host<'_>, scan_id: &str) -> Result<bool, OpError> {
    let unfinished = automation_runs::for_scan(host.conn, scan_id)?
        .filter(|r| matches!(r.state, RuleRunState::Owed | RuleRunState::Running));
    let Some(run) = unfinished else {
        return Ok(false);
    };
    let _lock = host.app.0.automation.lock();
    let (stored, status) = crate::automation::effective(host.app, Some(host.library))?;
    Ok(status == RuleStatus::Active
        && matches!(stored, RuleStored::Consent(c) if c.consent_id == run.consent_id))
}

impl Preparer {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hold this while an image is fetched and until it is named.
    pub(crate) fn fetching(&self) -> MutexGuard<'_, ()> {
        self.images.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Do the next thing for the lists to prepare: those of scans, oldest scan
    /// first, then the one the collector asked for.
    pub(crate) fn pass(&self, host: &Host<'_>) -> Result<Pass, OpError> {
        let (app, conn) = (host.app, host.conn);
        for id in db::skip_gone(conn, host.resolved, &app.now_iso())? {
            report(app, &id);
        }
        let mut runs = db::owed(conn, host.resolved)?;
        runs.retain(|r| r.kind == RunKind::Scan);
        runs.extend(
            db::open_asked(conn, host.resolved)?.filter(|r| r.state == RunState::Evaluating),
        );
        let mut again = None;
        for run in runs {
            if (host.interrupted)() {
                return Ok(Pass::Stopped);
            }
            match self.run(host, &run)? {
                Pass::Idle => {}
                Pass::Waits(d) => {
                    again = Some(again.map_or(d, |a: std::time::Duration| a.min(d)));
                }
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
        if db::set_state(host.conn, &run.id, to, why, &host.app.now_iso())? {
            report(host.app, &run.id);
        }
        Ok(Pass::Progressed)
    }

    fn run(&self, host: &Host<'_>, run: &Run) -> Result<Pass, OpError> {
        let (app, conn, timing) = (host.app, host.conn, host.timing);
        match consented(app, host.library, run)? {
            Consented::Yes => {}
            // Resuming writes a setting, which wakes.
            Consented::Wait => return Ok(Pass::Waits(timing.tick)),
            Consented::No => {
                super::check(app);
                return Self::end(host, run, RunState::Skipped, Some(SkipReason::Lapsed));
            }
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
            // A list that was owed keeps its record.
            let Some(record) = record else {
                return Self::end(host, run, RunState::Skipped, Some(SkipReason::ScanGone));
            };
            if app.ops().scan().checks_of(conn, &record)?.0.state == CheckState::Running
                || rule_first(host, &record.id)?
            {
                return Ok(Pass::Waits(timing.recheck));
            }
        }
        db::close_removed(conn, &run.id, &app.now_iso())?;
        let albums = db::albums(conn, &run.id)?;
        let pending: Vec<&AlbumRow> = albums
            .iter()
            .filter(|a| a.outcome.is_none() && a.album_id.is_some())
            .collect();
        if pending.is_empty() {
            // Nothing to approve: there is no list to wait for.
            let to = match albums.iter().any(|a| a.outcome == Some(Outcome::Eligible)) {
                true => RunState::AwaitingApproval,
                false => RunState::Done,
            };
            return Self::end(host, run, to, None);
        }
        // Nothing is decided about an album while the network is away.
        if !app.0.checks_online {
            return Ok(Pass::Waits(timing.tick));
        }
        let offline_for = self
            .state()
            .offline_until
            .map(|at| at.saturating_duration_since(Instant::now()))
            .filter(|left| !left.is_zero());
        if let Some(left) = offline_for {
            return Ok(Pass::Waits(left));
        }
        if run.state == RunState::Owed
            && db::set_state(conn, &run.id, RunState::Evaluating, None, &app.now_iso())?
        {
            report(app, &run.id);
        }
        let mut wait = None;
        for row in pending {
            let Some(album) = row.album_id.as_deref() else {
                continue;
            };
            let key = (run.id.clone(), album.to_owned());
            let not_before = self.state().not_before.get(&key).copied();
            let left = not_before
                .map(|at| at.saturating_duration_since(Instant::now()))
                .filter(|left| !left.is_zero())
                .or_else(|| app.gate().has_writer(&[album]).then_some(timing.recheck));
            match left {
                Some(d) => wait = Some(wait.map_or(d, |w: std::time::Duration| w.min(d))),
                None => return self.album(host, run, album),
            }
        }
        Ok(Pass::Waits(wait.unwrap_or(timing.recheck)))
    }

    /// What the checks have not finished with, and when that was read.
    fn checks(&self, host: &Host<'_>) -> Result<(Instant, std::sync::Arc<Unfinished>), OpError> {
        if let Some(held) = &self.state().checks
            && held.0.elapsed() < host.timing.recheck
        {
            return Ok(held.clone());
        }
        let at = Instant::now();
        let read = std::sync::Arc::new(unfinished(host.app, host.conn, host.resolved)?);
        self.state().checks = Some((at, read.clone()));
        Ok((at, read))
    }

    /// When to look at the album again, if the checks may still finish with
    /// it. What makes one stale wakes the sweep, but only once it is written,
    /// so an idle sweep has the last word when the album is still behind a
    /// while later: then the check could not look at it.
    fn checks_to_come(
        &self,
        host: &Host<'_>,
        key: &(String, String),
        read_at: Instant,
        checks: &Unfinished,
    ) -> Option<Instant> {
        let recheck = host.timing.recheck;
        let idle = !host.app.sweeper().is_busy();
        let mut state = self.state();
        if checks.finished(&key.1) {
            state.behind.remove(key);
            return None;
        }
        if !idle {
            state.behind.remove(key);
            state.checks = None;
            return Some(Instant::now() + recheck);
        }
        let first = *state.behind.entry(key.clone()).or_insert(read_at);
        (read_at < first + recheck).then(|| read_at + recheck)
    }

    /// Look at one album and record what comes of it.
    fn album(&self, host: &Host<'_>, run: &Run, album: &str) -> Result<Pass, OpError> {
        let (app, conn, timing) = (host.app, host.conn, host.timing);
        if !(host.reach)(DispatchPoint::CoverLookup(album.to_owned())) {
            return Ok(Pass::Stopped);
        }
        let (read_at, checks) = self.checks(host)?;
        let key = (run.id.clone(), album.to_owned());
        if let Some(at) = self.checks_to_come(host, &key, read_at, &checks) {
            self.state().not_before.insert(key, at);
            return Ok(Pass::Progressed);
        }
        let held = super::held_with_batches(app);
        let _images = self.fetching();
        let (found, answered) = assess(app, conn, album, host.transport, &held, &checks)?;
        if (host.interrupted)() {
            return Ok(Pass::Stopped);
        }
        // Reading and asking took their time: what allowed it may have
        // changed.
        if !matches!(consented(app, host.library, run)?, Consented::Yes) {
            return Ok(Pass::Progressed);
        }
        if stands_back(host) {
            return Ok(Pass::Waits(timing.recheck));
        }
        let now = app.now_iso();
        let facts;
        let answer = match &found {
            Assessment::Qualifies(q) => {
                facts = serde_json::to_string(&q.facts.tracks)
                    .map_err(|e| OpError::internal(e.to_string()))?;
                Answer {
                    outcome: Outcome::Eligible,
                    reason: None,
                    release_mbid: Some(&q.release_id),
                    image_sha256: Some(&q.image.sha256),
                    facts: Some(&facts),
                }
            }
            Assessment::Left(reason) => left(*reason),
            Assessment::NoAnswer if answered => {
                let tries = db::count_try(conn, &run.id, album)?;
                if tries < TRIES {
                    let at = Instant::now() + timing.retry * 4u32.pow(tries.saturating_sub(1));
                    self.state().not_before.insert(key, at);
                    return Ok(Pass::Progressed);
                }
                left(Reason::ImageUnavailable)
            }
            Assessment::NoAnswer => {
                self.state().offline_until = Some(Instant::now() + timing.retry);
                return Ok(Pass::Waits(timing.retry));
            }
        };
        if db::answer(conn, &run.id, album, &answer, &now)? {
            report(app, &run.id);
        }
        Ok(Pass::Progressed)
    }
}

fn left(reason: Reason) -> Answer<'static> {
    Answer {
        outcome: Outcome::LeftOut,
        reason: Some(reason),
        release_mbid: None,
        image_sha256: None,
        facts: None,
    }
}
