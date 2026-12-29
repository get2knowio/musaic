//! What a check last ran against (`check_inputs`, schema v19), and the
//! staleness rule the background check sweep plans from.
//!
//! **The digest.** Every Present album gets a *base digest* of everything
//! about it a check can read from the database: its whole `albums` row
//! (every column, so a column added later is covered without a change
//! here; the v20 disc columns only once they hold a value,
//! `SKIPPED_WHEN_NULL`), its fingerprint rows (implementation, time computed, AcoustID
//! recording and score; read from `idx_track_fingerprints_inputs`, not the
//! fingerprint text), its blocked MusicBrainz release groups and its
//! research as no-cover-art reads it (ended cover requests and old job
//! history records). Files are
//! represented by what the scan stores about them (the row's track lists,
//! cover columns and directory mtime), so a change on disk counts once a
//! scan has seen it: scans observe. A check's digest for an album is the
//! base digest with the check's id, [`INPUTS_VERSION`] and the check's
//! [`Check::input_extras`] (the filename templates) folded in; a [`Granularity::Library`] check has one digest over every
//! Present album's base digest.
//!
//! The digest is computed *before* a run and recorded only when the run
//! completes ([`crate::runner::run_check`]), so a change made while the run
//! was reading leaves the album stale, and a run that changes its own inputs
//! (a resolver storing an anchor) is followed by one more run, after which
//! the inputs are stable.
//!
//! **Stale** means: no row, a row with another digest, or a row older than
//! the check's [`Check::refresh_after`].

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::time::SystemTime;

use musaic_db::check_inputs::LIBRARY_ROW;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, Row};
use sha2::{Digest, Sha256};

use crate::base::{Check, CheckCtx, CheckEnv, CheckError, CheckScope, Granularity, ScopeKind};

/// Folded into every digest: bump it when what a digest covers changes, so
/// every check is rerun once.
pub const INPUTS_VERSION: &str = "check-inputs/3";

/// A digest as it is stored: lower-case hex.
type Hex = [u8; 64];

fn hex(hash: Sha256) -> Hex {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = [0; 64];
    for (pair, byte) in out.as_chunks_mut().0.iter_mut().zip(hash.finalize()) {
        *pair = [byte >> 4, byte & 15].map(|digit| DIGITS[usize::from(digit)]);
    }
    out
}

fn text(hex: &Hex) -> String {
    hex.iter().map(|&b| char::from(b)).collect()
}

/// Typed, length-prefixed fields for a SHA-256 (two different field sequences
/// never give the same bytes). They are gathered here and hashed together:
/// one pass hashes hundreds of thousands of them, each a few bytes.
#[derive(Default)]
struct Fields(Vec<u8>);

impl Fields {
    fn bytes(&mut self, tag: u8, b: &[u8]) {
        self.0.push(tag);
        self.0.extend_from_slice(&(b.len() as u64).to_le_bytes());
        self.0.extend_from_slice(b);
    }

    fn str(&mut self, s: &str) {
        self.bytes(b's', s.as_bytes());
    }

    fn value(&mut self, v: ValueRef<'_>) {
        match v {
            ValueRef::Null => self.0.push(b'n'),
            ValueRef::Integer(i) => self.bytes(b'i', &i.to_le_bytes()),
            ValueRef::Real(f) => self.bytes(b'r', &f.to_bits().to_le_bytes()),
            ValueRef::Text(t) => self.bytes(b't', t),
            ValueRef::Blob(b) => self.bytes(b'b', b),
        }
    }

    /// Hash what was gathered and start over, keeping the memory.
    fn hash_into(&mut self, hash: &mut Sha256) {
        hash.update(&self.0);
        self.0.clear();
    }
}

/// Columns added after rows already had recorded inputs, hashed only once
/// they hold a value: a NULL there digests as if the column did not exist,
/// so the upgrade that adds them leaves every album's digest as it was
/// (otherwise every check, the network ones included, would rerun over the
/// whole library once). Filling one in changes that album's digest.
const SKIPPED_WHEN_NULL: [&str; 2] = ["track_discs_json", "tag_disc_total"];

/// The columns of a statement, from one of them on.
struct Columns {
    from: usize,
    /// Each one's name as a field, and whether a NULL in it is skipped.
    names: Vec<(Fields, bool)>,
}

