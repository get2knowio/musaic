//! The v29 -> v30 step (spec 020): who confirmed a release, and the runs and
//! decisions of the rule, on the committed `db/v29-matches.db`, copied to a
//! temp dir before it is opened.

use std::path::{Path, PathBuf};

use musaic_db::{Db, Opened, SCHEMA_VERSION};
use rusqlite::Connection;
use rusqlite::types::ValueRef;

const NAME: &str = "v29-matches.db";
const NEW_TABLES: [&str; 3] = [
    "release_confirmations",
    "automation_runs",
    "automation_decisions",
];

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
        // The v31 tables came later.
        if NEW_TABLES.contains(&t) || t.starts_with("cover_run") {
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
         ('release_confirmations', 'automation_runs', 'automation_decisions')",
    )
    .len()
}

fn upgraded() -> (tempfile::TempDir, Db) {
    let t = tempfile::tempdir().unwrap();
    let (db, opened) = Db::open(copy(t.path(), "library.db")).unwrap();
    assert!(
        matches!(opened, Opened::Migrated { from: 29, .. }),
        "{opened:?}"
    );
    (t, db)
}

#[test]
fn a_v29_library_gains_the_automation_tables() {
    let (t, db) = upgraded();
    let c = db.connection();
    assert_eq!(version(c), SCHEMA_VERSION);
    assert_eq!(new_tables(c), 3);
    assert_eq!(rows(c, "SELECT COUNT(*) FROM automation_runs"), ["0"]);
    assert_eq!(rows(c, "SELECT COUNT(*) FROM automation_decisions"), ["0"]);
    assert!(rows(c, "PRAGMA foreign_key_check").is_empty());
    drop(t);
}

#[test]
fn each_chosen_release_becomes_the_collectors() {
    let (_t, db) = upgraded();
    let r = "'22222222-2222-4222-8222-222222222222'";
    let g = "'11111111-1111-4111-8111-111111111111'";
    let at = "'2026-01-03T00:00:00Z'";
    let tail = "'collector'|NULL|NULL|NULL|NULL";
    assert_eq!(
        rows(
            db.connection(),
            "SELECT album_id, release_mbid, release_group_mbid, confirmed_by, rule_id, \
             evidence_digest, decision_id, prior_question_digest, confirmed_at \
             FROM release_confirmations ORDER BY album_id"
        ),
        [
            format!("'e000000000000004'|{r}|{g}|{tail}|{at}"),
            format!("'e000000000000006'|{r}|{g}|{tail}|NULL"),
            format!("'e000000000000008'|{r}|{g}|{tail}|{at}"),
        ]
    );
}

#[test]
fn a_chosen_mark_without_a_release_is_kept_and_gets_no_row() {
    let (_t, db) = upgraded();
    let c = db.connection();
    assert_eq!(
        rows(
            c,
            "SELECT mb_anchor_chosen, mb_release_mbid FROM albums WHERE id = 'e000000000000005'"
        ),
        ["1|NULL"]
    );
    assert_eq!(
        rows(
            c,
            "SELECT COUNT(*) FROM release_confirmations WHERE album_id = 'e000000000000005'"
        ),
        ["0"]
    );
}

#[test]
fn nothing_else_changes_row_for_row() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "library.db");
    let before = {
        let c = Connection::open(&path).unwrap();
        assert_eq!(version(&c), 29);
        assert_eq!(new_tables(&c), 0);
        dump(&c)
    };
    let (db, _) = Db::open(&path).unwrap();
    assert_eq!(version(db.connection()), SCHEMA_VERSION);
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
    assert_eq!(new_tables(db.connection()), 3);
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
