//! What only reads takes no part in the work gate, so it can ask for the
//! database while a restore replaces the file: it waits for that and is
//! answered. Nothing goes to the network.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use common::hold_restore;
use musaic_app::App;
use musaic_app::ops::OpError;

type Read = fn(&App) -> Result<(), OpError>;

/// Reads of the kind the UI repeats, and one that takes a rule's lock.
const READS: [(&str, Read); 5] = [
    ("review", |app| app.ops().review().snapshot().map(drop)),
    ("automation", |app| {
        app.ops().automation().status().map(drop)
    }),
    ("cover rule", |app| {
        app.ops().cover_rule().status().map(drop)
    }),
    ("cover runs", |app| app.ops().cover_rule().runs().map(drop)),
    ("pause", |app| match app.ops().automation().pause() {
        // Never activated.
        Err(OpError::Conflict { .. }) => Ok(()),
        other => other.map(drop),
    }),
];

/// Ends the readers however the restores end, a failed one's panic included.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Join `thread`, passing a panic on, or fail once `deadline` is over: a thread
/// that hangs is left behind, not waited for.
fn joined<T>(what: &str, thread: JoinHandle<T>, deadline: Instant) -> T {
    while !thread.is_finished() {
        assert!(Instant::now() < deadline, "{what}: hangs");
        std::thread::sleep(Duration::from_millis(5));
    }
    thread
        .join()
        .unwrap_or_else(|p| std::panic::resume_unwind(p))
}

#[test]
fn reads_repeated_through_restores_are_all_answered() {
    let deadline = Instant::now() + Duration::from_secs(120);
    let (app, _scratch) = common::app_with(|b| b);
    let made = {
        // Whatever started with the app is over.
        drop(hold_restore(&app));
        app.ops().database().create_snapshot().unwrap()
    };
    let stop = Arc::new(AtomicBool::new(false));
    let readers = READS.map(|(name, read)| {
        let (app, stop) = (app.clone(), Arc::clone(&stop));
        let reader = std::thread::spawn(move || {
            let mut failed = Vec::new();
            while !stop.load(Ordering::SeqCst) {
                if let Err(e) = read(&app) {
                    failed.push(format!("{name}: {e:?}"));
                }
            }
            failed
        });
        (name, reader)
    });
    let restores = std::thread::spawn({
        let app = app.clone();
        move || {
            let _stop = Stop(stop);
            let mut done = 0;
            while done < 15 {
                match app.ops().database().restore_snapshot(&made.filename) {
                    Ok(_) => done += 1,
                    Err(OpError::Busy { .. }) => {
                        assert!(Instant::now() < deadline, "busy after {done} restores");
                        std::thread::yield_now();
                    }
                    Err(e) => panic!("after {done} restores: {e:?}"),
                }
            }
        }
    });
    joined("the restores", restores, deadline);
    let failed: Vec<String> = readers
        .into_iter()
        .flat_map(|(name, reader)| joined(name, reader, deadline))
        .collect();
    assert!(
        failed.is_empty(),
        "{} failed: {:?}",
        failed.len(),
        &failed[..1]
    );
}

/// A read that has a connection when a restore begins and asks for another is
/// answered, and the restore does not wait its time out for it.
#[test]
fn a_restore_does_not_wait_for_a_read_that_waits_for_it() {
    let deadline = Instant::now() + Duration::from_secs(60);
    let (app, _scratch) = common::app_with(|b| b);
    let made = {
        drop(hold_restore(&app));
        app.ops().database().create_snapshot().unwrap()
    };
    let (opened, is_open) = std::sync::mpsc::channel();
    let (closed, all_closed) = std::sync::mpsc::channel();
    let reader = std::thread::spawn({
        let app = app.clone();
        move || {
            let first = musaic_db::open_connection(app.db_path()).unwrap();
            opened.send(()).unwrap();
            // For the restore to reach its wait.
            std::thread::sleep(Duration::from_millis(500));
            // Opens more of its own.
            app.ops().automation().status().unwrap();
            // Gone when the restore did not wait: reported below.
            let _ = closed.send(());
            drop(first);
        }
    });
    is_open.recv().unwrap();
    let restore = std::thread::spawn({
        let app = app.clone();
        move || {
            let restored = app.ops().database().restore_snapshot(&made.filename);
            (restored.map(drop), all_closed.try_recv().is_ok())
        }
    });
    joined("the read", reader, deadline);
    let (restored, waited) = joined("the restore", restore, deadline);
    restored.unwrap();
    assert!(waited, "the file was replaced under an open connection");
}
