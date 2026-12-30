//! Database backup, restore and named snapshots.
//!
//! Ports the Python app's `db_backup.py`:
//!
//! * backups and snapshots are written with `VACUUM INTO`: one self-contained
//!   file, no `-wal`/`-shm`;
//! * snapshots live in `<config dir>/backups/` as
//!   `library-<YYYYMMDD-HHMMSSZ>-v<schema>.db`, a same-second clash adding
//!   `.1`, `.2`, ... before `.db`; listing is newest first by
//!   `(modified_at, tag, version, clash number)` descending, and retention
//!   prunes everything past the newest N snapshots (valid or not);
//! * a snapshot name is a bare file name: empty, containing `/` or `\`, or
//!   starting with `.` is rejected before touching the disk, and a name whose
//!   resolved path leaves the snapshot dir (a symlink) is rejected after;
//! * restore validates the upload first, moves `library.db` (+ `-wal`,
//!   `-shm`) aside as `<name>.bak-<tag>` (a same-second clash adding `.1`,
//!   `.2`, ...), copies the upload into place and reopens.
//!
//! Differences from the Python app, all deliberate:
//!
//! * restore takes the live [`Db`] by value, folds its WAL and closes it
//!   before moving files, so the aside copy is complete on its own (and in
//!   rollback-journal mode, as a backup is; opening it as a library sets WAL). The
//!   Python app moves the files under open connections; here a restore waits
//!   for them to close, and is refused if one does not (`file.rs`).
//! * a second restore in the same second gets names of its own for what it
//!   sets aside (the Python app overwrites the first one's).
//! * if the restored file cannot be opened, the previous database is put back
//!   (the Python app leaves the broken file live and reports an error).
//! * an upload older than v16 is accepted and migrated on reopen, as
//!   the Python app migrates it (only a version below `OLDEST_SCHEMA_VERSION` is
//!   refused); the newest accepted version is this build's, not
//!   the Python app's v16.
//! * the schema version in new file names is this build's ([`SCHEMA_VERSION`]).
//! * a name containing NUL is rejected as invalid (the Python app raises
//!   `ValueError`, an HTTP 500).
//! * only file names the app writes count as snapshots
//!   ([`parse_snapshot_name`]); the Python app took every `library-*.db`
//!   file for one (and restored from or deleted any named file), so a stray
//!   file in `backups/` could be listed, pruned, restored or deleted. Now it
//!   is never touched.
//! * same-second snapshots are ordered by their clash number, so `.2` is
//!   newer than `.1`, which is newer than the plain name (the Python app
//!   compared names as text, which put the plain name first and pruned `.1`
//!   before it, and `.10` before `.9`).
//!
//! The clock is a parameter everywhere (`tag`, `now`) so tests can script it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};

use crate::{Db, OLDEST_SCHEMA_VERSION, Opened, SCHEMA_VERSION};

pub const SNAPSHOT_PREFIX: &str = "library-";
pub const SNAPSHOT_SUFFIX: &str = ".db";

/// Tables an upload must have to count as a Musaic database.
const REQUIRED_TABLES: [&str; 3] = ["albums", "libraries", "schema_version"];

/// Each count's queries, tried in order until one runs: a file from an older
/// schema lacks the newer tables (an upload, or a backup listed before it is
/// restored), and a table that is missing in all of them counts 0.
const COUNT_QUERIES: [(&str, &[&str]); 7] = [
    ("albums", &["SELECT COUNT(*) FROM albums"]),
    (
        "albums_with_mbid",
        &["SELECT COUNT(*) FROM albums WHERE mb_release_group_mbid IS NOT NULL"],
    ),
    (
        "track_fingerprints",
        &["SELECT COUNT(*) FROM track_fingerprints"],
    ),
    ("track_tags", &["SELECT COUNT(*) FROM track_tags"]),
    ("tag_vocabulary", &["SELECT COUNT(*) FROM tag_vocabulary"]),
    // The key keeps its old name. From v24: research requests of every
    // epoch plus old job records no request names (history-only); before,
    // the old job table.
    (
        "ai_jobs",
        &[
            "SELECT (SELECT COUNT(*) FROM delegated_work) + (SELECT COUNT(*) FROM research_history \
             WHERE NOT EXISTS (SELECT 1 FROM delegated_work w WHERE w.legacy_job_id = research_history.id))",
            "SELECT COUNT(*) FROM ai_jobs",
        ],
    ),
    (
        "check_findings_open",
        &["SELECT COUNT(*) FROM check_findings WHERE resolved_at IS NULL AND ignored_at IS NULL"],
    ),
];

/// Row counts for the headline tables; a table that is missing counts 0.
pub type Counts = BTreeMap<String, i64>;

pub fn gather_counts(conn: &Connection) -> Counts {
    COUNT_QUERIES
        .iter()
        .map(|(label, queries)| {
            let n = queries
                .iter()
                .find_map(|sql| conn.query_row(sql, [], |r| r.get(0)).ok())
                .unwrap_or(0);
            ((*label).to_owned(), n)
        })
        .collect()
}

// ------------------------------------------------------------------ clock

/// `YYYYMMDD-HHMMSSZ` in UTC, the tag in backup and aside file names.
pub fn filename_tag(t: SystemTime) -> String {
    let (y, mo, d, h, mi, s) = utc_parts(unix_secs(t));
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}Z")
}

/// `YYYY-MM-DDTHH:MM:SSZ` in UTC (Python's `isoformat(timespec="seconds")` with `Z`).
pub fn iso_seconds(t: SystemTime) -> String {
    iso_from_secs(unix_secs(t))
}

fn iso_from_secs(secs: i64) -> String {
    let (y, mo, d, h, mi, s) = utc_parts(secs);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

fn unix_secs(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs_f64().ceil() as i64),
    }
}

fn utc_parts(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        y,
        m,
        d,
        (rem / 3600) as u32,
        (rem % 3600 / 60) as u32,
        (rem % 60) as u32,
    )
}

// ------------------------------------------------------------------ errors

