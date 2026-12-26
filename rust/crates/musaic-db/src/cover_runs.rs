//! The runs of the cover rule and, within each, the albums of its list (spec
//! 021). Tables of their own: the release rule's reads
//! ([`crate::automation_runs`]) never see them.
//!
//! A run is `owed` (by a scan) → `evaluating` → `awaiting_approval` →
//! `running` → `done`; a list the collector asked for starts `evaluating`. It
//! may end `skipped`, `cancelled` or `interrupted`. Nothing leaves a finished
//! state.
//!
//! These rows hold what is owed and the lists not yet approved. From an
//! approval on, the record under the config dir is the authority: rows here
//! are pruned, and a restore of the database loses them. No row holds a path.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::scan_dispatches::stored;
use crate::{Error, Result};

stored!(RunKind {
    Scan = "scan",
    Asked = "asked",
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

stored!(
    /// What became of one listed album.
    Outcome {
        Eligible = "eligible",
        LeftOut = "left_out",
        Written = "written",
        PartlyDone = "partly_done",
        Restored = "restored",
        PartlyRestored = "partly_restored",
        Gone = "gone",
    }
);

stored!(
    /// Why an album is left alone, or was not written.
    Reason {
        NotConfirmed = "not_confirmed",
        NoReleaseId = "no_release_id",
        ImageUnavailable = "image_unavailable",
        ImageInvalid = "image_invalid",
        ImageChanged = "image_changed",
        EmbeddedArt = "embedded_art",
        CoverFilePresent = "cover_file_present",
        Unreadable = "unreadable",
        NotWritable = "not_writable",
        SameFile = "same_file",
        LayoutUnsupported = "layout_unsupported",
        Held = "held",
        Missing = "missing",
        ChecksUnfinished = "checks_unfinished",
        InsufficientRecoveryCapacity = "insufficient_recovery_capacity",
        InsufficientLibraryCapacity = "insufficient_library_capacity",
        SpaceUnknown = "space_unknown",
        ContentChanged = "content_changed",
        ReleaseChanged = "release_changed",
        ConsentEnded = "consent_ended",
        Offline = "offline",
        Io = "io",
        Stopped = "stopped",
        Interrupted = "interrupted",
        Paused = "paused",
        NotApproved = "not_approved",
    }
);

impl Reason {
    /// Every reason, in the order they are explained.
    pub const ALL: [Reason; 26] = [
        Reason::NotConfirmed,
        Reason::NoReleaseId,
        Reason::Missing,
        Reason::Held,
        Reason::ChecksUnfinished,
        Reason::Unreadable,
        Reason::LayoutUnsupported,
        Reason::SameFile,
        Reason::EmbeddedArt,
        Reason::CoverFilePresent,
        Reason::NotWritable,
        Reason::ImageUnavailable,
        Reason::ImageInvalid,
        Reason::ImageChanged,
        Reason::Offline,
        Reason::InsufficientRecoveryCapacity,
        Reason::InsufficientLibraryCapacity,
        Reason::SpaceUnknown,
        Reason::ContentChanged,
        Reason::ReleaseChanged,
        Reason::ConsentEnded,
        Reason::Paused,
        Reason::Stopped,
        Reason::Interrupted,
        Reason::NotApproved,
        Reason::Io,
    ];
}

/// The states nothing leaves.
const FINISHED: &str = "('done','skipped','cancelled','interrupted')";
/// How long a finished run stays in the database.
const KEPT_DAYS: u32 = 90;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub kind: RunKind,
    /// `None` for an asked-for list, and once a scan's record is trimmed.
    pub scan_id: Option<String>,
    pub scope: Option<String>,
    pub consent_id: String,
    pub library_path: String,
    pub library_epoch: String,
    pub state: RunState,
    pub reason: Option<SkipReason>,
    pub created_at: String,
    pub updated_at: String,
    pub ended_at: Option<String>,
    pub refreshed: bool,
}

const COLUMNS: &str = "r.id, r.kind, r.scan_id, r.scope, r.consent_id, r.library_path, \
     r.library_epoch, r.state, r.reason, r.created_at, r.updated_at, r.ended_at, r.refreshed";

fn run(r: &Row<'_>) -> rusqlite::Result<Run> {
    Ok(Run {
        id: r.get(0)?,
        kind: r.get(1)?,
        scan_id: r.get(2)?,
        scope: r.get(3)?,
        consent_id: r.get(4)?,
        library_path: r.get(5)?,
        library_epoch: r.get(6)?,
        state: r.get(7)?,
        reason: r.get(8)?,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
        ended_at: r.get(11)?,
        refreshed: r.get(12)?,
    })
}

fn runs_where(conn: &Connection, tail: &str, params: impl rusqlite::Params) -> Result<Vec<Run>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM cover_runs r {tail}"))?;
    let rows = stmt.query_map(params, run)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// `WHERE` part: of the library named by `?1` in the database as it is now.
const HERE: &str = "r.library_path = ?1 \
     AND r.library_epoch = (SELECT epoch FROM library_epoch WHERE singleton = 1)";

/// What a committing scan is told to record for the cover rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverRunOwed {
    pub consent_id: String,
    /// `None`: owed.
    pub skipped: Option<SkipReason>,
}

