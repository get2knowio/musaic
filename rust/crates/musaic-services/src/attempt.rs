//! The digest of what a lookup of an album reads (spec 015): an attempt
//! counts for the album only while its digest is the album's. Computed from
//! the database alone, so a change on disk counts once a scan has seen it, and
//! nothing a lookup itself writes (the match, its stamps) dates it.

use std::collections::HashMap;

use musaic_db::local_attempts::{self, Inputs};
use rusqlite::Connection;
use sha2::{Digest, Sha256};

/// The digest of one album's inputs.
pub fn digest_of(i: &Inputs) -> String {
    let facts = serde_json::json!([
        i.title,
        i.artist,
        i.album_artist,
        i.dir_artist,
        i.dir_album,
        i.track_count,
        i.total_seconds,
        i.track_numbers,
        i.track_discs,
        i.disc_number,
        i.disc_total,
        i.blocked,
    ]);
    Sha256::digest(facts.to_string().as_bytes())
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The digest of the album as it is now; `None` when there is no such album.
pub fn attempt_digest(conn: &Connection, album_id: &str) -> musaic_db::Result<Option<String>> {
    let ids = serde_json::json!([album_id]).to_string();
    Ok(local_attempts::inputs(conn, Some(&ids))?
        .first()
        .map(digest_of))
}

/// What a question is asked from: the attempt's inputs and the stored match
/// (release group, release, and whether the collector chose it). No time.
pub fn question_of(
    attempt_digest: &str,
    release_group: Option<&str>,
    release: Option<&str>,
    chosen: bool,
) -> String {
    let facts = serde_json::json!([
        attempt_digest,
        release_group.unwrap_or(""),
        release.unwrap_or(""),
        chosen,
    ]);
    Sha256::digest(facts.to_string().as_bytes())
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// [`question_of`] for the album as it is now; `None` when there is no such
/// album.
pub fn question_digest(conn: &Connection, album_id: &str) -> musaic_db::Result<Option<String>> {
    let Some(attempt) = attempt_digest(conn, album_id)? else {
        return Ok(None);
    };
    let (group, release, chosen): (Option<String>, Option<String>, Option<i64>) = conn.query_row(
        "SELECT mb_release_group_mbid, mb_release_mbid, mb_anchor_chosen FROM albums WHERE id = ?1",
        [album_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok(Some(question_of(
        &attempt,
        group.as_deref(),
        release.as_deref(),
        chosen.unwrap_or(0) != 0,
    )))
}

/// The digests of the albums named in `ids_json` (a JSON array), or of all.
pub fn attempt_digests(
    conn: &Connection,
    ids_json: Option<&str>,
) -> musaic_db::Result<HashMap<String, String>> {
    Ok(local_attempts::inputs(conn, ids_json)?
        .iter()
        .map(|i| (i.album_id.clone(), digest_of(i)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_album_and_all_of_them_give_the_same_digest() {
        let dir = tempfile::tempdir().unwrap();
        let db = musaic_db::Db::open_or_create(dir.path().join("library.db"))
            .unwrap()
            .0;
        let c = db.connection();
        c.execute_batch(
            "INSERT INTO libraries(path) VALUES ('/m');
             INSERT INTO albums(id, library_path, path, title, total_seconds)
             VALUES ('a', '/m', '/m/a', 'A', 1.5), ('b', '/m', '/m/b', 'B', 1.5);
             INSERT INTO album_blocked_mb_release_groups VALUES ('a', 'z', 't'), ('a', 'y', 't');",
        )
        .unwrap();
        let all = attempt_digests(c, None).unwrap();
        assert_eq!(all.len(), 2);
        for id in ["a", "b"] {
            assert_eq!(attempt_digest(c, id).unwrap().as_ref(), all.get(id), "{id}");
        }
        assert_ne!(all["a"], all["b"]);
        assert_eq!(attempt_digest(c, "gone").unwrap(), None);
    }
}
