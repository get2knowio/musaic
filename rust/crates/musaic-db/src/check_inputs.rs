//! `check_inputs` (v19): what each health check last ran against.
//!
//! One row per (check, library, album) for a check whose result for an
//! album depends only on that album, or one row per (check, library) with
//! `album_id = ''` ([`LIBRARY_ROW`]) for a check that reads the whole
//! library. `digest` is opaque here (musaic-checks computes it); `checked_at`
//! is the run's start, ISO-8601 seconds in UTC.

use rusqlite::{Connection, params};

use crate::Result;

/// The `album_id` of a whole-library row.
pub const LIBRARY_ROW: &str = "";

/// One recorded row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputRow {
    pub check_id: String,
    pub album_id: String,
    pub digest: String,
    pub checked_at: String,
}

/// Every row of `library_path`, ordered by check then album.
pub fn rows_for_library(conn: &Connection, library_path: &str) -> Result<Vec<InputRow>> {
    let mut stmt = conn.prepare(
        "SELECT check_id, album_id, digest, checked_at FROM check_inputs \
         WHERE library_path = ?1 ORDER BY check_id, album_id",
    )?;
    let rows = stmt.query_map([library_path], |r| {
        Ok(InputRow {
            check_id: r.get(0)?,
            album_id: r.get(1)?,
            digest: r.get(2)?,
            checked_at: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Record that `check_id` ran against these `(album_id, digest)` inputs at
/// `checked_at` (replacing earlier rows of the same keys), in one
/// transaction.
pub fn record(
    conn: &Connection,
    check_id: &str,
    library_path: &str,
    digests: &[(String, String)],
    checked_at: &str,
) -> Result<()> {
    if digests.is_empty() {
        return Ok(());
    }
    let tx = crate::immediate(conn)?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO check_inputs(check_id, library_path, album_id, digest, checked_at) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(check_id, library_path, album_id) \
             DO UPDATE SET digest = excluded.digest, checked_at = excluded.checked_at",
        )?;
        for (album_id, digest) in digests {
            stmt.execute(params![
                check_id,
                library_path,
                album_id,
                digest,
                checked_at
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Forget every row of `check_id` (every library): the check is stale
/// everywhere. Returns the number of rows removed.
pub fn forget_check(conn: &Connection, check_id: &str) -> Result<usize> {
    Ok(conn.execute("DELETE FROM check_inputs WHERE check_id = ?1", [check_id])?)
}

/// Forget the rows of `check_id` for `album_ids` ([`LIBRARY_ROW`] for the
/// whole-library one): what they record is no longer how those albums are.
pub fn forget_albums(
    conn: &Connection,
    check_id: &str,
    library_path: &str,
    album_ids: &[String],
) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM check_inputs WHERE check_id = ?1 AND library_path = ?2 \
         AND album_id IN (SELECT value FROM json_each(?3))",
        params![
            check_id,
            library_path,
            serde_json::Value::from(album_ids.to_vec()).to_string()
        ],
    )?)
}

/// The Present albums of `library_path` that `check_id` has no row for: neither
/// their own nor a whole-library one.
pub fn albums_without_row(
    conn: &Connection,
    check_id: &str,
    library_path: &str,
) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT a.id FROM albums a WHERE a.library_path = ?2 \
           AND (a.missing_since IS NULL OR a.missing_since = '') \
           AND NOT EXISTS (SELECT 1 FROM check_inputs i WHERE i.check_id = ?1 \
             AND i.library_path = ?2 AND i.album_id IN (a.id, ''))",
    )?;
    let ids = stmt.query_map([check_id, library_path], |r| r.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

/// A save found `album_ids` new in `library_path`: nothing recorded about them
/// stands. A row can survive the removal of its album until the sweep prunes
/// it, and the same folder coming back has the same id and digest, so the
/// sweep would take it as checked; so would a whole-library row, whose digest
/// is the one it was when the album was there before.
pub(crate) fn forget_new_albums(
    conn: &Connection,
    library_path: &str,
    album_ids: &[&str],
) -> Result<()> {
    if album_ids.is_empty() {
        return Ok(());
    }
    // In chunks: `album_id` is not the key's first column, so each statement
    // reads the whole table, which one per album could not afford.
    for chunk in album_ids.chunks(500) {
        let marks = vec!["?"; chunk.len()].join(",");
        conn.execute(
            &format!("DELETE FROM check_inputs WHERE album_id IN ({marks})"),
            rusqlite::params_from_iter(chunk),
        )?;
    }
    conn.execute(
        "DELETE FROM check_inputs WHERE album_id = '' AND library_path = ?1",
        [library_path],
    )?;
    Ok(())
}

/// Remove album rows whose album no longer exists (deleted, or renamed to a
/// new id). Missing albums keep theirs: their rows are still in `albums`.
pub fn prune_orphans(conn: &Connection) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM check_inputs WHERE album_id <> '' \
         AND NOT EXISTS (SELECT 1 FROM albums a WHERE a.id = check_inputs.album_id)",
        [],
    )?)
}
