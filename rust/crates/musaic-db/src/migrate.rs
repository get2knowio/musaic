//! One-way migrations: v16 -> v17 (`fingerprint_impl`),
//! v17 -> v18 (AcoustID lookup outcome per fingerprint row; files the
//! fingerprinter rejected), v18 -> v19 (`check_inputs`: what each health
//! check last ran against, for the background check sweep), v19 -> v20
//! (each album's per-file disc numbers and the highest disc total its tags
//! name), v20 -> v21 (the `agent_*` tables of the agent bridge), then
//! v21 -> v22 (durable delegation and MCP Tasks), then v22 -> v23 (the retained
//! delegation event history and host observations).
//!
//! Backup rule: a database the Python app wrote (v16, or any older version
//! [`crate::python_chain`] brings to v16 first) is copied, to
//! `library.v<N>.before-rust.db` ([`backup_file_name`], N its version as
//! found; [`BACKUP_FILE_NAME`] for v16), before its first migration step;
//! that file is the rollback for the Python app, and musaic-secrets scrubs
//! keys from it. One backup only: if any `library.v<N>.before-rust.db`
//! is already there ([`existing_backup`]), an earlier interrupted attempt took
//! it from the untouched file, and no second one is written (an attempt
//! interrupted after the `v<N> -> v16` step finds a v16 file next time).
//! The Rust schema steps are additive and each runs in one transaction.
//! An interruption leaves the file at the version it had, and no further
//! backup file is written, so no new copy of plaintext settings rows
//! appears beside the database.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, backup::Backup};

use crate::{PYTHON_SCHEMA_VERSION, Result, SCHEMA_VERSION};

/// Written next to the database before the first migration. Never overwritten:
/// if it already exists, an earlier (interrupted) attempt took it from the
/// still-untouched v16 database, and that copy is the one to keep.
pub const BACKUP_FILE_NAME: &str = "library.v16.before-rust.db";

/// The pre-migration backup's name for a database found at `version`
/// (`library.v<version>.before-rust.db`; [`BACKUP_FILE_NAME`] for v16).
pub fn backup_file_name(version: i64) -> String {
    format!("library.v{version}.before-rust.db")
}

/// The pre-migration backup already in `dir`, if any: the
/// `library.v<N>.before-rust.db` with the lowest N in
/// [`crate::OLDEST_SCHEMA_VERSION`]..=v16 (there is only ever one unless a
/// file was copied in by hand; the lowest is the oldest original). This is
/// the file musaic-secrets must scrub, whatever N is.
pub fn existing_backup(dir: &Path) -> Option<PathBuf> {
    (crate::OLDEST_SCHEMA_VERSION..=PYTHON_SCHEMA_VERSION)
        .map(|v| dir.join(backup_file_name(v)))
        .find(|p| p.is_file())
}

/// `track_fingerprints.fingerprint_impl` for rows the Python app computed with fpcalc.
pub const FINGERPRINT_IMPL_FPCALC: &str = "fpcalc";
/// ... and for rows this build computes in-process (never compared with fpcalc rows).
pub const FINGERPRINT_IMPL_RUST: &str = "rust-chromaprint";

/// `track_fingerprints.acoustid_lookup_state` (v18): the last AcoustID
/// lookup of the row's fingerprint completed (a match, or "no match" when
/// `acoustid_recording_mbid` is NULL). Not asked again unless forced or the
/// fingerprint changes.
pub const LOOKUP_DONE: &str = "done";
/// ... the last lookup did not complete (network error, timeout, HTTP error,
/// rate limit, unreadable answer). Retried once `acoustid_retry_after` has
/// passed. NULL means no lookup has completed or failed for this fingerprint
/// yet (computed without a key, or a Python-app row with no recording).
pub const LOOKUP_FAILED: &str = "failed";

