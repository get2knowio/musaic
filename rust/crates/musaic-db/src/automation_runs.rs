//! The rule's runs and, within each, one decision per album (spec 020).
//!
//! A run of a scan is `owed` → `running` → `done`, or ends `skipped`. A run
//! the collector asked for is `evaluating` → `awaiting_approval` → `running`
//! → `done`, or ends `cancelled` or `interrupted`. Nothing leaves a finished
//! state. A decision is pending until it has an outcome, and is made once; a
//! `would_confirm` of an approved list takes its final outcome in place.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::Result;
use crate::scan_dispatches::stored;

stored!(RunKind {
    Scan = "scan",
    RunNow = "run_now",
});

stored!(RunState {
    Owed = "owed",
    Evaluating = "evaluating",
    AwaitingApproval = "awaiting_approval",
    Running = "running",
    Done = "done",
    Skipped = "skipped",
    Cancelled = "cancelled",
    Interrupted = "interrupted",
});

stored!(
    /// Why a run was skipped.
    SkipReason {
        Lapsed = "lapsed",
        ScanGone = "scan_gone",
        NoAlbums = "no_albums",
        Paused = "paused",
    }
);

stored!(Outcome {
    Confirmed = "confirmed",
    WouldConfirm = "would_confirm",
    NotUnique = "not_unique",
    Incomplete = "incomplete",
    NoFit = "no_fit",
    Excluded = "excluded",
    Gone = "gone",
    CouldNotEvaluate = "could_not_evaluate",
    Changed = "changed",
});

/// The states nothing leaves.
const FINISHED: &str = "('done','skipped','cancelled','interrupted')";
/// How long a finished run the collector asked for is kept.
const RUN_NOW_DAYS: u32 = 90;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub kind: RunKind,
    pub scan_id: Option<String>,
    pub scope: Option<String>,
    pub consent_id: String,
    pub rule_id: String,
    pub library_path: String,
    pub library_epoch: String,
    pub state: RunState,
    pub reason: Option<SkipReason>,
    pub list_digest: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub ended_at: Option<String>,
}

const COLUMNS: &str = "r.id, r.kind, r.scan_id, r.scope, r.consent_id, r.rule_id, \
     r.library_path, r.library_epoch, r.state, r.reason, r.list_digest, r.created_at, \
     r.updated_at, r.ended_at";

fn run(r: &Row<'_>) -> rusqlite::Result<Run> {
    Ok(Run {
        id: r.get(0)?,
        kind: r.get(1)?,
        scan_id: r.get(2)?,
        scope: r.get(3)?,
        consent_id: r.get(4)?,
        rule_id: r.get(5)?,
        library_path: r.get(6)?,
        library_epoch: r.get(7)?,
        state: r.get(8)?,
        reason: r.get(9)?,
        list_digest: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
        ended_at: r.get(13)?,
    })
}

/// The run a committed scan is owed, or the record of why there is none.
#[derive(Debug, Clone, Copy)]
pub struct NewScanRun<'a> {
    pub scan_id: &'a str,
    pub consent_id: &'a str,
    pub rule_id: &'a str,
    pub library_path: &'a str,
    /// `None`: owed.
    pub skipped: Option<SkipReason>,
}

/// What a committing scan is told to record for the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanRunOwed {
    pub consent_id: String,
    pub rule_id: String,
    /// `None`: owed.
    pub skipped: Option<SkipReason>,
}

/// Write a scan's run; `None` when the scan already has one.
pub fn insert_scan_run(
    conn: &Connection,
    new: &NewScanRun<'_>,
    now_iso: &str,
) -> Result<Option<String>> {
    prune(conn, now_iso)?;
    let id = crate::delegated_work::uuid(conn)?;
    let state = match new.skipped {
        None => RunState::Owed,
        Some(_) => RunState::Skipped,
    };
    let written = conn.execute(
        "INSERT INTO automation_runs(id, kind, scan_id, consent_id, rule_id, library_path,
             library_epoch, state, reason, created_at, updated_at, ended_at)
         SELECT ?1, 'scan', ?2, ?3, ?4, ?5, epoch, ?6, ?7, ?8, ?8, ?9
         FROM library_epoch WHERE singleton = 1
         ON CONFLICT(scan_id) DO NOTHING",
        params![
            id,
            new.scan_id,
            new.consent_id,
            new.rule_id,
            new.library_path,
            state,
            new.skipped,
            now_iso,
            new.skipped.map(|_| now_iso),
        ],
    )?;
    Ok((written > 0).then_some(id))
}

