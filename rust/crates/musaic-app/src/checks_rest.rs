//! Whether a health check has still to look at an album (specs 019 and 021).
//!
//! The one answer for the two that must not go by findings about to change:
//! the preparer of the cover lists and the dispatcher of the research after a
//! scan, which run on one thread. What a check is behind on is read from
//! stored state, the inputs its last completed run recorded. Whether that will
//! pass is observed of the running app ([`at_rest`]), and only delays: an album
//! no check is behind on needs no rest, and one that is behind while everything
//! rests is one a check could not look at. Neither says what is listed or sent.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use musaic_services::cover_eligibility::Unfinished;
use rusqlite::Connection;

use crate::App;
use crate::ops::OpError;

/// The checks at rest: how often the sweep was asked for a pass, and the newest
/// check run. The same value later says that nothing went on in between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rest {
    wakes: u64,
    last_run: i64,
}

/// `Some` when nothing is under way that can still make a check look at an
/// album. Asked in the order in which each can start the next: what holds the
/// work gate (a scan starts the fingerprint pool before it lets go; a writer
/// announces what it wrote), the pool (it announces an album's rows after the
/// last of them), the background subscribers an event started (the reruns,
/// which take the gate only once they run), and the sweep, which every one of
/// them wakes.
fn at_rest(app: &App, conn: &Connection) -> Result<Option<Rest>, OpError> {
    if app.sweep_should_wait()
        || app.pool().is_running()
        || !app.bus().wait_background_idle(Duration::ZERO)
    {
        return Ok(None);
    }
    let Some(wakes) = app.sweeper().at_rest() else {
        return Ok(None);
    };
    let last_run = musaic_db::findings::newest_run_id(conn)?;
    Ok(Some(Rest { wakes, last_run }))
}

/// One read of what the checks had not finished with.
#[derive(Clone)]
struct Read {
    started: Instant,
    ended: Instant,
    /// The checks were at rest before the read and still after it.
    rest: Option<Rest>,
    checks: Arc<Unfinished>,
}

/// The reads that decide whether a check could not look at an album or has
/// still to.
#[derive(Default)]
struct Reads {
    last: Option<Read>,
    /// The first read made at the rest `last` was made at.
    first: Option<Read>,
}

impl Reads {
    fn add(&mut self, read: Read) {
        if read.rest.is_none() || self.first.as_ref().is_none_or(|f| f.rest != read.rest) {
            self.first = read.rest.is_some().then(|| read.clone());
        }
        self.last = Some(read);
    }

    /// Whether a check that is behind on `album_id` stays so: nothing is under
    /// way `now`, and nothing was since a read at least `apart` before the
    /// last one, with the album behind in both. A write is committed a moment
    /// before it is announced, which one read cannot tell from a check that
    /// could not look.
    fn stays_behind(&mut self, album_id: &str, now: Option<Rest>, apart: Duration) -> bool {
        if now.is_none() {
            self.first = None;
        }
        let (Some(first), Some(last)) = (&self.first, &self.last) else {
            return false;
        };
        now == first.rest
            && now == last.rest
            && first.ended + apart <= last.started
            && !first.checks.finished(album_id)
            && !last.checks.finished(album_id)
    }
}

/// What was read, shared by the preparer and the dispatcher.
#[derive(Default)]
pub(crate) struct ChecksRest(Mutex<Reads>);