/// The v17 -> v18 statements, in order (also the text a fresh database gets).
pub(crate) const V18_STATEMENTS: &[&str] = &[
    "ALTER TABLE track_fingerprints ADD COLUMN acoustid_lookup_state TEXT",
    "ALTER TABLE track_fingerprints ADD COLUMN acoustid_lookup_failures INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE track_fingerprints ADD COLUMN acoustid_retry_after TEXT",
    // A Python-app row with a recording came from a completed lookup. One
    // without is a failure or a no-match the Python app could not tell apart:
    // left NULL (not yet looked up), so it gets one lookup.
    "UPDATE track_fingerprints SET acoustid_lookup_state = 'done' \
     WHERE acoustid_recording_mbid IS NOT NULL",
    // A file the fingerprinter rejected, remembered by its size and
    // times so it is not decoded again until it changes (or the
    // implementation does). ON UPDATE CASCADE: rows follow an album's id
    // when its directory is renamed (musaic-db renames.rs updates albums.id
    // under deferred foreign keys); ON DELETE CASCADE: they go with the album.
    "CREATE TABLE fingerprint_rejects (
        album_id          TEXT NOT NULL,
        filename          TEXT NOT NULL,
        file_signature    TEXT NOT NULL,
        fingerprint_impl  TEXT NOT NULL,
        rejected_at       TEXT NOT NULL,
        PRIMARY KEY (album_id, filename),
        FOREIGN KEY (album_id) REFERENCES albums(id) ON DELETE CASCADE ON UPDATE CASCADE
    )",
];

/// The v18 -> v19 statements, in order (also the text a fresh database gets).
pub(crate) const V19_STATEMENTS: &[&str] = &[
    // What a health check last ran against, per album (or once per library,
    // `album_id = ''`, for a check that reads the whole library): a digest
    // of its inputs and when it ran. The background check sweep reruns a
    // check where the digest no longer matches. No foreign key: a
    // whole-library row names no album, and a row left behind by a deleted
    // or renamed album only means "not checked yet" (the sweep prunes them).
    "CREATE TABLE check_inputs (
        check_id      TEXT NOT NULL,
        library_path  TEXT NOT NULL,
        album_id      TEXT NOT NULL,
        digest        TEXT NOT NULL,
        checked_at    TEXT NOT NULL,
        PRIMARY KEY (check_id, library_path, album_id)
    )",
    // The fingerprint columns a check's inputs digest reads, so computing
    // the digests reads this index and not the fingerprint text itself.
    "CREATE INDEX idx_track_fingerprints_inputs ON track_fingerprints(\
        album_id, filename, fingerprint_impl, last_computed_at, \
        acoustid_recording_mbid, acoustid_score)",
];

/// The v19 -> v20 statements, in order (also the text a fresh database gets).
/// Both columns are written by the scanner. They start NULL on every
/// existing row, meaning "not read yet": nothing is guessed from the folder
/// name, and a scan fills a row when it next reads its files.
pub(crate) const V20_STATEMENTS: &[&str] = &[
    // A JSON list parallel to `track_numbers_json` (same order, same
    // length): each file's disc number from its DISCNUMBER, or from a
    // disc-prefixed TRACKNUMBER ("2-05"), or null.
    "ALTER TABLE albums ADD COLUMN track_discs_json TEXT",
    // The highest DISCTOTAL / TOTALDISCS / DISCNUMBER "n/M" value among the
    // album's files; NULL when none names one (or not read yet).
    "ALTER TABLE albums ADD COLUMN tag_disc_total INTEGER",
];

