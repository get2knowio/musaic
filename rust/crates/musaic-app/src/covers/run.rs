//! Carrying out an approved list (spec 021), on a thread of its own, one album
//! at a time.
//!
//! The record under the config dir says what is left, so the thread keeps
//! nothing of its own. The work guard is taken for each album, not for the run,
//! so that a scan or a restore gets in between two. At its turn an album is
//! read again and written only if everything the list showed still holds; the
//! consent is read under its lock, which is held over that album's write.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use musaic_db::cover_runs::{self as db, Answer, Outcome, Reason, RunState};
use musaic_db::release_confirmations::evaluated_facts;
use musaic_events::Event;
use musaic_services::cover_consent::{Status, Stored};
use musaic_services::cover_eligibility::{self, Listed, TrackFacts, TurnEnv};
use musaic_services::cover_images::ImageStore;
use musaic_services::cover_record::{AlbumState, FileRecord, Progress, RunRecord};
use musaic_services::cover_write::{Flow, WriteOutcome, refresh_album, write_album};
use musaic_services::gate::WorkKind;

use super::{CoverPoint, effective, report};
use crate::App;
use crate::app::AppInner;
use crate::ops::OpError;

const LOG_TARGET: &str = "musaic.covers";

#[derive(Default)]
struct Ctl {
    wake: bool,
    shutdown: bool,
    /// Runs the collector stopped.
    stops: BTreeSet<String>,
}

#[derive(Default)]
struct Shared {
    ctl: Mutex<Ctl>,
    cv: Condvar,
}

impl Shared {
    fn ctl(&self) -> MutexGuard<'_, Ctl> {
        self.ctl.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The thread's handle.
#[derive(Default)]
pub(crate) struct CoverRunner {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// What one pass came to.
enum Pass {
    Idle,
    Progressed,
    Waits(Duration),
    /// A test's stop: leave everything as a process that died would.
    Died,
}

impl CoverRunner {
    pub(crate) fn wake(&self) {
        self.shared.ctl().wake = true;
        self.shared.cv.notify_all();
    }

    /// Start no further album of `run_id`. The caller holds the consent lock,
    /// so that no write is under way when this returns.
    pub(crate) fn stop_run(&self, run_id: &str) {
        self.shared.ctl().stops.insert(run_id.to_owned());
        self.wake();
    }

    fn stopped(&self, run_id: &str) -> bool {
        self.shared.ctl().stops.contains(run_id)
    }

    /// The app is closing: finish the album in hand and start no other.
    pub(crate) fn quit(&self) {
        self.shared.ctl().shutdown = true;
        self.shared.cv.notify_all();
    }

    fn quitting(&self) -> bool {
        self.shared.ctl().shutdown
    }

