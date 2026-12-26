//! The v28 -> v29 step (spec 019): the origin of a scan's record,
//! `scan_dispatches`, the scan of a batch, a request's question digest and
//! the index over album and kind, on the committed `db/v28-research.db`,
//! copied to a temp dir before it is opened.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use musaic_db::{Db, Opened, SCHEMA_VERSION, backup};
use rusqlite::Connection;
use rusqlite::types::ValueRef;

const NAME: &str = "v28-research.db";
/// The columns the step adds, by table.
const ADDED: [(&str, &str); 3] = [
    ("scan_commits", "origin"),
    ("work_batches", "scan_id"),
    ("delegated_work", "question_digest"),
];
const INDEX: &str = "delegated_work_album_kind";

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

/// Every row of every table, the version row, the new table and the new
/// columns apart.
fn dump(c: &Connection) -> Vec<String> {
    let mut out = Vec::new();
    for t in rows(
        c,
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' \
         AND name NOT IN ('schema_version', 'scan_dispatches', \
         'release_confirmations', 'automation_runs', 'automation_decisions', \
         'cover_runs', 'cover_run_albums') ORDER BY name",
    ) {
        let t = t.trim_matches('\'');
        let columns = rows(c, &format!("SELECT name FROM pragma_table_info('{t}')"))
            .into_iter()
            .map(|n| n.trim_matches('\'').to_string())
            .filter(|n| !ADDED.contains(&(t, n.as_str())))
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

/// `(table, column, type, notnull, default)` of each added column that exists.
fn added(c: &Connection) -> Vec<String> {
    ADDED
        .iter()
        .flat_map(|(table, column)| {
            rows(
                c,
                &format!(
                    "SELECT '{table}', name, type, [notnull], dflt_value \
                     FROM pragma_table_info('{table}') WHERE name = '{column}'"
                ),
            )
        })
        .collect()
}

fn new_objects(c: &Connection) -> Vec<String> {
    rows(
        c,
        &format!(
            "SELECT name FROM sqlite_master WHERE name IN ('scan_dispatches', '{INDEX}') \
             ORDER BY name"
        ),
    )
}

fn assert_migrated(c: &Connection) {
    assert_eq!(version(c), SCHEMA_VERSION);
    assert_eq!(
        new_objects(c),
        [format!("'{INDEX}'"), "'scan_dispatches'".into()]
    );
    assert_eq!(
        added(c),
        [
            "'scan_commits'|'origin'|'TEXT'|1|''desktop''",
            "'work_batches'|'scan_id'|'TEXT'|0|NULL",
            "'delegated_work'|'question_digest'|'TEXT'|0|NULL",
        ]
    );
    assert_eq!(rows(c, "SELECT COUNT(*) FROM scan_dispatches"), ["0"]);
    assert_eq!(
        rows(c, "SELECT DISTINCT origin FROM scan_commits"),
        ["'desktop'"]
    );
    assert_eq!(
        rows(c, "SELECT DISTINCT scan_id FROM work_batches"),
        ["NULL"]
    );
    assert_eq!(
        rows(c, "SELECT DISTINCT question_digest FROM delegated_work"),
        ["NULL"]
    );
    assert!(rows(c, "PRAGMA foreign_key_check").is_empty());
}

#[test]
fn the_v29_step_adds_four_things_and_changes_no_other_value() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "library.db");
    let kept = "SELECT id, batch_id, state, attempt_digest FROM delegated_work ORDER BY id";
    let batches = "SELECT id, origin FROM work_batches ORDER BY id";
    let (before, requests, origins) = {
        let c = Connection::open(&path).unwrap();
        assert_eq!(version(&c), 28);
        assert!(new_objects(&c).is_empty() && added(&c).is_empty());
        (dump(&c), rows(&c, kept), rows(&c, batches))
    };
    assert_eq!(requests.len(), 8);
    assert_eq!(
        origins,
        ["'batch-fix'|'fix_all'", "'batch-research'|'research_all'"]
    );
    let (db, opened) = Db::open(&path).unwrap();
    assert!(
        matches!(opened, Opened::Migrated { from: 28, .. }),
        "{opened:?}"
    );
    assert_migrated(db.connection());
    assert_eq!(dump(db.connection()), before);
    assert_eq!(rows(db.connection(), kept), requests);
    assert_eq!(rows(db.connection(), batches), origins);
    drop(db);
    // A second open changes nothing.
    let bytes = std::fs::read(&path).unwrap();
    let (db, opened) = Db::open(&path).unwrap();
    assert!(matches!(opened, Opened::Current));
    drop(db);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn an_interrupted_v29_step_commits_nothing_and_the_next_open_completes_it() {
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
    assert_eq!(version(&c), 28);
    assert!(new_objects(&c).is_empty() && added(&c).is_empty());
    c.execute_batch("DROP TRIGGER stop").unwrap();
    drop(c);
    let (db, _) = Db::open(&path).unwrap();
    assert_migrated(db.connection());
}

#[test]
fn a_new_database_has_the_same_schema() {
    let t = tempfile::tempdir().unwrap();
    let (db, _) = Db::open_or_create(t.path().join("new.db")).unwrap();
    let (upgraded, _) = Db::open(copy(t.path(), "old.db")).unwrap();
    for name in [
        "scan_dispatches",
        "scan_commits",
        "work_batches",
        "delegated_work",
    ] {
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
        assert_eq!(sql(db.connection()), sql(upgraded.connection()), "{name}");
    }
}

#[test]
fn a_restored_v28_snapshot_migrates() {
    let t = tempfile::tempdir().unwrap();
    let (db, _) = Db::open(copy(t.path(), "library.db")).unwrap();
    let old = copy(t.path(), "old.db");
    let (db, info) = backup::restore_from(db, &old, "20300101-000000Z", SystemTime::now()).unwrap();
    assert_eq!(info.schema_version, 28);
    assert_migrated(db.connection());
}