/// The v20 -> v21 statements, in order (also the text a fresh database gets).
/// Tables only; nothing existing changes. A pairing is never deleted (revoking
/// sets `revoked_at`), so the other tables keep their history by reference.
pub(crate) const V21_STATEMENTS: &[&str] = &[
    // A named, scoped, revocable grant to a local agent. The secret lives in
    // the OS keyring; only its SHA-256 fingerprint is kept here.
    "CREATE TABLE agent_pairings (
        id                 TEXT PRIMARY KEY,
        name               TEXT NOT NULL,
        scopes             TEXT NOT NULL,
        secret_fingerprint TEXT NOT NULL,
        created_at         TEXT NOT NULL,
        last_used_at       TEXT,
        revoked_at         TEXT
    )",
    // A missing row means the default decision for that kind.
    "CREATE TABLE agent_policies (
        pairing_id TEXT NOT NULL REFERENCES agent_pairings(id),
        kind       TEXT NOT NULL,
        decision   TEXT NOT NULL CHECK (decision IN ('allow','ask','refuse')),
        PRIMARY KEY (pairing_id, kind)
    )",
    // Immutable after insert.
    "CREATE TABLE agent_proposals (
        id            TEXT PRIMARY KEY,
        pairing_id    TEXT NOT NULL REFERENCES agent_pairings(id),
        album_id      TEXT NOT NULL,
        base_revision TEXT NOT NULL,
        patch         TEXT NOT NULL,
        digest        TEXT NOT NULL,
        kinds         TEXT NOT NULL,
        diff          TEXT NOT NULL,
        created_at    TEXT NOT NULL,
        expires_at    TEXT NOT NULL
    )",
    "CREATE TABLE agent_approvals (
        id             TEXT PRIMARY KEY,
        pairing_id     TEXT NOT NULL REFERENCES agent_pairings(id),
        action         TEXT NOT NULL CHECK (action IN
            ('fix_apply','scan_start','checks_start','analysis_start')),
        proposal_id    TEXT,
        request        TEXT,
        request_digest TEXT NOT NULL,
        album_revision TEXT,
        kinds          TEXT NOT NULL,
        state          TEXT NOT NULL CHECK (state IN
            ('pending','approved','denied','expired')),
        reason         TEXT,
        created_at     TEXT NOT NULL,
        expires_at     TEXT NOT NULL,
        decided_at     TEXT,
        operation_id   TEXT
    )",
    "CREATE INDEX idx_agent_approvals_state ON agent_approvals(state)",
    // The before-image of an agent-caused apply, written before the first
    // file changes. `after` is what the change left on disk, written once it
    // finished, so the desktop's Undo can tell whether anything changed
    // since. An undo records its own before-image as a row whose `undoes`
    // names the change it put back; that change becomes `undone`.
    "CREATE TABLE agent_changes (
        id          TEXT PRIMARY KEY,
        pairing_id  TEXT NOT NULL REFERENCES agent_pairings(id),
        proposal_id TEXT NOT NULL,
        approval_id TEXT,
        album_id    TEXT NOT NULL,
        created_at  TEXT NOT NULL,
        state       TEXT NOT NULL CHECK (state IN
            ('recorded','applied','partial','failed','undone')),
        before      TEXT NOT NULL,
        outcome     TEXT,
        after       TEXT,
        undoes      TEXT
    )",
    // Tool, outcome and time only: never an argument value.
    "CREATE TABLE agent_activity (
        id         INTEGER PRIMARY KEY,
        pairing_id TEXT NOT NULL,
        at         TEXT NOT NULL,
        tool       TEXT NOT NULL,
        outcome    TEXT NOT NULL
    )",
    "CREATE INDEX idx_agent_activity_pairing ON agent_activity(pairing_id, id)",
];

pub(crate) fn backup_before_migration(
    conn: &Connection,
    db_path: &Path,
    found: i64,
) -> Result<PathBuf> {
    let dir = db_path.parent().unwrap_or_else(|| Path::new("."));
    let dest = dir.join(backup_file_name(found));
    // Write to a temp name and rename, so a crash mid-copy never leaves a
    // truncated file under the real name (which would then be "kept"). A
    // crash leaves the temp copy and its -journal / -wal / -shm, which hold
    // the source's settings rows (API keys): removed on every call
    // before anything else (crate::backup::remove_db_with_sidecars).
    // Leftovers are removed for every version's name, not only `found`'s.
    for v in crate::OLDEST_SCHEMA_VERSION..=PYTHON_SCHEMA_VERSION {
        crate::backup::remove_db_with_sidecars(&dir.join(format!("{}.tmp", backup_file_name(v))))?;
    }
    let tmp = dir.join(format!("{}.tmp", backup_file_name(found)));
    if let Some(existing) = existing_backup(dir) {
        return Ok(existing);
    }
    {
        let mut out = Connection::open(&tmp)?;
        let backup = Backup::new(conn, &mut out)?;
        backup.run_to_completion(256, Duration::ZERO, None)?;
        drop(backup);
        // A copy of a WAL-mode database is itself marked WAL; make the backup
        // a self-contained rollback-journal file, so opening it later leaves
        // no -wal / -shm beside it (it is never written to again).
        out.pragma_update(None, "journal_mode", "DELETE")?;
    }
    std::fs::rename(&tmp, &dest)?;
    Ok(dest)
}

/// A fresh database, as the Python app's `db.bootstrap()` creates one,
/// then the same steps a v16 file goes through ([`upgrade`]). WAL first (it cannot change inside a
/// transaction), then `synchronous=NORMAL` for this connection, then every
/// statement plus the version row in one transaction: an interruption leaves
/// a file with no schema objects, which [`crate::Db::open_or_create`] treats
/// as absent and creates again.
pub(crate) fn create_fresh(conn: &mut Connection) -> Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    let tx = crate::immediate(conn)?;
    for stmt in crate::schema_v16::STATEMENTS {
        tx.execute(stmt, [])?;
    }
    tx.execute(
        "INSERT INTO schema_version(version) VALUES (?1)",
        [PYTHON_SCHEMA_VERSION],
    )?;
    tx.commit()?;
    upgrade(conn, PYTHON_SCHEMA_VERSION)
}