/// The run a committing scan of `library_path` is owed, with a pending row
/// for each of its new `albums`: what becomes of them until the rule looks
/// (a rename, a merge, a removal) is then recorded against the run. In the
/// snapshot save's transaction.
pub fn owe(
    conn: &Connection,
    scan_id: &str,
    rule: &ScanRunOwed,
    library_path: &str,
    albums: &[&str],
    now_iso: &str,
) -> Result<()> {
    let new = NewScanRun {
        scan_id,
        consent_id: &rule.consent_id,
        rule_id: &rule.rule_id,
        library_path,
        skipped: rule.skipped,
    };
    if let Some(run) = insert_scan_run(conn, &new, now_iso)?
        && rule.skipped.is_none()
    {
        for album in albums {
            insert_pending(conn, &run, album)?;
        }
    }
    Ok(())
}

/// Write a run the collector asked for, `evaluating`.
pub fn insert_run_now(
    conn: &Connection,
    scope: &str,
    consent_id: &str,
    rule_id: &str,
    library_path: &str,
    now_iso: &str,
) -> Result<String> {
    prune(conn, now_iso)?;
    let id = crate::delegated_work::uuid(conn)?;
    conn.execute(
        "INSERT INTO automation_runs(id, kind, scope, consent_id, rule_id, library_path,
             library_epoch, state, created_at, updated_at)
         SELECT ?1, 'run_now', ?2, ?3, ?4, ?5, epoch, 'evaluating', ?6, ?6
         FROM library_epoch WHERE singleton = 1",
        params![id, scope, consent_id, rule_id, library_path, now_iso],
    )?;
    Ok(id)
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<Run>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM automation_runs r WHERE r.id = ?1"),
            [id],
            run,
        )
        .optional()?)
}

pub fn for_scan(conn: &Connection, scan_id: &str) -> Result<Option<Run>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM automation_runs r WHERE r.scan_id = ?1"),
            [scan_id],
            run,
        )
        .optional()?)
}

/// Every kept run, newest first.
pub fn list(conn: &Connection) -> Result<Vec<Run>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM automation_runs r ORDER BY r.created_at DESC, r.rowid DESC"
    ))?;
    let rows = stmt.query_map([], run)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The unfinished runs of scans of `library_path` in the database as it is
/// now, in commit order.
pub fn owed(conn: &Connection, library_path: &str) -> Result<Vec<Run>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM automation_runs r JOIN scan_commits c ON c.id = r.scan_id
         WHERE r.state IN ('owed','running') AND r.library_path = ?1
           AND r.library_epoch = (SELECT epoch FROM library_epoch WHERE singleton = 1)
         ORDER BY c.seq"
    ))?;
    let rows = stmt.query_map([library_path], run)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Whether any run is still to be worked on.
pub fn any_unfinished(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM automation_runs
             WHERE state IN ('owed','evaluating','awaiting_approval','running'))",
        [],
        |r| r.get(0),
    )?)
}

/// End the unfinished runs that are not of `library_path` in the database as
/// it is now (another folder, or a restored database): their ids.
pub fn skip_gone(conn: &Connection, library_path: &str, now_iso: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!(
        "UPDATE automation_runs SET state = 'skipped', reason = 'scan_gone', updated_at = ?2,
             ended_at = ?2
         WHERE state NOT IN {FINISHED} AND (library_path <> ?1
             OR library_epoch <> (SELECT epoch FROM library_epoch WHERE singleton = 1))
         RETURNING id"
    ))?;
    let rows = stmt.query_map([library_path, now_iso], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The run the collector asked for that is not finished, of `library_path` in
/// the database as it is now. There is at most one.
pub fn open_run_now(conn: &Connection, library_path: &str) -> Result<Option<Run>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM automation_runs r
                 WHERE r.kind = 'run_now' AND r.state NOT IN {FINISHED} AND r.library_path = ?1
                   AND r.library_epoch = (SELECT epoch FROM library_epoch WHERE singleton = 1)
                 ORDER BY r.rowid LIMIT 1"
            ),
            [library_path],
            run,
        )
        .optional()?)
}