/// The run a committing scan of `library_path` is owed, with a pending row
/// for each of its new `albums`, so that a rename, a merge or a removal
/// before they are looked at is recorded against the run. A scan that already
/// has a run gets no second one. In the snapshot save's transaction.
pub fn owe(
    conn: &Connection,
    scan_id: &str,
    rule: &CoverRunOwed,
    library_path: &str,
    albums: &[&str],
    now_iso: &str,
) -> Result<()> {
    crate::atomically(conn, |conn| {
        prune(conn, now_iso)?;
        let id = crate::delegated_work::uuid(conn)?;
        let state = match rule.skipped {
            None => RunState::Owed,
            Some(_) => RunState::Skipped,
        };
        let written = conn.execute(
            "INSERT INTO cover_runs(id, kind, scan_id, consent_id, library_path, library_epoch,
                 state, reason, created_at, updated_at, ended_at)
             SELECT ?1, 'scan', ?2, ?3, ?4, epoch, ?5, ?6, ?7, ?7, ?8
             FROM library_epoch WHERE singleton = 1
             ON CONFLICT(scan_id) DO NOTHING",
            params![
                id,
                scan_id,
                rule.consent_id,
                library_path,
                state,
                rule.skipped,
                now_iso,
                rule.skipped.map(|_| now_iso),
            ],
        )?;
        if written > 0 && rule.skipped.is_none() {
            add_albums(conn, &id, albums)?;
        }
        Ok(())
    })
}

/// Write a list the collector asked for, `evaluating`. `None` when one is
/// already open: there is at most one.
pub fn insert_asked(
    conn: &Connection,
    scope: &str,
    consent_id: &str,
    library_path: &str,
    now_iso: &str,
) -> Result<Option<String>> {
    crate::atomically(conn, |conn| {
        prune(conn, now_iso)?;
        if open_asked(conn, library_path)?.is_some() {
            return Ok(None);
        }
        let id = crate::delegated_work::uuid(conn)?;
        conn.execute(
            "INSERT INTO cover_runs(id, kind, scope, consent_id, library_path, library_epoch,
                 state, created_at, updated_at)
             SELECT ?1, 'asked', ?2, ?3, ?4, epoch, 'evaluating', ?5, ?5
             FROM library_epoch WHERE singleton = 1",
            params![id, scope, consent_id, library_path, now_iso],
        )?;
        Ok(Some(id))
    })
}

/// The list the collector asked for that is not finished.
pub fn open_asked(conn: &Connection, library_path: &str) -> Result<Option<Run>> {
    Ok(runs_where(
        conn,
        &format!(
            "WHERE r.kind = 'asked' AND r.state NOT IN {FINISHED} AND {HERE} ORDER BY r.rowid \
             LIMIT 1"
        ),
        [library_path],
    )?
    .pop())
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<Run>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM cover_runs r WHERE r.id = ?1"),
            [id],
            run,
        )
        .optional()?)
}

pub fn for_scan(conn: &Connection, scan_id: &str) -> Result<Option<Run>> {
    Ok(runs_where(conn, "WHERE r.scan_id = ?1", [scan_id])?.pop())
}

/// Every kept run, newest first.
pub fn list(conn: &Connection) -> Result<Vec<Run>> {
    runs_where(conn, "ORDER BY r.created_at DESC, r.rowid DESC", [])
}

/// The runs of scans whose list is still to be prepared, in commit order.
pub fn owed(conn: &Connection, library_path: &str) -> Result<Vec<Run>> {
    runs_where(
        conn,
        &format!(
            "JOIN scan_commits c ON c.id = r.scan_id
             WHERE r.state IN ('owed','evaluating') AND {HERE} ORDER BY c.seq"
        ),
        [library_path],
    )
}

/// The lists that wait for an approval, oldest first.
pub fn waiting(conn: &Connection, library_path: &str) -> Result<Vec<Run>> {
    runs_where(
        conn,
        &format!("WHERE r.state = 'awaiting_approval' AND {HERE} ORDER BY r.rowid"),
        [library_path],
    )
}

