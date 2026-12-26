//! The v26 -> v27 step (spec 017): `agent_pairings.last_listened_at`, on the
//! committed `db/v26-pairings.db`, copied to a temp dir before it is opened.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use musaic_db::{Db, Error, Opened, SCHEMA_VERSION, backup};
use rusqlite::Connection;
use rusqlite::types::ValueRef;

const NAME: &str = "v26-pairings.db";

fn copy(dir: &Path, name: &str) -> PathBuf {
    let dest = dir.join(name);
    std::fs::copy(musaic_testdata::public(format!("db/{NAME}")), &dest).unwrap();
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

/// Every row of every table, the version row and the new column apart.
fn dump(c: &Connection) -> Vec<String> {
    let mut out = Vec::new();
    for t in rows(
        c,
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' \
         AND name NOT IN ('schema_version', 'scan_commits', 'scan_commit_albums', \
         'scan_dispatches', \
         'release_confirmations', 'automation_runs', 'automation_decisions', \
         'cover_runs', 'cover_run_albums') ORDER BY name",
    ) {
        let t = t.trim_matches('\'');
        let columns = rows(c, &format!("SELECT name FROM pragma_table_info('{t}')"))
            .into_iter()
            .map(|n| n.trim_matches('\'').to_string())
            .filter(|n| {
                ![
                    "last_listened_at",
                    "unevaluated_json",
                    "scan_id",
                    "question_digest",
                ]
                .contains(&n.as_str())
            })
            .collect::<Vec<_>>()
            .join(", ");
        let mut r = rows(c, &format!("SELECT {columns} FROM \"{t}\""));
        r.sort();
        out.push(format!("{t}: {}", r.join(";")));
    }
    out
}

fn version(c: &Connection) -> i64 {
    c.query_row("SELECT version FROM schema_version", [], |r| r.get(0))
        .unwrap()
}

fn column(c: &Connection) -> Vec<String> {
    rows(
        c,
        "SELECT type, [notnull], dflt_value FROM pragma_table_info('agent_pairings') \
         WHERE name = 'last_listened_at'",
    )
}

fn assert_v27(c: &Connection) {
    assert_eq!(version(c), SCHEMA_VERSION);
    assert_eq!(column(c), ["'TEXT'|0|NULL"]);
    assert_eq!(
        rows(
            c,
            "SELECT id, last_listened_at FROM agent_pairings ORDER BY id"
        ),
        ["'p_both'|NULL", "'p_gone'|NULL", "'p_read'|NULL"]
    );
}

#[test]
fn the_v27_step_adds_the_time_and_changes_no_other_value() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "library.db");
    let before = {
        let c = Connection::open(&path).unwrap();
        assert_eq!(version(&c), 26);
        assert!(column(&c).is_empty());
        dump(&c)
    };
    let (db, opened) = Db::open(&path).unwrap();
    assert!(
        matches!(opened, Opened::Migrated { from: 26, .. }),
        "{opened:?}"
    );
    assert_v27(db.connection());
    assert_eq!(dump(db.connection()), before);
    drop(db);
    // A second open changes nothing.
    let bytes = std::fs::read(&path).unwrap();
    let (db, opened) = Db::open(&path).unwrap();
    assert!(matches!(opened, Opened::Current));
    drop(db);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn an_interrupted_v27_step_commits_nothing_and_the_next_open_completes_it() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "library.db");
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER stop BEFORE UPDATE ON schema_version
             BEGIN SELECT RAISE(ABORT, 'stopped'); END",
        )
        .unwrap();
    assert!(Db::open(&path).is_err());
    let c = Connection::open(&path).unwrap();
    assert_eq!(version(&c), 26);
    assert!(column(&c).is_empty(), "the added column was rolled back");
    c.execute_batch("DROP TRIGGER stop").unwrap();
    drop(c);
    let (db, _) = Db::open(&path).unwrap();
    assert_v27(db.connection());
}

#[test]
fn a_file_newer_than_v27_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "library.db");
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
fn a_restored_v26_snapshot_migrates() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "library.db");
    let (db, _) = Db::open(&path).unwrap();
    db.connection()
        .execute(
            "UPDATE agent_pairings SET last_listened_at = '2026-02-01T00:00:00Z'",
            [],
        )
        .unwrap();
    let old = copy(t.path(), "old.db");
    let (db, info) = backup::restore_from(db, &old, "20300101-000000Z", SystemTime::now()).unwrap();
    assert_eq!(info.schema_version, 26);
    assert_v27(db.connection());
}
