//! What is owed for each committed scan that found new albums (spec 019):
//! one `scan_dispatches` row per such scan.
//!
//! The snapshot save writes the row, in its transaction
//! ([`crate::albums::save_snapshot_keeping`]): `owed`, or `skipped` with why
//! nothing will be sent. An `owed` row ends `done` or `skipped`, and nothing
//! leaves those two. The row goes with its record, so every update may find
//! none: that is an answer, not an error.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::Result;

/// A value stored as text.
macro_rules! stored {
    ($(#[$doc:meta])* $name:ident { $($(#[$v:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$v])* $variant),+
        }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }

            pub fn parse(s: &str) -> Option<Self> {
                match s {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl rusqlite::types::FromSql for $name {
            fn column_result(
                value: rusqlite::types::ValueRef<'_>,
            ) -> rusqlite::types::FromSqlResult<Self> {
                Self::parse(value.as_str()?).ok_or(rusqlite::types::FromSqlError::InvalidType)
            }
        }

        impl rusqlite::ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
                Ok(self.as_str().into())
            }
        }
    };
}

pub(crate) use stored;

stored!(State {
    Owed = "owed",
    Done = "done",
    Skipped = "skipped",
});

stored!(
    /// Why nothing was, or will be, sent.
    SkipReason {
        /// The preference was off when the scan committed.
        Off = "off",
        /// It was paused then.
        Paused = "paused",
        /// An assistant started the scan.
        AssistantScan = "assistant_scan",
        /// The record is of another library or an earlier database.
        ScanGone = "scan_gone",
        /// The consent it was owed under no longer holds.
        ConsentLapsed = "consent_lapsed",
    }
);

stored!(
    /// What an owed row waits for, where that is worth saying.
    Waiting {
        /// A check is running, or has still to run, on a new album.
        ChecksRunning = "checks_running",
        /// A check failed on a new album, or could not look at it.
        ChecksIncomplete = "checks_incomplete",
        LookingUp = "looking_up",
        LookupsIncomplete = "lookups_incomplete",
    }
);

/// What the save writes for a scan that found new albums.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Research {
    /// Consent was in force: research is owed under it.
    Owed {
        consent_id: String,
    },
    Skipped(SkipReason),
}

/// The albums a dispatch left out, by why.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftOut {
    pub already_asked: usize,
    /// A match, tags, a cover or an answer is there for the collector to
    /// accept.
    pub awaiting_approval: usize,
    pub settled: usize,
    pub missing: usize,
    pub held: usize,
    pub not_askable: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispatch {
    pub scan_id: String,
    pub state: State,
    pub consent_id: Option<String>,
    pub batch_id: Option<String>,
    /// Requests made.
    pub queued: usize,
    pub left_out: LeftOut,
    pub reason: Option<SkipReason>,
    pub waiting: Option<Waiting>,
    pub updated_at: String,
}

const COLUMNS: &str = "d.scan_id, d.state, d.consent_id, d.batch_id, d.queued, \
     d.left_out_already_asked, d.left_out_awaiting, d.left_out_settled, d.left_out_missing, \
     d.left_out_held, d.left_out_not_askable, d.reason, d.waiting_reason, d.updated_at";

fn dispatch(r: &Row<'_>) -> rusqlite::Result<Dispatch> {
    let count = |i: usize| r.get::<_, i64>(i).map(|n| n.max(0) as usize);
    Ok(Dispatch {
        scan_id: r.get(0)?,
        state: r.get(1)?,
        consent_id: r.get(2)?,
        batch_id: r.get(3)?,
        queued: count(4)?,
        left_out: LeftOut {
            already_asked: count(5)?,
            awaiting_approval: count(6)?,
            settled: count(7)?,
            missing: count(8)?,
            held: count(9)?,
            not_askable: count(10)?,
        },
        reason: r.get(11)?,
        waiting: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

/// Write a scan's row.
pub fn insert(conn: &Connection, scan_id: &str, research: &Research, at: &str) -> Result<()> {
    let (state, consent, reason) = match research {
        Research::Owed { consent_id } => (State::Owed, Some(consent_id.as_str()), None),
        Research::Skipped(reason) => (State::Skipped, None, Some(*reason)),
    };
    conn.execute(
        "INSERT INTO scan_dispatches(scan_id, state, consent_id, reason, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![scan_id, state, consent, reason, at],
    )?;
    Ok(())
}

pub fn get(conn: &Connection, scan_id: &str) -> Result<Option<Dispatch>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM scan_dispatches d WHERE d.scan_id = ?1"),
            [scan_id],
            dispatch,
        )
        .optional()?)
}

/// The rows of those of `scan_ids` that have one.
pub fn for_scans(conn: &Connection, scan_ids: &[&str]) -> Result<Vec<Dispatch>> {
    let mut out = Vec::new();
    for id in scan_ids {
        out.extend(get(conn, id)?);
    }
    Ok(out)
}

/// The record is one of `?1` as the database is now.
const CURRENT: &str = "c.library_path = ?1 \
     AND c.library_epoch = (SELECT epoch FROM library_epoch WHERE singleton = 1)";

