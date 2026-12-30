//! The dispatcher (spec 019): sends what committed scans owe, once.
//!
//! One thread. Whatever wakes it (an event, the pool's or the sweep's change
//! signal, the start of the app, a timer) only says "look again": every
//! decision is read from stored state, the `scan_dispatches` rows first. With
//! nothing owed a look is one indexed read.
//!
//! For each owed row, oldest first: the record must still be current and the
//! consent it was owed under still in force; no scan may be running, the
//! checks on its new albums must be final and no writer on them running. A row
//! that has to wait is passed over. Then each new album that was never looked
//! up as it is now is looked up, paced, one at a time, over the background
//! network path; the matches of one such round start one rerun of the checks,
//! not one each. Then, once no check has still to look at them
//! ([`crate::checks_rest`]), the albums are classified as Research all
//! classifies them and one request is made per question not asked before.
//!
//! The same thread runs the automation rule (spec 020,
//! [`crate::automation`]), an album a pass and before anything is sent: what
//! is asked about a scan waits for the rule's run of it, so nothing is asked
//! that the rule is about to settle.
//!
//! It takes the work guard only while it asks, never starts a check, writes no
//! music file and approves nothing. A restore [suspends](Dispatcher::suspend)
//! it; shutdown [stops](Dispatcher::stop_within) it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use musaic_db::automation_runs::{self, RunState};
use musaic_db::cover_runs;
use musaic_db::delegated_work::{self as db, BatchOrigin, Once};
use musaic_db::local_attempts::{self, FailReason, Outcome};
use musaic_db::scan_commits::{self, Kind, ScanRecord};
use musaic_db::scan_dispatches::{self, Dispatch, LeftOut, SkipReason, Waiting};
use musaic_events::{AgentWhat, CallbackId, Event, EventKind, Subscriber, Topic};
use musaic_services::automation_consent::{Status as RuleStatus, Stored as RuleStored};
use musaic_services::batch_record::BatchState;
use musaic_services::production::{Parts, SharedTransport};
use musaic_services::research_classify::{Equivalence, Reason};
use musaic_services::research_consent::{State as ConsentState, Stored};
use musaic_services::scan_checks::CheckState;
use rusqlite::Connection;

use crate::app::{App, AppInner};
use crate::automation::{Host, Pass, Runner};
use crate::desktop_research::{Ask, AskError, BatchRef};
use crate::ops::OpError;
use crate::ops::record::HeldBatch;

/// The logger name of the dispatcher's lines.
const LOG_TARGET: &str = "musaic.research_after_scan";
/// How many times a lookup a service fails is tried.
const TRIES: u32 = 3;

/// Where the dispatcher is, for a test to look or to stop it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchPoint {
    /// About to look at what is owed.
    Look,
    /// About to look an album up.
    Lookup(String),
    /// The batch is stored on the row; no request made yet.
    BatchStored,
    /// That many requests made by this pass.
    Queued(usize),
    /// Every request made; the row is still owed.
    Finishing,
    /// The automation rule is about to evaluate an album.
    RuleLookup(String),
    /// The rule found one release and is about to confirm it.
    RuleEffect(String),
    /// The rule's confirmation is committed and not yet announced.
    RuleCommitted(String),
    /// A cover list is about to look at an album.
    CoverLookup(String),
}

/// Called at each [`DispatchPoint`]; `false` ends the dispatcher there, as a
/// process that died would.
pub type DispatchHook = Arc<dyn Fn(&DispatchPoint) -> bool + Send + Sync>;

/// How long the dispatcher sleeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchTiming {
    /// While a row waits for something that can pass.
    pub recheck: Duration,
    /// Otherwise, without a wake.
    pub tick: Duration,
    /// Before a failed lookup is tried again; four times longer each time a
    /// service fails it.
    pub retry: Duration,
}

impl Default for DispatchTiming {
    fn default() -> Self {
        DispatchTiming {
            recheck: Duration::from_secs(2),
            tick: Duration::from_secs(30),
            retry: Duration::from_secs(30),
        }
    }
}

#[derive(Default)]
struct Ctl {
    wake: bool,
    shutdown: bool,
    suspended: usize,
    /// A pass is running (it may hold a database connection).
    working: bool,
}

