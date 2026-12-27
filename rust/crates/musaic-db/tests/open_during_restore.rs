//! Connections asked for while a restore replaces the database file: each is
//! to a whole database, and none creates a file.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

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

/// Ends the readers however the restores end, a failed one's panic included.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Join `threads`, passing a panic on, or fail once `deadline` is over: a
/// thread that hangs is left behind, not waited for.
fn joined<T>(threads: Vec<std::thread::JoinHandle<T>>, deadline: Instant) -> Vec<T> {
    let mut out = Vec::new();
    for thread in threads {
        while !thread.is_finished() {
            assert!(Instant::now() < deadline, "a thread hangs");
            std::thread::sleep(Duration::from_millis(5));
        }
        out.push(
            thread
                .join()
                .unwrap_or_else(|p| std::panic::resume_unwind(p)),
        );
    }
    out
}

#[test]
fn readers_during_a_restore_never_meet_a_missing_or_empty_file() {
    let deadline = Instant::now() + Duration::from_secs(120);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let (mut db, _) = Db::open_or_create(&path).unwrap();
    let kept = tempfile::tempdir().unwrap();
    let copy = backup::make_backup_in(&db, kept.path(), "20300101-000000Z").unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let readers = (0..4)
        .map(|_| {
            let (stop, path) = (Arc::clone(&stop), path.clone());
            std::thread::spawn(move || {
                let mut bad = Vec::new();
                while !stop.load(Ordering::SeqCst) {
                    if let Err(e) = albums(&path) {
                        bad.push(e.to_string());
                    }
                    // Steady readers alone could keep a restore waiting.
                    std::thread::sleep(Duration::from_micros(200));
                }
                bad
            })
        })
        .collect();
    let restores = std::thread::spawn(move || {
        let _stop = Stop(stop);
        for n in 0..40 {
            let tag = format!("20300101-{n:06}Z");
            db = backup::restore_from(db, &copy, &tag, SystemTime::now())
                .unwrap_or_else(|e| panic!("{:?}", e.error))
                .0;
        }
    });
    joined(vec![restores], deadline);
    let bad: Vec<String> = joined(readers, deadline).into_iter().flatten().collect();
    assert!(
        bad.is_empty(),
        "{} failed: {:?}",
        bad.len(),
        &bad[..bad.len().min(3)]
    );
}
