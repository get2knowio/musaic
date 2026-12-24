//! What the app's own lookups for an album came to (spec 015): against which
//! facts each was made and how it ended. Research on an album is asked about
//! only after a completed one for the album as it is now.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::Result;

/// How a lookup ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Matched,
    NoMatch,
    /// Several releases are plausible.
    Ambiguous,
    /// For a passing reason ([`Attempt::reason`]); not a completed attempt.
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailReason {
    Offline,
    Service,
    AudioIncomplete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub album_id: String,
    /// The digest of the facts the lookup read.
    pub inputs_digest: String,
    pub outcome: Outcome,
    /// Set for [`Outcome::Failed`] and only for it.
    pub reason: Option<FailReason>,
    /// Whether the lookup found a cover; `None` when not known.
    pub cover_found: Option<bool>,
    /// Tracks the lookup could not place; `None` when not known.
    pub unmatched_tracks: Option<i64>,
    /// Unix milliseconds.
    pub at: i64,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Matched => "matched",
            Self::NoMatch => "no_match",
            Self::Ambiguous => "ambiguous",
            Self::Failed => "failed",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "matched" => Self::Matched,
            "no_match" => Self::NoMatch,
            "ambiguous" => Self::Ambiguous,
            _ => Self::Failed,
        }
    }
}

impl FailReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Service => "service",
            Self::AudioIncomplete => "audio_incomplete",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "offline" => Self::Offline,
            "service" => Self::Service,
            _ => Self::AudioIncomplete,
        }
    }
}

const COLUMNS: &str = "album_id, inputs_digest, outcome, reason, cover, unmatched_tracks, at";

fn attempt(row: &Row<'_>) -> rusqlite::Result<Attempt> {
    let outcome: String = row.get(2)?;
    let reason: Option<String> = row.get(3)?;
    let cover: Option<String> = row.get(4)?;
    Ok(Attempt {
        album_id: row.get(0)?,
        inputs_digest: row.get(1)?,
        outcome: Outcome::parse(&outcome),
        reason: reason.as_deref().map(FailReason::parse),
        cover_found: cover.map(|c| c == "found"),
        unmatched_tracks: row.get(5)?,
        at: row.get(6)?,
    })
}

/// Records `attempt`. `false` when the album is not in the cache. A failure
/// does not replace an answer for the same digest. The album keeps three
/// rows: the one for this digest, which is the album as it is, and the two
/// newest others.
pub fn record(conn: &Connection, attempt: &Attempt) -> Result<bool> {
    let tx = crate::immediate(conn)?;
    let known: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM albums WHERE id = ?1)",
        [&attempt.album_id],
        |r| r.get(0),
    )?;
    if !known {
        return Ok(false);
    }
    tx.execute(
        "INSERT INTO local_attempts
             (album_id, inputs_digest, outcome, reason, cover, unmatched_tracks, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(album_id, inputs_digest) DO UPDATE SET
             outcome = excluded.outcome, reason = excluded.reason, cover = excluded.cover,
             unmatched_tracks = excluded.unmatched_tracks, at = excluded.at
         WHERE excluded.outcome <> 'failed' OR local_attempts.outcome = 'failed'",
        params![
            attempt.album_id,
            attempt.inputs_digest,
            attempt.outcome.as_str(),
            attempt.reason.map(FailReason::as_str),
            attempt
                .cover_found
                .map(|found| if found { "found" } else { "none" }),
            attempt.unmatched_tracks,
            attempt.at,
        ],
    )?;
    tx.execute(
        "DELETE FROM local_attempts
         WHERE album_id = ?1 AND inputs_digest <> ?2 AND inputs_digest NOT IN (
             SELECT inputs_digest FROM local_attempts
             WHERE album_id = ?1 AND inputs_digest <> ?2
             ORDER BY at DESC, rowid DESC LIMIT 2)",
        [&attempt.album_id, &attempt.inputs_digest],
    )?;
    tx.commit()?;
    Ok(true)
}

/// The album's last recorded attempt.
pub fn latest(conn: &Connection, album_id: &str) -> Result<Option<Attempt>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM local_attempts WHERE album_id = ?1
                 ORDER BY at DESC, rowid DESC LIMIT 1"
            ),
            [album_id],
            attempt,
        )
        .optional()?)
}

/// The album's attempt against `digest`, however it ended.
pub fn for_digest(conn: &Connection, album_id: &str, digest: &str) -> Result<Option<Attempt>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM local_attempts
                 WHERE album_id = ?1 AND inputs_digest = ?2"
            ),
            [album_id, digest],
            attempt,
        )
        .optional()?)
}

/// The completed attempt against `digest`.
pub fn completed(conn: &Connection, album_id: &str, digest: &str) -> Result<Option<Attempt>> {
    Ok(for_digest(conn, album_id, digest)?.filter(|a| a.outcome != Outcome::Failed))
}

/// Every attempt of the albums named in `ids_json` (a JSON array), or of all
/// albums, by album and then oldest first.
pub fn of_albums(conn: &Connection, ids_json: Option<&str>) -> Result<Vec<Attempt>> {
    let only = match ids_json {
        Some(_) => "WHERE album_id IN (SELECT value FROM json_each(?1))",
        None => "WHERE ?1 IS NULL",
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM local_attempts {only} ORDER BY album_id, at, rowid"
    ))?;
    let rows = stmt.query_map([ids_json], attempt)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// What a lookup of one album reads from the database: what its attempt is
/// recorded against. Nothing a lookup or a scan's bookkeeping writes is in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Inputs {
    pub album_id: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub dir_artist: Option<String>,
    pub dir_album: Option<String>,
    pub track_count: i64,
    pub total_seconds: f64,
    pub track_numbers: Option<String>,
    pub track_discs: Option<String>,
    pub disc_number: Option<i64>,
    pub disc_total: Option<i64>,
    /// The rejected release groups, a sorted JSON array.
    pub blocked: String,
}

/// The inputs of the albums named in `ids_json`, or of all albums, in one
/// statement.
pub fn inputs(conn: &Connection, ids_json: Option<&str>) -> Result<Vec<Inputs>> {
    let only = match ids_json {
        Some(_) => "WHERE a.id IN (SELECT value FROM json_each(?1))",
        None => "WHERE ?1 IS NULL",
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT a.id, a.title, a.artist, a.album_artist, a.dir_artist, a.dir_album,
             a.track_count, a.total_seconds, a.track_numbers_json, a.track_discs_json,
             a.disc_number, a.disc_total,
             (SELECT json_group_array(release_group_mbid) FROM (
                 SELECT release_group_mbid FROM album_blocked_mb_release_groups b
                 WHERE b.album_id = a.id ORDER BY release_group_mbid))
         FROM albums a {only} ORDER BY a.id"
    ))?;
    let rows = stmt.query_map([ids_json], |r| {
        Ok(Inputs {
            album_id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            album_artist: r.get(3)?,
            dir_artist: r.get(4)?,
            dir_album: r.get(5)?,
            track_count: r.get(6)?,
            total_seconds: r.get(7)?,
            track_numbers: r.get(8)?,
            track_discs: r.get(9)?,
            disc_number: r.get(10)?,
            disc_total: r.get(11)?,
            blocked: r.get(12)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