/// When a lookup that failed may be tried again. How often a service failed
/// it is on the scan's row, so that a restart grants no new tries.
#[derive(Default)]
struct Retries {
    /// By album and the digest of the album as it was.
    not_before: HashMap<(String, String), Instant>,
    /// The network did not answer: nothing is tried before this.
    offline_until: Option<Instant>,
}

#[derive(Default)]
struct Shared {
    ctl: Mutex<Ctl>,
    cv: Condvar,
    /// Set to stop a network request that is waiting (shutdown, suspension).
    stop: Arc<AtomicBool>,
    retries: Mutex<Retries>,
}

impl Shared {
    fn ctl(&self) -> MutexGuard<'_, Ctl> {
        self.ctl.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn retries(&self) -> MutexGuard<'_, Retries> {
        self.retries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self) {
        self.ctl().wake = true;
        self.cv.notify_all();
    }

    fn interrupted(&self) -> bool {
        let c = self.ctl();
        c.shutdown || c.suspended > 0
    }
}

/// The dispatcher's handle.
#[derive(Default)]
pub(crate) struct Dispatcher {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// Keeps the dispatcher out while held.
#[must_use = "the dispatcher resumes when this is dropped"]
pub(crate) struct Suspension {
    shared: Arc<Shared>,
}

impl Drop for Suspension {
    fn drop(&mut self) {
        let mut c = self.shared.ctl();
        c.suspended = c.suspended.saturating_sub(1);
        if c.suspended == 0 && !c.shutdown {
            self.shared.stop.store(false, Ordering::SeqCst);
            c.wake = true;
        }
        drop(c);
        self.shared.cv.notify_all();
    }
}

impl Dispatcher {
    /// The flag the lookups' transport stops on.
    pub(crate) fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.shared.stop)
    }

    pub(crate) fn wake(&self) {
        self.shared.wake();
    }

    /// Wait for the pass in progress to end and keep the dispatcher out until
    /// the returned guard drops. For a restore.
    pub(crate) fn suspend(&self) -> Suspension {
        let mut c = self.shared.ctl();
        c.suspended += 1;
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.cv.notify_all();
        while c.working {
            c = self
                .shared
                .cv
                .wait(c)
                .unwrap_or_else(PoisonError::into_inner);
        }
        Suspension {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Stop for good and wait up to `timeout` for the thread.
    pub(crate) fn stop_within(&self, timeout: Duration) -> bool {
        self.shared.ctl().shutdown = true;
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.cv.notify_all();
        let handle = self
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let Some(handle) = handle else {
            return true;
        };
        let deadline = Instant::now() + timeout;
        while !handle.is_finished() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = handle.join();
        true
    }

    /// Start the thread, once. It holds the app only while it looks.
    pub(crate) fn start(
        &self,
        app: &App,
        parts: Parts,
        transport: SharedTransport,
        timing: DispatchTiming,
        hook: Option<DispatchHook>,
    ) {
        let weak = Arc::downgrade(&app.0);
        let shared = Arc::clone(&self.shared);
        // Asked here, so that an app owing nothing opens no database behind
        // its caller's back right after it started. A list that was still
        // being evaluated when the app closed is not carried on.
        shared.ctl().wake = musaic_db::open_connection(app.db_path())
            .and_then(|c| {
                automation_runs::interrupt_evaluating(&c, &app.now_iso())?;
                Ok(scan_dispatches::any_owed(&c)?
                    || automation_runs::any_unfinished(&c)?
                    || cover_runs::any_preparing(&c)?)
            })
            .unwrap_or(true);
        let worker = Worker {
            shared,
            parts,
            transport,
            rule: Runner::default(),
            timing,
            hook,
        };
        let spawned = std::thread::Builder::new()
            .name("research-after-scan".into())
            .spawn(move || worker.run(&weak));
        match spawned {
            Ok(handle) => {
                *self.thread.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
            }
            Err(e) => app
                .log()
                .error(LOG_TARGET, &format!("the dispatcher did not start: {e}")),
        }
    }
}

/// Wake the dispatcher on what can change what it waits for. It never hears
/// its own report.
pub(crate) fn subscribe(app: &App) {
    for kind in [
        EventKind::LibraryScanCompleted,
        EventKind::ChecksRerunFinished,
        EventKind::TrackFingerprinted,
        EventKind::AlbumMbAnchorSet,
        EventKind::AlbumRenamed,
        EventKind::AlbumSaveChanged,
        EventKind::AlbumBatchChanged,
        EventKind::BulkBatchCompleted,
        EventKind::SettingsChanged,
        EventKind::AgentStateChanged,
    ] {
        let weak = Arc::downgrade(&app.0);
        app.bus().register(
            Topic::Kind(kind),
            Subscriber::from_fn(move |event| {
                let other_agent_state = matches!(
                    event,
                    Event::AgentStateChanged { what, .. } if *what != AgentWhat::Pairings
                );
                if !other_agent_state && let Some(inner) = weak.upgrade() {
                    inner.dispatcher.wake();
                }
                Ok(())
            })
            // After the inline subscribers that write what a look reads.
            .priority(300)
            .name("research_after_scan_wake"),
        );
    }
    for changed in [app.pool().changed(), app.sweeper().changed()] {
        let weak = Arc::downgrade(&app.0);
        changed.add_listener(Arc::new(move || {
            if let Some(inner) = weak.upgrade() {
                inner.dispatcher.wake();
            }
        }));
    }
}

/// What one look at a row came to.
enum Looked {
    /// The row is finished, or gone.
    Ended,
    /// It waits for something that can pass: look again after this long, or
    /// at a wake.
    Waits(Duration),
    /// The dispatcher was stopped, suspended or told to end.
    Stopped,
}

/// What the lookup step came to.
enum Lookups {
    /// Every album was looked up before, or used up its tries.
    NoneNeeded,
    /// Some were made, over as long as their pacing took.
    Made,
    Ended(Looked),
}

/// Lookups whose changes to albums ask for one rerun of the checks together:
/// each is published under `in_bulk_run`, and one `BulkBatchCompleted` follows
/// when this drops, if there was any. Should the app die before that, the check
/// sweep of the next start finds what changed from the recorded inputs.
struct Grouped<'a> {
    app: &'a App,
    changed: Arc<AtomicBool>,
    listener: CallbackId,
}

