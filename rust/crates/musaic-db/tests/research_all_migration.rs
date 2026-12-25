//! The v25 -> v26 step (spec 015): `local_attempts`, the origin of a batch and
//! the digest a request was made against, on the committed `db/v25-research.db`
//! and the older job fixtures, each copied to a temp dir before it is opened.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use musaic_db::{Db, Error, Opened, SCHEMA_VERSION, backup};
use rusqlite::Connection;
use rusqlite::types::ValueRef;

const FIXTURES: [&str; 4] = [
    "v25-research.db",
    "v20-jobs.db",
    "v22-jobs.db",
    "v23-jobs.db",
];

fn copy(dir: &Path, name: &str) -> PathBuf {
    let dest = dir.join(name);
    std::fs::copy(musaic_testdata::public(format!("db/{name}")), &dest).unwrap();
    dest
}

fn rows(c: &Connection, sql: &str) -> Vec<String> {
    let mut stmt = c.prepare(sql).unwrap();
    let n = stmt.column_count();
    stmt.query_map([], |r| {
        Ok((0..n)
            .map(|i| match r.get_ref(i).unwrap() {
                ValueRef::Null => "NULL".into(),
                ValueRef::Integer(v) => v.to_string(),
                ValueRef::Real(v) => v.to_string(),
                ValueRef::Text(t) => format!("'{}'", String::from_utf8_lossy(t)),
                ValueRef::Blob(b) => format!("blob{b:?}"),
            })
            .collect::<Vec<_>>()
            .join("|"))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// Every row of the albums, findings, work, batches and pairings, without the
/// columns this step adds.
fn dump(c: &Connection) -> Vec<String> {
    [
        (
            "albums",
            "id, path, title, mb_release_group_mbid, mb_release_mbid, missing_since",
        ),
        ("check_findings", "*"),
        (
            "delegated_work",
            "id, group_id, kind, album_id, state, revision, input_json, batch_id",
        ),
        (
            "work_batches",
            "id, library_epoch, check_id, started_at, finished_at",
        ),
        (
            "agent_pairings",
            "id, name, scopes, secret_fingerprint, created_at, last_used_at, revoked_at",
        ),
        ("agent_policies", "*"),
    ]
    .iter()
    .map(|(table, columns)| {
        let there = !rows(
            c,
            &format!("SELECT 1 FROM sqlite_master WHERE type='table' AND name='{table}'"),
        )
        .is_empty();
        let has_batches = !rows(
            c,
            "SELECT 1 FROM pragma_table_info('delegated_work') WHERE name='batch_id'",
        )
        .is_empty();
        if !there || (*table == "delegated_work" && !has_batches) {
            return format!("{table}: -");
        }
        let mut r = rows(c, &format!("SELECT {columns} FROM {table}"));
        r.sort();
        format!("{table}: {}", r.join(";"))
    })
    .collect()
}

fn version(c: &Connection) -> i64 {
    c.query_row("SELECT version FROM schema_version", [], |r| r.get(0))
        .unwrap()
}

/// What the step adds, as the file has it.
fn assert_v26(c: &Connection, name: &str) {
    assert_eq!(version(c), SCHEMA_VERSION, "{name}");
    assert_eq!(
        rows(c, "SELECT COUNT(*) FROM local_attempts"),
        ["0"],
        "{name}"
    );
    assert!(
        rows(c, "SELECT id FROM work_batches WHERE origin <> 'fix_all'").is_empty(),
        "{name}"
    );
    assert!(
        rows(
            c,
            "SELECT id FROM delegated_work WHERE attempt_digest IS NOT NULL"
        )
        .is_empty(),
        "{name}"
    );
    assert_eq!(
        rows(c, "PRAGMA foreign_key_check"),
        Vec::<String>::new(),
        "{name}"
    );
}

#[test]
fn the_v26_step_keeps_every_row_and_adds_its_own() {
    for name in FIXTURES {
        let t = tempfile::tempdir().unwrap();
        let path = copy(t.path(), name);
        let (before, was) = {
            let c = Connection::open(&path).unwrap();
            (dump(&c), version(&c))
        };
        let (db, opened) = Db::open(&path).unwrap();
        assert!(
            matches!(opened, Opened::Migrated { from, .. } if from == was),
            "{name}"
        );
        assert_v26(db.connection(), name);
        if was == 25 {
            assert_eq!(dump(db.connection()), before, "{name}");
            assert_eq!(
                rows(
                    db.connection(),
                    "SELECT COUNT(*) FROM delegated_work WHERE batch_id IS NOT NULL"
                ),
                ["7"]
            );
        }
        drop(db);
        let bytes = std::fs::read(&path).unwrap();
        let (db, opened) = Db::open(&path).unwrap();
        assert!(matches!(opened, Opened::Current), "{name}");
        drop(db);
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{name}");
    }
}

#[test]
fn an_interrupted_v26_step_commits_nothing_and_the_next_open_completes_it() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "v25-research.db");
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER stop BEFORE UPDATE ON schema_version
             BEGIN SELECT RAISE(ABORT, 'stopped'); END",
        )
        .unwrap();
    assert!(Db::open(&path).is_err());
    let c = Connection::open(&path).unwrap();
    assert_eq!(version(&c), 25);
    assert!(
        rows(
            &c,
            "SELECT 1 FROM sqlite_master WHERE name='local_attempts'"
        )
        .is_empty()
    );
    assert!(
        rows(
            &c,
            "SELECT 1 FROM pragma_table_info('work_batches') WHERE name='origin'"
        )
        .is_empty()
    );
    c.execute_batch("DROP TRIGGER stop").unwrap();
    drop(c);
    let (db, _) = Db::open(&path).unwrap();
    assert_v26(db.connection(), "after the interruption");
}