/// Validation or IO failure. `Display` is the user-facing message, worded as
/// the Python app words it where the case exists there.
#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    #[error("Upload path doesn't exist: {}", .0.display())]
    UploadMissing(PathBuf),
    #[error("Upload is too small to be a SQLite database.")]
    TooSmall,
    #[error("Upload doesn't look like a SQLite database — wrong file format.")]
    NotSqlite,
    #[error("Could not open upload as SQLite: {0}")]
    CannotOpen(String),
    #[error("Upload is a SQLite DB but doesn't look like a Musaic backup — missing tables: {0}")]
    MissingTables(String),
    #[error("Could not read schema_version from upload: {0}")]
    SchemaUnreadable(String),
    #[error("Upload's schema_version table is empty — refusing to restore.")]
    SchemaEmpty,
    #[error(
        "Upload is from a newer build (schema v{found}); this build only knows up to v{supported}. Update Musaic before restoring."
    )]
    Newer { found: i64, supported: i64 },
    #[error(
        "Upload's schema_version v{found} is older than any Musaic database (oldest v{oldest}); refusing to restore."
    )]
    Older { found: i64, oldest: i64 },
    #[error("Invalid snapshot name: {}", py_repr(.0))]
    InvalidName(String),
    #[error("Snapshot name escapes backup dir: {}", py_repr(.0))]
    Escapes(String),
    #[error("Snapshot not found: {0}")]
    NotFound(String),
    /// A connection to the live database stayed open. Nothing was changed, so
    /// the same restore can be asked for again.
    #[error(
        "The library database is still in use, so nothing was restored. Try again in a moment."
    )]
    InUse,
    #[error("Couldn't replace live DB: {0}")]
    Swap(std::io::Error),
    #[error("The restored database could not be opened ({0}); the previous database was put back.")]
    OpenFailed(crate::Error),
    #[error(transparent)]
    Db(#[from] crate::Error),
}

impl From<rusqlite::Error> for RestoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db(e.into())
    }
}

impl From<std::io::Error> for RestoreError {
    fn from(e: std::io::Error) -> Self {
        Self::Db(e.into())
    }
}

/// Python's `repr()` of a str, enough for names in messages.
fn py_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

// ------------------------------------------------------------------ info / backup

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbInfo {
    pub path: PathBuf,
    pub exists: bool,
    pub size_bytes: u64,
    pub schema_version: Option<i64>,
    pub current_schema: i64,
    pub counts: Counts,
    pub modified_at: Option<String>,
}

/// `GET /api/db/info`.
pub fn db_info(db: &Db) -> DbInfo {
    let meta = std::fs::metadata(db.path()).ok().filter(|m| m.is_file());
    DbInfo {
        path: db.path().to_path_buf(),
        exists: meta.is_some(),
        size_bytes: meta.as_ref().map_or(0, |m| m.len()),
        schema_version: db.schema_version().ok(),
        current_schema: SCHEMA_VERSION,
        counts: gather_counts(db.connection()),
        modified_at: meta.and_then(|m| m.modified().ok()).map(iso_seconds),
    }
}

/// `VACUUM INTO target`: a clean single-file copy of the live database.
/// Refuses (SQLite error) when `target` exists.
pub fn vacuum_into(conn: &Connection, target: &Path) -> crate::Result<()> {
    let Some(t) = target.to_str() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "backup path is not valid UTF-8",
        )
        .into());
    };
    conn.execute_batch(&format!("VACUUM INTO '{}'", t.replace('\'', "''")))?;
    Ok(())
}

/// The name a downloaded backup arrives as: `musaic-v<schema>-<tag>.db`.
pub fn suggested_backup_filename(tag: &str) -> String {
    format!("musaic-v{SCHEMA_VERSION}-{tag}.db")
}

/// `make_backup(target_dir)`: writes `<dir>/library-<tag>.db`, replacing a
/// file of that name. (The download route's temp-file variant is the
/// caller's choice of `dir`.)
pub fn make_backup_in(db: &Db, dir: &Path, tag: &str) -> crate::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let target = dir.join(format!("{SNAPSHOT_PREFIX}{tag}{SNAPSHOT_SUFFIX}"));
    if target.exists() {
        std::fs::remove_file(&target)?;
    }
    vacuum_into(db.connection(), &target)?;
    Ok(target)
}

// ------------------------------------------------------------------ restore

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadInfo {
    pub schema_version: i64,
    pub size_bytes: u64,
    pub counts: Counts,
}

/// Confirm `path` is a Musaic database this build can open, without changing it.
pub fn validate_upload(path: &Path) -> Result<UploadInfo, RestoreError> {
    let meta = match std::fs::metadata(path) {
        Ok(m) if m.is_file() => m,
        _ => return Err(RestoreError::UploadMissing(path.to_path_buf())),
    };
    if meta.len() < 16 {
        return Err(RestoreError::TooSmall);
    }
    let mut header = [0u8; 15];
    {
        use std::io::Read;
        std::fs::File::open(path)?.read_exact(&mut header)?;
    }
    if &header != b"SQLite format 3" {
        return Err(RestoreError::NotSqlite);
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| RestoreError::CannotOpen(e.to_string()))?;
    let tables: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table'")
            .map_err(|e| RestoreError::CannotOpen(e.to_string()))?;
        stmt.query_map([], |r| r.get(0))
            .and_then(|rows| rows.collect())
            .map_err(|e| RestoreError::CannotOpen(e.to_string()))?
    };
    let missing: Vec<&str> = REQUIRED_TABLES
        .iter()
        .copied()
        .filter(|t| !tables.iter().any(|n| n == t))
        .collect();
    if !missing.is_empty() {
        return Err(RestoreError::MissingTables(missing.join(", ")));
    }
    let version: i64 = match conn.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    }) {
        Ok(v) => v,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Err(RestoreError::SchemaEmpty),
        Err(e) => return Err(RestoreError::SchemaUnreadable(sqlite_message(&e))),
    };
    if version > SCHEMA_VERSION {
        return Err(RestoreError::Newer {
            found: version,
            supported: SCHEMA_VERSION,
        });
    }
    if version < OLDEST_SCHEMA_VERSION {
        return Err(RestoreError::Older {
            found: version,
            oldest: OLDEST_SCHEMA_VERSION,
        });
    }
    Ok(UploadInfo {
        schema_version: version,
        size_bytes: meta.len(),
        counts: gather_counts(&conn),
    })
}

/// SQLite's own message (what Python's `str(sqlite3.Error)` shows).
fn sqlite_message(e: &rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(_, Some(msg)) => msg.clone(),
        rusqlite::Error::SqlInputError { msg, .. } => msg.clone(),
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreInfo {
    /// The upload's version before this build migrated it.
    pub schema_version: i64,
    pub size_bytes: u64,
    pub counts: Counts,
    pub restored_at: String,
    /// Where the previous `library.db` (and any `-wal` / `-shm`) went.
    pub aside_paths: Vec<PathBuf>,
    /// What reopening did (an older upload is migrated to [`SCHEMA_VERSION`]).
    pub opened: Opened,
}

/// A failed restore. `db` is the live database, open again, whenever it could
/// be reopened (always, unless the disk itself is failing).
pub struct RestoreFailed {
    pub error: RestoreError,
    pub db: Option<Db>,
}

impl std::fmt::Debug for RestoreFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RestoreFailed")
            .field("error", &self.error)
            .field("db_open", &self.db.is_some())
            .finish()
    }
}