/// The owed rows of `library_path`'s current records, in commit order.
pub fn owed(conn: &Connection, library_path: &str) -> Result<Vec<Dispatch>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM scan_dispatches d JOIN scan_commits c ON c.id = d.scan_id
         WHERE d.state = 'owed' AND {CURRENT} ORDER BY c.seq"
    ))?;
    let rows = stmt.query_map([library_path], dispatch)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// End as `scan_gone` the owed rows that another library or an earlier
/// database left; returns their scans.
pub fn skip_gone(conn: &Connection, library_path: &str, at: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!(
        "UPDATE scan_dispatches SET state = 'skipped', reason = 'scan_gone',
             waiting_reason = NULL, updated_at = ?2
         WHERE state = 'owed' AND scan_id NOT IN
             (SELECT c.id FROM scan_commits c WHERE {CURRENT}) RETURNING scan_id"
    ))?;
    let rows = stmt.query_map(params![library_path, at], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Whether any scan is owed research.
pub fn any_owed(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM scan_dispatches WHERE state = 'owed')",
        [],
        |r| r.get(0),
    )?)
}

/// Say what an owed row waits for; `true` when that changed something.
pub fn set_waiting(
    conn: &Connection,
    scan_id: &str,
    waiting: Option<Waiting>,
    at: &str,
) -> Result<bool> {
    Ok(conn.execute(
        "UPDATE scan_dispatches SET waiting_reason = ?2, updated_at = ?3
         WHERE scan_id = ?1 AND state = 'owed' AND waiting_reason IS NOT ?2",
        params![scan_id, waiting, at],
    )? != 0)
}

/// The JSON path of `album_id` in `lookup_failures`.
fn failures_path(album_id: &str) -> String {
    format!("$.\"{album_id}\"")
}

/// How often a catalog service failed the lookup of the album as `digest`
/// describes it, for this scan's research.
pub fn lookup_failures(
    conn: &Connection,
    scan_id: &str,
    album_id: &str,
    digest: &str,
) -> Result<u32> {
    let path = failures_path(album_id);
    Ok(conn
        .query_row(
            "SELECT json_extract(lookup_failures, ?2 || '[1]') FROM scan_dispatches
             WHERE scan_id = ?1 AND json_extract(lookup_failures, ?2 || '[0]') = ?3",
            params![scan_id, path, digest],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

/// One more such failure; returns how many there are now, `None` when the row
/// is gone or no longer owed.
pub fn add_lookup_failure(
    conn: &Connection,
    scan_id: &str,
    album_id: &str,
    digest: &str,
) -> Result<Option<u32>> {
    Ok(conn
        .query_row(
            "UPDATE scan_dispatches SET lookup_failures = json_set(
                 ifnull(lookup_failures, '{}'), ?2, json_array(?3,
                     CASE WHEN json_extract(lookup_failures, ?2 || '[0]') IS ?3
                          THEN json_extract(lookup_failures, ?2 || '[1]') + 1 ELSE 1 END))
             WHERE scan_id = ?1 AND state = 'owed'
             RETURNING json_extract(lookup_failures, ?2 || '[1]')",
            params![scan_id, failures_path(album_id), digest],
            |r| r.get(0),
        )
        .optional()?)
}

/// Store the batch a dispatch makes its requests in, unless one is stored
/// already, and return the stored one: a restart continues it. `None` when
/// the row is gone or no longer owed.
pub fn start(conn: &Connection, scan_id: &str, batch_id: &str, at: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "UPDATE scan_dispatches SET batch_id = COALESCE(batch_id, ?2), updated_at = ?3,
                 waiting_reason = NULL
             WHERE scan_id = ?1 AND state = 'owed' RETURNING batch_id",
            params![scan_id, batch_id, at],
            |r| r.get(0),
        )
        .optional()?)
}

/// End an owed row as `done`; `false` when there is no owed row.
pub fn finish(conn: &Connection, scan_id: &str, left_out: &LeftOut, at: &str) -> Result<bool> {
    Ok(conn.execute(
        "UPDATE scan_dispatches SET state = 'done', waiting_reason = NULL,
             left_out_already_asked = ?2, left_out_settled = ?3, left_out_missing = ?4,
             left_out_held = ?5, left_out_not_askable = ?6, left_out_awaiting = ?7,
             updated_at = ?8
         WHERE scan_id = ?1 AND state = 'owed'",
        params![
            scan_id,
            left_out.already_asked as i64,
            left_out.settled as i64,
            left_out.missing as i64,
            left_out.held as i64,
            left_out.not_askable as i64,
            left_out.awaiting_approval as i64,
            at
        ],
    )? != 0)
}

/// End an owed row as `skipped`, keeping what it had queued; `false` when
/// there is no owed row.
pub fn skip(conn: &Connection, scan_id: &str, reason: SkipReason, at: &str) -> Result<bool> {
    Ok(conn.execute(
        "UPDATE scan_dispatches SET state = 'skipped', reason = ?2, waiting_reason = NULL,
             updated_at = ?3
         WHERE scan_id = ?1 AND state = 'owed'",
        params![scan_id, reason, at],
    )? != 0)
}

/// One more request made, on the request's transaction.
pub(crate) fn add_queued(tx: &Connection, scan_id: &str, at: &str) -> Result<()> {
    tx.execute(
        "UPDATE scan_dispatches SET queued = queued + 1, updated_at = ?2
         WHERE scan_id = ?1 AND state = 'owed'",
        params![scan_id, at],
    )?;
    Ok(())
}