impl<'a> Grouped<'a> {
    fn new(app: &'a App) -> Self {
        let changed = Arc::new(AtomicBool::new(false));
        let (seen, here) = (changed.clone(), std::thread::current().id());
        // Heard on the publishing thread: another's bulk run is its own.
        let listener = Subscriber::from_fn(move |_| {
            if std::thread::current().id() == here && musaic_events::in_bulk_run() {
                seen.store(true, Ordering::SeqCst);
            }
            Ok(())
        })
        .name("research_after_scan_grouped");
        let id = listener.id();
        app.bus().register(Topic::AlbumScoped, listener);
        Grouped {
            app,
            changed,
            listener: id,
        }
    }

    fn run<R>(&self, lookup: impl FnOnce() -> R) -> R {
        musaic_events::context::with_bulk_run(lookup)
    }
}

impl Drop for Grouped<'_> {
    fn drop(&mut self) {
        self.app
            .bus()
            .unregister(Topic::AlbumScoped, &self.listener);
        if self.changed.load(Ordering::SeqCst) {
            self.app.bus().publish(&Event::BulkBatchCompleted);
        }
    }
}

/// Why an album was left out; the first that applies is the one it is counted
/// under.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Left {
    AlreadyAsked,
    AwaitingApproval,
    Settled,
    Missing,
    Held,
    NotAskable,
}

fn leave(left: &mut BTreeMap<String, Left>, album: &str, why: Left) {
    left.entry(album.to_owned())
        .and_modify(|w| *w = why.min(*w))
        .or_insert(why);
}

struct Worker {
    shared: Arc<Shared>,
    /// The resolver over the background network path.
    parts: Parts,
    /// The same path, for the rule's own lookups.
    transport: SharedTransport,
    rule: Runner,
    timing: DispatchTiming,
    hook: Option<DispatchHook>,
}