impl Columns {
    fn new(stmt: &rusqlite::Statement<'_>, from: usize) -> Columns {
        let names = stmt.column_names().skip(from).map(|name| {
            let mut field = Fields::default();
            field.str(name);
            (field, SKIPPED_WHEN_NULL.contains(&name))
        });
        Columns {
            from,
            names: names.collect(),
        }
    }

    /// Add every column of `row`.
    fn add(&self, row: &Row<'_>, to: &mut Fields) {
        for (i, (name, skipped_when_null)) in self.names.iter().enumerate() {
            let value = row.get_ref(self.from + i).unwrap_or(ValueRef::Null);
            if *skipped_when_null && matches!(value, ValueRef::Null) {
                continue;
            }
            to.0.extend_from_slice(&name.0);
            to.value(value);
        }
    }
}

fn text_at<'r>(row: &'r Row<'_>, column: usize) -> rusqlite::Result<&'r str> {
    Ok(row.get_ref(column)?.as_str()?)
}

fn find<T>(sorted: &[(String, T)], id: &str) -> Option<usize> {
    sorted.binary_search_by(|(a, _)| a.as_str().cmp(id)).ok()
}

/// Fold the rows of `sql` (first column the album id, by which they are
/// ordered, the rest its data) into the hashes of the albums they belong to,
/// each row under `section`.
fn fold_child_rows(
    conn: &Connection,
    sql: &str,
    section: &str,
    albums: &mut [(String, Sha256)],
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(sql)?;
    let columns = Columns::new(&stmt, 1);
    let mut fields = Fields::default();
    // The album the last row was of, and where it is in `albums`.
    let mut id = String::new();
    let mut at = find(albums, &id);
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let of = text_at(row, 0)?;
        if of != id {
            if let Some(at) = at {
                fields.hash_into(&mut albums[at].1);
            }
            id.clear();
            id.push_str(of);
            at = find(albums, &id);
        }
        if at.is_some() {
            fields.str(section);
            columns.add(row, &mut fields);
        }
    }
    if let Some(at) = at {
        fields.hash_into(&mut albums[at].1);
    }
    Ok(())
}

/// The base digest of every Present album of `library_path` (NULL or ""
/// `missing_since`, as the runner's scope), by album id; `only` limits it
/// to those ids.
pub fn album_digests(
    conn: &Connection,
    library_path: &str,
    only: Option<&[String]>,
) -> rusqlite::Result<BTreeMap<String, String>> {
    let bases = bases(conn, library_path, only)?;
    Ok(bases.into_iter().map(|(id, b)| (id, text(&b))).collect())
}

/// [`album_digests`], ordered by album id.
fn bases(
    conn: &Connection,
    library_path: &str,
    only: Option<&[String]>,
) -> rusqlite::Result<Vec<(String, Hex)>> {
    let only_json = only.map(|ids| serde_json::Value::from(ids.to_vec()).to_string());
    let mut hashers: Vec<(String, Sha256)> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT * FROM albums WHERE library_path = ?1 \
               AND (missing_since IS NULL OR missing_since = '') \
               AND (?2 IS NULL OR id IN (SELECT value FROM json_each(?2)))",
        )?;
        let id_col = stmt.column_index("id")?;
        let columns = Columns::new(&stmt, 0);
        let mut fields = Fields::default();
        let mut rows = stmt.query(rusqlite::params![library_path, only_json])?;
        while let Some(row) = rows.next()? {
            fields.str("album");
            columns.add(row, &mut fields);
            let mut hash = Sha256::new();
            fields.hash_into(&mut hash);
            hashers.push((row.get(id_col)?, hash));
        }
    }
    if hashers.is_empty() {
        return Ok(Vec::new());
    }
    // As SQLite orders the ids: by their bytes.
    hashers.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    // Children in a fixed order, each table read once (its rows for albums
    // outside the list are skipped).
    fold_child_rows(
        conn,
        "SELECT album_id, filename, fingerprint_impl, last_computed_at, \
                acoustid_recording_mbid, acoustid_score \
         FROM track_fingerprints ORDER BY album_id, filename",
        "fingerprint",
        &mut hashers,
    )?;
    fold_child_rows(
        conn,
        "SELECT album_id, release_group_mbid FROM album_blocked_mb_release_groups \
         ORDER BY album_id, release_group_mbid",
        "blocked",
        &mut hashers,
    )?;
    // Research (schema v24): exactly the requests a check can read, which are
    // those of no-cover-art's rule (keep the two in step): an ended request
    // for a cover, by its state, result and creation time. A request that is
    // asked, claimed or worked on, or is about something else, changes no
    // check's answer; folding it in would run every check of the album, and
    // every check of the whole library, again at each step of an assistant.
    // Not `revision` or `updated_at`, which each lease renewal bumps. An old
    // job's history record is never updated but for its album id, so its id,
    // type, status and acted-on time cover it.
    fold_child_rows(
        conn,
        "SELECT album_id, id, kind, state, result_id, legacy_job_id, created_at \
         FROM delegated_work \
         WHERE kind = 'cover.research' AND legacy_job_id IS NULL \
           AND state IN ('failed', 'applied', 'discarded') \
         ORDER BY album_id, id",
        "request",
        &mut hashers,
    )?;
    fold_child_rows(
        conn,
        "SELECT album_id, id, job_type, status, acted_on_at \
         FROM research_history ORDER BY album_id, id",
        "history",
        &mut hashers,
    )?;
    Ok(hashers.into_iter().map(|(id, h)| (id, hex(h))).collect())
}

