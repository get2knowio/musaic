//! The one consistent read behind a research preview (spec 015).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use musaic_db::{Db, research_scope, review};
use rusqlite::Connection;
use rusqlite::trace::{TraceEvent, TraceEventCodes};

fn scratch() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    drop(Db::open_or_create(&path).unwrap());
    let conn = musaic_db::open_connection(&path).unwrap();
    conn.execute_batch("INSERT INTO libraries(path) VALUES ('/lib'), ('/other');")
        .unwrap();
    (dir, conn)
}

fn album(conn: &Connection, id: &str, lib: &str) {
    conn.execute(
        "INSERT INTO albums(id, library_path, path, title, track_count, mb_release_group_mbid, \
         mb_anchor_chosen) VALUES (?1, ?2, ?1, ?1, 2, 'rg', 1)",
        [id, lib],
    )
    .unwrap();
}

/// A finding, a block, an attempt and requests of two epochs for `id`.
fn facts(conn: &Connection, id: &str) {
    conn.execute_batch(&format!(
        "INSERT INTO check_findings(check_id, album_id, severity, summary, detail_json, \
             first_seen_at, last_seen_at, ignored_at, resolved_at) VALUES \
           ('a', '{id}', 'warn', 'open', '{{\"x\":1}}', 't', 't', NULL, NULL), \
           ('b', '{id}', 'warn', 'ignored', NULL, 't', 't', 't', NULL), \
           ('c', '{id}', 'warn', 'gone', NULL, 't', 't', NULL, 't');
         INSERT INTO album_blocked_mb_release_groups VALUES ('{id}', 'blocked', 't');
         INSERT INTO local_attempts VALUES ('{id}', 'd', 'matched', NULL, 'none', 0, 1);"
    ))
    .unwrap();
    let epoch: String = conn
        .query_row("SELECT epoch FROM library_epoch", [], |r| r.get(0))
        .unwrap();
    for (n, epoch, state) in [
        (1, epoch.as_str(), "queued"),
        (2, epoch.as_str(), "cancelled"),
        (3, "older", "queued"),
    ] {
        conn.execute(
            "INSERT INTO delegated_work(id, group_id, kind, album_id, library_epoch, \
             base_revision, state, input_json, input_digest, created_at, updated_at, \
             available_at, max_attempts, attempt_digest) \
             VALUES (?1, ?1, 'cover.research', ?2, ?3, 'r', ?4, '{}', 'i', 1, 1, 1, 3, 'd')",
            [
                format!("{id}-{n}"),
                id.to_string(),
                epoch.to_string(),
                state.to_string(),
            ],
        )
        .unwrap();
    }
}

#[test]
fn it_returns_the_library_folders_albums_and_the_current_epochs_requests() {
    let (_dir, conn) = scratch();
    for (id, lib) in [("a", "/lib"), ("b", "/lib"), ("c", "/other")] {
        album(&conn, id, lib);
        facts(&conn, id);
    }
    let tx = review::begin(&conn).unwrap();
    let all = research_scope::read(&tx, "/lib", None).unwrap();
    let ids: Vec<_> = all.albums.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["a", "b"]);
    assert_eq!(all.albums[0].release_group_mbid.as_deref(), Some("rg"));
    assert!(all.albums[0].anchor_chosen);
    assert_eq!(all.inputs.len(), 2);
    assert_eq!(all.inputs[0].blocked, "[\"blocked\"]");
    let found: Vec<_> = all
        .findings
        .iter()
        .map(|f| {
            (
                f.album_id.as_str(),
                f.check_id.as_str(),
                f.ignored,
                f.detail.is_some(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("a", "a", false, true),
            ("a", "b", true, false),
            ("b", "a", false, true),
            ("b", "b", true, false)
        ]
    );
    assert_eq!(all.attempts.len(), 2);
    let requests: Vec<_> = all
        .requests
        .iter()
        .map(|r| {
            (
                r.album_id.as_str(),
                r.state.as_str(),
                r.attempt_digest.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        requests,
        [("a", "queued", Some("d")), ("b", "queued", Some("d"))]
    );

    let one = research_scope::read(&tx, "/lib", Some("[\"b\",\"c\",\"gone\"]")).unwrap();
    assert_eq!(one.albums.len(), 1);
    assert_eq!(one.albums[0].id, "b");
    assert_eq!(
        (one.inputs.len(), one.attempts.len(), one.requests.len()),
        (1, 1, 1)
    );
}

#[test]
fn a_write_after_the_first_read_is_not_seen() {
    let (dir, conn) = scratch();
    album(&conn, "a", "/lib");
    let tx = review::begin(&conn).unwrap();
    let other = musaic_db::open_connection(dir.path().join("library.db")).unwrap();
    album(&other, "b", "/lib");
    facts(&other, "a");
    let scope = research_scope::read(&tx, "/lib", None).unwrap();
    assert_eq!(scope.albums.len(), 1);
    assert!(scope.findings.is_empty() && scope.attempts.is_empty() && scope.requests.is_empty());
}

#[test]
fn the_number_of_statements_does_not_grow_with_the_albums() {
    let statements = |albums: usize| {
        let (_dir, mut conn) = scratch();
        for n in 0..albums {
            album(&conn, &format!("a{n}"), "/lib");
            facts(&conn, &format!("a{n}"));
        }
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        conn.trace_v2(
            TraceEventCodes::SQLITE_TRACE_STMT,
            Some(move |_: TraceEvent<'_>| {
                seen.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .unwrap();
        let tx = review::begin(&conn).unwrap();
        let scope = research_scope::read(&tx, "/lib", None).unwrap();
        assert_eq!(scope.albums.len(), albums);
        count.load(Ordering::SeqCst)
    };
    let one = statements(1);
    assert!(one > 0);
    assert_eq!(statements(40), one);
}