impl Worker {
    fn run(&self, app: &Weak<AppInner>) {
        let mut waiting: Option<Duration> = None;
        loop {
            {
                let mut c = self.shared.ctl();
                let sleep = waiting
                    .unwrap_or(self.timing.tick)
                    .clamp(Duration::from_millis(1), self.timing.tick);
                let due = Instant::now() + sleep;
                loop {
                    if c.shutdown {
                        return;
                    }
                    let left = due.saturating_duration_since(Instant::now());
                    if c.suspended == 0 && (c.wake || left.is_zero()) {
                        break;
                    }
                    let left = if left.is_zero() { sleep } else { left };
                    c = self
                        .shared
                        .cv
                        .wait_timeout(c, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
                c.wake = false;
                c.working = true;
            }
            let Some(inner) = app.upgrade() else {
                self.shared.ctl().working = false;
                self.shared.cv.notify_all();
                return;
            };
            let app_now = App(inner);
            let looked =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.look(&app_now)));
            drop(app_now);
            // A failed pass is tried again at the next tick or wake.
            waiting = match looked {
                Ok(Ok(again)) => again,
                Ok(Err(e)) => {
                    log(app, &format!("research after scans failed: {e:?}"));
                    None
                }
                Err(_) => {
                    log(app, "research after scans failed: panic");
                    None
                }
            };
            self.shared.ctl().working = false;
            self.shared.cv.notify_all();
        }
    }

    /// `false` when the hook ends the dispatcher here.
    fn reach(&self, point: DispatchPoint) -> bool {
        let go_on = self.hook.as_ref().is_none_or(|hook| hook(&point));
        if !go_on {
            self.shared.ctl().shutdown = true;
        }
        go_on
    }

    /// One pass over what is owed: how soon to look again without a wake,
    /// `None` when nothing waits for something that can pass.
    fn look(&self, app: &App) -> Result<Option<Duration>, OpError> {
        if !self.reach(DispatchPoint::Look) {
            return Ok(None);
        }
        let conn = musaic_db::open_connection(app.db_path())?;
        let dispatches = scan_dispatches::any_owed(&conn)?;
        let covers = cover_runs::any_preparing(&conn)?;
        if !dispatches && !covers && !automation_runs::any_unfinished(&conn)? {
            return Ok(None);
        }
        // With the folder absent (an unmounted drive) nothing can be read, and
        // a lookup would only use up its tries.
        let Some(library) = app.library_dir().filter(|l| Path::new(l).is_dir()) else {
            return Ok(None);
        };
        let resolved = musaic_scan::py_resolve(Path::new(&library))
            .to_string_lossy()
            .into_owned();
        let reach = |point| self.reach(point);
        let interrupted = || self.shared.interrupted();
        let host = Host {
            app,
            conn: &conn,
            library: &library,
            resolved: &resolved,
            transport: &self.transport,
            timing: self.timing,
            reach: &reach,
            interrupted: &interrupted,
        };
        let again_of = |pass| match pass {
            Pass::Idle | Pass::Stopped => None,
            // One album a pass; the next at once.
            Pass::Progressed => Some(Duration::ZERO),
            Pass::Waits(d) => Some(d),
        };
        let ruled = self.rule.pass(&host)?;
        if matches!(ruled, Pass::Stopped) {
            return Ok(None);
        }
        let mut again: Option<Duration> = again_of(ruled);
        // After the rule, so that what it confirms is on the scan's list.
        if covers {
            let listed = app.0.cover_preparer.pass(&host)?;
            if matches!(listed, Pass::Stopped) {
                return Ok(None);
            }
            again = [again, again_of(listed)].into_iter().flatten().min();
        }
        if !dispatches {
            return Ok(again);
        }
        for scan_id in scan_dispatches::skip_gone(&conn, &resolved, &app.now_iso())? {
            if let Some(gone) = scan_dispatches::get(&conn, &scan_id)? {
                end_batch(app, &conn, &gone)?;
            }
            report(app, &scan_id);
        }
        for row in scan_dispatches::owed(&conn, &resolved)? {
            if self.shared.interrupted() {
                break;
            }
            match self.row(app, &conn, &library, &row)? {
                Looked::Ended => {}
                Looked::Waits(d) => again = Some(again.map_or(d, |a| a.min(d))),
                Looked::Stopped => break,
            }
        }
        Ok(again)
    }