/// Every step from `found` up to [`SCHEMA_VERSION`], each in its own
/// transaction (each re-checks the version, so a step another process
/// already ran is skipped): the Python app's own chain to v16 for an older file
/// ([`crate::python_chain`], one transaction as in the Python app), then v17,
/// v18, v19, v20, v21, v22, v23, v24, v25, v26, v27.
pub(crate) fn upgrade(conn: &mut Connection, found: i64) -> Result<()> {
    steps(conn, found, SCHEMA_VERSION)
}

/// Test seam: run the steps from the version the file is at up to `target`
/// (at least v16) and no further, so a test can build a database as an older
/// build left it (the committed v20 / v22 / v23 fixtures under
/// `testdata/db/`). Takes no backup and does not touch the journal mode.
#[doc(hidden)]
pub fn upgrade_to(conn: &mut Connection, target: i64) -> Result<()> {
    let found: i64 = conn.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    steps(conn, found, target.min(SCHEMA_VERSION))
}

fn steps(conn: &mut Connection, found: i64, target: i64) -> Result<()> {
    if found < PYTHON_SCHEMA_VERSION {
        crate::python_chain::to_python_version(conn)?;
    }
    if found <= PYTHON_SCHEMA_VERSION && target >= 17 {
        v16_to_v17(conn)?;
    }
    if found <= 17 && target >= 18 {
        v17_to_v18(conn)?;
    }
    if found <= 18 && target >= 19 {
        v18_to_v19(conn)?;
    }
    if found <= 19 && target >= 20 {
        v19_to_v20(conn)?;
    }
    if found <= 20 && target >= 21 {
        v20_to_v21(conn)?;
    }
    if found <= 21 && target >= 22 {
        v21_to_v22(conn)?;
    }
    if found <= 22 && target >= 23 {
        v22_to_v23(conn)?;
    }
    if found <= 23 && target >= 24 {
        v23_to_v24(conn)?;
    }
    if found <= 24 && target >= 25 {
        v24_to_v25(conn)?;
    }
    if found <= 25 && target >= 26 {
        v25_to_v26(conn)?;
    }
    if found <= 26 && target >= 27 {
        v26_to_v27(conn)?;
    }
    if found <= 27 && target >= 28 {
        v27_to_v28(conn)?;
    }
    if found <= 28 && target >= 29 {
        v28_to_v29(conn)?;
    }
    if found <= 29 && target >= 30 {
        v29_to_v30(conn)?;
    }
    if found <= 30 && target >= 31 {
        v30_to_v31(conn)?;
    }
    if found <= 31 && target >= 32 {
        v31_to_v32(conn)?;
    }
    Ok(())
}

pub(crate) fn v16_to_v17(conn: &mut Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    // Re-check inside the transaction: another process may have migrated
    // between our version read and here.
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == PYTHON_SCHEMA_VERSION {
        tx.execute_batch(&format!(
            "ALTER TABLE track_fingerprints
                 ADD COLUMN fingerprint_impl TEXT NOT NULL DEFAULT '{FINGERPRINT_IMPL_FPCALC}';
             UPDATE schema_version SET version = 17;"
        ))?;
    }
    tx.commit()?;
    Ok(())
}

