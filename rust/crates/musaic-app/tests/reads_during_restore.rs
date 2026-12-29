//! What only reads takes no part in the work gate, so it can ask for the
//! database while a restore replaces the file: it waits for that and is
//! answered. Nothing goes to the network.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use common::hold_restore;
use musaic_app::App;
use musaic_app::ops::OpError;
use musaic_net::{Request, Response, Transport, TransportError};
use musaic_services::gate::Busy;
use musaic_services::production::Network;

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

/// A connection that stays open refuses the restore with a reason of its own,
/// and everything is as before: the data, what is in the folder, and who may
/// ask next.
#[test]
fn a_restore_with_the_database_in_use_is_refused_and_can_be_asked_for_again() {
    let deadline = Instant::now() + Duration::from_secs(120);
    let (app, scratch) = common::app_with(|b| b);
    drop(hold_restore(&app));
    let made = app.ops().database().create_snapshot().unwrap();
    let held = musaic_db::open_connection(app.db_path()).unwrap();
    held.execute(
        "INSERT INTO settings(key, value) VALUES ('marker', 'after')",
        [],
    )
    .unwrap();
    let marker = |app: &App| {
        let conn = musaic_db::open_connection(app.db_path()).unwrap();
        musaic_db::settings::get_raw(&conn, "marker").unwrap()
    };
    let asides = || {
        std::fs::read_dir(&scratch.config)
            .unwrap()
            .filter(|e| {
                let name = e.as_ref().unwrap().file_name();
                name.to_string_lossy().contains(".bak-")
            })
            .count()
    };
    let restore = std::thread::spawn({
        let (app, name) = (app.clone(), made.filename.clone());
        move || app.ops().database().restore_snapshot(&name)
    });
    match joined("the restore", restore, deadline) {
        Err(OpError::Busy { reason, message }) => {
            assert_eq!(reason, Busy::DatabaseInUse);
            assert_eq!(message, Busy::DatabaseInUse.detail());
        }
        other => panic!("{:?}", other.map(drop)),
    }
    assert_eq!(marker(&app).as_deref(), Some("after"));
    assert_eq!(asides(), 0);
    assert_eq!(app.gate().snapshot(), (0, false));

    drop(held);
    app.ops()
        .database()
        .restore_snapshot(&made.filename)
        .unwrap();
    assert_eq!(marker(&app), None);
    assert_eq!(asides(), 1);
}

type Restore = Arc<Mutex<Option<(App, String)>>>;

/// A service that takes its time: a restore begins and ends before it answers.
struct Slow(Restore, Arc<Mutex<Option<Result<(), OpError>>>>);

impl Transport for Slow {
    fn send(&self, _: &Request) -> Result<Response, TransportError> {
        if let Some((app, snapshot)) = self.0.lock().unwrap().take() {
            let restored = app.ops().database().restore_snapshot(&snapshot);
            *self.1.lock().unwrap() = Some(restored.map(drop));
        }
        Ok(Response {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        })
    }
}

/// The name of a recording is asked of MusicBrainz, which can take longer than
/// a restore waits: no connection is held over it.
#[test]
fn a_restore_does_not_wait_for_a_request() {
    let (restore, restored) = (Restore::default(), Arc::default());
    let slow = Arc::new(Slow(Arc::clone(&restore), Arc::clone(&restored)));
    let (app, _scratch) = common::app_with(|b| b.network(Network::Live(slow)));
    drop(hold_restore(&app));
    let finding = {
        let conn = musaic_db::open_connection(app.db_path()).unwrap();
        conn.execute(
            "INSERT INTO check_findings
                 (check_id, summary, detail_json, first_seen_at, last_seen_at)
             VALUES ('duplicate-tracks', 's', ?1, 't', 't')",
            [r#"{"recording_mbid": "11111111-2222-4333-8444-555555555555"}"#],
        )
        .unwrap();
        conn.last_insert_rowid()
    };
    let made = app.ops().database().create_snapshot().unwrap();
    *restore.lock().unwrap() = Some((app.clone(), made.filename));
    app.ops().checks().duplicate_canonical(finding).unwrap();
    let restored = restored.lock().unwrap().take();
    restored.expect("nothing was asked for").unwrap();
}

/// Keeps its first file until told to go on, and takes a moment for each.
#[derive(Default)]
struct Unhurried {
    go: Arc<AtomicBool>,
    has_a_file: AtomicBool,
}

impl musaic_services::fingerprint::Fingerprinter for Unhurried {
    fn fingerprint(&self, _: &std::path::Path) -> Result<(String, u64), String> {
        self.has_a_file.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(60);
        while !self.go.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(20));
        Ok(("AQAAstub".into(), 3))
    }
    fn implementation(&self) -> &str {
        musaic_db::FINGERPRINT_IMPL_RUST
    }
}