/// Replace the live database with `upload`. `tag` names the aside
/// files (`library.db.bak-<tag>`, or `library.db.bak-<tag>.1` and so on when
/// that is taken), `now` stamps `restored_at`.
///
/// Order: validate (nothing touched on failure) -> wait for every other
/// connection to close (nothing touched, and [`RestoreError::InUse`], when one
/// stays open, one of another program's included) -> fold the WAL into the live
/// file, take it out of WAL mode and close it -> move `library.db` (and a `-wal`
/// or `-shm`, were there one) aside -> copy the upload in -> open it (migrating an older file to [`SCHEMA_VERSION`]). A failure after the move puts
/// the previous files back and reopens them.
///
/// No extra copy is taken for the migration of an older upload, because the
/// pre-upgrade guarantee (a copy of what is being upgraded exists, and the
/// upgrade does not run without it) already holds here: the file migrated is
/// `upload`'s copy at the live path, never `upload` itself (a snapshot in the
/// backup folder, or the user's own file), which stays as it was, and the
/// live database it replaces is set aside as `.bak-<tag>` first. A failed
/// migration puts that file back. Each of those is a copy of the database as
/// it was before the step.
///
/// Secrets: an upload written by the Python app may carry API keys in its
/// settings table. The caller must run the secrets migration (musaic-secrets)
/// on the returned `Db`, exactly as after any other open.
pub fn restore_from(
    db: Db,
    upload: &Path,
    tag: &str,
    now: SystemTime,
) -> Result<(Db, RestoreInfo), Box<RestoreFailed>> {
    restore_from_with(db, upload, tag, now, crate::file::DRAIN_BUDGET, &|| {})
}

/// [`restore_from`], with how long it waits for other connections and a test's
/// hook while no file is at the live path.
fn restore_from_with(
    db: Db,
    upload: &Path,
    tag: &str,
    now: SystemTime,
    wait: Duration,
    no_file: &dyn Fn(),
) -> Result<(Db, RestoreInfo), Box<RestoreFailed>> {
    let info = match validate_upload(upload) {
        Ok(i) => i,
        Err(error) => {
            return Err(Box::new(RestoreFailed {
                error,
                db: Some(db),
            }));
        }
    };
    let live = db.path().to_path_buf();
    // Prepare the restored epoch before its database can ever become the
    // live file. A crash immediately after the rename cannot resurrect old
    // task handles, leases or outbox announcements.
    let prepared = (|| -> Result<_, RestoreError> {
        let scratch = tempfile::tempdir_in(live.parent().unwrap_or(Path::new(".")))?;
        let staged = scratch.path().join("restored.db");
        std::fs::copy(upload, &staged)?;
        let (restored, opened) = Db::open(&staged).map_err(RestoreError::OpenFailed)?;
        let ms = now
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        crate::delegated_work::rotate_restored_epoch(restored.connection(), ms)
            .map_err(RestoreError::OpenFailed)?;
        close_checkpointed(restored)?;
        Ok((scratch, staged, opened))
    })();
    let (_scratch, staged, opened) = match prepared {
        Ok(result) => result,
        Err(error) => {
            return Err(Box::new(RestoreFailed {
                error,
                db: Some(db),
            }));
        }
    };
    // From here until a database is at `live` again nobody else opens it, but
    // for a thread that has to before it can close the connection it has.
    let replacing = crate::file::replacing(&live);
    // `db` is the one of our own. With another open, the swap would fail on
    // Windows and could lose the restored database's WAL elsewhere.
    if !replacing.drain(1, wait) {
        return Err(Box::new(RestoreFailed {
            error: RestoreError::InUse,
            db: Some(db),
        }));
    }
    // Another program's connection is in no count of ours.
    match held_elsewhere(&db, wait.min(FOREIGN_BUDGET)) {
        Ok(false) => {}
        Ok(true) => {
            return Err(Box::new(RestoreFailed {
                error: RestoreError::InUse,
                db: Some(db),
            }));
        }
        Err(e) => {
            drop(db);
            return Err(Box::new(RestoreFailed {
                error: e.into(),
                db: Db::open(&live).ok().map(|(d, _)| d),
            }));
        }
    }
    if let Err((_, e)) = db.conn.close() {
        return Err(Box::new(RestoreFailed {
            error: e.into(),
            db: Db::open(&live).ok().map(|(d, _)| d),
        }));
    }

    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let swap = (|| -> std::io::Result<()> {
        if let Some(parent) = live.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let aside = Aside::claim(&live, tag)?;
        for ext in ["", "-wal", "-shm"] {
            let src = PathBuf::from(format!("{}{ext}", live.display()));
            let dst = aside.path(ext);
            // Out of WAL mode and closed, the database left none to move.
            match rename_when_free(&src, &dst) {
                Ok(()) => moved.push((src, dst)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => aside.release(&moved),
                Err(e) => {
                    aside.release(&moved);
                    return Err(e);
                }
            }
        }
        no_file();
        rename_when_free(&staged, &live)?;
        Ok(())
    })();
    if let Err(e) = swap {
        // The restored file came last, so what is at `live` is still its own.
        move_back(&moved);
        return Err(Box::new(RestoreFailed {
            error: RestoreError::Swap(e),
            db: Db::open(&live).ok().map(|(d, _)| d),
        }));
    }

    match Db::open(&live) {
        Ok((db, _)) => Ok((
            db,
            RestoreInfo {
                schema_version: info.schema_version,
                size_bytes: info.size_bytes,
                counts: info.counts,
                restored_at: iso_seconds(now),
                aside_paths: moved.into_iter().map(|(_, d)| d).collect(),
                opened,
            },
        )),
        Err(e) => {
            remove_restored(&live);
            move_back(&moved);
            Err(Box::new(RestoreFailed {
                error: RestoreError::OpenFailed(e),
                db: Db::open(&live).ok().map(|(d, _)| d),
            }))
        }
    }
}

/// The names one restore sets the live database aside under.
struct Aside<'a> {
    live: &'a Path,
    /// The tag, and after a clash its number.
    suffix: String,
}

