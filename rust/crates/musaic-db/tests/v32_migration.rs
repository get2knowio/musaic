//! The v31 -> v32 step: `scan_dispatches` made again with one more waiting
//! reason (`checks_running`), on the committed `db/v31-dispatches.db`, copied
//! to a temp dir before it is opened.

use std::path::{Path, PathBuf};

use musaic_db::scan_dispatches::{self, Waiting};
use musaic_db::{Db, Opened, SCHEMA_VERSION};
use rusqlite::Connection;
use rusqlite::types::ValueRef;

const NAME: &str = "v31-dispatches.db";
const AT: &str = "2026-03-01T00:00:00Z";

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

/// Every row of every table but the version row, in the order stored.
fn dump(c: &Connection) -> Vec<String> {
    let tables = "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' \
         AND name <> 'schema_version' ORDER BY name";
    let mut out = Vec::new();
    for t in rows(c, tables) {
        let t = t.trim_matches('\'');
        let r = rows(c, &format!("SELECT * FROM \"{t}\""));
        out.push(format!("{t}: {}", r.join(";")));
    }
    out
}

/// Every object of the schema by name, without its text.
fn objects(c: &Connection) -> Vec<String> {
    rows(
        c,
        "SELECT type, name, tbl_name FROM sqlite_master ORDER BY type, name",
    )
}

/// The table's columns, keys and foreign keys.
fn shape(c: &Connection) -> Vec<String> {
    let mut out = rows(c, "SELECT * FROM pragma_table_info('scan_dispatches')");
    out.extend(rows(
        c,
        "SELECT * FROM pragma_foreign_key_list('scan_dispatches')",
    ));
    out.extend(rows(
        c,
        "SELECT * FROM pragma_index_list('scan_dispatches')",
    ));
    out
}

fn version(c: &Connection) -> i64 {
    c.query_row("SELECT version FROM schema_version", [], |r| r.get(0))
        .unwrap()
}

fn waits(c: &Connection, reason: &str) -> rusqlite::Result<usize> {
    c.execute(
        "UPDATE scan_dispatches SET waiting_reason = ?1 WHERE scan_id = 'scan-waits-nothing'",
        [reason],
    )
}

#[test]
fn nothing_stored_changes() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "library.db");
    let (before, had, was) = {
        let c = Connection::open(&path).unwrap();
        assert_eq!(version(&c), 31);
        assert!(waits(&c, "checks_running").is_err());
        (dump(&c), objects(&c), shape(&c))
    };
    // The fixture waits for every reason v31 had, and has rows of every other
    // state and reason.
    let dispatches = (before.iter())
        .find(|t| t.starts_with("scan_dispatches: "))
        .unwrap();
    for held in [
        "'checks_incomplete'",
        "'looking_up'",
        "'lookups_incomplete'",
        "synthetic-digest",
        "'done'|'synthetic-consent'|'batch-after-scan'|7|1|2|3|4|5|6",
        "'off'",
        "'paused'",
        "'assistant_scan'",
        "'scan_gone'",
        "'consent_lapsed'",
    ] {
        assert!(dispatches.contains(held), "{held}");
    }

    let (db, opened) = Db::open(&path).unwrap();
    assert!(
        matches!(opened, Opened::Migrated { from: 31, .. }),
        "{opened:?}"
    );
    let c = db.connection();
    assert_eq!((version(c), SCHEMA_VERSION), (32, 32));
    assert_eq!(dump(c), before);
    assert_eq!(objects(c), had);
    assert_eq!(shape(c), was);
    assert!(rows(c, "PRAGMA foreign_key_check").is_empty());
    assert_eq!(rows(c, "PRAGMA integrity_check"), ["'ok'"]);
}

#[test]
fn the_new_reason_is_stored_and_an_unknown_one_is_still_refused() {
    let t = tempfile::tempdir().unwrap();
    let (db, _) = Db::open(copy(t.path(), "library.db")).unwrap();
    let c = db.connection();
    let scan = "scan-waits-nothing";
    let why = Some(Waiting::ChecksRunning);
    assert!(scan_dispatches::set_waiting(c, scan, why, AT).unwrap());
    let row = scan_dispatches::get(c, scan).unwrap().unwrap();
    assert_eq!(row.waiting, why);
    for refused in [
        "UPDATE scan_dispatches SET waiting_reason = 'the_moon' WHERE state = 'owed'",
        "UPDATE scan_dispatches SET waiting_reason = 'checks_running' WHERE state = 'done'",
        "UPDATE scan_dispatches SET state = 'waiting' WHERE state = 'owed'",
        "UPDATE scan_dispatches SET reason = 'off' WHERE state = 'owed'",
        "UPDATE scan_dispatches SET scan_id = 'no-such-scan' WHERE state = 'done'",
    ] {
        assert!(c.execute(refused, []).is_err(), "{refused}");
    }
    // A record still takes its row with it.
    c.execute("DELETE FROM scan_commits WHERE id = ?1", [scan])
        .unwrap();
    assert_eq!(scan_dispatches::get(c, scan).unwrap(), None);
}

#[test]
fn running_twice_changes_nothing() {
    let t = tempfile::tempdir().unwrap();
    let path = copy(t.path(), "library.db");
    drop(Db::open(&path).unwrap());
    let bytes = std::fs::read(&path).unwrap();
    let (db, opened) = Db::open(&path).unwrap();
    assert!(matches!(opened, Opened::Current));
    drop(db);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn a_new_database_has_the_same_schema() {
    let t = tempfile::tempdir().unwrap();
    let (new, _) = Db::open_or_create(t.path().join("new.db")).unwrap();
    let (old, _) = Db::open(copy(t.path(), "old.db")).unwrap();
    let sql = |c: &Connection| {
        rows(
            c,
            "SELECT type, name, sql FROM sqlite_master WHERE tbl_name = 'scan_dispatches' \
             ORDER BY name",
        )
    };
    assert_eq!(sql(new.connection()).len(), 2);
    assert_eq!(sql(new.connection()), sql(old.connection()));
}