/// Whether a list is still to be prepared.
pub fn any_preparing(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM cover_runs WHERE state IN ('owed','evaluating'))",
        [],
        |r| r.get(0),
    )?)
}

/// Count a failed request for a listed album; returns how many there were.
pub fn count_try(conn: &Connection, run_id: &str, album_id: &str) -> Result<u32> {
    Ok(conn
        .query_row(
            "UPDATE cover_run_albums SET tries = tries + 1
             WHERE run_id = ?1 AND album_id = ?2 RETURNING tries",
            [run_id, album_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default())
}

/// Whether a list is still to be prepared or written.
pub fn any_unfinished(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM cover_runs
             WHERE state IN ('owed','evaluating','running'))",
        [],
        |r| r.get(0),
    )?)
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
            "UPDATE cover_runs SET state = ?2, reason = ?3, updated_at = ?4,
                 ended_at = CASE WHEN ?2 IN {FINISHED} THEN ?4 END
             WHERE id = ?1 AND state NOT IN {FINISHED}"
        ),
        params![id, to, reason, now_iso],
    )? > 0)
}

/// At start: neither a preparation nor an approved run that was under way is
/// carried on. An owed list is still owed; a list that waits still waits.
pub fn interrupt_unfinished(conn: &Connection, now_iso: &str) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE cover_runs SET state = 'interrupted', updated_at = ?1, ended_at = ?1
         WHERE state IN ('evaluating','running')",
        [now_iso],
    )?)
}

/// End the unfinished runs that are not of `library_path` in the database as
/// it is now (another folder, or a restored database): their ids.
pub fn skip_gone(conn: &Connection, library_path: &str, now_iso: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!(
        "UPDATE cover_runs SET state = 'skipped', reason = 'scan_gone', updated_at = ?2,
             ended_at = ?2
         WHERE state NOT IN {FINISHED} AND (library_path <> ?1
             OR library_epoch <> (SELECT epoch FROM library_epoch WHERE singleton = 1))
         RETURNING id"
    ))?;
    let rows = stmt.query_map([library_path, now_iso], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Drop the runs that ended more than 90 days before `now_iso`.
pub fn prune(conn: &Connection, now_iso: &str) -> Result<usize> {
    Ok(conn.execute(
        &format!(
            "DELETE FROM cover_runs WHERE state IN {FINISHED}
             AND ended_at < strftime('%Y-%m-%dT%H:%M:%SZ', ?1, '-{KEPT_DAYS} days')"
        ),
        [now_iso],
    )?)
}

/// One album of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumRow {
    pub run_id: String,
    pub position: u32,
    /// `None` once the album is removed.
    pub album_id: Option<String>,
    pub artist: String,
    pub title: String,
    /// `None` while pending.
    pub outcome: Option<Outcome>,
    pub reason: Option<Reason>,
    pub release_mbid: Option<String>,
    pub image_sha256: Option<String>,
    pub facts: Option<String>,
    pub tries: u32,
    pub decided_at: Option<String>,
}

/// Pending rows for a run's albums, after the ones it has, named as they are
/// now. An album the run already lists is not listed again.
pub fn add_albums(conn: &Connection, run_id: &str, album_ids: &[&str]) -> Result<()> {
    let mut stmt = conn.prepare(
        "INSERT OR IGNORE INTO cover_run_albums(run_id, position, album_id, artist, title)
         SELECT ?1,
             (SELECT COALESCE(MAX(position) + 1, 0) FROM cover_run_albums WHERE run_id = ?1),
             a.id, COALESCE(a.album_artist, a.artist, ''), COALESCE(a.title, '')
         FROM albums a WHERE a.id = ?2",
    )?;
    for album in album_ids {
        stmt.execute([run_id, album])?;
    }
    Ok(())
}