impl<'a> Aside<'a> {
    /// The first names nothing has: `<live>.bak-<tag>`, then with `.1`, `.2`,
    /// ... after it. Creating the main one, empty, is what takes them: a
    /// rename replaces whatever is there, so looking first is not enough.
    fn claim(live: &'a Path, tag: &str) -> std::io::Result<Self> {
        let mut clash = 0u32;
        loop {
            let suffix = match clash {
                0 => tag.to_owned(),
                n => format!("{tag}.{n}"),
            };
            let aside = Aside { live, suffix };
            let main = aside.path("");
            // The handle is closed before the name is looked at again: on
            // Windows a file removed while it is open stays, pending, and
            // another claim of that name is then denied instead of told it
            // exists.
            match std::fs::File::create_new(&main).map(drop) {
                Ok(()) if aside.has_leftovers() => std::fs::remove_file(&main)?,
                Ok(()) => return Ok(aside),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
            clash += 1;
        }
    }

    /// Where the file `<live><ext>` goes.
    fn path(&self, ext: &str) -> PathBuf {
        PathBuf::from(format!("{}{ext}.bak-{}", self.live.display(), self.suffix))
    }

    /// Whether a WAL or journal of an earlier file of these names is there: it
    /// is not to be overwritten, nor taken for this one's.
    fn has_leftovers(&self) -> bool {
        let main = self.path("");
        ["-wal", "-shm"]
            .iter()
            .map(|ext| self.path(ext))
            .chain(
                SQLITE_SIDECARS
                    .iter()
                    .map(|ext| PathBuf::from(format!("{}{ext}", main.display()))),
            )
            .any(|p| std::fs::symlink_metadata(p).is_ok())
    }

    /// Give the claimed name back, unless the database is there by now.
    fn release(&self, moved: &[(PathBuf, PathBuf)]) {
        let main = self.path("");
        if moved.iter().all(|(_, dst)| *dst != main) {
            let _ = std::fs::remove_file(main);
        }
    }
}

/// How long a rename waits for another handle on the file to close.
const SWAP_BUSY_BUDGET: Duration = Duration::from_secs(10);
const SWAP_BUSY_STEP: Duration = Duration::from_millis(50);

/// Windows refuses to rename a file while any handle to it is open. The app's
/// own connections are closed by now (`file.rs`), but others are not waited
/// for there: a scanner can hold the file for a moment. Its end is what is
/// waited for, so the rename is retried for a bounded time rather than failing a
/// restore the user can do nothing about. Elsewhere a rename never fails
/// that way and is tried once.
fn rename_when_free(from: &Path, to: &Path) -> std::io::Result<()> {
    retry_while_busy(
        is_sharing_violation,
        SWAP_BUSY_BUDGET,
        SWAP_BUSY_STEP,
        || std::fs::rename(from, to),
    )
}

#[cfg(windows)]
fn is_sharing_violation(e: &std::io::Error) -> bool {
    // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
    matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

#[cfg(not(windows))]
fn is_sharing_violation(_: &std::io::Error) -> bool {
    false
}

fn retry_while_busy<T>(
    busy: impl Fn(&std::io::Error) -> bool,
    budget: Duration,
    step: Duration,
    mut op: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    let deadline = std::time::Instant::now() + budget;
    loop {
        match op() {
            Err(e) if busy(&e) && std::time::Instant::now() < deadline => {
                std::thread::sleep(step);
            }
            r => return r,
        }
    }
}

#[cfg(test)]
mod replacement_tests {
    use super::*;
    use crate::{file, open_connection};

    const LONG: Duration = Duration::from_secs(30);

    /// Ask for a connection while no file is there, and for nothing else until
    /// it waits (or, were it not kept out, has its answer).
    fn opened_in_between(path: &Path, upload: &Path, db: Db) -> (bool, crate::Result<i64>) {
        std::thread::scope(|s| {
            let asked = std::cell::RefCell::new(None);
            let tag = "20300101-000000Z";
            let restored = restore_from_with(db, upload, tag, UNIX_EPOCH, LONG, &|| {
                let open = s.spawn(|| {
                    let conn = open_connection(path)?;
                    Ok(conn.query_row("SELECT COUNT(*) FROM albums", [], |r| r.get(0))?)
                });
                while file::waiting(path) == 0 && !open.is_finished() {
                    std::thread::yield_now();
                }
                asked.replace(Some(open));
            });
            let answer = asked.take().unwrap().join().unwrap();
            (restored.is_ok(), answer)
        })
    }

    #[test]
    fn an_open_during_the_replacement_waits_and_reads_the_restored_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let (db, _) = Db::open_or_create(&path).unwrap();
        let copy = make_backup_in(&db, dir.path(), "20300101-000000Z").unwrap();
        let (restored, answer) = opened_in_between(&path, &copy, db);
        assert!(restored);
        assert_eq!(answer.unwrap(), 0);
        assert_eq!(file::waiting(&path), 0);
    }

    /// A thread with a connection asks for a second one once the restore has
    /// begun. Both read the same database, and the file is moved only when both
    /// are closed: a wait for each other would end the restore refused where a
    /// file in use cannot be moved.
    #[test]
    fn a_restore_waits_for_a_thread_that_opens_a_second_connection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let (db, _) = Db::open_or_create(&path).unwrap();
        let copy = make_backup_in(&db, dir.path(), "20300101-000000Z").unwrap();
        db.connection()
            .execute_batch("CREATE TABLE only_before (x)")
            .unwrap();
        let closed = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            let (opened, is_open) = std::sync::mpsc::channel();
            let reader = s.spawn({
                let (path, closed) = (&path, &closed);
                move || {
                    let first = open_connection(path).unwrap();
                    opened.send(()).unwrap();
                    // For the restore to reach its wait.
                    std::thread::sleep(Duration::from_millis(300));
                    let second = open_connection(path).unwrap();
                    let same = has_only_before(&first) && has_only_before(&second);
                    closed.store(true, std::sync::atomic::Ordering::SeqCst);
                    drop((first, second));
                    same
                }
            });
            is_open.recv().unwrap();
            let waited = std::cell::Cell::new(false);
            let tag = "20300101-000000Z";
            let restored = restore_from_with(db, &copy, tag, UNIX_EPOCH, LONG, &|| {
                waited.set(closed.load(std::sync::atomic::Ordering::SeqCst));
            });
            assert!(reader.join().unwrap(), "the second read another database");
            assert!(waited.get(), "the file was moved under a connection");
            let db = restored.unwrap_or_else(|e| panic!("{:?}", e.error)).0;
            assert!(!has_only_before(db.connection()));
        });
    }

    /// Whatever stays open, the wait for it ends, and so does the wait of the
    /// opens behind it.
    #[test]
    fn a_connection_that_stays_open_is_waited_for_only_so_long() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        drop(Db::open_or_create(&path).unwrap());
        std::thread::scope(|s| {
            let (path, held) = (&path, open_connection(&path).unwrap());
            s.spawn(move || {
                let replacing = file::replacing(path);
                assert!(!replacing.drain(0, Duration::from_millis(20)));
            })
            .join()
            .unwrap();
            s.spawn(move || open_connection(path).map(drop))
                .join()
                .unwrap()
                .unwrap();
            drop(held);
            s.spawn(move || assert!(file::replacing(path).drain(0, Duration::ZERO)))
                .join()
                .unwrap();
        });
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// The live database is replaced only once nothing else has it open:
    /// otherwise the restore says so, and all is as it was. The connection
    /// that is in the way reads on, and holds back what a checkpoint would
    /// fold, as a long read does.
    #[test]
    fn a_restore_with_a_connection_open_is_refused_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let (db, _) = Db::open_or_create(&path).unwrap();
        let kept = tempfile::tempdir().unwrap();
        let copy = make_backup_in(&db, kept.path(), "20300101-000000Z").unwrap();
        let tag = "20300102-000000Z";
        let count = |conn: &Connection| -> i64 {
            conn.query_row("SELECT COUNT(*) FROM only_before", [], |r| r.get(0))
                .unwrap()
        };
        db.connection()
            .execute_batch("CREATE TABLE only_before (x); INSERT INTO only_before VALUES (1)")
            .unwrap();
        // Whichever thread it is of, this one included.
        let held = open_connection(&path).unwrap();
        held.execute_batch("BEGIN").unwrap();
        assert_eq!(count(&held), 1);
        db.connection()
            .execute_batch("INSERT INTO only_before VALUES (2)")
            .unwrap();
        let before = names_in(dir.path());
        let main = std::fs::read(&path).unwrap();
        let wal = std::fs::read(dir.path().join("library.db-wal")).unwrap();

        let wait = Duration::from_millis(20);
        let failed = restore_from_with(db, &copy, tag, UNIX_EPOCH, wait, &|| {
            panic!("the file was moved")
        })
        .err()
        .expect("refused");
        assert!(matches!(failed.error, RestoreError::InUse), "{failed:?}");
        assert_eq!(names_in(dir.path()), before);
        assert!(std::fs::read(&path).unwrap() == main);
        assert!(std::fs::read(dir.path().join("library.db-wal")).unwrap() == wal);
        let db = failed.db.expect("still open");
        assert_eq!(count(db.connection()), 2);
        assert_eq!(count(&held), 1);
        // Another thread's open is let in again.
        std::thread::scope(|s| {
            let open = s.spawn(|| count(&open_connection(&path).unwrap()));
            assert_eq!(open.join().unwrap(), 2);
        });

        drop(held);
        let (db, info) = restore_from(db, &copy, tag, UNIX_EPOCH).unwrap();
        assert!(!has_only_before(db.connection()));
        assert_eq!(info.aside_paths.len(), 1);
        assert_eq!(count(&Connection::open(&info.aside_paths[0]).unwrap()), 2);
    }

    /// The same for a connection we did not make and do not count: another
    /// program's. It reads nothing now, and has nothing to say but its lock.
    #[test]
    fn a_restore_with_the_database_open_in_another_program_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let (db, _) = Db::open_or_create(&path).unwrap();
        let kept = tempfile::tempdir().unwrap();
        let copy = make_backup_in(&db, kept.path(), "20300101-000000Z").unwrap();
        let tag = "20300102-000000Z";
        db.connection()
            .execute_batch("CREATE TABLE only_before (x)")
            .unwrap();
        let foreign = Connection::open(&path).unwrap();
        assert!(has_only_before(&foreign));
        let before = names_in(dir.path());

        let wait = Duration::from_millis(20);
        let failed = restore_from_with(db, &copy, tag, UNIX_EPOCH, wait, &|| {
            panic!("the file was moved")
        })
        .err()
        .expect("refused");
        assert!(matches!(failed.error, RestoreError::InUse), "{failed:?}");
        assert_eq!(names_in(dir.path()), before);
        let db = failed.db.expect("still open");
        let mode = |conn: &Connection| -> String {
            conn.query_row("PRAGMA journal_mode", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(mode(db.connection()), "wal");
        // Both go on: what one writes the other reads.
        foreign
            .execute_batch("INSERT INTO only_before VALUES (1)")
            .unwrap();
        let rows = |conn: &Connection| -> i64 {
            conn.query_row("SELECT COUNT(*) FROM only_before", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(rows(db.connection()), 1);
        assert!(!has_only_before(&Connection::open(&copy).unwrap()));

        drop(foreign);
        let (db, info) = restore_from(db, &copy, tag, UNIX_EPOCH).unwrap();
        assert!(!has_only_before(db.connection()));
        assert_eq!(mode(db.connection()), "wal");
        assert_eq!(info.aside_paths.len(), 1);
        assert_eq!(rows(&Connection::open(&info.aside_paths[0]).unwrap()), 1);
    }

    /// Another program that is done in a moment is waited for.
    #[test]
    fn another_program_is_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let (db, _) = Db::open_or_create(&path).unwrap();
        let foreign = Connection::open(&path).unwrap();
        assert!(!has_only_before(&foreign));
        assert!(held_elsewhere(&db, Duration::ZERO).unwrap());
        let closing = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                closing.store(true, std::sync::atomic::Ordering::SeqCst);
                drop(foreign);
            });
            assert!(!held_elsewhere(&db, LONG).unwrap());
            assert!(closing.load(std::sync::atomic::Ordering::SeqCst));
        });
    }

    /// A program that opens the database once it was found free, and closes it
    /// after the restore, takes nothing of the restored one with it. Windows
    /// does not move a file that is open.
    #[cfg(unix)]
    #[test]
    fn a_program_that_opens_the_database_late_removes_no_journal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let (db, _) = Db::open_or_create(&path).unwrap();
        let copy = make_backup_in(&db, dir.path(), "20300101-000000Z").unwrap();
        assert!(!held_elsewhere(&db, Duration::ZERO).unwrap());
        let foreign = Connection::open(&path).unwrap();
        assert!(!has_only_before(&foreign));
        let (db, _) = restore_from(db, &copy, "20300102-000000Z", UNIX_EPOCH).unwrap();
        db.connection()
            .execute_batch("CREATE TABLE only_before (x)")
            .unwrap();
        drop(foreign);
        assert!(dir.path().join("library.db-wal").exists());
        assert!(has_only_before(&open_connection(&path).unwrap()));
    }

    /// A WAL that a crash left, which nobody holds, refuses nothing, and what
    /// was committed to it is in the copy that is set aside.
    /// Copies the files of an open database, which Windows can refuse.
    #[cfg(unix)]
    #[test]
    fn a_leftover_journal_is_folded_into_what_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let crashed = tempfile::tempdir().unwrap();
        let at = crashed.path().join("library.db");
        let copy = {
            let (db, _) = Db::open_or_create(&at).unwrap();
            let copy = make_backup_in(&db, dir.path(), "20300101-000000Z").unwrap();
            // The files as they are while it is written to, all in the WAL.
            db.connection()
                .execute_batch(
                    "PRAGMA wal_checkpoint(TRUNCATE); PRAGMA wal_autocheckpoint = 0;
                     CREATE TABLE only_before (x); INSERT INTO only_before VALUES (1), (2)",
                )
                .unwrap();
            for ext in ["", "-wal"] {
                let name = format!("library.db{ext}");
                std::fs::copy(crashed.path().join(&name), dir.path().join(&name)).unwrap();
            }
            copy
        };
        // The main file alone has none of it.
        let alone = dir.path().join("alone.db");
        std::fs::copy(&path, &alone).unwrap();
        assert!(!has_only_before(&Connection::open(&alone).unwrap()));

        let (db, _) = Db::open(&path).unwrap();
        let (db, info) = restore_from(db, &copy, "20300102-000000Z", UNIX_EPOCH).unwrap();
        assert!(!has_only_before(db.connection()));
        assert_eq!(info.aside_paths.len(), 1, "{:?}", info.aside_paths);
        let aside = Connection::open(&info.aside_paths[0]).unwrap();
        let rows: i64 = aside
            .query_row("SELECT COUNT(*) FROM only_before", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 2);
    }

    fn has_only_before(conn: &Connection) -> bool {
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = 'only_before')",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    /// What was set aside, a leftover WAL of it included, is never written
    /// over, whoever claims a name at the same moment.
    #[test]
    fn a_name_to_set_aside_under_is_taken_once() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("library.db");
        std::fs::write(dir.path().join("library.db-wal.bak-t"), "a WAL").unwrap();
        std::fs::write(dir.path().join("library.db.bak-t.1-journal"), "a journal").unwrap();
        let mut taken: Vec<String> = std::thread::scope(|s| {
            let claims: Vec<_> = (0..8)
                .map(|_| s.spawn(|| Aside::claim(&live, "t").unwrap().suffix))
                .collect();
            claims.into_iter().map(|c| c.join().unwrap()).collect()
        });
        taken.sort();
        let want: Vec<String> = (2..10).map(|n| format!("t.{n}")).collect();
        assert_eq!(taken, want);
        assert_eq!(names_in(dir.path()).len(), 10);
    }

    /// The live file could not be moved, so nothing was: it is not taken for
    /// the restored one and removed.
    #[test]
    fn a_restore_that_cannot_move_the_live_file_leaves_it_and_lets_opens_in() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let (db, _) = Db::open_or_create(&path).unwrap();
        let copy = make_backup_in(&db, dir.path(), "20300101-000000Z").unwrap();
        db.connection()
            .execute_batch("CREATE TABLE only_before (x)")
            .unwrap();
        // Nothing can be moved to a folder that is not there.
        let failed = restore_from(db, &copy, "no-folder/x", UNIX_EPOCH)
            .err()
            .expect("refused");
        assert!(matches!(failed.error, RestoreError::Swap(_)));
        assert!(failed.db.is_some());
        std::thread::scope(|s| {
            let open = s.spawn(|| {
                let conn = open_connection(&path).unwrap();
                conn.execute_batch("SELECT x FROM only_before").unwrap();
            });
            open.join().unwrap();
        });
    }

    // Held while it waits, a lock its thread has does not stop the restore.
    #[test]
    fn a_replacement_ends_whatever_a_waiting_thread_holds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        drop(Db::open_or_create(&path).unwrap());
        let lock = std::sync::Mutex::new(());
        std::thread::scope(|s| {
            let replacing = file::replacing(&path);
            assert!(replacing.drain(0, LONG));
            let waits = s.spawn(|| {
                let _held = lock.lock().unwrap();
                open_connection(&path).map(drop)
            });
            while file::waiting(&path) == 0 {
                std::thread::yield_now();
            }
            // The thread of the restore opens as it likes.
            open_connection(&path).unwrap();
            Db::open(&path).unwrap();
            assert!(!waits.is_finished());
            drop(replacing);
            waits.join().unwrap().unwrap();
            drop(lock.lock().unwrap());
        });
    }

    #[test]
    fn a_replacement_waits_for_the_opens_under_way() {
        let path = Path::new("/nowhere/library.db");
        std::thread::scope(|s| {
            let opening = file::opening(path);
            let replaces = s.spawn(|| file::replacing(path).drain(0, LONG));
            // Another open waits behind the replacement, not beside it.
            let other = s.spawn(|| drop(file::opening(path)));
            std::thread::yield_now();
            assert!(!replaces.is_finished());
            drop(opening);
            assert!(replaces.join().unwrap());
            other.join().unwrap();
        });
    }
}