impl ChecksRest {
    fn reads(&self) -> MutexGuard<'_, Reads> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn held(&self, for_: Duration) -> Option<Arc<Unfinished>> {
        let reads = self.reads();
        let last = reads.last.as_ref()?;
        (last.ended.elapsed() < for_).then(|| last.checks.clone())
    }

    /// What the checks have not finished with. Reading it goes over the whole
    /// library, so one read answers for the albums looked at within `for_`.
    pub(crate) fn read(
        &self,
        app: &App,
        conn: &Connection,
        library: &str,
        for_: Duration,
    ) -> Result<Arc<Unfinished>, OpError> {
        match self.held(for_) {
            Some(held) => Ok(held),
            None => self.read_now(app, conn, library),
        }
    }

    fn read_now(
        &self,
        app: &App,
        conn: &Connection,
        library: &str,
    ) -> Result<Arc<Unfinished>, OpError> {
        let before = at_rest(app, conn)?;
        let started = Instant::now();
        let checks = Arc::new(to_run(app, conn, library)?);
        let ended = Instant::now();
        let after = at_rest(app, conn)?;
        self.reads().add(Read {
            started,
            ended,
            rest: before.filter(|rest| after == Some(*rest)),
            checks: checks.clone(),
        });
        Ok(checks)
    }

    /// Whether the checks that are behind on `albums` stay so: they could not
    /// look at them, and nothing under way will bring them back.
    pub(crate) fn stay_behind(
        &self,
        app: &App,
        conn: &Connection,
        albums: &[&str],
        apart: Duration,
    ) -> Result<bool, OpError> {
        let now = at_rest(app, conn)?;
        let mut reads = self.reads();
        Ok(albums.iter().all(|a| reads.stays_behind(a, now, apart)))
    }

    /// Whether a check has still to look at one of `albums`. "No" is always
    /// read now; "yes" may be up to `apart` old, so that waiting reads the
    /// library no more often than that.
    pub(crate) fn still_to_come(
        &self,
        app: &App,
        conn: &Connection,
        library: &str,
        albums: &[String],
        apart: Duration,
    ) -> Result<bool, OpError> {
        let behind = |checks: &Unfinished| -> Vec<&str> {
            let of = albums.iter().filter(|a| !checks.finished(a));
            of.map(String::as_str).collect()
        };
        let mut left = self.held(apart).map(|c| behind(&c)).unwrap_or_default();
        if left.is_empty() {
            left = behind(&*self.read_now(app, conn, library)?);
        }
        Ok(!left.is_empty() && !self.stay_behind(app, conn, &left, apart)?)
    }
}

/// What the check sweep would run now. Offline that leaves out what a check
/// needs the network for: it does not come until the app is online.
fn to_run(app: &App, conn: &Connection, library: &str) -> Result<Unfinished, OpError> {
    let env = &app.0.checks_env;
    let plan = musaic_checks::inputs::plan_stale(conn, env, library, app.now())
        .map_err(|e| OpError::internal(e.to_string()))?;
    let plan = match app.0.checks_online {
        true => plan,
        false => musaic_checks::offline::limit(conn, env, library, plan)?.runnable,
    };
    Ok(Unfinished::planned(plan))
}

#[cfg(test)]
mod tests {
    use super::*;

    const APART: Duration = Duration::from_secs(2);

    fn rest(wakes: u64, last_run: i64) -> Option<Rest> {
        Some(Rest { wakes, last_run })
    }

    /// A read that took no time: its second, its rest and the album it found
    /// behind.
    type At = (u64, Option<Rest>, &'static str);

    fn reads(of: &[At]) -> Reads {
        let start = Instant::now();
        let mut reads = Reads::default();
        for (second, rest, behind) in of {
            let at = start + Duration::from_secs(*second);
            reads.add(Read {
                started: at,
                ended: at,
                rest: *rest,
                checks: Arc::new(Unfinished::of([behind.to_string()])),
            });
        }
        reads
    }

    #[test]
    fn an_album_stays_behind_only_after_two_reads_apart_at_one_rest() {
        let still = rest(4, 9);
        let cases: [(&str, &[At], Option<Rest>, bool); 9] = [
            ("nothing read", &[], still, false),
            ("one read", &[(0, still, "a")], still, false),
            (
                "too soon",
                &[(0, still, "a"), (1, still, "a")],
                still,
                false,
            ),
            ("twice", &[(0, still, "a"), (2, still, "a")], still, true),
            (
                "woken between",
                &[(0, still, "a"), (2, rest(5, 9), "a")],
                rest(5, 9),
                false,
            ),
            (
                "a run between",
                &[(0, still, "a"), (2, rest(4, 10), "a")],
                rest(4, 10),
                false,
            ),
            (
                "busy between, and rest since for a moment only",
                &[(0, still, "a"), (1, None, "a"), (2, still, "a")],
                still,
                false,
            ),
            (
                "behind only since",
                &[(0, still, "b"), (2, still, "a")],
                still,
                false,
            ),
            (
                "something since the last read",
                &[(0, still, "a"), (2, still, "a")],
                rest(4, 10),
                false,
            ),
        ];
        for (what, of, now, stays) in cases {
            assert_eq!(reads(of).stays_behind("a", now, APART), stays, "{what}");
        }
    }

    #[test]
    fn work_seen_between_two_reads_starts_over() {
        let still = rest(4, 9);
        let mut reads = reads(&[(0, still, "a"), (2, still, "a")]);
        assert!(!reads.stays_behind("a", None, APART));
        assert!(!reads.stays_behind("a", still, APART));
    }
}