/// The list is evaluated: wait for the collector's answer to it, whose digest
/// is `list_digest`.
pub fn await_approval(
    conn: &Connection,
    id: &str,
    list_digest: &str,
    now_iso: &str,
) -> Result<bool> {
    Ok(conn.execute(
        "UPDATE automation_runs SET state = 'awaiting_approval', list_digest = ?2,
             updated_at = ?3
         WHERE id = ?1 AND state = 'evaluating'",
        [id, list_digest, now_iso],
    )? > 0)
}

/// Move a run that has not finished to `to`. `reason` goes with `skipped`.
pub fn set_state(
    conn: &Connection,
    id: &str,
    to: RunState,
    reason: Option<SkipReason>,
    now_iso: &str,
) -> Result<bool> {
    Ok(conn.execute(
        &format!(
            "UPDATE automation_runs SET state = ?2, reason = ?3, updated_at = ?4,
                 ended_at = CASE WHEN ?2 IN {FINISHED} THEN ?4 END
             WHERE id = ?1 AND state NOT IN {FINISHED}"
        ),
        params![id, to, reason, now_iso],
    )? > 0)
}

/// At start: an evaluation that was under way is not carried on.
pub fn interrupt_evaluating(conn: &Connection, now_iso: &str) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE automation_runs SET state = 'interrupted', updated_at = ?1, ended_at = ?1
         WHERE state = 'evaluating'",
        [now_iso],
    )?)
}

/// Drop finished runs the collector asked for that ended more than 90 days
/// before `now_iso`. Runs of scans go with their scan record.
pub fn prune(conn: &Connection, now_iso: &str) -> Result<usize> {
    Ok(conn.execute(
        &format!(
            "DELETE FROM automation_runs WHERE kind = 'run_now' AND state IN {FINISHED}
             AND ended_at < strftime('%Y-%m-%dT%H:%M:%SZ', ?1, '-{RUN_NOW_DAYS} days')"
        ),
        [now_iso],
    )?)
}

/// An outcome and what goes with it.
#[derive(Debug, Clone, Copy)]
pub struct Decision<'a> {
    pub outcome: Outcome,
    pub reason: Option<&'a str>,
    pub release_mbid: Option<&'a str>,
    pub release_group_mbid: Option<&'a str>,
    /// Plain facts as JSON: no path, no secret.
    pub evidence: Option<&'a str>,
    pub inputs_digest: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionRow {
    pub id: String,
    pub run_id: String,
    /// `None` once the album is removed.
    pub album_id: Option<String>,
    pub title: String,
    pub artist: String,
    /// `None` while pending.
    pub outcome: Option<Outcome>,
    pub reason: Option<String>,
    pub release_mbid: Option<String>,
    pub release_group_mbid: Option<String>,
    pub evidence: Option<String>,
    pub inputs_digest: Option<String>,
    pub tries: u32,
    pub refreshed: bool,
    pub decided_at: Option<String>,
}

const DECISION: &str = "id, run_id, album_id, title, artist, outcome, reason, release_mbid, \
     release_group_mbid, evidence, inputs_digest, tries, refreshed, decided_at";

fn decision_row(r: &Row<'_>) -> rusqlite::Result<DecisionRow> {
    Ok(DecisionRow {
        id: r.get(0)?,
        run_id: r.get(1)?,
        album_id: r.get(2)?,
        title: r.get(3)?,
        artist: r.get(4)?,
        outcome: r.get(5)?,
        reason: r.get(6)?,
        release_mbid: r.get(7)?,
        release_group_mbid: r.get(8)?,
        evidence: r.get(9)?,
        inputs_digest: r.get(10)?,
        tries: r.get(11)?,
        refreshed: r.get(12)?,
        decided_at: r.get(13)?,
    })
}

/// A run's decisions, in the order they were added.
pub fn decisions(conn: &Connection, run_id: &str) -> Result<Vec<DecisionRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {DECISION} FROM automation_decisions WHERE run_id = ?1 ORDER BY rowid"
    ))?;
    let rows = stmt.query_map([run_id], decision_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// One decision; `None` when it is gone.
pub fn decision(conn: &Connection, id: &str) -> Result<Option<DecisionRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {DECISION} FROM automation_decisions WHERE id = ?1"),
            [id],
            decision_row,
        )
        .optional()?)
}

