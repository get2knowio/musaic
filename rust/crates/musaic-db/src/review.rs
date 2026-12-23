//! The reads of one Review snapshot (spec 011): findings, the albums they are
//! about, research requests, pending permission requests and each check's last
//! finished run, all from one read transaction, so the counts and rows built from them
//! agree. Each part is its own result: one that cannot be read does not lose
//! the others.

use rusqlite::{Connection, Transaction, params};

use crate::findings::{self, FindingRow, RunRow};
use crate::{Result, delegated_work};

/// An album of the configured library, as much as a Review row shows of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumRow {
    pub id: String,
    pub dir_name: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub dir_artist: Option<String>,
    pub album_artist_sort: Option<String>,
    pub artist_sort: Option<String>,
    pub is_compilation: bool,
    pub missing: bool,
}

/// A research request that is waiting, held, awaiting review or failed, for an
/// album of the configured library and the current library epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestRow {
    pub work_id: String,
    pub group_id: String,
    pub album_id: String,
    pub kind: String,
    pub state: String,
    /// The stored result's `outcome`; `None` without one.
    pub outcome: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRow {
    pub id: String,
    pub action: String,
    /// The album of the proposal the card is about, when it has one.
    pub album_id: Option<String>,
    pub expires_at: String,
}

/// What one snapshot is made of.
#[derive(Debug)]
pub struct Parts {
    /// Every album row of the library, by id.
    pub albums: Result<Vec<AlbumRow>>,
    /// Open, not ignored findings, of any folder: whose they are is decided
    /// against `albums`.
    pub findings: Result<Vec<FindingRow>>,
    pub requests: Result<Vec<RequestRow>>,
    /// Pending and not yet expired.
    pub approvals: Result<Vec<ApprovalRow>>,
    /// The latest run of each check that ended.
    pub runs: Result<Vec<RunRow>>,
}

/// Opens the read transaction and takes its snapshot, so a caller can order
/// snapshots by what it does while this runs.
pub fn begin(conn: &Connection) -> Result<Transaction<'_>> {
    let tx = conn.unchecked_transaction()?;
    // A deferred transaction sees the database as of its first read.
    tx.query_row("SELECT COUNT(*) FROM sqlite_schema", [], |_| Ok(()))?;
    Ok(tx)
}

/// Every part, read inside `tx`. `now` is the clock as stored timestamps are
/// written (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn read(tx: &Transaction<'_>, library_path: &str, now: &str) -> Parts {
    Parts {
        albums: albums(tx, library_path),
        findings: open_findings(tx),
        requests: requests(tx, library_path),
        approvals: approvals(tx, now),
        runs: findings::last_finished_runs(tx),
    }
}

fn albums(conn: &Connection, library_path: &str) -> Result<Vec<AlbumRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, dir_name, title, artist, album_artist, dir_artist, album_artist_sort, \
         artist_sort, is_compilation, missing_since IS NOT NULL FROM albums WHERE library_path = ?1",
    )?;
    let rows = stmt.query_map([library_path], |r| {
        Ok(AlbumRow {
            id: r.get(0)?,
            dir_name: r.get(1)?,
            title: r.get(2)?,
            artist: r.get(3)?,
            album_artist: r.get(4)?,
            dir_artist: r.get(5)?,
            album_artist_sort: r.get(6)?,
            artist_sort: r.get(7)?,
            is_compilation: r.get(8)?,
            missing: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn open_findings(conn: &Connection) -> Result<Vec<FindingRow>> {
    findings::list_findings(
        conn,
        &findings::FindingFilter {
            limit: Some(i64::MAX),
            ..Default::default()
        },
    )
}

fn requests(conn: &Connection, library_path: &str) -> Result<Vec<RequestRow>> {
    // `epoch` first: a missing table is this part's failure, not an empty one.
    let epoch = delegated_work::epoch(conn)?;
    let mut stmt = conn.prepare(
        "SELECT w.id, w.group_id, w.album_id, w.kind, w.state, \
                json_extract(r.result_json, '$.outcome'), w.created_at \
         FROM delegated_work w \
         JOIN albums a ON a.id = w.album_id AND a.library_path = ?2 \
         LEFT JOIN work_results r ON r.id = w.result_id \
         WHERE w.library_epoch = ?1 \
           AND w.state IN ('queued','claimed','running','awaiting_review','failed')",
    )?;
    let rows = stmt.query_map(params![epoch, library_path], |r| {
        Ok(RequestRow {
            work_id: r.get(0)?,
            group_id: r.get(1)?,
            album_id: r.get(2)?,
            kind: r.get(3)?,
            state: r.get(4)?,
            outcome: r.get(5)?,
            created_at: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn approvals(conn: &Connection, now: &str) -> Result<Vec<ApprovalRow>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.action, p.album_id, a.expires_at \
         FROM agent_approvals a LEFT JOIN agent_proposals p ON p.id = a.proposal_id \
         WHERE a.state = 'pending' AND a.expires_at > ?1 \
         ORDER BY a.created_at, a.id",
    )?;
    let rows = stmt.query_map([now], |r| {
        Ok(ApprovalRow {
            id: r.get(0)?,
            action: r.get(1)?,
            album_id: r.get(2)?,
            expires_at: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    fn scratch() -> (tempfile::TempDir, Connection) {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("library.db");
        drop(Db::open_or_create(&path).unwrap());
        let conn = crate::open_connection(&path).unwrap();
        (tmp, conn)
    }

    #[test]
    fn albums_are_those_of_the_folder_and_findings_the_open_ones() {
        let (_tmp, conn) = scratch();
        for (id, lib, missing) in [
            ("a", "/lib", None),
            ("b", "/old", None),
            ("c", "/lib", Some("t")),
        ] {
            conn.execute("INSERT OR IGNORE INTO libraries (path) VALUES (?1)", [lib])
                .unwrap();
            conn.execute(
                "INSERT INTO albums (id, library_path, path, missing_since) VALUES (?1, ?2, ?1, ?3)",
                params![id, lib, missing],
            )
            .unwrap();
        }
        let open = findings::upsert_finding(&conn, "x", Some("a"), "warn", "s", None, "t").unwrap();
        let gone = findings::upsert_finding(&conn, "x", Some("c"), "warn", "s", None, "t").unwrap();
        findings::ignore_finding(&conn, gone, None, "t").unwrap();
        let tx = begin(&conn).unwrap();
        let parts = read(&tx, "/lib", "2026-01-01T00:00:00Z");
        let albums = parts.albums.unwrap();
        let mut ids: Vec<_> = albums.iter().map(|a| (a.id.as_str(), a.missing)).collect();
        ids.sort_unstable();
        assert_eq!(ids, [("a", false), ("c", true)]);
        let found: Vec<_> = parts.findings.unwrap().iter().map(|f| f.id).collect();
        assert_eq!(found, [open]);
        assert!(parts.requests.unwrap().is_empty());
        assert!(parts.approvals.unwrap().is_empty());
        assert!(parts.runs.unwrap().is_empty());
    }
}