#[cfg(test)]
mod swap_retry_tests {
    use super::*;

    fn busy() -> std::io::Error {
        std::io::Error::other("busy")
    }

    #[test]
    fn waits_until_the_file_is_free() {
        let mut left = 3;
        let r = retry_while_busy(
            |e| e.to_string() == "busy",
            Duration::from_secs(5),
            Duration::from_millis(1),
            || {
                if left > 0 {
                    left -= 1;
                    Err(busy())
                } else {
                    Ok(7)
                }
            },
        );
        assert_eq!(r.unwrap(), 7);
    }

    #[test]
    fn gives_up_after_the_budget() {
        let r: std::io::Result<()> = retry_while_busy(
            |_| true,
            Duration::from_millis(20),
            Duration::from_millis(1),
            || Err(busy()),
        );
        assert!(r.is_err());
    }

    #[test]
    fn other_errors_are_not_retried() {
        let mut calls = 0;
        let r: std::io::Result<()> = retry_while_busy(
            |_| false,
            Duration::from_secs(5),
            Duration::from_millis(1),
            || {
                calls += 1;
                Err(busy())
            },
        );
        assert!(r.is_err());
        assert_eq!(calls, 1);
    }
}

/// Fold the WAL into the main file and close, so the main file alone is the
/// whole database.
fn close_checkpointed(db: Db) -> Result<(), RestoreError> {
    let Db { conn, .. } = db;
    let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
    if mode.eq_ignore_ascii_case("wal") {
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    }
    conn.close().map_err(|(_, e)| RestoreError::from(e))
}