#[test]
fn a_file_newer_than_v26_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "v25-research.db");
    drop(Db::open(&path).unwrap());
    Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE schema_version SET version = ?1",
            [SCHEMA_VERSION + 1],
        )
        .unwrap();
    assert!(matches!(Db::open(&path), Err(Error::NewerSchema { .. })));
}

#[test]
fn restoring_brings_batches_from_a_v25_snapshot_and_attempts_from_a_v26_backup() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "v25-research.db");
    let (db, _) = Db::open(&path).unwrap();
    db.connection()
        .execute(
            "INSERT INTO local_attempts(album_id, inputs_digest, outcome, at)
             VALUES ('c000000000000001', 'd', 'matched', 1)",
            [],
        )
        .unwrap();
    let file = backup::make_backup_in(&db, &t.path().join("exports"), "20300101-000000Z").unwrap();
    db.connection()
        .execute("DELETE FROM local_attempts", [])
        .unwrap();
    let (db, _) = backup::restore_from(db, &file, "20300101-000001Z", SystemTime::now()).unwrap();
    assert_eq!(
        rows(
            db.connection(),
            "SELECT album_id, outcome FROM local_attempts"
        ),
        ["'c000000000000001'|'matched'"]
    );
    let old = t.path().join("old.db");
    std::fs::copy(musaic_testdata::public("db/v25-research.db"), &old).unwrap();
    let (db, info) = backup::restore_from(db, &old, "20300101-000002Z", SystemTime::now()).unwrap();
    assert_eq!(info.schema_version, 25);
    assert_v26(db.connection(), "restored v25 file");
    assert_eq!(
        rows(
            db.connection(),
            "SELECT id, check_id, origin FROM work_batches ORDER BY id"
        ),
        [
            "'batch-finished'|'no-cover-art'|'fix_all'",
            "'batch-open'|'no-cover-art'|'fix_all'"
        ]
    );
    assert_eq!(
        rows(
            db.connection(),
            "SELECT COUNT(*) FROM delegated_work WHERE batch_id IS NOT NULL"
        ),
        ["7"]
    );
}