/// A run's albums, in the order they were listed.
pub fn albums(conn: &Connection, run_id: &str) -> Result<Vec<AlbumRow>> {
    let mut stmt = conn.prepare(
        "SELECT run_id, position, album_id, artist, title, outcome, reason, release_mbid,
             image_sha256, facts, tries, decided_at
         FROM cover_run_albums WHERE run_id = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map([run_id], |r| {
        Ok(AlbumRow {
            run_id: r.get(0)?,
            position: r.get(1)?,
            album_id: r.get(2)?,
            artist: r.get(3)?,
            title: r.get(4)?,
            outcome: r.get(5)?,
            reason: r.get(6)?,
            release_mbid: r.get(7)?,
            image_sha256: r.get(8)?,
            facts: r.get(9)?,
            tries: r.get(10)?,
            decided_at: r.get(11)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// What is found out about one listed album.
#[derive(Debug, Clone, Copy)]
pub struct Answer<'a> {
    pub outcome: Outcome,
    pub reason: Option<Reason>,
    pub release_mbid: Option<&'a str>,
    pub image_sha256: Option<&'a str>,
    /// A JSON list of per-track facts, each naming its `file` without a path.
    pub facts: Option<&'a str>,
}

/// Every `file` the facts name is a bare name.
fn bare_names(facts: &str) -> bool {
    let Ok(serde_json::Value::Array(tracks)) = serde_json::from_str(facts) else {
        return false;
    };
    tracks.iter().all(|t| {
        t.get("file")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|f| !f.is_empty() && f != "." && f != ".." && !f.contains(['/', '\\']))
    })
}

/// Record the answer for a listed album of a run that is being prepared or
/// written: for a pending one, or for an `eligible` one at its turn. `false`
/// when the run takes none, or the album has its answer.
pub fn answer(
    conn: &Connection,
    run_id: &str,
    album_id: &str,
    a: &Answer<'_>,
    now_iso: &str,
) -> Result<bool> {
    if a.facts.is_some_and(|f| !bare_names(f)) {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the facts of an album name a path",
        )));
    }
    Ok(conn.execute(
        "UPDATE cover_run_albums SET outcome = ?3, reason = ?4,
             release_mbid = COALESCE(?5, release_mbid),
             image_sha256 = COALESCE(?6, image_sha256), facts = COALESCE(?7, facts),
             decided_at = ?8
         WHERE run_id = ?1 AND album_id = ?2
             AND (outcome IS NULL OR (outcome = 'eligible' AND ?3 <> 'eligible'))
             AND EXISTS(SELECT 1 FROM cover_runs
                 WHERE id = ?1 AND state IN ('evaluating','running'))",
        params![
            run_id,
            album_id,
            a.outcome,
            a.reason,
            a.release_mbid,
            a.image_sha256,
            a.facts,
            now_iso,
        ],
    )? > 0)
}

/// Answer the albums removed since the run listed them; returns how many.
pub fn close_removed(conn: &Connection, run_id: &str, now_iso: &str) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE cover_run_albums SET outcome = 'gone', reason = NULL, decided_at = ?2
         WHERE run_id = ?1 AND album_id IS NULL AND (outcome IS NULL OR outcome = 'eligible')",
        [run_id, now_iso],
    )?)
}

/// A run's albums by outcome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub eligible: usize,
    pub left_out: usize,
    pub written: usize,
    pub partly_done: usize,
    pub restored: usize,
    pub partly_restored: usize,
    pub gone: usize,
    pub pending: usize,
}

pub fn counts(conn: &Connection, run_id: &str) -> Result<Counts> {
    let mut stmt = conn.prepare(
        "SELECT outcome, COUNT(*) FROM cover_run_albums WHERE run_id = ?1 GROUP BY outcome",
    )?;
    let rows = stmt.query_map([run_id], |r| {
        Ok((r.get::<_, Option<Outcome>>(0)?, r.get::<_, i64>(1)?))
    })?;
    let mut out = Counts::default();
    for row in rows {
        let (outcome, n) = row?;
        let slot = match outcome {
            None => &mut out.pending,
            Some(Outcome::Eligible) => &mut out.eligible,
            Some(Outcome::LeftOut) => &mut out.left_out,
            Some(Outcome::Written) => &mut out.written,
            Some(Outcome::PartlyDone) => &mut out.partly_done,
            Some(Outcome::Restored) => &mut out.restored,
            Some(Outcome::PartlyRestored) => &mut out.partly_restored,
            Some(Outcome::Gone) => &mut out.gone,
        };
        *slot = n.max(0) as usize;
    }
    Ok(out)
}

/// A merge, for the row of `from` that is about to be deleted. What a run had
/// not written about it ends as `gone` and stays with no album: the run did
/// not list the survivor on its account. What was done becomes the survivor's
/// history, one per run; where the run already lists the survivor, its row
/// stays and this one stays behind.
pub(crate) fn move_to_survivor(
    tx: &Connection,
    from: &str,
    into: &str,
    now_iso: &str,
) -> Result<usize> {
    let done = tx.execute(
        "UPDATE OR IGNORE cover_run_albums SET album_id = ?2
         WHERE album_id = ?1 AND outcome IS NOT NULL AND outcome NOT IN ('eligible','gone')",
        [from, into],
    )?;
    let gone = tx.execute(
        "UPDATE cover_run_albums SET outcome = 'gone', reason = NULL, decided_at = ?2,
             album_id = NULL
         WHERE album_id = ?1 AND (outcome IS NULL OR outcome = 'eligible')",
        [from, now_iso],
    )?;
    Ok(done + gone)
}