/// See [`V18_STATEMENTS`].
pub(crate) fn v17_to_v18(conn: &mut Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 17 {
        for stmt in V18_STATEMENTS {
            tx.execute(stmt, [])?;
        }
        tx.execute("UPDATE schema_version SET version = 18", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// See [`V19_STATEMENTS`].
pub(crate) fn v18_to_v19(conn: &mut Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 18 {
        for stmt in V19_STATEMENTS {
            tx.execute(stmt, [])?;
        }
        tx.execute("UPDATE schema_version SET version = 19", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// See [`V20_STATEMENTS`].
pub(crate) fn v19_to_v20(conn: &mut Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 19 {
        for stmt in V20_STATEMENTS {
            tx.execute(stmt, [])?;
        }
        tx.execute("UPDATE schema_version SET version = 20", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// See [`V21_STATEMENTS`].
pub(crate) fn v20_to_v21(conn: &mut Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 20 {
        for stmt in V21_STATEMENTS {
            tx.execute(stmt, [])?;
        }
        tx.execute("UPDATE schema_version SET version = 21", [])?;
    }
    tx.commit()?;
    Ok(())
}

fn v21_to_v22(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 21 {
        // A locally resolved proposal has no pairing. Keep its undo alongside
        // the paired changes without fabricating a principal or keyring item.
        tx.execute_batch(
            "ALTER TABLE agent_changes RENAME TO previous_agent_changes;
             CREATE TABLE agent_changes (
                id TEXT PRIMARY KEY,
                pairing_id TEXT REFERENCES agent_pairings(id),
                proposal_id TEXT NOT NULL,
                approval_id TEXT,
                album_id TEXT NOT NULL,
                created_at TEXT NOT NULL,
                state TEXT NOT NULL CHECK (state IN ('recorded','applied','partial','failed','undone')),
                before TEXT NOT NULL,
                outcome TEXT,
                after TEXT,
                undoes TEXT
             );
             INSERT INTO agent_changes SELECT * FROM previous_agent_changes ORDER BY rowid;
             DROP TABLE previous_agent_changes;
             CREATE INDEX agent_changes_proposal ON agent_changes(proposal_id);",
        )?;
        tx.execute_batch(include_str!("delegated_work.sql"))?;
        tx.execute_batch(include_str!("operation_schema.sql"))?;
        crate::delegated_work::migrate_legacy(&tx)?;
        tx.execute("UPDATE schema_version SET version = 22", [])?;
    }
    tx.commit()?;
    Ok(())
}

fn v22_to_v23(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 22 {
        tx.execute_batch(include_str!("delegation_events.sql"))?;
        // The literal, never SCHEMA_VERSION: this step makes v23 only, and a
        // larger constant written here would skip every later step on each
        // v22 file (v24's would never run).
        tx.execute("UPDATE schema_version SET version = 23", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// The settings rows of the retired model provider. The two key rows
/// (`ai_api_key`, `firecrawl_api_key`) are not here: the key scrub removes
/// them after open, and also from snapshots and backups.
const RETIRED_SETTINGS: [&str; 4] = [
    "ai_provider_id",
    "ai_model_id",
    "ai_max_parallel",
    "ai_queue_paused",
];

/// v23 -> v24: one store for research. Every old job is copied verbatim
/// into `research_history`; an old job of a known type that has no request
/// yet gets its requests in the current epoch (the v22 mapping,
/// [`crate::delegated_work::link_job`]); then `ai_jobs` is dropped. Also the
/// batch origin table, `batch_id` on requests and event-history rows, and
/// `claim_many` in `work_replays`. Reads no album and deletes no album row:
/// a job whose album is gone is copied like any other.
///
/// `research_v24.sql` holds the schema; `delegated_work.sql` is not edited,
/// because the v21 -> v22 step includes it and a column added there would
/// make this step's `ALTER` fail on files coming from v21 or older.
fn v23_to_v24(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 23 {
        tx.execute_batch(include_str!("research_v24.sql"))?;
        let has_jobs: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='ai_jobs')",
            [],
            |r| r.get(0),
        )?;
        if has_jobs {
            tx.execute(
                "INSERT OR IGNORE INTO research_history
                     (id, album_id, album_path, album_title, job_type, hint, status,
                      acted_on_action, error, result_json, created_at, started_at,
                      completed_at, acted_on_at, attach_cover, migrated_at)
                 SELECT id, album_id, album_path, album_title, job_type, COALESCE(hint, ''),
                        status, acted_on_action, error, result_json, created_at, started_at,
                        completed_at, acted_on_at, COALESCE(attach_cover, 1),
                        CAST(unixepoch('subsec') * 1000 AS INTEGER)
                 FROM ai_jobs",
                [],
            )?;
            let unlinked: Vec<crate::research_history::JobRow> = {
                let mut stmt = tx.prepare(
                    "SELECT * FROM ai_jobs j
                     WHERE NOT EXISTS (SELECT 1 FROM delegated_work w WHERE w.legacy_job_id = j.id)
                     ORDER BY created_at, id",
                )?;
                stmt.query_map([], crate::research_history::JobRow::from_row)?
                    .collect::<rusqlite::Result<_>>()?
            };
            if !unlinked.is_empty() {
                let epoch = crate::delegated_work::epoch(&tx)?;
                for job in &unlinked {
                    crate::delegated_work::link_job(&tx, &epoch, job)?;
                }
            }
        }
        for key in RETIRED_SETTINGS {
            tx.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        }
        tx.execute_batch(
            "DROP INDEX IF EXISTS idx_ai_jobs_status;
             DROP INDEX IF EXISTS idx_ai_jobs_album;
             DROP INDEX IF EXISTS idx_ai_jobs_created;
             DROP TABLE IF EXISTS ai_jobs;",
        )?;
        // The literal, for the same reason as in v22 -> v23.
        tx.execute("UPDATE schema_version SET version = 24", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// v24 -> v25: the mark on a match the collector approved (spec 014). Every
/// existing row starts unmarked.
fn v24_to_v25(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 24 {
        tx.execute_batch(
            "ALTER TABLE albums ADD COLUMN mb_anchor_chosen INTEGER NOT NULL DEFAULT 0
                 CHECK (mb_anchor_chosen IN (0, 1))",
        )?;
        // The literal, for the same reason as in v22 -> v23.
        tx.execute("UPDATE schema_version SET version = 25", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// v25 -> v26: see `research_v26.sql`.
fn v25_to_v26(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 25 {
        tx.execute_batch(include_str!("research_v26.sql"))?;
        // The literal, for the same reason as in v22 -> v23.
        tx.execute("UPDATE schema_version SET version = 26", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// v26 -> v27: when each pairing last listened for work (spec 017), so it
/// outlives a restart. Every existing row starts without a time.
fn v26_to_v27(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 26 {
        tx.execute_batch("ALTER TABLE agent_pairings ADD COLUMN last_listened_at TEXT")?;
        // The literal, for the same reason as in v22 -> v23.
        tx.execute("UPDATE schema_version SET version = 27", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// v27 -> v28: see `scan_commits.sql`.
fn v27_to_v28(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 27 {
        tx.execute_batch(include_str!("scan_commits.sql"))?;
        // The literal, for the same reason as in v22 -> v23.
        tx.execute("UPDATE schema_version SET version = 28", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// v28 -> v29: see `research_v29.sql`.
fn v28_to_v29(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 28 {
        tx.execute_batch(include_str!("research_v29.sql"))?;
        // The literal, for the same reason as in v22 -> v23.
        tx.execute("UPDATE schema_version SET version = 29", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// v29 -> v30: see `automation_v30.sql`.
fn v29_to_v30(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 29 {
        tx.execute_batch(include_str!("automation_v30.sql"))?;
        // The literal, for the same reason as in v22 -> v23.
        tx.execute("UPDATE schema_version SET version = 30", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// v30 -> v31: see `cover_v31.sql`.
fn v30_to_v31(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 30 {
        tx.execute_batch(include_str!("cover_v31.sql"))?;
        // The literal, for the same reason as in v22 -> v23.
        tx.execute("UPDATE schema_version SET version = 31", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// v31 -> v32: see `dispatch_v32.sql`.
fn v31_to_v32(conn: &Connection) -> Result<()> {
    let tx = crate::immediate(conn)?;
    let current: i64 = tx.query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
        r.get(0)
    })?;
    if current == 31 {
        tx.execute_batch(include_str!("dispatch_v32.sql"))?;
        // The literal, for the same reason as in v22 -> v23.
        tx.execute("UPDATE schema_version SET version = 32", [])?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(conn: &Connection) -> i64 {
        conn.query_row("SELECT version FROM schema_version", [], |r| r.get(0))
            .unwrap()
    }

    /// The v22 -> v23 step writes 23 whatever this build's constant is, so
    /// the v24 step (and any later one) still runs on a v22 file.
    #[test]
    fn a_v22_file_reaches_23_whatever_the_build_constant() {
        const { assert!(SCHEMA_VERSION > 23) };
        let mut conn = Connection::open_in_memory().unwrap();
        crate::configure_connection(&conn).unwrap();
        let tx = crate::immediate(&conn).unwrap();
        for stmt in crate::schema_v16::STATEMENTS {
            tx.execute(stmt, []).unwrap();
        }
        tx.execute("INSERT INTO schema_version(version) VALUES (16)", [])
            .unwrap();
        tx.commit().unwrap();
        upgrade_to(&mut conn, 22).unwrap();
        assert_eq!(at(&conn), 22);
        v22_to_v23(&conn).unwrap();
        assert_eq!(at(&conn), 23);
        upgrade_to(&mut conn, SCHEMA_VERSION).unwrap();
        assert_eq!(at(&conn), SCHEMA_VERSION);
    }
}
