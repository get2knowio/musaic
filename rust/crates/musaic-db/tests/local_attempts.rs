//! `local_attempts` (spec 015): one row per album and digest, at most three per
//! album, and a failure never replaces an answer.

use musaic_db::Db;
use musaic_db::local_attempts::{self, Attempt, FailReason, Outcome};
use rusqlite::Connection;

fn db() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open_or_create(dir.path().join("library.db")).unwrap().0;
    db.connection()
        .execute_batch(
            "INSERT INTO libraries(path) VALUES ('/music');
             INSERT INTO albums(id, library_path, path) VALUES ('a', '/music', '/music/a');
             INSERT INTO albums(id, library_path, path) VALUES ('b', '/music', '/music/b');",
        )
        .unwrap();
    (dir, db)
}

fn attempt(album: &str, digest: &str, outcome: Outcome, at: i64) -> Attempt {
    Attempt {
        album_id: album.into(),
        inputs_digest: digest.into(),
        outcome,
        reason: (outcome == Outcome::Failed).then_some(FailReason::Offline),
        cover_found: None,
        unmatched_tracks: None,
        at,
    }
}

fn digests(c: &Connection, album: &str) -> Vec<String> {
    local_attempts::of_albums(c, Some(&format!("[\"{album}\"]")))
        .unwrap()
        .into_iter()
        .map(|a| a.inputs_digest)
        .collect()
}

#[test]
fn an_attempt_is_read_back_and_an_unknown_album_records_nothing() {
    let (_t, db) = db();
    let c = db.connection();
    let mut first = attempt("a", "d1", Outcome::Matched, 1);
    first.cover_found = Some(true);
    first.unmatched_tracks = Some(2);
    assert!(local_attempts::record(c, &first).unwrap());
    assert_eq!(local_attempts::latest(c, "a").unwrap(), Some(first.clone()));
    assert_eq!(
        local_attempts::completed(c, "a", "d1").unwrap(),
        Some(first)
    );
    assert_eq!(local_attempts::completed(c, "a", "d2").unwrap(), None);
    assert_eq!(local_attempts::latest(c, "b").unwrap(), None);
    assert!(!local_attempts::record(c, &attempt("gone", "d1", Outcome::Matched, 2)).unwrap());
    local_attempts::record(c, &attempt("b", "d9", Outcome::NoMatch, 3)).unwrap();
    assert_eq!(local_attempts::of_albums(c, None).unwrap().len(), 2);
}

#[test]
fn a_failure_never_replaces_an_answer_for_the_same_digest() {
    let (_t, db) = db();
    let c = db.connection();
    local_attempts::record(c, &attempt("a", "d1", Outcome::Failed, 1)).unwrap();
    assert_eq!(local_attempts::completed(c, "a", "d1").unwrap(), None);
    local_attempts::record(c, &attempt("a", "d1", Outcome::NoMatch, 2)).unwrap();
    local_attempts::record(c, &attempt("a", "d1", Outcome::Failed, 3)).unwrap();
    let kept = local_attempts::for_digest(c, "a", "d1").unwrap().unwrap();
    assert_eq!(
        (kept.outcome, kept.reason, kept.at),
        (Outcome::NoMatch, None, 2)
    );
    // Another answer does replace it.
    local_attempts::record(c, &attempt("a", "d1", Outcome::Matched, 4)).unwrap();
    let kept = local_attempts::for_digest(c, "a", "d1").unwrap().unwrap();
    assert_eq!(kept.outcome, Outcome::Matched);
}

#[test]
fn three_rows_an_album_and_the_one_being_written_is_never_pruned() {
    let (_t, db) = db();
    let c = db.connection();
    for n in 1..=5 {
        local_attempts::record(c, &attempt("a", &format!("d{n}"), Outcome::NoMatch, n)).unwrap();
    }
    local_attempts::record(c, &attempt("b", "d1", Outcome::NoMatch, 1)).unwrap();
    assert_eq!(digests(c, "a"), ["d3", "d4", "d5"]);
    assert_eq!(digests(c, "b"), ["d1"]);
    // The album is as it was at d3 again: a failure now leaves that answer,
    // the oldest row, in place.
    local_attempts::record(c, &attempt("a", "d3", Outcome::Failed, 9)).unwrap();
    assert!(local_attempts::completed(c, "a", "d3").unwrap().is_some());
    // A clock that went back does not prune the row just written.
    local_attempts::record(c, &attempt("a", "d0", Outcome::Matched, 0)).unwrap();
    assert_eq!(digests(c, "a"), ["d0", "d4", "d5"]);
}

#[test]
fn the_table_refuses_unknown_words_and_a_reason_without_a_failure() {
    let (_t, db) = db();
    let c = db.connection();
    let insert = |digest: &str, outcome: &str, reason: Option<&str>| {
        c.execute(
            "INSERT INTO local_attempts(album_id, inputs_digest, outcome, reason, at)
             VALUES ('a', ?1, ?2, ?3, 1)",
            rusqlite::params![digest, outcome, reason],
        )
        .is_ok()
    };
    assert!(insert("ok", "matched", None), "a valid row is accepted");
    assert!(insert("ok2", "failed", Some("service")));
    assert!(!insert("x1", "maybe", None));
    assert!(!insert("x2", "failed", Some("tired")));
    assert!(!insert("x3", "failed", None));
    assert!(!insert("x4", "no_match", Some("offline")));
}
