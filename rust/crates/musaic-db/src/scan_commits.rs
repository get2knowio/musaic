//! The record of each committed scan (spec 018): which albums it found new,
//! changed, returned or newly missing.
//!
//! **Written only by the snapshot save** ([`crate::albums::save_snapshot_keeping`]),
//! inside its transaction: a scan that does not commit leaves no record, and
//! nothing else creates one. After that the albums of a record only shrink or
//! follow an album to its new id (rename and adoption through the foreign
//! key's cascade, a merge through [`move_to_survivor`], a removal through the
//! cascade). A restore replaces the records with the snapshot's own.
//!
//! **Read** by the `scan` operations. A record is *current* while its library
//! path is the configured one and its epoch is the present one: a restore or
//! a change of library folder rotates the epoch.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::Result;

/// A record's identity (a UUID).
pub type ScanId = String;

/// How many records that list an album are kept per library.
pub const KEPT_LISTING_RECORDS: usize = 20;

/// What a scan found an album to be; one per album and scan, in this order of
/// preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// No library had a row for it.
    New,
    /// It was Missing and is back.
    Returned,
    /// What the catalog records about it differs.
    Changed,
    /// It went Present to Missing.
    Missing,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::New, Kind::Changed, Kind::Returned, Kind::Missing];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::New => "new",
            Kind::Returned => "returned",
            Kind::Changed => "changed",
            Kind::Missing => "missing",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// Who started the scan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Origin {
    /// The collector, in the desktop app.
    #[default]
    Desktop,
    /// An assistant, through its tools.
    Assistant,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Desktop => "desktop",
            Origin::Assistant => "assistant",
        }
    }

    pub fn parse(s: &str) -> Option<Origin> {
        match s {
            "desktop" => Some(Origin::Desktop),
            "assistant" => Some(Origin::Assistant),
            _ => None,
        }
    }
}

/// How many albums of each kind a scan found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub new: usize,
    pub changed: usize,
    pub returned: usize,
    pub missing: usize,
}

/// One `scan_commits` row. Its counts are what the scan found: a later
/// removal or merge shrinks the lists, not these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanRecord {
    pub id: ScanId,
    pub library_path: String,
    pub library_epoch: String,
    pub committed_at: String,
    /// The library's first scan: nothing in it is "new" to the collector.
    pub first_scan: bool,
    /// Albums the scan saved.
    pub album_count: usize,
    pub counts: Counts,
    /// The highest `check_runs.id` when the scan committed: a run with a
    /// higher one ran after it, whatever the clock says.
    pub last_check_run_id: i64,
    pub origin: Origin,
}

const COLUMNS: &str = "id, library_path, library_epoch, committed_at, first_scan, album_count, \
                       new_count, changed_count, returned_count, missing_count, last_check_run_id, \
                       origin";

fn record(r: &Row<'_>) -> rusqlite::Result<ScanRecord> {
    let count = |i: usize| r.get::<_, i64>(i).map(|n| n.max(0) as usize);
    Ok(ScanRecord {
        id: r.get(0)?,
        library_path: r.get(1)?,
        library_epoch: r.get(2)?,
        committed_at: r.get(3)?,
        first_scan: r.get(4)?,
        album_count: count(5)?,
        counts: Counts {
            new: count(6)?,
            changed: count(7)?,
            returned: count(8)?,
            missing: count(9)?,
        },
        last_check_run_id: r.get(10)?,
        // The column's constraint allows the two values only.
        origin: Origin::parse(&r.get::<_, String>(11)?).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                11,
                rusqlite::types::Type::Text,
                "unknown scan origin".into(),
            )
        })?,
    })
}

/// What the snapshot save knows about the record it is about to write.
pub(crate) struct NewRecord<'a> {
    pub library_path: &'a str,
    pub committed_at: &'a str,
    pub first_scan: bool,
    pub album_count: usize,
    /// One entry per album.
    pub albums: &'a [(&'a str, Kind)],
    pub origin: Origin,
}

/// The library has no record and no album row yet. Read before the save
/// writes anything.
pub fn is_first_scan(conn: &Connection, library_path: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM scan_commits WHERE library_path = ?1) \
         AND NOT EXISTS(SELECT 1 FROM albums WHERE library_path = ?1)",
        [library_path],
        |r| r.get(0),
    )?)
}

/// Write one record on the save's transaction and drop the ones that are no
/// longer kept. Returns its id and counts.
pub(crate) fn insert(tx: &Connection, new: &NewRecord<'_>) -> Result<(ScanId, Counts)> {
    let count = |kind| new.albums.iter().filter(|(_, k)| *k == kind).count();
    let counts = Counts {
        new: count(Kind::New),
        changed: count(Kind::Changed),
        returned: count(Kind::Returned),
        missing: count(Kind::Missing),
    };
    let id = crate::delegated_work::uuid(tx)?;
    tx.execute(
        &format!(
            "INSERT INTO scan_commits ({COLUMNS}) VALUES \
             (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, \
              (SELECT COALESCE(MAX(id), 0) FROM check_runs), ?11)"
        ),
        params![
            id,
            new.library_path,
            crate::delegated_work::epoch(tx)?,
            new.committed_at,
            new.first_scan,
            new.album_count as i64,
            counts.new as i64,
            counts.changed as i64,
            counts.returned as i64,
            counts.missing as i64,
            new.origin.as_str(),
        ],
    )?;
    let mut stmt =
        tx.prepare("INSERT INTO scan_commit_albums (scan_id, album_id, kind) VALUES (?1, ?2, ?3)")?;
    for (album, kind) in new.albums {
        stmt.execute([id.as_str(), album, kind.as_str()])?;
    }
    trim(tx, new.library_path)?;
    Ok((id, counts))
}