/// A check's part of its digests: a hash of what is the same for every album,
/// which each album's digest goes on from.
struct CheckHash(Sha256);

impl CheckHash {
    fn new(check_id: &str, extras: &str) -> Self {
        let mut fields = Fields::default();
        fields.str(INPUTS_VERSION);
        fields.str(check_id);
        fields.str(extras);
        let mut hash = Sha256::new();
        fields.hash_into(&mut hash);
        CheckHash(hash)
    }

    /// The digest of a [`Granularity::Album`] check for the album with this
    /// base digest. `room` is empty, and left so.
    fn album(&self, base: &[u8], room: &mut Fields) -> Hex {
        room.bytes(b's', base);
        let mut hash = self.0.clone();
        room.hash_into(&mut hash);
        hex(hash)
    }

    /// The digest of a [`Granularity::Library`] check over every Present
    /// album, by id.
    fn library<'a>(self, bases: impl Iterator<Item = (&'a str, &'a [u8])>) -> Hex {
        let mut hash = self.0;
        let mut fields = Fields::default();
        fields.str("library");
        for (id, base) in bases {
            fields.str(id);
            fields.bytes(b's', base);
            fields.hash_into(&mut hash);
        }
        fields.hash_into(&mut hash);
        hex(hash)
    }
}

fn each(bases: &[(String, Hex)]) -> impl Iterator<Item = (&str, &[u8])> {
    bases.iter().map(|(id, b)| (id.as_str(), b.as_slice()))
}

/// A [`Granularity::Album`] check's digest for one album.
pub fn album_check_digest(check_id: &str, extras: &str, base: &str) -> String {
    text(&CheckHash::new(check_id, extras).album(base.as_bytes(), &mut Fields::default()))
}

/// A [`Granularity::Library`] check's digest over every Present album.
pub fn library_check_digest(
    check_id: &str,
    extras: &str,
    bases: &BTreeMap<String, String>,
) -> String {
    let bases = bases.iter().map(|(id, b)| (id.as_str(), b.as_bytes()));
    text(&CheckHash::new(check_id, extras).library(bases))
}

