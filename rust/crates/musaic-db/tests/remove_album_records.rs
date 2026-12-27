//! What removing an album's row takes with it, and what stays (spec 009,
//! FR-040). The removal confirmation's words
//! (`frontend/src/lib/actionEffects.ts`) say what this shows.
//!
//! The tables are read from the schema, so a new table with an album id
//! fails here until it is classified.

use musaic_db::{Db, albums};
use rusqlite::{Connection, types::Value};

/// Removed with the album's row (`ON DELETE CASCADE`).
const GONE: [&str; 9] = [
    "album_blocked_mb_release_groups",
    // A decision stays in the history without the id.
    "automation_decisions",
    // So does a listed album of the cover rule.
    "cover_run_albums",
    "fingerprint_rejects",
    "local_attempts",
    "release_confirmations",
    "scan_commit_albums",
    "track_fingerprints",
    "track_tags",
];

/// Left as they are, under the removed album's id.
const STAYS: [&str; 6] = [
    "agent_changes",
    "agent_proposals",
    "check_findings",
    "check_inputs",
    "delegated_work",
    "research_history",
];

/// Every `(table, column)` that names an album.
fn album_columns(conn: &Connection) -> Vec<(String, String)> {
    let mut stmt = conn
        .prepare(
            "SELECT m.name, c.name FROM sqlite_master m JOIN pragma_table_info(m.name) c \
             WHERE m.type = 'table' AND c.name LIKE '%album_id%' ORDER BY 1, 2",
        )
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// A row of `table` for `album`: every column filled, by its declared type.
fn insert(conn: &Connection, table: &str, album: &str, n: i64) {
    let columns: Vec<(String, String)> = conn
        .prepare("SELECT name, type FROM pragma_table_info(?1)")
        .unwrap()
        .query_map([table], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let values: Vec<Value> = columns
        .iter()
        .map(|(name, kind)| {
            if name.contains("album_id") || (table == "albums" && name == "id") {
                Value::Text(album.to_owned())
            } else if kind.to_uppercase().contains("INT") || kind.to_uppercase() == "REAL" {
                Value::Integer(n)
            } else {
                Value::Text(format!("{name}-{n}"))
            }
        })
        .collect();
    let names = columns
        .iter()
        .map(|c| c.0.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let marks = vec!["?"; columns.len()].join(", ");
    conn.execute(
        &format!("INSERT INTO {table} ({names}) VALUES ({marks})"),
        rusqlite::params_from_iter(values),
    )
    .unwrap_or_else(|e| panic!("{table}: {e}"));
}

fn count(conn: &Connection, table: &str, column: &str, album: &str) -> i64 {
    conn.query_row(
        &format!("SELECT COUNT(*) FROM {table} WHERE {column} = ?1"),
        [album],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn removing_a_row_takes_its_cascade_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    drop(Db::open_or_create(&path).unwrap());
    let conn = Connection::open(&path).unwrap();
    // Rows made to order: only the deletion is under test.
    conn.execute_batch("PRAGMA foreign_keys = OFF; PRAGMA ignore_check_constraints = ON;")
        .unwrap();
    let columns = album_columns(&conn);
    insert(&conn, "albums", "gone", 1);
    insert(&conn, "albums", "kept", 2);
    let mut n = 2;
    for (table, _) in &columns {
        for album in ["gone", "kept"] {
            n += 1;
            // A table with two album columns gets one row per album.
            let column = &columns.iter().find(|c| &c.0 == table).unwrap().1;
            if count(&conn, table, column, album) == 0 {
                insert(&conn, table, album, n);
            }
        }
    }

    let unclassified: Vec<&str> = columns
        .iter()
        .map(|c| c.0.as_str())
        .filter(|t| !GONE.contains(t) && !STAYS.contains(t))
        .collect();
    assert!(
        unclassified.is_empty(),
        "classify these tables: {unclassified:?}"
    );

    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    assert!(albums::delete_album(&conn, "gone").unwrap());

    // The row, and the match stored on it.
    let left: Vec<String> = conn
        .prepare("SELECT id FROM albums")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(left, ["kept"]);
    for (table, column) in &columns {
        let expected = i64::from(STAYS.contains(&table.as_str()));
        assert_eq!(count(&conn, table, column, "gone"), expected, "{table}");
        assert_eq!(count(&conn, table, column, "kept"), 1, "{table}");
    }
}