/// Ends the files in hand however a test ends.
struct Go(Arc<AtomicBool>);

impl Drop for Go {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// An app whose fingerprinting keeps its first file, and how it goes on.
fn fingerprinting() -> (App, common::Scratch, Go) {
    let slow = Arc::new(Unhurried::default());
    let go = Go(Arc::clone(&slow.go));
    let (app, scratch) = common::app_with(|b| {
        let slow = slow.clone();
        b.fingerprinting(musaic_services::production::Fingerprinting::Local(slow))
            .pool_sleeper(Arc::new(common::NoSleep))
    });
    common::configure(&app, &scratch);
    assert!(common::scan(&app, false).count() > 2);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !slow.has_a_file.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "no pass began");
        std::thread::sleep(Duration::from_millis(5));
    }
    (app, scratch, go)
}

fn snapshot(app: &App, deadline: Instant) -> String {
    loop {
        match app.ops().database().create_snapshot() {
            Ok(made) => return made.filename,
            Err(e) => assert!(Instant::now() < deadline, "{e:?}"),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Make a restore while a fingerprinting pass has a file in hand, which ends
/// that pass, and wait until a pass after it has finished.
fn restore_and_finish(
    app: &App,
    go: &Go,
    deadline: Instant,
    restore: impl Fn(&App) -> Result<(), OpError> + Send + 'static,
) -> Result<(), OpError> {
    assert!(app.pool().is_running());
    let thread = std::thread::spawn({
        let app = app.clone();
        move || loop {
            match restore(&app) {
                // What the scan left to do is not over.
                Err(OpError::Busy {
                    reason: Busy::WorkRunning,
                    ..
                }) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                ended => return ended,
            }
        }
    });
    while !app.pool().is_paused() {
        assert!(Instant::now() < deadline, "no restore began");
        assert!(!thread.is_finished(), "the pass was not stopped");
        std::thread::yield_now();
    }
    // The restore waits for the file in hand.
    go.0.store(true, Ordering::SeqCst);
    let ended = joined("the restore", thread, deadline);
    common::wait_for_fingerprints(app);
    ended
}

/// How many Present albums have tracks the library database holds no
/// fingerprint for, and how many albums there are.
fn unfingerprinted(app: &App) -> (i64, i64) {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    conn.query_row(
        "SELECT COALESCE(SUM(track_count >
                    (SELECT COUNT(*) FROM track_fingerprints f WHERE f.album_id = a.id)), 0),
                COUNT(*) FROM albums a WHERE missing_since IS NULL",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

/// The fingerprinting a restore stops goes on when the restore is refused.
#[test]
fn a_refused_restore_lets_the_fingerprinting_go_on() {
    let deadline = Instant::now() + Duration::from_secs(120);
    let (app, _scratch, go) = fingerprinting();
    let made = snapshot(&app, deadline);
    let held = musaic_db::open_connection(app.db_path()).unwrap();
    let refused = restore_and_finish(&app, &go, deadline, move |app| {
        app.ops().database().restore_snapshot(&made).map(drop)
    });
    assert!(matches!(
        refused,
        Err(OpError::Busy {
            reason: Busy::DatabaseInUse,
            ..
        })
    ));
    assert_eq!(unfingerprinted(&app).0, 0);
    drop(held);
}

/// And when another program is what has the database open.
#[test]
fn a_restore_refused_for_another_program_lets_the_fingerprinting_go_on() {
    let deadline = Instant::now() + Duration::from_secs(120);
    let (app, _scratch, go) = fingerprinting();
    let made = snapshot(&app, deadline);
    let foreign = rusqlite::Connection::open(app.db_path()).unwrap();
    let albums = |c: &rusqlite::Connection| -> i64 {
        c.query_row("SELECT COUNT(*) FROM albums", [], |r| r.get(0))
            .unwrap()
    };
    let before = albums(&foreign);
    let name = made.clone();
    let refused = restore_and_finish(&app, &go, deadline, move |app| {
        app.ops().database().restore_snapshot(&name).map(drop)
    });
    match refused {
        Err(OpError::Busy { reason, message }) => {
            assert_eq!(reason, Busy::DatabaseInUse);
            assert_eq!(message, Busy::DatabaseInUse.detail());
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(unfingerprinted(&app), (0, before));
    assert_eq!(albums(&foreign), before);

    drop(foreign);
    drop(hold_restore(&app));
    app.ops().database().restore_snapshot(&made).unwrap();
}

/// What is not a backup, or not there, is rejected, and the pass that was
/// stopped for it runs again.
#[test]
fn a_rejected_restore_lets_the_fingerprinting_go_on() {
    type Attempt = fn(&App) -> Result<(), OpError>;
    let attempts: [(&str, Attempt); 4] = [
        ("not a database", |app| {
            let file = app.config_dir().join("letter.txt");
            std::fs::write(&file, "Dear collector, this is no database.").unwrap();
            app.ops().database().restore_from(&file).map(drop)
        }),
        ("of a newer build", |app| {
            let file = app.config_dir().join("newer.db");
            let _ = std::fs::remove_file(&file);
            let conn = rusqlite::Connection::open(&file).unwrap();
            conn.execute_batch(
                "CREATE TABLE albums (x); CREATE TABLE libraries (x);
                 CREATE TABLE schema_version (version); INSERT INTO schema_version VALUES (9999)",
            )
            .unwrap();
            drop(conn);
            app.ops().database().restore_from(&file).map(drop)
        }),
        ("not to be upgraded", |app| {
            let file = app.config_dir().join("older.db");
            let _ = std::fs::remove_file(&file);
            let conn = rusqlite::Connection::open(&file).unwrap();
            conn.execute_batch(
                "CREATE TABLE albums (x); CREATE TABLE libraries (x);
                 CREATE TABLE schema_version (version); INSERT INTO schema_version VALUES (20)",
            )
            .unwrap();
            drop(conn);
            app.ops().database().restore_from(&file).map(drop)
        }),
        ("no such snapshot", |app| {
            let name = "library-20300101-000000Z-v31.db";
            app.ops().database().restore_snapshot(name).map(drop)
        }),
    ];
    for (what, attempt) in attempts {
        let deadline = Instant::now() + Duration::from_secs(120);
        let (app, _scratch, go) = fingerprinting();
        let rejected = restore_and_finish(&app, &go, deadline, attempt);
        assert!(
            matches!(rejected, Err(OpError::Rejected { .. })),
            "{what}: {rejected:?}"
        );
        let (left, albums) = unfingerprinted(&app);
        assert!(left == 0 && albums > 2, "{what}: {left} of {albums}");
    }
}

/// After a restore the pass is over the restored database's albums, here ones
/// the replaced database no longer had.
#[test]
fn a_restore_lets_the_fingerprinting_go_on_in_the_restored_database() {
    let deadline = Instant::now() + Duration::from_secs(120);
    let (app, _scratch, go) = fingerprinting();
    let made = snapshot(&app, deadline);
    let albums = unfingerprinted(&app).1;
    musaic_db::open_connection(app.db_path())
        .unwrap()
        .execute("UPDATE albums SET missing_since = 't'", [])
        .unwrap();
    restore_and_finish(&app, &go, deadline, move |app| {
        app.ops().database().restore_snapshot(&made).map(drop)
    })
    .unwrap();
    assert!(albums > 2);
    assert_eq!(unfingerprinted(&app), (0, albums));
}

/// Also when the pass had finished before: the older database that comes back
/// has not what it stored.
#[test]
fn a_restore_fingerprints_what_the_restored_database_lacks() {
    let deadline = Instant::now() + Duration::from_secs(120);
    let (app, _scratch, go) = fingerprinting();
    let made = snapshot(&app, deadline);
    go.0.store(true, Ordering::SeqCst);
    common::wait_for_fingerprints(&app);
    let (left, albums) = unfingerprinted(&app);
    assert_eq!(left, 0);
    drop(hold_restore(&app));
    app.ops().database().restore_snapshot(&made).unwrap();
    // Asked for before the restore answered, so this is not the first pass's end.
    common::wait_for_fingerprints(&app);
    assert_eq!(unfingerprinted(&app), (0, albums));
}