/// The `(album_id, digest)` rows a completed run of `check` over `scope`
/// records, computed before the run: an album-scoped or library-wide run of
/// a [`Granularity::Album`] check records each album in scope; a
/// [`Granularity::Library`] check records its one library row when the run
/// covered the whole library (scope `all`, or a check that always sees the
/// whole library). `None`: the run records nothing (an incremental run, or
/// an album-scoped run of a library check).
pub fn run_digests(
    ctx: &CheckCtx<'_>,
    check: &dyn Check,
    scope: &CheckScope,
) -> Result<Option<Vec<(String, String)>>, CheckError> {
    let id = check.meta().id;
    match check.granularity() {
        Granularity::Album => {
            if !scope.can_resolve() {
                return Ok(None);
            }
            if scope.albums.is_empty() {
                return Ok(Some(Vec::new()));
            }
            let ids: Vec<String> = scope.albums.iter().map(|a| a.id.clone()).collect();
            let only = (scope.kind != ScopeKind::All).then_some(&ids[..]);
            let bases = bases(ctx.conn, &scope.library_path, only)?;
            let hash = CheckHash::new(id, &check.input_extras(ctx)?);
            let mut room = Fields::default();
            Ok(Some(
                ids.into_iter()
                    .filter_map(|a| {
                        let (_, base) = &bases[find(&bases, &a)?];
                        Some((a, text(&hash.album(base, &mut room))))
                    })
                    .collect(),
            ))
        }
        Granularity::Library => {
            if scope.kind != ScopeKind::All && !check.sees_whole_library() {
                return Ok(None);
            }
            let bases = bases(ctx.conn, &scope.library_path, None)?;
            let hash = CheckHash::new(id, &check.input_extras(ctx)?);
            Ok(Some(vec![(
                LIBRARY_ROW.to_string(),
                text(&hash.library(each(&bases))),
            )]))
        }
    }
}

/// One check's stale work in a library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleWork {
    pub check_id: &'static str,
    pub granularity: Granularity,
    pub uses_network: bool,
    /// The albums to rerun ([`Granularity::Album`]); empty for a library
    /// check (which reruns library-wide).
    pub albums: Vec<String>,
    /// The stale ones with a recorded row whose digest is another
    /// ([`LIBRARY_ROW`] for a library check): not those never looked at, nor
    /// those only past the refresh window.
    pub outdated: Vec<String>,
}

impl StaleWork {
    /// Units of work, for progress: one per album, one for a library run.
    pub fn units(&self) -> usize {
        match self.granularity {
            Granularity::Album => self.albums.len(),
            Granularity::Library => 1,
        }
    }
}

/// What a check's recorded row says of the digest it would record now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Fresh,
    /// The same digest, past the check's refresh window.
    Aged,
    /// Another digest.
    Outdated,
}

/// The oldest `checked_at` that still counts for `check` at `now`.
fn cutoff(check: &dyn Check, now: SystemTime) -> Option<String> {
    check
        .refresh_after()
        .and_then(|d| now.checked_sub(d))
        .map(musaic_db::backup::iso_seconds)
}

/// `row` holds the digest and when it was recorded from column `from` on.
fn judge(
    row: &Row<'_>,
    from: usize,
    want: &Hex,
    cutoff: Option<&str>,
) -> rusqlite::Result<Verdict> {
    if text_at(row, from)?.as_bytes() != want {
        return Ok(Verdict::Outdated);
    }
    let at = text_at(row, from + 1)?;
    Ok(match cutoff {
        Some(oldest) if at < oldest => Verdict::Aged,
        _ => Verdict::Fresh,
    })
}

/// The recorded row of one check and album ([`LIBRARY_ROW`] for the library
/// row); `None` without one.
fn row_verdict(
    conn: &Connection,
    check_id: &str,
    library_path: &str,
    album_id: &str,
    want: &Hex,
    cutoff: Option<&str>,
) -> rusqlite::Result<Option<Verdict>> {
    conn.prepare_cached(
        "SELECT digest, checked_at FROM check_inputs \
         WHERE check_id = ?1 AND library_path = ?2 AND album_id = ?3",
    )?
    .query_row([check_id, library_path, album_id], |r| {
        judge(r, 0, want, cutoff)
    })
    .optional()
}

