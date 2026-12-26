//! What only reads takes no part in the work gate, so it can ask for the
//! database while a restore replaces the file: it waits for that and is
//! answered. Nothing goes to the network.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};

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

#[test]
fn reads_repeated_through_restores_are_all_answered() {
    let (app, _scratch) = common::app_with(|b| b);
    let made = {
        // Whatever started with the app is over.
        drop(hold_restore(&app));
        app.ops().database().create_snapshot().unwrap()
    };
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let readers: Vec<_> = READS
            .iter()
            .map(|(name, read)| {
                let (app, stop) = (&app, &stop);
                s.spawn(move || {
                    let mut failed = Vec::new();
                    while !stop.load(Ordering::SeqCst) {
                        if let Err(e) = read(app) {
                            failed.push(format!("{name}: {e:?}"));
                        }
                    }
                    failed
                })
            })
            .collect();
        let mut done = 0;
        while done < 15 {
            match app.ops().database().restore_snapshot(&made.filename) {
                Ok(_) => done += 1,
                Err(OpError::Busy { .. }) => std::thread::yield_now(),
                Err(e) => panic!("{e:?}"),
            }
        }
        stop.store(true, Ordering::SeqCst);
        let failed: Vec<_> = readers
            .into_iter()
            .flat_map(|r| r.join().unwrap())
            .collect();
        assert!(
            failed.is_empty(),
            "{} failed: {:?}",
            failed.len(),
            &failed[..1]
        );
    });
}