/// How long a restore waits for another program to close the database. Shorter
/// than the wait for our own connections: a program that has it open keeps it
/// open, and every open of ours waits meanwhile.
const FOREIGN_BUDGET: Duration = Duration::from_secs(2);
const FOREIGN_STEP: Duration = Duration::from_millis(50);

/// Whether anything but `db` has the live database open after `wait`, another
/// program included. The caller has seen every other connection of ours close.
///
/// Asked of SQLite's own locks, by leaving WAL mode: that needs the whole file
/// to itself, and every connection that has read a WAL database holds a shared
/// lock on it until it closes. A `-wal` file says less, since a crash leaves one
/// that nobody holds; [`Db::open`] has read that one already, and it is folded
/// here. When the answer is `true` nothing was written. When it is `false` the
/// main file is the whole database, with no WAL beside it. A program that
/// opens it from now on finds a rollback-journal database, so when it closes it
/// has no WAL to remove by name.
///
/// Not seen: a program that opened the file and has never read from it, which
/// holds no lock.
fn held_elsewhere(db: &Db, wait: Duration) -> rusqlite::Result<bool> {
    let conn = db.connection();
    // The wait is this loop's: SQLite asks for that lock once only.
    conn.busy_timeout(Duration::ZERO)?;
    let deadline = std::time::Instant::now() + wait;
    loop {
        match leave_wal(conn) {
            Ok(true) => return Ok(false),
            Ok(false) => {}
            Err(e)
                if matches!(
                    e.sqlite_error_code(),
                    Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
                ) => {}
            Err(e) => return Err(e),
        }
        if std::time::Instant::now() >= deadline {
            conn.busy_timeout(crate::BUSY_TIMEOUT)?;
            return Ok(true);
        }
        std::thread::sleep(FOREIGN_STEP);
    }
}