    pub(crate) fn stop_within(&self, timeout: Duration) -> bool {
        self.quit();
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

    /// Start the thread, once. It holds the app only while it works.
    pub(crate) fn start(&self, app: &App, recheck: Duration) {
        let weak = Arc::downgrade(&app.0);
        let shared = Arc::clone(&self.shared);
        // What a run that stopped still owes is announced now.
        shared.ctl().wake = app
            .0
            .cover_store
            .runs()
            .iter()
            .any(|r| r.info.refresh_owed || r.info.state == Progress::Running);
        let spawned = std::thread::Builder::new()
            .name("cover-run".into())
            .spawn(move || work(&shared, &weak, recheck));
        match spawned {
            Ok(handle) => {
                *self.thread.lock().unwrap_or_else(PoisonError::into_inner) = Some(handle);
            }
            Err(e) => app
                .log()
                .error(LOG_TARGET, &format!("the cover run did not start: {e}")),
        }
    }
}

fn work(shared: &Shared, app: &Weak<AppInner>, recheck: Duration) {
    let idle = Duration::from_secs(5);
    let mut waiting: Option<Duration> = None;
    loop {
        let woken = {
            let mut c = shared.ctl();
            let due = Instant::now() + waiting.unwrap_or(idle);
            loop {
                if c.shutdown {
                    return;
                }
                let left = due.saturating_duration_since(Instant::now());
                if c.wake || left.is_zero() {
                    break;
                }
                c = shared
                    .cv
                    .wait_timeout(c, left)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
            std::mem::take(&mut c.wake)
        };
        let Some(inner) = app.upgrade() else {
            return;
        };
        // With nothing asked and nothing waited for, there is nothing to do.
        if !woken && waiting.is_none() {
            continue;
        }
        let app_now = App(inner);
        let passed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pass(&app_now)));
        waiting = match passed {
            Ok(Ok(Pass::Idle)) => None,
            Ok(Ok(Pass::Progressed)) => Some(Duration::ZERO),
            Ok(Ok(Pass::Waits(d))) => Some(d),
            Ok(Ok(Pass::Died)) => return,
            Ok(Err(e)) => {
                app_now
                    .log()
                    .error(LOG_TARGET, &format!("a cover run failed: {e:?}"));
                Some(recheck)
            }
            Err(_) => {
                app_now.log().error(LOG_TARGET, "a cover run failed: panic");
                let store = app_now.0.cover_store.clone();
                let _edit = store.edit();
                for mut record in store.runs() {
                    super::reconcile::albums(&app_now, &mut record, None);
                }
                Some(recheck)
            }
        };
    }
}

/// The next thing for the approved runs, the oldest approval first.
fn pass(app: &App) -> Result<Pass, OpError> {
    let mut runs = app.0.cover_store.runs();
    runs.sort_by(|a, b| a.info.approved_at.cmp(&b.info.approved_at));
    let mut wait: Option<Duration> = None;
    for record in runs {
        if app.0.cover_runner.quitting() {
            return Ok(Pass::Idle);
        }
        if record.info.state != Progress::Running {
            refresh(app, &record.run_id)?;
            continue;
        }
        match turn(app, &record)? {
            Pass::Idle => {}
            Pass::Waits(d) => wait = Some(wait.map_or(d, |w| w.min(d))),
            done => return Ok(done),
        }
    }
    Ok(wait.map_or(Pass::Idle, Pass::Waits))
}

/// Change the record of `run_id` under the edit lock.
fn change(
    app: &App,
    run_id: &str,
    f: impl FnOnce(&mut RunRecord),
) -> Result<Option<RunRecord>, OpError> {
    let store = &app.0.cover_store;
    let _edit = store.edit();
    let Some(mut record) = store.get(run_id) else {
        return Ok(None);
    };
    f(&mut record);
    store
        .save(&record)
        .map_err(|e| OpError::internal(e.to_string()))?;
    Ok(Some(record))
}

/// One library-wide refresh for what the run wrote since the last one.
pub(crate) fn refresh(app: &App, run_id: &str) -> Result<(), OpError> {
    if app
        .0
        .cover_store
        .get(run_id)
        .is_some_and(|r| r.info.refresh_owed)
    {
        // Outside a bulk run, or the reruns it asks for would be skipped.
        app.bus().publish(&Event::BulkBatchCompleted);
        change(app, run_id, |r| r.info.refresh_owed = false)?;
    }
    Ok(())
}

/// End a run: what is left of it is not written, for `why`. It writes the
/// database, so it waits while a restore runs.
fn end(app: &App, run_id: &str, why: Option<Reason>) -> Result<Pass, OpError> {
    let Ok(_guard) = app.gate().begin_work() else {
        return Ok(Pass::Waits(app.0.cover_recheck));
    };
    let now = app.now_iso();
    let reason = why.map(|r| r.as_str().to_string());
    let mut left = Vec::new();
    change(app, run_id, |record| {
        record.info.state = Progress::Done;
        record.info.ended_at = Some(now.clone());
        record.info.reason = reason.clone();
        for album in &mut record.albums {
            if album.state == AlbumState::Pending {
                album.state = AlbumState::NotWritten;
                album.reason = reason.clone();
                left.push(album.album_id.clone());
            }
        }
    })?;
    let conn = musaic_db::open_connection(app.db_path())?;
    for album in left {
        mirror(&conn, run_id, &album, Outcome::LeftOut, why, &now)?;
    }
    db::set_state(&conn, run_id, RunState::Done, None, &now)?;
    refresh(app, run_id)?;
    app.0.cover_runner.shared.ctl().stops.remove(run_id);
    super::clean_images(app, &conn);
    report(app, run_id);
    Ok(Pass::Progressed)
}

/// Keep the database's row of a run in step, while it has one.
fn mirror(
    conn: &rusqlite::Connection,
    run_id: &str,
    album_id: &str,
    outcome: Outcome,
    reason: Option<Reason>,
    now: &str,
) -> Result<(), OpError> {
    db::answer(
        conn,
        run_id,
        album_id,
        &Answer {
            outcome,
            reason,
            release_mbid: None,
            image_sha256: None,
            facts: None,
        },
        now,
    )?;
    Ok(())
}

/// What the consent and the collector say about writing for `record` now.
enum May {
    Write,
    /// Paused, or the file cannot be read.
    Wait,
    No(Reason),
}

/// The caller holds the consent lock.
fn may(app: &App, record: &RunRecord) -> Result<May, OpError> {
    if app.0.cover_runner.stopped(&record.run_id) {
        return Ok(May::No(Reason::Stopped));
    }
    let (stored, status) = effective(app, app.library_dir().as_deref())?;
    let id = &record.info.consent_id;
    Ok(match (stored, status) {
        (Stored::Unreadable, _) => May::Wait,
        (Stored::Consent(c), Status::Active) if c.consent_id == *id => May::Write,
        (Stored::Consent(c), Status::Paused) if c.consent_id == *id => May::Wait,
        _ => May::No(Reason::ConsentEnded),
    })
}

fn listed(files: &[FileRecord]) -> Vec<TrackFacts> {
    files.iter().map(FileRecord::facts).collect()
}

/// Settle an album without writing anything of it.
fn leave(app: &App, run_id: &str, a: usize, why: Option<Reason>) -> Result<Pass, OpError> {
    let mut id = String::new();
    change(app, run_id, |record| {
        let album = &mut record.albums[a];
        album.state = match why {
            Some(_) => AlbumState::NotWritten,
            None => AlbumState::Gone,
        };
        album.reason = why.map(|r| r.as_str().to_string());
        id = album.album_id.clone();
    })?;
    let conn = musaic_db::open_connection(app.db_path())?;
    let outcome = match why {
        Some(_) => Outcome::LeftOut,
        None => Outcome::Gone,
    };
    mirror(&conn, run_id, &id, outcome, why, &app.now_iso())?;
    report(app, run_id);
    Ok(Pass::Progressed)
}

/// The next album of one run.
fn turn(app: &App, record: &RunRecord) -> Result<Pass, OpError> {
    let run_id = record.run_id.as_str();
    let recheck = app.0.cover_recheck;
    // The database file may be being replaced: it is not even read.
    if app.gate().snapshot().1 {
        return Ok(Pass::Waits(recheck));
    }
    let next = record
        .albums
        .iter()
        .position(|a| a.state == AlbumState::Pending);
    let allowed = {
        // Begun since: with the lock held, nothing waits for a restore.
        let Some(_db) = app.database_now() else {
            return Ok(Pass::Waits(recheck));
        };
        let _lock = app.0.covers.lock();
        may(app, record)?
    };
    match allowed {
        May::No(why) => return end(app, run_id, Some(why)),
        May::Wait => {
            refresh(app, run_id)?;
            return Ok(Pass::Waits(recheck));
        }
        May::Write => {}
    }
    let Some(a) = next else {
        return end(app, run_id, None);
    };
    let album = &record.albums[a];
    let id = album.album_id.clone();
    if !hook(app, &CoverPoint::Turn(id.clone())) {
        return Ok(Pass::Died);
    }
    let Some(library) = app.library_dir().filter(|l| Path::new(l).is_dir()) else {
        // An unmounted drive: wait, and mark nothing.
        refresh(app, run_id)?;
        return Ok(Pass::Waits(recheck));
    };
    if app.scan().is_running() {
        return Ok(Pass::Waits(recheck));
    }
    // Refused only while a restore runs.
    let Ok(_guard) = app.gate().begin(WorkKind::AlbumSave) else {
        return Ok(Pass::Waits(recheck));
    };
    let _db = app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
    let mut conn = musaic_db::open_connection(app.db_path())?;
    let held = super::held_with_batches(app);
    // Taken before the album is looked up, so that a rename under way is over.
    let Some(_slot) = app.gate().cover_album_slot(&[&id]) else {
        if held.ids.contains(&id) {
            return leave(app, run_id, a, Some(Reason::Held));
        }
        return Ok(Pass::Waits(recheck));
    };
    let store = app.0.cover_store.clone();
    // Read again: `record` is from before the wait for all of the above. A
    // renamed album has its turn under its new id.
    let same = |r: &RunRecord| {
        r.info.state == Progress::Running
            && r.albums[a].state == AlbumState::Pending
            && r.albums[a].album_id == id
    };
    if !store.get(run_id).is_some_and(|r| same(&r)) {
        return Ok(Pass::Progressed);
    }
    let Some(row) = evaluated_facts(&conn, &id)? else {
        return leave(app, run_id, a, None);
    };
    if row.missing_since.is_some_and(|m| !m.is_empty()) {
        return leave(app, run_id, a, Some(Reason::Missing));
    }
    let path = row.path.unwrap_or_default();
    if held.ids.contains(&id) || held.paths.contains(&path) {
        return leave(app, run_id, a, Some(Reason::Held));
    }
    let tracks = listed(&album.files);
    let images = ImageStore::new(app.config_dir());
    let env = TurnEnv {
        held: &held,
        images: &images,
        config_dir: app.config_dir(),
        space: &*app.0.free_space,
        open_for_write: &cover_eligibility::open_for_write,
    };
    let approved = Listed {
        release_id: &album.release_id,
        image_sha256: &album.image_sha256,
        tracks: &tracks,
    };
    let jpeg = match cover_eligibility::check_again(&conn, &id, &approved, &env)? {
        Ok(jpeg) => jpeg,
        Err(why) => return leave(app, run_id, a, Some(why)),
    };
    let edit = store.edit();
    let Some(mut record) = store.get(run_id).filter(same) else {
        return Ok(Pass::Progressed);
    };
    let owed = record.info.refresh_owed;
    // Recorded before anything is looked at again: a scan that starts from
    // now on finds the album held, and a refresh stays owed after a crash.
    record.albums[a].state = AlbumState::Writing;
    record.albums[a].path = path.clone();
    record.info.refresh_owed = true;
    store
        .save(&record)
        .map_err(|e| OpError::internal(e.to_string()))?;
    let outcome = {
        let _lock = app.0.covers.lock();
        let go = !app.scan().is_running()
            && !app.0.cover_runner.quitting()
            // Not known is not allowed: the album goes back to waiting.
            && matches!(may(app, &record), Ok(May::Write));
        if !go {
            record.albums[a].state = AlbumState::Pending;
            record.info.refresh_owed = owed;
            store
                .save(&record)
                .map_err(|e| OpError::internal(e.to_string()))?;
            return Ok(Pass::Waits(recheck));
        }
        let at = |point| match hook(app, &CoverPoint::Write(id.clone(), point)) {
            true => Flow::Continue,
            false => Flow::Stop,
        };
        write_album(&store, &mut record, a, &jpeg, Some(&at))
    };
    let (outcome, why, wrote) = match outcome {
        WriteOutcome::Stopped => return Ok(Pass::Died),
        WriteOutcome::Written => (Outcome::Written, None, true),
        WriteOutcome::PartlyDone(why) => (Outcome::PartlyDone, Some(why), true),
        WriteOutcome::NotWritten(why) => (Outcome::LeftOut, Some(why), false),
    };
    if !wrote {
        record.info.refresh_owed = owed;
        if let Err(e) = store
            .save(&record)
            .and_then(|()| store.drop_leads(run_id, a))
        {
            app.log()
                .warn(LOG_TARGET, &format!("a cover run record: {e}"));
        }
    }
    drop(edit);
    // The record has it. What was written is announced either way.
    if let Err(e) = mirror(&conn, run_id, &id, outcome, why, &app.now_iso()) {
        app.log().error(
            LOG_TARGET,
            &format!("a cover run's album could not be noted in the database: {e:?}"),
        );
    }
    if wrote {
        if !hook(app, &CoverPoint::Written(id.clone())) {
            return Ok(Pass::Died);
        }
        if let Err(e) = refresh_album(
            &mut conn,
            app.bus(),
            Some(&library),
            app.0.track_order,
            &app.now_iso(),
            &id,
            Path::new(&path),
        ) {
            app.log().error(
                LOG_TARGET,
                &format!("an album could not be read again after its cover: {e}"),
            );
        }
    }
    report(app, run_id);
    Ok(Pass::Progressed)
}

fn hook(app: &App, point: &CoverPoint) -> bool {
    app.0.cover_hook.as_ref().is_none_or(|hook| hook(point))
}
