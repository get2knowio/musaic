//! The v30 -> v31 step (spec 021): the tables of the cover rule's runs, on the
//! committed `db/v30-rules.db`, copied to a temp dir before it is opened.

use std::path::{Path, PathBuf};

use musaic_db::{Db, Opened, SCHEMA_VERSION};
use rusqlite::Connection;
use rusqlite::types::ValueRef;

const NAME: &str = "v30-rules.db";
const NEW_TABLES: [&str; 2] = ["cover_runs", "cover_run_albums"];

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

/// Every row of every table but the version row and the new tables.
fn dump(c: &Connection) -> Vec<String> {
    let mut out = Vec::new();
    for t in rows(
        c,
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' \
         AND name <> 'schema_version' ORDER BY name",
    ) {
        let t = t.trim_matches('\'');
        if NEW_TABLES.contains(&t) {
            continue;
        }
        let mut r = rows(c, &format!("SELECT * FROM \"{t}\""));
        r.sort();
        out.push(format!("{t}: {}", r.join(";")));
    }
    out
}

fn version(c: &Connection) -> i64 {
    c.query_row("SELECT version FROM schema_version", [], |r| r.get(0))
        .unwrap()
}

fn new_tables(c: &Connection) -> usize {
    rows(
        c,
        "SELECT name FROM sqlite_master WHERE type='table' AND name IN \
         ('cover_runs', 'cover_run_albums')",
    )
    .len()
}

#[test]
fn a_v30_library_gains_the_cover_tables() {
    let t = tempfile::tempdir().unwrap();
    let (db, opened) = Db::open(copy(t.path(), "library.db")).unwrap();
    assert!(
        matches!(opened, Opened::Migrated { from: 30, .. }),
        "{opened:?}"
    );
    assert_eq!(SCHEMA_VERSION, 31);
    let c = db.connection();
    assert_eq!(version(c), 31);
    assert_eq!(new_tables(c), 2);
    assert_eq!(rows(c, "SELECT COUNT(*) FROM cover_runs"), ["0"]);
    assert_eq!(rows(c, "SELECT COUNT(*) FROM cover_run_albums"), ["0"]);
    assert!(rows(c, "PRAGMA foreign_key_check").is_empty());
}

#[test]
fn nothing_else_changes_row_for_row() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "library.db");
    let before = {
        let c = Connection::open(&path).unwrap();
        assert_eq!(version(&c), 30);
        assert_eq!(new_tables(&c), 0);
        dump(&c)
    };
    // The fixture holds the release rule's runs and every decision.
    assert!(
        before
            .iter()
            .any(|t| t.starts_with("automation_runs: ") && t.contains("run-scan-owed"))
    );
    assert!(
        before
            .iter()
            .any(|t| t.starts_with("automation_decisions: ") && t.contains("would_confirm"))
    );
    let (db, _) = Db::open(&path).unwrap();
    assert_eq!(version(db.connection()), 31);
    assert_eq!(dump(db.connection()), before);
}

#[test]
fn running_twice_changes_nothing() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "library.db");
    drop(Db::open(&path).unwrap());
    let bytes = std::fs::read(&path).unwrap();
    let (db, opened) = Db::open(&path).unwrap();
    assert!(matches!(opened, Opened::Current));
    assert_eq!(new_tables(db.connection()), 2);
    drop(db);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn a_new_database_has_the_same_schema() {
    let t = tempfile::tempdir().unwrap();
    let (db, _) = Db::open_or_create(t.path().join("new.db")).unwrap();
    let (old, _) = Db::open(copy(t.path(), "old.db")).unwrap();
    for name in NEW_TABLES {
        let sql = |c: &Connection| {
            rows(
                c,
                &format!(
                    "SELECT type, name, sql FROM sqlite_master WHERE tbl_name = '{name}' \
                     ORDER BY name"
                ),
            )
        };
        assert!(!sql(db.connection()).is_empty(), "{name}");
        assert_eq!(sql(db.connection()), sql(old.connection()), "{name}");
    }
}