/// Decide the pending albums that were removed since the run listed them;
/// returns how many.
pub fn close_removed(conn: &Connection, run_id: &str, now_iso: &str) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE automation_decisions SET outcome = 'gone', reason = NULL, decided_at = ?2
         WHERE run_id = ?1 AND album_id IS NULL
             AND (outcome IS NULL OR outcome = 'would_confirm')",
        [run_id, now_iso],
    )?)
}

/// Whether the run has a confirmation no library-wide refresh covered yet.
pub fn unrefreshed(conn: &Connection, run_id: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM automation_decisions
             WHERE run_id = ?1 AND outcome = 'confirmed' AND refreshed = 0)",
        [run_id],
        |r| r.get(0),
    )?)
}

/// A refresh covered every confirmation the run made so far.
pub fn mark_refreshed(conn: &Connection, run_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE automation_decisions SET refreshed = 1
         WHERE run_id = ?1 AND outcome = 'confirmed'",
        [run_id],
    )?;
    Ok(())
}

/// A run's decisions by outcome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub confirmed: usize,
    pub would_confirm: usize,
    pub not_unique: usize,
    pub incomplete: usize,
    pub no_fit: usize,
    pub excluded: usize,
    pub gone: usize,
    pub could_not_evaluate: usize,
    pub changed: usize,
    pub pending: usize,
}

pub fn counts(conn: &Connection, run_id: &str) -> Result<Counts> {
    let mut stmt = conn.prepare(
        "SELECT outcome, COUNT(*) FROM automation_decisions WHERE run_id = ?1 GROUP BY outcome",
    )?;
    let rows = stmt.query_map([run_id], |r| {
        Ok((r.get::<_, Option<Outcome>>(0)?, r.get::<_, i64>(1)?))
    })?;
    let mut out = Counts::default();
    for row in rows {
        let (outcome, n) = row?;
        let slot = match outcome {
            None => &mut out.pending,
            Some(Outcome::Confirmed) => &mut out.confirmed,
            Some(Outcome::WouldConfirm) => &mut out.would_confirm,
            Some(Outcome::NotUnique) => &mut out.not_unique,
            Some(Outcome::Incomplete) => &mut out.incomplete,
            Some(Outcome::NoFit) => &mut out.no_fit,
            Some(Outcome::Excluded) => &mut out.excluded,
            Some(Outcome::Gone) => &mut out.gone,
            Some(Outcome::CouldNotEvaluate) => &mut out.could_not_evaluate,
            Some(Outcome::Changed) => &mut out.changed,
        };
        *slot = n.max(0) as usize;
    }
    Ok(out)
}

/// The run still takes decisions.
fn open(conn: &Connection, run_id: &str) -> Result<bool> {
    Ok(get(conn, run_id)?
        .is_some_and(|r| matches!(r.state, RunState::Evaluating | RunState::Running)))
}

