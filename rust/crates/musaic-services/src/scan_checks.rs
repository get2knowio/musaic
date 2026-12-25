//! Whether the health checks have finished for the albums a scan found new
//! (spec 018), derived from the recorded check runs on every ask, so the
//! answer is the same after a restart. Read only: `scan.summary` and
//! `scan.retry_checks` use it.
//!
//! For each registered check and album, the newest ended run made after the
//! scan's save whose scope covers the album decides: completed, with the
//! album evaluated, is done; failed, or listed as not evaluated, is
//! incomplete; no such run is still running. A later change to the album
//! does not reopen it: the runs are judged, not their inputs.

use std::collections::{HashMap, HashSet};

use musaic_checks::{CheckError, Registry};
use musaic_db::findings::{self, EndedRun};
use rusqlite::{Connection, OptionalExtension};

/// The checks on a set of albums, taken together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Final,
    Running,
    Incomplete,
}

/// Why a check is incomplete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckReason {
    Failed,
    NotEvaluated,
    /// It asks MusicBrainz about one of the albums and the app is offline.
    NeedsNetwork,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncompleteCheck {
    pub check: String,
    pub reason: CheckReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanChecks {
    /// `Running` while any check has still to run, whatever else failed.
    pub state: CheckState,
    /// The checks that ran and did not finish, or cannot run, in display
    /// order.
    pub incomplete: Vec<IncompleteCheck>,
}

/// What the answer depends on besides the recorded runs.
#[derive(Debug, Clone, Copy)]
pub struct Conditions<'a> {
    /// Resolved, as the check runs record it.
    pub library_path: &'a str,
    /// Only runs after this one count.
    pub after_run_id: i64,
    /// Checks may use the network.
    pub online: bool,
    /// A scan runs or the fingerprint pass does.
    pub fingerprints_coming: bool,
}

/// For each album, the newest of `runs` (newest first) that looked at it.
/// Read run by run, not album by album: a large library has thousands of runs
/// of one album each.
fn newest_covering<'r>(
    runs: &'r [(EndedRun, Option<HashSet<String>>)],
    check_id: &str,
    whole: bool,
    albums: &[String],
) -> Vec<Option<&'r EndedRun>> {
    let mut found = vec![None; albums.len()];
    let mut open: HashMap<&str, usize> = (albums.iter().enumerate())
        .map(|(i, a)| (a.as_str(), i))
        .collect();
    for (run, list) in runs.iter().filter(|(r, _)| r.check_id == check_id) {
        if open.is_empty() {
            break;
        }
        if whole || run.scope == "all" || run.scope == "incremental" {
            for (_, i) in open.drain() {
                found[i] = Some(run);
            }
        } else if let Some(list) = list {
            for album in list {
                if let Some(i) = open.remove(album.as_str()) {
                    found[i] = Some(run);
                }
            }
        }
    }
    found
}

/// What is known about an album's fingerprints.
struct Fingerprints {
    /// A file has neither a fingerprint nor a recorded rejection.
    lacking: bool,
    newest: Option<String>,
}

fn fingerprints(conn: &Connection, album: &str) -> rusqlite::Result<Fingerprints> {
    let tracks: i64 = conn
        .query_row(
            "SELECT ifnull(track_count, 0) FROM albums WHERE id = ?1",
            [album],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    let seen: i64 = conn.query_row(
        "SELECT COUNT(*) FROM (SELECT filename FROM track_fingerprints WHERE album_id = ?1 \
         UNION SELECT filename FROM fingerprint_rejects WHERE album_id = ?1)",
        [album],
        |r| r.get(0),
    )?;
    let newest = conn.query_row(
        "SELECT MAX(last_computed_at) FROM track_fingerprints WHERE album_id = ?1",
        [album],
        |r| r.get(0),
    )?;
    Ok(Fingerprints {
        lacking: seen < tracks,
        newest,
    })
}

/// The state of every registered check over `albums`.
pub fn state(
    conn: &Connection,
    registry: &Registry,
    albums: &[String],
    at: &Conditions<'_>,
) -> Result<ScanChecks, musaic_db::Error> {
    let mut incomplete = Vec::new();
    let mut running = false;
    // A run that was stopped, to make way for other work or by who asked for
    // it, says nothing about the albums: what ran before it stands.
    let stopped = [CheckError::Interrupted, CheckError::Cancelled].map(|e| e.to_string());
    let stopped = stopped.each_ref().map(String::as_str);
    let runs: Vec<(EndedRun, Option<HashSet<String>>)> = if albums.is_empty() {
        Vec::new()
    } else {
        findings::ended_runs_after(conn, at.library_path, at.after_run_id, &stopped)?
            .into_iter()
            .map(|r| {
                let list = serde_json::from_str(&r.scope).ok();
                (r, list)
            })
            .collect()
    };
    for meta in registry.all_meta() {
        let Some(check) = registry.get(meta.id) else {
            continue;
        };
        // Offline, only these wait for a run; the others need the network.
        let judged = if check.uses_network() && !at.online {
            Some(musaic_checks::offline::judged(
                check.as_ref(),
                conn,
                at.library_path,
            )?)
        } else {
            None
        };
        let newest = newest_covering(&runs, meta.id, check.sees_whole_library(), albums);
        let mut reason = None;
        for (album, newest) in albums.iter().zip(newest) {
            let verdict = match newest {
                None => None,
                Some(r) if !r.completed => Some(CheckReason::Failed),
                Some(r) if r.unevaluated.iter().any(|a| a == album) => {
                    Some(CheckReason::NotEvaluated)
                }
                Some(r) => {
                    // Times are whole seconds, so a fingerprint written in the
                    // second the run started counts as covered: taking it as
                    // newer could leave the answer running for good, when the
                    // run did see it and nothing reruns it. If the run missed
                    // it, its recorded inputs differ, the background sweep runs
                    // the check again, and the answer was early by that long.
                    if check.reads_fingerprints() {
                        let f = fingerprints(conn, album)?;
                        running |= (at.fingerprints_coming && f.lacking)
                            || f.newest.is_some_and(|n| n > r.started_at);
                    }
                    continue;
                }
            };
            if judged.as_ref().is_some_and(|j| !j.contains(album)) {
                reason = Some(CheckReason::NeedsNetwork);
                continue;
            }
            match verdict {
                None => running = true,
                Some(v) => {
                    // A failure says more than an album left out.
                    if reason != Some(CheckReason::Failed) {
                        reason = Some(v);
                    }
                }
            }
        }
        if let Some(reason) = reason {
            incomplete.push(IncompleteCheck {
                check: meta.id.to_string(),
                reason,
            });
        }
    }
    let state = if running {
        CheckState::Running
    } else if incomplete.is_empty() {
        CheckState::Final
    } else {
        CheckState::Incomplete
    };
    Ok(ScanChecks { state, incomplete })
}
