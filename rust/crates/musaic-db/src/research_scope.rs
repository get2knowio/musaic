//! The reads of one research preview (spec 015): every album in question with
//! its match, the facts a lookup reads, its open and ignored findings, its
//! recorded attempts and its requests, from one read transaction and in a
//! fixed number of statements whatever the album count.

use rusqlite::{Connection, Transaction, params};

use crate::local_attempts::{self, Attempt, Inputs};
use crate::{Result, delegated_work};

/// An album of the configured library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopeAlbum {
    pub id: String,
    /// For the hold list; never sent anywhere.
    pub path: Option<String>,
    pub dir_name: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub dir_artist: Option<String>,
    pub album_artist_sort: Option<String>,
    pub artist_sort: Option<String>,
    pub is_compilation: bool,
    pub missing: bool,
    pub track_count: i64,
    /// The files' disc numbers, as stored (a JSON array).
    pub track_discs: Option<String>,
    pub release_group_mbid: Option<String>,
    pub release_mbid: Option<String>,
    /// The collector approved the match.
    pub anchor_chosen: bool,
    /// The album's question digest before a rule confirmed its release
    /// (spec 020).
    pub prior_question_digest: Option<String>,
}

/// An unresolved finding, ignored ones included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeFinding {
    pub album_id: String,
    pub check_id: String,
    pub ignored: bool,
    pub detail: Option<String>,
}

/// A research request of the current library epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeRequest {
    pub album_id: String,
    pub kind: String,
    pub state: String,
    /// The album's attempt digest when it was made.
    pub attempt_digest: Option<String>,
    /// The digest of its facts and stored match when it was made.
    pub question_digest: Option<String>,
}

#[derive(Debug, Default)]
pub struct Scope {
    pub albums: Vec<ScopeAlbum>,
    pub inputs: Vec<Inputs>,
    pub findings: Vec<ScopeFinding>,
    pub attempts: Vec<Attempt>,
    pub requests: Vec<ScopeRequest>,
}

/// The albums of `library_path` named in `ids_json` (a JSON array), or all of
/// them, read inside `tx` ([`crate::review::begin`]).
pub fn read(tx: &Transaction<'_>, library_path: &str, ids_json: Option<&str>) -> Result<Scope> {
    let epoch = delegated_work::epoch(tx)?;
    let albums = albums(tx, library_path, ids_json)?;
    let ids: Vec<&str> = albums.iter().map(|a| a.id.as_str()).collect();
    let ids = serde_json::to_string(&ids).expect("strings serialize");
    Ok(Scope {
        inputs: local_attempts::inputs(tx, Some(&ids))?,
        findings: findings(tx, &ids)?,
        attempts: local_attempts::of_albums(tx, Some(&ids))?,
        requests: requests(tx, &epoch, &ids)?,
        albums,
    })
}

fn albums(
    conn: &Connection,
    library_path: &str,
    ids_json: Option<&str>,
) -> Result<Vec<ScopeAlbum>> {
    let mut stmt = conn.prepare(
        "SELECT id, path, dir_name, title, artist, album_artist, dir_artist, album_artist_sort, \
             artist_sort, is_compilation, missing_since IS NOT NULL, track_count, \
             track_discs_json, mb_release_group_mbid, mb_release_mbid, mb_anchor_chosen, \
             (SELECT prior_question_digest FROM release_confirmations \
              WHERE album_id = albums.id) \
         FROM albums WHERE library_path = ?1 \
           AND (?2 IS NULL OR id IN (SELECT value FROM json_each(?2))) \
         ORDER BY id",
    )?;
    let rows = stmt.query_map(params![library_path, ids_json], |r| {
        Ok(ScopeAlbum {
            id: r.get(0)?,
            path: r.get(1)?,
            dir_name: r.get(2)?,
            title: r.get(3)?,
            artist: r.get(4)?,
            album_artist: r.get(5)?,
            dir_artist: r.get(6)?,
            album_artist_sort: r.get(7)?,
            artist_sort: r.get(8)?,
            is_compilation: r.get::<_, Option<i64>>(9)?.unwrap_or(0) != 0,
            missing: r.get(10)?,
            track_count: r.get::<_, Option<i64>>(11)?.unwrap_or(0),
            track_discs: r.get(12)?,
            release_group_mbid: r.get(13)?,
            release_mbid: r.get(14)?,
            anchor_chosen: r.get::<_, Option<i64>>(15)?.unwrap_or(0) != 0,
            prior_question_digest: r.get(16)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn findings(conn: &Connection, ids_json: &str) -> Result<Vec<ScopeFinding>> {
    let mut stmt = conn.prepare(
        "SELECT album_id, check_id, ignored_at IS NOT NULL, detail_json FROM check_findings \
         WHERE resolved_at IS NULL AND album_id IN (SELECT value FROM json_each(?1)) \
         ORDER BY album_id, check_id, id",
    )?;
    let rows = stmt.query_map([ids_json], |r| {
        Ok(ScopeFinding {
            album_id: r.get(0)?,
            check_id: r.get(1)?,
            ignored: r.get(2)?,
            detail: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn requests(conn: &Connection, epoch: &str, ids_json: &str) -> Result<Vec<ScopeRequest>> {
    let mut stmt = conn.prepare(
        "SELECT album_id, kind, state, attempt_digest, question_digest FROM delegated_work \
         WHERE library_epoch = ?1 AND state NOT IN ('failed', 'cancelled') \
           AND album_id IN (SELECT value FROM json_each(?2)) \
         ORDER BY album_id, created_at, id",
    )?;
    let rows = stmt.query_map([epoch, ids_json], |r| {
        Ok(ScopeRequest {
            album_id: r.get(0)?,
            kind: r.get(1)?,
            state: r.get(2)?,
            attempt_digest: r.get(3)?,
            question_digest: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