/// Whether the file is in rollback-journal mode now. The answer to the change
/// is the connection's; only after a read is it what the file says.
fn leave_wal(conn: &Connection) -> rusqlite::Result<bool> {
    let mode = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, String>(0));
    mode("PRAGMA journal_mode = DELETE")?;
    conn.query_row("SELECT COUNT(*) FROM sqlite_master", [], |_| Ok(()))?;
    Ok(mode("PRAGMA journal_mode")?.eq_ignore_ascii_case("delete"))
}

/// Drop the restored file, once it is at `live`, and the WAL/SHM made for it.
fn remove_restored(live: &Path) {
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", live.display()));
    }
}

/// Undo what was moved aside.
fn move_back(moved: &[(PathBuf, PathBuf)]) {
    for (src, dst) in moved.iter().rev() {
        let _ = std::fs::rename(dst, src);
    }
}

// ------------------------------------------------------------------ snapshots

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotEntry {
    pub filename: String,
    pub size_bytes: u64,
    pub modified_at: String,
    pub schema_version: Option<i64>,
    pub valid: bool,
    pub counts: Counts,
    /// mtime in whole seconds (what `modified_at` shows).
    pub modified_unix: i64,
}

/// What a snapshot's file name says about it, in age order: the tag
/// (`YYYYMMDD-HHMMSSZ`, which sorts as text), the schema version, and the
/// clash number (0 for the plain name, then 1, 2, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SnapshotName<'a> {
    pub tag: &'a str,
    pub version: u64,
    pub clash: u64,
}

/// `name` as [`create_snapshot`] (or the Python app) writes it:
/// `library-<YYYYMMDD-HHMMSSZ>-v<schema>.db`, or with `.<n>` before `.db`
/// after a same-second clash. Anything else is not a snapshot: the app
/// never lists, prunes, restores from or deletes it.
pub fn parse_snapshot_name(name: &str) -> Option<SnapshotName<'_>> {
    fn number(s: &str) -> Option<u64> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    }
    let rest = name
        .strip_prefix(SNAPSHOT_PREFIX)?
        .strip_suffix(SNAPSHOT_SUFFIX)?;
    let tag = rest.get(..16)?;
    let b = tag.as_bytes();
    let tag_ok = b.iter().enumerate().all(|(i, c)| match i {
        8 => *c == b'-',
        15 => *c == b'Z',
        _ => c.is_ascii_digit(),
    });
    if !tag_ok {
        return None;
    }
    let rest = rest[16..].strip_prefix("-v")?;
    let (version, clash) = match rest.split_once('.') {
        Some((v, n)) => (number(v)?, number(n)?),
        None => (number(rest)?, 0),
    };
    Some(SnapshotName {
        tag,
        version,
        clash,
    })
}

/// Whether `name` is a snapshot file name the app writes ([`parse_snapshot_name`]).
pub fn is_snapshot_name(name: &str) -> bool {
    parse_snapshot_name(name).is_some()
}

/// Every regular file (or link to one) in `dir` whose name is a snapshot
/// name ([`parse_snapshot_name`]), newest first: by whole-second mtime, then
/// by what the name says (tag, version, clash number). Files that do not
/// open as a Musaic database are listed with `valid: false` so they can be
/// deleted. Creates `dir` if needed.
pub fn list_snapshots(dir: &Path) -> std::io::Result<Vec<SnapshotEntry>> {
    std::fs::create_dir_all(dir)?;
    let mut entries = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let Ok(name) = e.file_name().into_string() else {
            continue;
        };
        if !is_snapshot_name(&name) {
            continue;
        }
        let path = e.path();
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified_unix = meta.modified().map(unix_secs).unwrap_or(0);
        let mut entry = SnapshotEntry {
            filename: name,
            size_bytes: meta.len(),
            modified_at: iso_from_secs(modified_unix),
            schema_version: None,
            valid: false,
            counts: Counts::new(),
            modified_unix,
        };
        if let Ok(conn) = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) && let Ok(v) = conn.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
            r.get::<_, i64>(0)
        }) {
            entry.schema_version = Some(v);
            entry.valid = true;
            entry.counts = gather_counts(&conn);
        }
        entries.push(entry);
    }
    // Every listed name parses (checked above).
    fn key(e: &SnapshotEntry) -> (i64, Option<SnapshotName<'_>>) {
        (e.modified_unix, parse_snapshot_name(&e.filename))
    }
    entries.sort_by(|a, b| key(b).cmp(&key(a)));
    Ok(entries)
}