/// The album's row in a run: its id and outcome.
fn row_of(
    conn: &Connection,
    run_id: &str,
    album_id: &str,
) -> Result<Option<(String, Option<Outcome>)>> {
    Ok(conn
        .query_row(
            "SELECT id, outcome FROM automation_decisions WHERE run_id = ?1 AND album_id = ?2",
            [run_id, album_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// The album has no final decision in the run.
pub(crate) fn undecided(conn: &Connection, run_id: &str, album_id: &str) -> Result<bool> {
    Ok(row_of(conn, run_id, album_id)?
        .is_none_or(|(_, o)| matches!(o, None | Some(Outcome::WouldConfirm))))
}

/// A pending row, naming the album as it is now.
fn insert_pending(conn: &Connection, run_id: &str, album_id: &str) -> Result<String> {
    let id = crate::delegated_work::uuid(conn)?;
    conn.execute(
        "INSERT INTO automation_decisions(id, run_id, album_id, title, artist)
         SELECT ?1, ?2, a.id, COALESCE(a.title, ''), COALESCE(a.album_artist, a.artist, '')
         FROM (SELECT 1) LEFT JOIN albums a ON a.id = ?3",
        [id.as_str(), run_id, album_id],
    )?;
    Ok(id)
}

/// Pending rows for a run's albums, named as they are now.
pub fn add_pending(conn: &Connection, run_id: &str, album_ids: &[&str]) -> Result<()> {
    for album in album_ids {
        insert_pending(conn, run_id, album)?;
    }
    Ok(())
}

/// Pending rows for a run's albums, named as the caller names them.
pub fn add_albums(
    conn: &Connection,
    run_id: &str,
    albums: &[(String, String, String)],
) -> Result<()> {
    let mut stmt = conn.prepare(
        "INSERT OR IGNORE INTO automation_decisions(id, run_id, album_id, title, artist)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (album, title, artist) in albums {
        let id = crate::delegated_work::uuid(conn)?;
        stmt.execute([id.as_str(), run_id, album, title, artist])?;
    }
    Ok(())
}

/// Write the album's decision, unchecked; returns its id.
pub(crate) fn write(
    conn: &Connection,
    run_id: &str,
    album_id: &str,
    d: &Decision<'_>,
    now_iso: &str,
) -> Result<String> {
    let id = match row_of(conn, run_id, album_id)? {
        Some((id, _)) => id,
        None => insert_pending(conn, run_id, album_id)?,
    };
    conn.execute(
        "UPDATE automation_decisions SET outcome = ?2, reason = ?3,
             release_mbid = COALESCE(?4, release_mbid),
             release_group_mbid = COALESCE(?5, release_group_mbid),
             evidence = COALESCE(?6, evidence), inputs_digest = COALESCE(?7, inputs_digest),
             decided_at = ?8
         WHERE id = ?1",
        params![
            id,
            d.outcome,
            d.reason,
            d.release_mbid,
            d.release_group_mbid,
            d.evidence,
            d.inputs_digest,
            now_iso,
        ],
    )?;
    Ok(id)
}

/// Decide an album of a run that still takes decisions; `false` when the run
/// does not, or the album already has its decision.
pub fn decide(
    conn: &Connection,
    run_id: &str,
    album_id: &str,
    d: &Decision<'_>,
    now_iso: &str,
) -> Result<bool> {
    crate::atomically(conn, |conn| {
        if !open(conn, run_id)? {
            return Ok(false);
        }
        let takes = match row_of(conn, run_id, album_id)? {
            None | Some((_, None)) => true,
            Some((_, Some(Outcome::WouldConfirm))) => d.outcome != Outcome::WouldConfirm,
            Some(_) => false,
        };
        if takes {
            write(conn, run_id, album_id, d, now_iso)?;
        }
        Ok(takes)
    })
}

/// Forget the tries that evaluating a list took: once approved, each album
/// has its own.
pub fn forget_tries(conn: &Connection, run_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE automation_decisions SET tries = 0
         WHERE run_id = ?1 AND outcome = 'would_confirm'",
        [run_id],
    )?;
    Ok(())
}

/// Count a failed try on the album's pending row; returns how many so far.
pub fn count_try(conn: &Connection, run_id: &str, album_id: &str) -> Result<u32> {
    crate::atomically(conn, |conn| {
        let id = match row_of(conn, run_id, album_id)? {
            Some((id, _)) => id,
            None => insert_pending(conn, run_id, album_id)?,
        };
        Ok(conn.query_row(
            "UPDATE automation_decisions SET tries = tries + 1 WHERE id = ?1 RETURNING tries",
            [id],
            |r| r.get(0),
        )?)
    })
}

/// A merge, for the row of `from` that is about to be deleted. What a run had
/// not decided about it ends as `gone` and stays with no album: the run did
/// not list the survivor on its account. What was decided becomes the
/// survivor's history, one per run, `confirmed` kept over anything else;
/// where the survivor is still to be decided by that run, it stays behind.
pub(crate) fn move_to_survivor(
    tx: &Connection,
    from: &str,
    into: &str,
    now_iso: &str,
) -> Result<usize> {
    let rows: Vec<(String, String, Option<Outcome>)> = {
        let mut stmt =
            tx.prepare("SELECT id, run_id, outcome FROM automation_decisions WHERE album_id = ?1")?;
        stmt.query_map([from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    let pending = |o: Option<Outcome>| matches!(o, None | Some(Outcome::WouldConfirm));
    let rank = |o: Option<Outcome>| u8::from(o != Some(Outcome::Confirmed));
    for (id, run_id, outcome) in &rows {
        if pending(*outcome) {
            tx.execute(
                "UPDATE automation_decisions SET outcome = 'gone', reason = NULL,
                     decided_at = ?2 WHERE id = ?1",
                [id.as_str(), now_iso],
            )?;
            continue;
        }
        match row_of(tx, run_id, into)? {
            Some((_, theirs)) if pending(theirs) => {}
            Some((_, theirs)) if rank(theirs) <= rank(*outcome) => {
                tx.execute("DELETE FROM automation_decisions WHERE id = ?1", [id])?;
            }
            held => {
                if let Some((held, _)) = held {
                    tx.execute("DELETE FROM automation_decisions WHERE id = ?1", [held])?;
                }
                tx.execute(
                    "UPDATE automation_decisions SET album_id = ?1 WHERE id = ?2",
                    [into, id.as_str()],
                )?;
            }
        }
    }
    Ok(rows.len())
}

/// What the database holds about one album that decides whether the rule may
/// look at it at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumFacts {
    pub id: String,
    pub path: Option<String>,
    /// The collector's mark, or a recorded confirmation that is the
    /// collector's.
    pub collector_choice: bool,
    /// A confirmation the rule made.
    pub rule_confirmation: bool,
    /// Any release group the collector rejected.
    pub rejected: bool,
    /// A discarded identity suggestion, a declined proposal or an ignored
    /// match finding.
    pub prior_decision: bool,
    /// An unresolved research request.
    pub open_request: bool,
    /// A proposal waiting for approval.
    pub awaiting_approval: bool,
    pub missing: bool,
}

/// The [`AlbumFacts`] of the albums of `library_path`, or of `album` alone,
/// by id. `now_iso` says which approval cards have run out.
pub fn album_facts(
    conn: &Connection,
    library_path: &str,
    album: Option<&str>,
    now_iso: &str,
) -> Result<Vec<AlbumFacts>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.path,
             (a.mb_anchor_chosen <> 0
                     AND NOT EXISTS(SELECT 1 FROM release_confirmations r
                         WHERE r.album_id = a.id AND r.confirmed_by = 'rule'))
                 OR EXISTS(SELECT 1 FROM release_confirmations r
                     WHERE r.album_id = a.id AND r.confirmed_by = 'collector'),
             EXISTS(SELECT 1 FROM release_confirmations r
                 WHERE r.album_id = a.id AND r.confirmed_by = 'rule'),
             EXISTS(SELECT 1 FROM album_blocked_mb_release_groups b WHERE b.album_id = a.id),
             EXISTS(SELECT 1 FROM delegated_work w WHERE w.album_id = a.id
                     AND w.state = 'discarded'
                     AND w.kind IN ('metadata.identify', 'metadata.correct'))
                 OR EXISTS(SELECT 1 FROM agent_proposals p
                     JOIN agent_approvals c ON c.proposal_id = p.id
                     WHERE p.album_id = a.id AND c.state = 'denied')
                 OR EXISTS(SELECT 1 FROM check_findings f WHERE f.album_id = a.id
                     AND f.ignored_at IS NOT NULL
                     AND f.check_id IN ('unidentified-album', 'tags-out-of-sync')),
             EXISTS(SELECT 1 FROM delegated_work w WHERE w.album_id = a.id
                 AND w.library_epoch = (SELECT epoch FROM library_epoch WHERE singleton = 1)
                 AND w.state IN ('queued', 'claimed', 'running', 'awaiting_review')),
             EXISTS(SELECT 1 FROM agent_proposals p
                 JOIN agent_approvals c ON c.proposal_id = p.id
                 WHERE p.album_id = a.id AND c.state = 'pending' AND c.expires_at > ?3),
             a.missing_since IS NOT NULL
         FROM albums a
         WHERE a.library_path = ?1 AND (?2 IS NULL OR a.id = ?2)
         ORDER BY a.id",
    )?;
    let rows = stmt.query_map(params![library_path, album, now_iso], |r| {
        Ok(AlbumFacts {
            id: r.get(0)?,
            path: r.get(1)?,
            collector_choice: r.get(2)?,
            rule_confirmation: r.get(3)?,
            rejected: r.get(4)?,
            prior_decision: r.get(5)?,
            open_request: r.get(6)?,
            awaiting_approval: r.get(7)?,
            missing: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
