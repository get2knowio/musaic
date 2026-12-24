//! The candidate's two trials on SQLite, so that the two are compared like
//! with like: a writing process is killed, and the disk fills.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use musaic_db::delegated_work::{self, Claim};
use musaic_db::{Db, open_connection};
use musaic_store_bench::fixture::{
    Facts, NOW_ISO, NOW_MS, Params, SCANNED_AT, generate, invented_albums,
};
use musaic_store_bench::stores::sqlite::content;
use musaic_store_bench::stores::{Input, Workload};
use rusqlite::Connection;

const CHILD: &str = "MUSAIC_SQLITE_KILL_CHILD";

struct Catalog {
    _tmp: tempfile::TempDir,
    path: PathBuf,
    facts: Facts,
}

fn catalog() -> Catalog {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("library.db");
    drop(Db::open_or_create(&path).unwrap());
    let mut conn = open_connection(&path).unwrap();
    let albums = invented_albums("/invented", 200);
    let facts = generate(&mut conn, "/invented", &albums, &Params::for_albums(200), 1).unwrap();
    drop(conn);
    Catalog {
        _tmp: tmp,
        path,
        facts,
    }
}

fn claim(
    conn: &Connection,
    work_id: &str,
) -> delegated_work::QueueResult<delegated_work::ClaimRow> {
    delegated_work::claim(
        conn,
        Claim {
            work_id,
            principal_id: "pairing-bench",
            idempotency_key: work_id,
            request_digest: "trial",
            lease_token_hash: "trial",
            now: NOW_MS,
        },
    )
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "@{line}").unwrap();
    out.flush().unwrap();
}

/// What the parent starts: claims in a loop, or a large change left open.
#[test]
fn child() {
    let Ok(task) = std::env::var(CHILD) else {
        return;
    };
    let (what, path) = task.split_once(':').unwrap();
    let conn = open_connection(path).unwrap();
    if what == "claim" {
        let mut stmt = conn
            .prepare("SELECT id FROM delegated_work WHERE state = 'queued' ORDER BY id")
            .unwrap();
        let queued: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for id in queued {
            claim(&conn, &id).unwrap().unwrap();
            say(&id);
        }
    } else {
        // A change of many pages, with a cache too small to hold it, so part
        // of it is already in the write-ahead log when the process dies.
        conn.execute_batch(
            "PRAGMA cache_size = 10; BEGIN IMMEDIATE; \
             UPDATE track_fingerprints SET fingerprint = fingerprint || 'x';",
        )
        .unwrap();
        say("inside");
    }
    loop {
        std::thread::park();
    }
}

fn start(what: &str, path: &Path) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["child", "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, format!("{what}:{}", path.display()))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}

fn kill_after(mut child: Child, lines: usize) -> Vec<String> {
    let mut seen = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        if let Some((_, report)) = line.unwrap().split_once('@') {
            seen.push(report.to_owned());
            if seen.len() == lines {
                break;
            }
        }
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(seen.len(), lines, "the child ended early");
    seen
}

fn sound(conn: &Connection) {
    let report: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(report, "ok");
}

#[test]
fn every_reported_claim_survives_a_kill() {
    for lines in [1, 2, 7, 13, 18] {
        let catalog = catalog();
        let seen = kill_after(start("claim", &catalog.path), lines);
        let conn = open_connection(&catalog.path).unwrap();
        sound(&conn);
        for id in &seen {
            let row = delegated_work::get(&conn, id).unwrap().unwrap();
            assert_eq!(row.state, "claimed", "{id}");
        }
        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        // Each claim is whole: it left its saved answer too.
        assert_eq!(
            count("SELECT COUNT(*) FROM work_replays WHERE request_digest = 'trial'"),
            count("SELECT COUNT(*) FROM work_attempts WHERE lease_token_hash = 'trial'")
        );
    }
}

#[test]
fn a_change_killed_half_way_leaves_nothing() {
    let catalog = catalog();
    let before = content(&catalog.path).unwrap();
    kill_after(start("change", &catalog.path), 1);
    let conn = open_connection(&catalog.path).unwrap();
    sound(&conn);
    drop(conn);
    assert_eq!(content(&catalog.path).unwrap(), before);
}

/// SQLite may not grow past what it already is.
fn full(conn: &Connection) {
    let pages: i64 = conn
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .unwrap();
    conn.query_row(&format!("PRAGMA max_page_count = {pages}"), [], |_| Ok(()))
        .unwrap();
}

#[test]
fn a_save_and_claims_on_a_full_disk() {
    let catalog = catalog();
    let mut conn = open_connection(&catalog.path).unwrap();
    full(&conn);
    let before = content(&catalog.path).unwrap();
    let many = invented_albums("/invented", 2000);
    let input = Input::from_facts("/invented", &many, &catalog.facts);
    assert_eq!(Workload::SnapshotSave.id(), "snapshot_save");
    let failure = musaic_db::albums::save_snapshot(
        &mut conn,
        "/invented",
        SCANNED_AT,
        NOW_ISO,
        &input.albums,
    )
    .expect_err("it does not fit")
    .to_string();
    assert!(failure.contains("full"), "{failure}");
    assert_eq!(content(&catalog.path).unwrap(), before);
    sound(&conn);
    // Claims use the free pages, then fail the same way, on the same
    // connection, and each that returned is kept.
    let mut kept = Vec::new();
    let mut refused = None;
    for id in &catalog.facts.queued {
        match claim(&conn, id) {
            Ok(_) => kept.push(id),
            Err(error) => {
                refused = Some((id, error.to_string()));
                break;
            }
        }
    }
    for id in kept {
        assert_eq!(
            delegated_work::get(&conn, id).unwrap().unwrap().state,
            "claimed"
        );
    }
    let (id, failure) = refused.expect("the free pages never ran out");
    assert!(failure.contains("full"), "{failure}");
    assert_eq!(
        delegated_work::get(&conn, id).unwrap().unwrap().state,
        "queued"
    );
    sound(&conn);
}