    /// Whether the consent `row` was owed under is still in force; the row is
    /// ended when it is not.
    fn consented(
        &self,
        app: &App,
        conn: &Connection,
        library: &str,
        row: &Dispatch,
    ) -> Result<bool, OpError> {
        let held = super::pause_if_changed(app, Some(library))?;
        let holds = matches!(&held.stored, Stored::Consent(c)
            if c.state == ConsentState::On && Some(&c.consent_id) == row.consent_id.as_ref());
        if !holds
            && scan_dispatches::skip(
                conn,
                &row.scan_id,
                SkipReason::ConsentLapsed,
                &app.now_iso(),
            )?
        {
            end_batch(app, conn, row)?;
            report(app, &row.scan_id);
        }
        Ok(holds)
    }

    fn wait(
        app: &App,
        conn: &Connection,
        scan_id: &str,
        why: Option<Waiting>,
        again: Duration,
    ) -> Result<Looked, OpError> {
        if scan_dispatches::set_waiting(conn, scan_id, why, &app.now_iso())? {
            report(app, scan_id);
        }
        Ok(Looked::Waits(again))
    }

    fn row(
        &self,
        app: &App,
        conn: &Connection,
        library: &str,
        row: &Dispatch,
    ) -> Result<Looked, OpError> {
        loop {
            // Lookups take minutes for many albums, in which one can be
            // renamed, a save or a scan begin, or consent lapse: everything is
            // read again after them, before anything is asked.
            if let Some(looked) = self.step(app, conn, library, row)? {
                return Ok(looked);
            }
        }
    }

    /// One try at `row` from what is stored now; `None` after lookups.
    fn step(
        &self,
        app: &App,
        conn: &Connection,
        library: &str,
        row: &Dispatch,
    ) -> Result<Option<Looked>, OpError> {
        let scan_id = row.scan_id.as_str();
        if !self.consented(app, conn, library, row)? {
            return Ok(Some(Looked::Ended));
        }
        let Some(record) = scan_commits::get(conn, scan_id)? else {
            return Ok(Some(Looked::Ended));
        };
        let soon = self.timing.recheck;
        if app.scan().is_running() {
            return Self::wait(app, conn, scan_id, None, soon).map(Some);
        }
        let (checks, present) = app.ops().scan().checks_of(conn, &record)?;
        match checks.state {
            CheckState::Running => {
                let why = Some(Waiting::ChecksRunning);
                return Self::wait(app, conn, scan_id, why, soon).map(Some);
            }
            // Only a retry changes this, and a retry wakes.
            CheckState::Incomplete => {
                let why = Some(Waiting::ChecksIncomplete);
                return Self::wait(app, conn, scan_id, why, self.timing.tick).map(Some);
            }
            CheckState::Final => {}
        }
        // A wake comes with each album the rule decides.
        if self.rule_first(app, conn, library, scan_id)? {
            return Self::wait(app, conn, scan_id, None, soon).map(Some);
        }
        let new = scan_commits::albums(conn, scan_id, Kind::New)?;
        if writing(app, &new) {
            return Self::wait(app, conn, scan_id, None, soon).map(Some);
        }
        match self.lookups(app, conn, library, row, &present)? {
            Lookups::NoneNeeded => {}
            Lookups::Made => return Ok(None),
            Lookups::Ended(looked) => return Ok(Some(looked)),
        }
        // Asked from findings a check is about to change, a question could be
        // the wrong one. One that could not look at an album is not waited for
        // once nothing can still bring it there.
        let library_path = &record.library_path;
        let rest = &app.0.checks_rest;
        if !present.is_empty() && rest.still_to_come(app, conn, library_path, &present, soon)? {
            let why = Some(Waiting::ChecksRunning);
            return Self::wait(app, conn, scan_id, why, soon).map(Some);
        }
        self.ask(app, conn, library, row, &record, &new).map(Some)
    }

    /// The rule's run of this scan is still to finish, under a consent that
    /// lets it. A paused or lapsed rule holds nothing back.
    fn rule_first(
        &self,
        app: &App,
        conn: &Connection,
        library: &str,
        scan_id: &str,
    ) -> Result<bool, OpError> {
        let unfinished = automation_runs::for_scan(conn, scan_id)?
            .filter(|r| matches!(r.state, RunState::Owed | RunState::Running));
        let Some(run) = unfinished else {
            return Ok(false);
        };
        let _lock = app.0.automation.lock();
        let (stored, status) = crate::automation::effective(app, Some(library))?;
        Ok(status == RuleStatus::Active
            && matches!(stored, RuleStored::Consent(c) if c.consent_id == run.consent_id))
    }

