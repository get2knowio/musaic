//! The generated catalog, on invented albums: every state is there, and one
//! seed gives one content.

use std::collections::BTreeSet;

use musaic_db::{Db, open_connection};
use musaic_store_bench::canonical::{digest, to_text};
use musaic_store_bench::fixture::{CHECKS, Facts, NOW_MS, Params, generate, invented_albums};
use musaic_store_bench::stores::sqlite::content;
use rusqlite::Connection;

fn catalog(seed: u64) -> (tempfile::TempDir, Facts, Connection) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("library.db");
    drop(Db::open_or_create(&path).unwrap());
    let mut conn = open_connection(&path).unwrap();
    let albums = invented_albums("/invented", 200);
    let facts = generate(
        &mut conn,
        "/invented",
        &albums,
        &Params::for_albums(200),
        seed,
    )
    .unwrap();
    (tmp, facts, conn)
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn texts(conn: &Connection, sql: &str) -> BTreeSet<String> {
    let mut stmt = conn.prepare(sql).unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn the_check_ids_are_the_registry_s() {
    let registry = musaic_checks::Registry::default();
    let ids: Vec<&str> = registry.iter().map(|c| c.meta().id).collect();
    assert_eq!(ids, CHECKS);
}

#[test]
fn holds_every_state_and_record() {
    let (_tmp, facts, conn) = catalog(1);
    assert_eq!(
        texts(&conn, "SELECT DISTINCT state FROM delegated_work"),
        [
            "applied",
            "awaiting_review",
            "cancelled",
            "claimed",
            "discarded",
            "failed",
            "queued",
            "running"
        ]
        .map(String::from)
        .into()
    );
    assert_eq!(facts.queued.len(), 18);
    for check in CHECKS {
        for (label, sql) in [
            ("open", "resolved_at IS NULL AND ignored_at IS NULL"),
            ("ignored", "ignored_at IS NOT NULL"),
            ("resolved", "resolved_at IS NOT NULL"),
        ] {
            let n = count(
                &conn,
                &format!("SELECT COUNT(*) FROM check_findings WHERE check_id='{check}' AND {sql}"),
            );
            assert!(n > 0, "{check} has no {label} finding");
        }
    }
    assert!(
        count(
            &conn,
            "SELECT COUNT(*) FROM check_findings WHERE album_id IS NULL"
        ) > 0
    );
    assert_eq!(
        texts(&conn, "SELECT DISTINCT status FROM check_runs"),
        ["completed", "failed"].map(String::from).into()
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM albums WHERE missing_since IS NOT NULL"
        ),
        2
    );
    let cutoff = NOW_MS - 7 * 24 * 60 * 60 * 1000;
    let events = count(&conn, "SELECT COUNT(*) FROM delegation_events");
    assert_eq!(events, 400);
    let old = count(
        &conn,
        &format!("SELECT COUNT(*) FROM delegation_events WHERE committed_at < {cutoff}"),
    );
    assert!((190..=210).contains(&old), "{old} old event rows");
    for table in [
        "work_batches",
        "work_attempts",
        "work_results",
        "work_replays",
        "delegation_audit",
        "delegation_outbox",
        "track_fingerprints",
        "track_tags",
        "agent_approvals",
    ] {
        assert!(
            count(&conn, &format!("SELECT COUNT(*) FROM {table}")) > 0,
            "{table}"
        );
    }
}

#[test]
fn one_seed_gives_one_content() {
    let digests: Vec<String> = [7, 7, 8]
        .into_iter()
        .map(|seed| {
            let (tmp, ..) = catalog(seed);
            let content = content(&tmp.path().join("library.db")).unwrap();
            digest([to_text(&content).as_str()])
        })
        .collect();
    assert_eq!(digests[0], digests[1]);
    assert_ne!(digests[0], digests[2]);
}
