//! The v24 -> v25 step (spec 014): `albums.mb_anchor_chosen`, on the
//! committed `db/v24-library.db`, copied to a temp dir before it is opened.

use std::path::{Path, PathBuf};

use musaic_db::{Db, Error, Opened, SCHEMA_VERSION};
use rusqlite::Connection;
use rusqlite::types::ValueRef;

fn copy(dir: &Path) -> PathBuf {
    let dest = dir.join("library.db");
    std::fs::copy(musaic_testdata::public("db/v24-library.db"), &dest).unwrap();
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

/// Every row of every table, the version row, the new column and what later
/// steps add apart.
fn dump(c: &Connection) -> Vec<String> {
    let mut out = Vec::new();
    for t in rows(
        c,
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' \
         AND name NOT IN ('schema_version', 'local_attempts', 'scan_commits', \
         'scan_commit_albums', 'scan_dispatches', \
         'release_confirmations', 'automation_runs', 'automation_decisions', \
         'cover_runs', 'cover_run_albums') ORDER BY name",
    ) {
        let t = t.trim_matches('\'');
        let columns = rows(c, &format!("SELECT name FROM pragma_table_info('{t}')"))
            .into_iter()
            .map(|n| n.trim_matches('\'').to_string())
            .filter(|n| {
                ![
                    "mb_anchor_chosen",
                    "origin",
                    "attempt_digest",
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
        "SELECT type, [notnull], dflt_value FROM pragma_table_info('albums') \
         WHERE name = 'mb_anchor_chosen'",
    )
}

#[test]
fn the_v25_step_adds_the_mark_and_changes_no_other_value() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path());
    let before = {
        let c = Connection::open(&path).unwrap();
        assert_eq!(version(&c), 24);
        assert!(column(&c).is_empty());
        dump(&c)
    };
    let (db, opened) = Db::open(&path).unwrap();
    assert!(matches!(opened, Opened::Migrated { from: 24, .. }));
    let c = db.connection();
    assert_eq!(version(c), SCHEMA_VERSION);
    assert_eq!(dump(c), before);
    assert_eq!(column(c), ["'INTEGER'|1|'0'"]);
    assert_eq!(
        rows(c, "SELECT DISTINCT mb_anchor_chosen FROM albums"),
        ["0"]
    );
    c.execute("UPDATE albums SET mb_anchor_chosen = 1", [])
        .unwrap();
    assert!(
        c.execute("UPDATE albums SET mb_anchor_chosen = 2", [])
            .is_err()
    );
    assert!(
        c.execute("UPDATE albums SET mb_anchor_chosen = NULL", [])
            .is_err()
    );
    drop(db);
    // A second open changes nothing.
    let bytes = std::fs::read(&path).unwrap();
    let (db, opened) = Db::open(&path).unwrap();
    assert!(matches!(opened, Opened::Current));
    drop(db);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn an_interrupted_v25_step_commits_nothing_and_the_next_open_completes_it() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path());
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER stop BEFORE UPDATE ON schema_version
             BEGIN SELECT RAISE(ABORT, 'stopped'); END",
        )
        .unwrap();
    assert!(Db::open(&path).is_err());
    let c = Connection::open(&path).unwrap();
    assert_eq!(version(&c), 24);
    assert!(column(&c).is_empty(), "the added column was rolled back");
    c.execute_batch("DROP TRIGGER stop").unwrap();
    drop(c);
    let (db, _) = Db::open(&path).unwrap();
    assert_eq!(version(db.connection()), SCHEMA_VERSION);
    assert_eq!(column(db.connection()).len(), 1);
}

#[test]
fn a_file_newer_than_v25_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path());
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