    /// The present albums of `present` that nothing holds and that have no
    /// completed lookup as they are now, with the digest of each.
    fn never_looked_up(
        &self,
        app: &App,
        conn: &Connection,
        present: &[String],
    ) -> Result<Vec<(String, String)>, OpError> {
        if present.is_empty() {
            return Ok(Vec::new());
        }
        let ids = crate::agent::to_json_text(&present);
        let digests = musaic_services::attempt::attempt_digests(conn, Some(&ids))?;
        let mut out = Vec::new();
        for id in present {
            let Some(digest) = digests.get(id) else {
                continue;
            };
            if local_attempts::completed(conn, id, digest)?.is_some() {
                continue;
            }
            let row = musaic_db::renames::rename_plan_row(conn, id)?;
            let path = row.and_then(|r| r.path).unwrap_or_default();
            if app.holds(id, &path) {
                continue;
            }
            out.push((id.clone(), digest.clone()));
        }
        Ok(out)
    }

    /// Look up what was never looked up.
    fn lookups(
        &self,
        app: &App,
        conn: &Connection,
        library: &str,
        row: &Dispatch,
        present: &[String],
    ) -> Result<Lookups, OpError> {
        let scan_id = row.scan_id.as_str();
        let mut need = Vec::new();
        for (album, digest) in self.never_looked_up(app, conn, present)? {
            if scan_dispatches::lookup_failures(conn, scan_id, &album, &digest)? < TRIES {
                need.push((album, digest));
            }
        }
        if need.is_empty() {
            return Ok(Lookups::NoneNeeded);
        }
        let incomplete = Some(Waiting::LookupsIncomplete);
        // Told to stay off the network: nothing is tried.
        if !app.0.checks_online {
            return Self::wait(app, conn, scan_id, incomplete, self.timing.tick)
                .map(Lookups::Ended);
        }
        let offline_for = self
            .shared
            .retries()
            .offline_until
            .map(|at| at.saturating_duration_since(Instant::now()))
            .filter(|left| !left.is_zero());
        if let Some(left) = offline_for {
            return Self::wait(app, conn, scan_id, incomplete, left).map(Lookups::Ended);
        }
        // Dropped on every way out of here, waits included, and so before
        // anything waits for the rerun it asks for.
        let grouped = Grouped::new(app);
        // When the first of the albums still to try may be tried.
        let mut next: Option<Instant> = None;
        let mut later = |at: Instant| next = Some(next.map_or(at, |n| n.min(at)));
        for (album, digest) in need {
            let key = (album.clone(), digest.clone());
            let not_before = self.shared.retries().not_before.get(&key).copied();
            if let Some(at) = not_before.filter(|at| Instant::now() < *at) {
                later(at);
                continue;
            }
            if self.shared.interrupted() {
                return Ok(Lookups::Ended(Looked::Stopped));
            }
            if !self.consented(app, conn, library, row)? {
                return Ok(Lookups::Ended(Looked::Ended));
            }
            if app.scan().is_running()
                || app.gate().snapshot().1
                || writing(app, std::slice::from_ref(&album))
            {
                return Self::wait(app, conn, scan_id, None, self.timing.recheck)
                    .map(Lookups::Ended);
            }
            if scan_dispatches::set_waiting(
                conn,
                scan_id,
                Some(Waiting::LookingUp),
                &app.now_iso(),
            )? {
                report(app, scan_id);
            }
            if !self.reach(DispatchPoint::Lookup(album.clone())) {
                return Ok(Lookups::Ended(Looked::Stopped));
            }
            self.parts.resolver.invalidate(Some(&album));
            let answered = grouped.run(|| {
                self.parts
                    .resolve_checked(conn, Some(library), &album, "", false)
            });
            if self.shared.interrupted() {
                return Ok(Lookups::Ended(Looked::Stopped));
            }
            let attempt = local_attempts::for_digest(conn, &album, &digest)?;
            if attempt
                .as_ref()
                .is_some_and(|a| a.outcome != Outcome::Failed)
            {
                self.shared.retries().not_before.remove(&key);
                continue;
            }
            if let Err(e) = answered {
                app.log()
                    .warn(LOG_TARGET, &format!("album {album} was not looked up: {e}"));
            }
            // Offline says nothing about the album: not one of its tries, and
            // the others would fail the same way.
            if attempt.is_some_and(|a| a.reason == Some(FailReason::Offline)) {
                let pause = self.timing.retry;
                self.shared.retries().offline_until = Some(Instant::now() + pause);
                return Self::wait(app, conn, scan_id, incomplete, pause).map(Lookups::Ended);
            }
            let Some(failures) =
                scan_dispatches::add_lookup_failure(conn, scan_id, &album, &digest)?
            else {
                return Ok(Lookups::Ended(Looked::Ended));
            };
            if failures < TRIES {
                let at = Instant::now() + self.timing.retry * 4u32.pow(failures - 1);
                self.shared.retries().not_before.insert(key, at);
                later(at);
            }
        }
        match next {
            Some(at) => {
                let left = at.saturating_duration_since(Instant::now());
                Self::wait(app, conn, scan_id, incomplete, left).map(Lookups::Ended)
            }
            None => Ok(Lookups::Made),
        }
    }