/// Keep the library's newest record and the [`KEPT_LISTING_RECORDS`] newest
/// whose scan listed an album, so the scan at every launch, which usually
/// finds nothing, never pushes out one that found something. A record the
/// rule has not finished with is kept too, however long it waits.
fn trim(tx: &Connection, library_path: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM scan_commits WHERE library_path = ?1 \
         AND seq <> (SELECT MAX(seq) FROM scan_commits WHERE library_path = ?1) \
         AND seq NOT IN (SELECT seq FROM scan_commits WHERE library_path = ?1 \
             AND new_count + changed_count + returned_count + missing_count > 0 \
             ORDER BY seq DESC LIMIT ?2) \
         AND id NOT IN (SELECT scan_id FROM automation_runs \
             WHERE scan_id IS NOT NULL AND state IN ('owed','running')) \
         AND id NOT IN (SELECT scan_id FROM cover_runs \
             WHERE scan_id IS NOT NULL AND state IN ('owed','evaluating'))",
        params![library_path, KEPT_LISTING_RECORDS as i64],
    )?;
    Ok(())
}

/// A merge: the records' rows of `from` become the survivor's. Where a scan
/// already lists the survivor, one row stays with the preferred kind.
pub(crate) fn move_to_survivor(tx: &Connection, from: &str, into: &str) -> Result<usize> {
    let rows: Vec<(String, String)> = {
        let mut stmt =
            tx.prepare("SELECT scan_id, kind FROM scan_commit_albums WHERE album_id = ?1")?;
        stmt.query_map([from], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    // `new` over `returned` over `changed` over `missing`.
    let rank = |kind: &str| match Kind::parse(kind) {
        Some(Kind::New) => 0,
        Some(Kind::Returned) => 1,
        Some(Kind::Changed) => 2,
        _ => 3,
    };
    for (scan, kind) in &rows {
        let held: Option<String> = tx
            .query_row(
                "SELECT kind FROM scan_commit_albums WHERE scan_id = ?1 AND album_id = ?2",
                [scan, into],
                |r| r.get(0),
            )
            .optional()?;
        match held {
            None => tx.execute(
                "UPDATE scan_commit_albums SET album_id = ?1 WHERE scan_id = ?2 AND album_id = ?3",
                [into, scan, from],
            )?,
            Some(held) => {
                if rank(kind) < rank(&held) {
                    tx.execute(
                        "UPDATE scan_commit_albums SET kind = ?1 \
                         WHERE scan_id = ?2 AND album_id = ?3",
                        [kind, scan.as_str(), into],
                    )?;
                }
                tx.execute(
                    "DELETE FROM scan_commit_albums WHERE scan_id = ?1 AND album_id = ?2",
                    [scan.as_str(), from],
                )?
            }
        };
    }
    Ok(rows.len())
}

/// Every kept record, of any library, newest first.
pub fn list(conn: &Connection) -> Result<Vec<ScanRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM scan_commits ORDER BY seq DESC"
    ))?;
    let rows = stmt.query_map([], record)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<ScanRecord>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM scan_commits WHERE id = ?1"),
            [id],
            record,
        )
        .optional()?)
}

/// The newest record of `library_path` made in the present epoch.
pub fn latest_current(conn: &Connection, library_path: &str) -> Result<Option<ScanRecord>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM scan_commits WHERE library_path = ?1 \
                 AND library_epoch = ?2 ORDER BY seq DESC LIMIT 1"
            ),
            [library_path, &crate::delegated_work::epoch(conn)?],
            record,
        )
        .optional()?)
}

/// [`latest_current`] among the records that list an album.
pub fn latest_listing_current(conn: &Connection, library_path: &str) -> Result<Option<ScanRecord>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM scan_commits WHERE library_path = ?1 \
                 AND library_epoch = ?2 \
                 AND new_count + changed_count + returned_count + missing_count > 0 \
                 ORDER BY seq DESC LIMIT 1"
            ),
            [library_path, &crate::delegated_work::epoch(conn)?],
            record,
        )
        .optional()?)
}

/// The record belongs to `library_path` as it is now.
pub fn is_current(conn: &Connection, record: &ScanRecord, library_path: &str) -> Result<bool> {
    Ok(record.library_path == library_path
        && record.library_epoch == crate::delegated_work::epoch(conn)?)
}

/// The record's new albums that are Present now, in library order.
pub fn present_new_albums(conn: &Connection, id: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT s.album_id FROM scan_commit_albums s JOIN albums a ON a.id = s.album_id \
         WHERE s.scan_id = ?1 AND s.kind = 'new' AND ifnull(a.missing_since, '') = '' \
         ORDER BY a.rowid",
    )?;
    let rows = stmt.query_map([id], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The albums of one kind, in row order.
pub fn albums(conn: &Connection, id: &str, kind: Kind) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT s.album_id FROM scan_commit_albums s JOIN albums a ON a.id = s.album_id \
         WHERE s.scan_id = ?1 AND s.kind = ?2 ORDER BY a.rowid",
    )?;
    let rows = stmt.query_map([id, kind.as_str()], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