/// Every registered check's stale work in `library_path` at `now`, in
/// registry order (checks with nothing stale left out). Empty when the
/// library has never been scanned. Missing albums are never stale: they
/// are not checked (their findings and rows stay as they are).
pub fn plan_stale(
    conn: &Connection,
    env: &CheckEnv,
    library_path: &str,
    now: SystemTime,
) -> Result<Vec<StaleWork>, CheckError> {
    // One state of the database for all that is read: a run that ends
    // meanwhile would otherwise look like a row that no longer matches.
    let _snapshot = match conn.is_autocommit() {
        true => Some(conn.unchecked_transaction()?),
        false => None,
    };
    let known: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM libraries WHERE path = ?1",
            [library_path],
            |r| r.get(0),
        )
        .optional()?;
    if known.is_none() {
        return Ok(Vec::new());
    }
    let bases = bases(conn, library_path, None)?;
    let mut recorded = conn.prepare(
        "SELECT album_id, digest, checked_at FROM check_inputs \
         WHERE check_id = ?1 AND library_path = ?2 ORDER BY album_id",
    )?;
    let ctx = CheckCtx::new(conn, env);
    let mut room = Fields::default();
    let mut out = Vec::new();
    for check in env.registry.iter() {
        let id = check.meta().id;
        let hash = CheckHash::new(id, &check.input_extras(&ctx)?);
        let cutoff = cutoff(check.as_ref(), now);
        let cutoff = cutoff.as_deref();
        let granularity = check.granularity();
        let mut albums = Vec::new();
        let mut outdated = Vec::new();
        match granularity {
            Granularity::Album => {
                // Both lists are ordered by album id: one walk over the two.
                let mut rows = recorded.query([id, library_path])?;
                let mut row = rows.next()?;
                for (album, base) in &bases {
                    let mut found = None;
                    while let Some(r) = row {
                        match text_at(r, 0)?.cmp(album) {
                            // Of an album that is not Present, or gone.
                            Ordering::Less => row = rows.next()?,
                            Ordering::Equal => {
                                let want = hash.album(base, &mut room);
                                found = Some(judge(r, 1, &want, cutoff)?);
                                break;
                            }
                            Ordering::Greater => break,
                        }
                    }
                    if found == Some(Verdict::Fresh) {
                        continue;
                    }
                    if found == Some(Verdict::Outdated) {
                        outdated.push(album.clone());
                    }
                    albums.push(album.clone());
                }
                if albums.is_empty() {
                    continue;
                }
            }
            Granularity::Library => {
                let want = hash.library(each(&bases));
                match row_verdict(conn, id, library_path, LIBRARY_ROW, &want, cutoff)? {
                    Some(Verdict::Fresh) => continue,
                    Some(Verdict::Outdated) => outdated.push(LIBRARY_ROW.to_string()),
                    Some(Verdict::Aged) | None => {}
                }
            }
        }
        out.push(StaleWork {
            check_id: id,
            granularity,
            uses_network: check.uses_network(),
            albums,
            outdated,
        });
    }
    Ok(out)
}

/// Right before a planned batch runs: which of `albums` (a
/// [`Granularity::Album`] check's batch) are still stale, or (`albums`
/// `None`, a library check) whether the library row is: `Some` with the
/// work left, `None` when nothing is. Another run (a post-scan rerun) may
/// have refreshed them while the sweep waited; an album no longer Present
/// is dropped.
pub fn still_stale(
    conn: &Connection,
    env: &CheckEnv,
    library_path: &str,
    check_id: &str,
    albums: Option<&[String]>,
    now: SystemTime,
) -> Result<Option<Vec<String>>, CheckError> {
    let Some(check) = env.registry.get(check_id) else {
        return Ok(None);
    };
    let hash = CheckHash::new(check_id, &check.input_extras(&CheckCtx::new(conn, env))?);
    let cutoff = cutoff(check.as_ref(), now);
    let fresh = |album: &str, want: &Hex| -> rusqlite::Result<bool> {
        let row = row_verdict(conn, check_id, library_path, album, want, cutoff.as_deref())?;
        Ok(row == Some(Verdict::Fresh))
    };
    match albums {
        Some(ids) => {
            let bases = bases(conn, library_path, Some(ids))?;
            let mut room = Fields::default();
            let mut left = Vec::new();
            for id in ids {
                let Some(at) = find(&bases, id) else { continue };
                if !fresh(id, &hash.album(&bases[at].1, &mut room))? {
                    left.push(id.clone());
                }
            }
            Ok((!left.is_empty()).then_some(left))
        }
        None => {
            let bases = bases(conn, library_path, None)?;
            let fresh = fresh(LIBRARY_ROW, &hash.library(each(&bases)))?;
            Ok((!fresh).then(Vec::new))
        }
    }
}