    /// Make the requests and end the row, under the work guard.
    fn ask(
        &self,
        app: &App,
        conn: &Connection,
        library: &str,
        row: &Dispatch,
        record: &ScanRecord,
        new: &[String],
    ) -> Result<Looked, OpError> {
        let scan_id = row.scan_id.as_str();
        // Refused only while a restore runs.
        let Ok(_guard) = app.gate().begin_work() else {
            return Ok(Looked::Waits(self.timing.recheck));
        };
        let now = crate::agent::delegation::now_ms(app);
        let batch_id = row
            .batch_id
            .clone()
            .unwrap_or_else(crate::agent::delegation::uuid);
        let Some(batch_id) = scan_dispatches::start(conn, scan_id, &batch_id, &app.now_iso())?
        else {
            return Ok(Looked::Ended);
        };
        if row.batch_id.is_none() {
            report(app, scan_id);
        }
        if !self.reach(DispatchPoint::BatchStored) {
            return Ok(Looked::Stopped);
        }
        let batch = BatchRef {
            id: batch_id,
            origin: BatchOrigin::AfterScan,
            check_id: None,
            scan_id: Some(scan_id.to_owned()),
            started_at: now,
        };
        let _held = HeldBatch::new(app, &batch.id);
        // An earlier run of this dispatch may have asked some already: they
        // are done, whatever has become of them.
        let done: HashSet<(String, String)> =
            db::asked_in_batch(conn, &batch.id)?.into_iter().collect();
        let read =
            crate::ops::research::read(app, conn, library, Some(new), Equivalence::Question)?;

        let mut left: BTreeMap<String, Left> = BTreeMap::new();
        // `Missing` is every new album that is no longer there to ask about:
        // Missing now, removed, or merged into another since the scan.
        let listed: HashSet<&str> = read.albums.iter().map(|(a, _)| a.id.as_str()).collect();
        for id in new.iter().filter(|id| !listed.contains(id.as_str())) {
            leave(&mut left, id, Left::Missing);
        }
        for (album, classified) in &read.albums {
            for e in &classified.excluded {
                let why = match e.reason {
                    Reason::AwaitingApproval => Left::AwaitingApproval,
                    Reason::Settled => Left::Settled,
                    Reason::Missing => Left::Missing,
                    Reason::Held => Left::Held,
                    // Named one by one: a new reason has to be counted
                    // somewhere on purpose.
                    Reason::RejectedRelease
                    | Reason::AttemptFailed
                    | Reason::NoAttempt
                    | Reason::Ignored
                    | Reason::WaitingForIdentification
                    | Reason::Duplicates
                    | Reason::LayoutOnly => Left::NotAskable,
                };
                leave(&mut left, &album.id, why);
            }
        }

        let mut queued = 0_usize;
        let mut lapsed = false;
        'albums: for (album, classified) in &read.albums {
            for question in &classified.questions {
                let kind = question.kind.request_kind();
                if done.contains(&(album.id.clone(), kind.into())) {
                    continue;
                }
                if self.shared.interrupted() {
                    crate::agent::delegation::publish_pending(app, conn);
                    return Ok(Looked::Stopped);
                }
                if !self.consented(app, conn, library, row)? {
                    lapsed = true;
                    break 'albums;
                }
                let ask = Ask {
                    album_id: &album.id,
                    kind,
                    hint: "",
                    batch: &batch,
                    epoch: &record.library_epoch,
                };
                match crate::desktop_research::enqueue_after_scan(app, conn, &ask) {
                    Ok(Once::Queued) => {
                        queued += 1;
                        if queued.is_multiple_of(crate::agent::delegation::PUBLISH_PAGE as usize) {
                            crate::agent::delegation::publish_pending(app, conn);
                            report(app, scan_id);
                        }
                        if !self.reach(DispatchPoint::Queued(queued)) {
                            return Ok(Looked::Stopped);
                        }
                    }
                    Ok(Once::ThisBatch) => {}
                    Ok(Once::AlreadyAsked) => {
                        leave(&mut left, &album.id, Left::AlreadyAsked);
                    }
                    Ok(Once::OtherEpoch) => return Ok(Looked::Waits(self.timing.recheck)),
                    Ok(Once::NotOwed) => {
                        db::finish_batch(conn, &batch.id, crate::agent::delegation::now_ms(app))?;
                        crate::agent::delegation::publish_pending(app, conn);
                        return Ok(Looked::Ended);
                    }
                    Err(AskError::Missing) => {
                        leave(&mut left, &album.id, Left::Missing);
                    }
                    Err(AskError::Failed(e)) => {
                        app.log().error(
                            LOG_TARGET,
                            &format!("album {} could not be asked about: {e:?}", album.id),
                        );
                        leave(&mut left, &album.id, Left::NotAskable);
                    }
                }
            }
        }
        if !lapsed {
            if !self.reach(DispatchPoint::Finishing) {
                return Ok(Looked::Stopped);
            }
            // One renamed meanwhile was asked for under an id it no longer has.
            let listed_now = scan_commits::albums(conn, scan_id, Kind::New)?;
            if listed_now.iter().any(|id| !new.contains(id)) {
                crate::agent::delegation::publish_pending(app, conn);
                return Ok(Looked::Waits(self.timing.recheck));
            }
            // An album that was asked about was not left out, whatever else
            // about it has to wait.
            for (album, _) in db::asked_in_batch(conn, &batch.id)? {
                left.remove(&album);
            }
            let count = |why: Left| left.values().filter(|w| **w == why).count();
            let left_out = LeftOut {
                already_asked: count(Left::AlreadyAsked),
                awaiting_approval: count(Left::AwaitingApproval),
                settled: count(Left::Settled),
                // A removed album's row left the record too.
                missing: count(Left::Missing) + record.counts.new.saturating_sub(new.len()),
                held: count(Left::Held),
                not_askable: count(Left::NotAskable),
            };
            if scan_dispatches::finish(conn, scan_id, &left_out, &app.now_iso())? {
                report(app, scan_id);
            }
        }
        db::finish_batch(conn, &batch.id, crate::agent::delegation::now_ms(app))?;
        crate::agent::delegation::publish_pending(app, conn);
        Ok(Looked::Ended)
    }
}

fn report(app: &App, scan_id: &str) {
    app.bus().publish(&Event::ScanResearchChanged {
        scan_id: scan_id.to_owned(),
    });
}

/// The run that made `row`'s batch is over: without this one stopped part-way
/// would be shown as unfinished for good.
fn end_batch(app: &App, conn: &Connection, row: &Dispatch) -> Result<(), OpError> {
    if let Some(batch) = &row.batch_id {
        db::finish_batch(conn, batch, crate::agent::delegation::now_ms(app))?;
    }
    Ok(())
}

fn log(app: &Weak<AppInner>, line: &str) {
    if let Some(inner) = app.upgrade() {
        inner.log.error(LOG_TARGET, line);
    }
}

/// A save, batch or conversion of one of `albums` is running. An unfinished
/// one is not: its album is left out as held instead.
fn writing(app: &App, albums: &[String]) -> bool {
    let ids: Vec<&str> = albums.iter().map(String::as_str).collect();
    app.gate().has_writer(&ids)
        || app.0.batch_records.list().iter().any(|r| {
            r.header.state == BatchState::Running
                && r.header
                    .members
                    .iter()
                    .any(|m| ids.contains(&m.album_id.as_str()))
        })
}
