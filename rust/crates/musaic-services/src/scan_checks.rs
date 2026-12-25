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

use std::collections::HashSet;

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
    /// It asks MusicBrainz and the app is offline.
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

/// Whether a run looked at the album.
fn covers(run: &EndedRun, list: &Option<HashSet<String>>, whole: bool, album: &str) -> bool {
    whole
        || run.scope == "all"
        || run.scope == "incremental"
        || list.as_ref().is_some_and(|l| l.contains(album))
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
    // A run stopped to make way for other work is run again: it says nothing.
    let interrupted = CheckError::Interrupted.to_string();
    let runs: Vec<(EndedRun, Option<HashSet<String>>)> = if albums.is_empty() {
        Vec::new()
    } else {
        findings::ended_runs_after(conn, at.library_path, at.after_run_id, &interrupted)?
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
        let whole = check.sees_whole_library();
        let mut reason = None;
        for album in albums {
            let newest = runs
                .iter()
                .find(|(r, list)| r.check_id == meta.id && covers(r, list, whole, album));
            let verdict = match newest {
                None => None,
                Some((r, _)) if !r.completed => Some(CheckReason::Failed),
                Some((r, _)) if r.unevaluated.iter().any(|a| a == album) => {
                    Some(CheckReason::NotEvaluated)
                }
                Some((r, _)) => {
                    if check.reads_fingerprints() {
                        let f = fingerprints(conn, album)?;
                        running |= (at.fingerprints_coming && f.lacking)
                            || f.newest.is_some_and(|n| n > r.started_at);
                    }
                    continue;
                }
            };
            if check.uses_network() && !at.online {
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