/// A snapshot name to its path inside `dir`, refusing anything that is not a
/// bare file name, that resolves outside `dir`, that is not there, or whose
/// name the app does not write ([`parse_snapshot_name`]; checked last, so a
/// missing file still answers "not found" as the Python app does).
pub fn resolve_snapshot(dir: &Path, name: &str) -> Result<PathBuf, RestoreError> {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.starts_with('.')
        || name.contains('\0')
    {
        return Err(RestoreError::InvalidName(name.to_owned()));
    }
    let p = musaic_core::config::resolve_path(&dir.join(name))?;
    let snap_dir = musaic_core::config::resolve_path(dir)?;
    if p.strip_prefix(&snap_dir).is_err() {
        return Err(RestoreError::Escapes(name.to_owned()));
    }
    if !p.is_file() {
        return Err(RestoreError::NotFound(name.to_owned()));
    }
    if !is_snapshot_name(name) {
        return Err(RestoreError::InvalidName(name.to_owned()));
    }
    Ok(p)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedSnapshot {
    pub filename: String,
    pub size_bytes: u64,
    pub modified_at: String,
    pub schema_version: i64,
    pub pruned: Vec<String>,
}

/// `library-<tag>-v<schema>.db`, the name a new snapshot gets before clash handling.
pub fn snapshot_file_name(tag: &str) -> String {
    format!("{SNAPSHOT_PREFIX}{tag}-v{SCHEMA_VERSION}{SNAPSHOT_SUFFIX}")
}

/// Take a snapshot now and prune to the newest `retention` (0 or less: no pruning).
pub fn create_snapshot(
    db: &Db,
    dir: &Path,
    retention: i64,
    tag: &str,
    now: SystemTime,
) -> crate::Result<CreatedSnapshot> {
    std::fs::create_dir_all(dir)?;
    let base = snapshot_file_name(tag);
    let stem = &base[..base.len() - SNAPSHOT_SUFFIX.len()];
    let mut target = dir.join(&base);
    let mut n = 0;
    while target.exists() {
        n += 1;
        target = dir.join(format!("{stem}.{n}{SNAPSHOT_SUFFIX}"));
    }
    vacuum_into(db.connection(), &target)?;
    let size_bytes = std::fs::metadata(&target)?.len();
    let pruned = prune_snapshots(dir, retention)?;
    Ok(CreatedSnapshot {
        filename: target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned(),
        size_bytes,
        modified_at: iso_seconds(now),
        schema_version: SCHEMA_VERSION,
        pruned,
    })
}

/// The copy taken before a schema upgrade (the startup hook in
/// musaic-services), as far as it can be told from the folder: the newest
/// valid snapshot written at a schema version this build wrote and has since
/// moved past (above [`PYTHON_SCHEMA_VERSION`], below [`SCHEMA_VERSION`]).
/// Such a snapshot is what to go back to if the upgrade turns out wrong, so
/// [`prune_snapshots`] keeps it. A later upgrade writes a newer copy, which
/// becomes this one; the older one is then pruned like any other. Newest
/// first, as [`list_snapshots`] orders `snaps`.
fn pre_upgrade_copy(snaps: &[SnapshotEntry]) -> Option<&str> {
    snaps
        .iter()
        .find(|s| {
            s.valid
                && s.schema_version
                    .is_some_and(|v| v > crate::PYTHON_SCHEMA_VERSION && v < SCHEMA_VERSION)
        })
        .map(|s| s.filename.as_str())
}

/// Delete the oldest snapshots beyond `retention` (none when it is 0 or
/// less), except the copy taken before the last schema upgrade
/// ([`pre_upgrade_copy`]), which outlives any retention count until a later
/// upgrade supersedes it (or the user deletes it). Returns the names removed.
pub fn prune_snapshots(dir: &Path, retention: i64) -> std::io::Result<Vec<String>> {
    if retention <= 0 {
        return Ok(Vec::new());
    }
    let snaps = list_snapshots(dir)?;
    let keep = usize::try_from(retention).unwrap_or(usize::MAX);
    let protected = pre_upgrade_copy(&snaps).map(str::to_owned);
    let mut deleted = Vec::new();
    for s in snaps.into_iter().skip(keep) {
        if protected.as_deref() == Some(s.filename.as_str()) {
            continue;
        }
        match std::fs::remove_file(dir.join(&s.filename)) {
            Ok(()) => deleted.push(s.filename),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => deleted.push(s.filename),
            Err(_) => {} // the Python app logs and carries on
        }
    }
    Ok(deleted)
}

/// Remove one snapshot. `Ok(false)` if it vanished between the check and the delete.
pub fn delete_snapshot(dir: &Path, name: &str) -> Result<bool, RestoreError> {
    let p = resolve_snapshot(dir, name)?;
    match std::fs::remove_file(p) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Restore the live database from a snapshot in `dir`.
pub fn restore_from_snapshot(
    db: Db,
    dir: &Path,
    name: &str,
    tag: &str,
    now: SystemTime,
) -> Result<(Db, RestoreInfo), Box<RestoreFailed>> {
    match resolve_snapshot(dir, name) {
        Ok(p) => restore_from(db, &p, tag, now),
        Err(error) => Err(Box::new(RestoreFailed {
            error,
            db: Some(db),
        })),
    }
}

/// Seconds since the newest snapshot's (whole-second) mtime; `None` without snapshots.
pub fn latest_snapshot_age_seconds(dir: &Path, now: SystemTime) -> std::io::Result<Option<f64>> {
    let snaps = list_snapshots(dir)?;
    Ok(snaps.first().map(|s| {
        let now = now
            .duration_since(UNIX_EPOCH)
            .unwrap_or(Duration::ZERO)
            .as_secs_f64();
        now - s.modified_unix as f64
    }))
}

/// The startup hook: snapshot unless retention is 0 or the newest snapshot is
/// younger than `min_interval_hours` (0 or less: always snapshot).
pub fn maybe_auto_snapshot(
    db: &Db,
    dir: &Path,
    retention: i64,
    min_interval_hours: f64,
    tag: &str,
    now: SystemTime,
) -> crate::Result<Option<CreatedSnapshot>> {
    if retention <= 0 {
        return Ok(None);
    }
    if min_interval_hours > 0.0
        && let Some(age) = latest_snapshot_age_seconds(dir, now)?
        && age < min_interval_hours * 3600.0
    {
        return Ok(None);
    }
    create_snapshot(db, dir, retention, tag, now).map(Some)
}

/// Suffixes of the files a SQLite database at `p` may have beside it.
const SQLITE_SIDECARS: [&str; 3] = ["-journal", "-wal", "-shm"];

/// Remove a temporary database copy and every SQLite file beside it
/// (`-journal`, `-wal`, `-shm`). A copy interrupted by a crash, e.g. the
/// pre-migration backup's `library.v16.before-rust.db.tmp`, holds
/// whatever the source held, settings rows with API keys included;
/// a hot `-journal` or a `-wal` beside it can hold more. The main file goes
/// first, so an interruption here never leaves a sidecar that could be
/// applied to a later file of the same name without the next call deleting
/// it too. A file that is not there is not an error.
pub fn remove_db_with_sidecars(p: &Path) -> std::io::Result<()> {
    let base = p.as_os_str().to_owned();
    let mut paths = vec![p.to_path_buf()];
    for s in SQLITE_SIDECARS {
        let mut name = base.clone();
        name.push(s);
        paths.push(PathBuf::from(name));
    }
    for path in paths {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
