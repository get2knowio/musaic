//! Connections asked for while a restore replaces the database file: each is
//! to a whole database, and none creates a file.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use musaic_db::{Db, backup, open_connection};

fn albums(path: &Path) -> musaic_db::Result<i64> {
    let conn = open_connection(path)?;
    Ok(conn.query_row("SELECT COUNT(*) FROM albums", [], |r| r.get(0))?)
}

#[test]
fn opening_a_database_that_is_not_there_creates_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    assert!(open_connection(&path).is_err());
    assert!(Db::open(&path).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    // The one that is asked to does.
    drop(Db::open_or_create(&path).unwrap());
    assert_eq!(albums(&path).unwrap(), 0);
}

#[test]
fn readers_during_a_restore_never_meet_a_missing_or_empty_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let (mut db, _) = Db::open_or_create(&path).unwrap();
    let kept = tempfile::tempdir().unwrap();
    let copy = backup::make_backup_in(&db, kept.path(), "20300101-000000Z").unwrap();
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let readers: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    let mut bad = Vec::new();
                    while !stop.load(Ordering::SeqCst) {
                        if let Err(e) = albums(&path) {
                            bad.push(e.to_string());
                        }
                        // Steady readers alone could keep a restore waiting.
                        std::thread::sleep(std::time::Duration::from_micros(200));
                    }
                    bad
                })
            })
            .collect();
        for n in 0..40 {
            let tag = format!("20300101-{n:06}Z");
            db = backup::restore_from(db, &copy, &tag, SystemTime::now())
                .unwrap_or_else(|e| panic!("{:?}", e.error))
                .0;
        }
        stop.store(true, Ordering::SeqCst);
        let bad: Vec<String> = readers
            .into_iter()
            .flat_map(|r| r.join().unwrap())
            .collect();
        assert!(
            bad.is_empty(),
            "{} failed: {:?}",
            bad.len(),
            &bad[..bad.len().min(3)]
        );
    });
}
