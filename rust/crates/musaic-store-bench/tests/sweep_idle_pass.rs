//! How long a pass of the background check sweep takes that finds nothing to
//! do, on the prepared catalog of the store measurement
//! (`scripts/bench/store/README.md`). By hand only; it applies no threshold.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use musaic_checks::inputs::{album_check_digest, album_digests, library_check_digest, plan_stale};
use musaic_checks::{CheckCtx, CheckEnv, Granularity, Resolution, ResolutionSource};
use musaic_db::check_inputs::{self, LIBRARY_ROW};
use musaic_services::check_sweep::{CheckSweeper, SweepDeps};
use musaic_services::host_log::HostLog;
use rusqlite::Connection;

const WARM_UP: usize = 3;
const RUNS: usize = 25;

struct Unused;

impl ResolutionSource for Unused {
    fn resolve(&self, _: &Connection, _: &str) -> Result<Resolution, String> {
        Err("nothing is stale, so nothing is looked up".into())
    }
}

struct Lines;

impl HostLog for Lines {
    fn info(&self, _: &str, m: &str) {
        println!("{m}");
    }
    fn warn(&self, _: &str, m: &str) {
        println!("{m}");
    }
    fn error(&self, _: &str, m: &str) {
        panic!("{m}");
    }
}

/// The time the calling thread spent on a processor (Linux only).
fn cpu() -> Option<Duration> {
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    let nanos = stat.split_whitespace().next()?.parse().ok()?;
    Some(Duration::from_nanos(nanos))
}

fn say(what: &str, mut of: Vec<Duration>) {
    of.sort();
    if let (Some(median), Some(worst)) = (of.get(of.len() / 2), of.last()) {
        println!("{what:<34} median {median:>10.1?}   worst {worst:>10.1?}");
    }
}

fn measure(what: &str, mut work: impl FnMut()) {
    let (mut wall, mut on_cpu) = (Vec::new(), Vec::new());
    for run in 0..WARM_UP + RUNS {
        let (at, before) = (Instant::now(), cpu());
        work();
        if run >= WARM_UP {
            wall.push(at.elapsed());
            on_cpu.extend(cpu().zip(before).map(|(now, then)| now - then));
        }
    }
    say(&format!("{what}, wall"), wall);
    say(&format!("{what}, cpu"), on_cpu);
}

/// Record every check as having run against the catalog as it is.
fn finish_every_check(conn: &Connection, env: &CheckEnv, library: &str) {
    let bases = album_digests(conn, library, None).unwrap();
    let at = musaic_db::backup::iso_seconds(SystemTime::now());
    for check in env.registry.iter() {
        let id = check.meta().id;
        let extras = check.input_extras(&CheckCtx::new(conn, env)).unwrap();
        let rows: Vec<(String, String)> = match check.granularity() {
            Granularity::Album => (bases.iter())
                .map(|(album, base)| (album.clone(), album_check_digest(id, &extras, base)))
                .collect(),
            Granularity::Library => vec![(
                LIBRARY_ROW.into(),
                library_check_digest(id, &extras, &bases),
            )],
        };
        check_inputs::record(conn, id, library, &rows, &at).unwrap();
    }
}

fn sweep_passes(db: &Path, env: &CheckEnv, folder: &str) {
    let opened = Arc::new(AtomicUsize::new(0));
    let sweeper = CheckSweeper::new();
    let (path, count, folder) = (db.to_owned(), opened.clone(), folder.to_owned());
    sweeper.start(SweepDeps {
        open_db: Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            musaic_db::open_connection(&path).map_err(|e| e.to_string())
        }),
        library_dir: Arc::new(move || Some(folder.clone())),
        env: env.clone(),
        busy: Arc::new(|| false),
        now: Arc::new(SystemTime::now),
        log: Arc::new(Lines),
        settle: Duration::ZERO,
        network: true,
        refresh_tick: Duration::from_secs(3600),
    });
    let rest = || {
        while sweeper.at_rest().is_none() {
            std::thread::sleep(Duration::from_micros(100));
        }
    };
    rest();
    let before = opened.load(Ordering::SeqCst);
    let mut wall = Vec::new();
    for run in 0..WARM_UP + RUNS {
        let at = Instant::now();
        sweeper.wake();
        rest();
        if run >= WARM_UP {
            wall.push(at.elapsed());
        }
    }
    assert_eq!(opened.load(Ordering::SeqCst), before + WARM_UP + RUNS);
    say("a whole pass from its wake, wall", wall);
    assert!(sweeper.stop_within(Duration::from_secs(60)));
}

#[test]
#[ignore = "a measurement: needs MUSAIC_STORE_BENCH_WORK, a folder `prepare` made"]
fn a_pass_that_finds_nothing_to_do() {
    let work = std::env::var_os("MUSAIC_STORE_BENCH_WORK").expect("MUSAIC_STORE_BENCH_WORK");
    let work = PathBuf::from(work);
    let tmp = tempfile::tempdir_in(&work).unwrap();
    let db = tmp.path().join("library.db");
    std::fs::copy(work.join("catalog").join("library.db"), &db).unwrap();
    let conn = musaic_db::open_connection(&db).unwrap();
    let library: String = conn
        .query_row("SELECT path FROM libraries", [], |r| r.get(0))
        .unwrap();
    let env = CheckEnv::new(Arc::new(Unused));
    finish_every_check(&conn, &env, &library);
    assert_eq!(
        plan_stale(&conn, &env, &library, SystemTime::now()).unwrap(),
        []
    );
    let (albums, bytes): (i64, i64) = conn
        .query_row(
            "SELECT COUNT(*), SUM(length(track_artists_json)) FROM albums",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    println!("{albums} albums, {bytes} bytes of track artists, {RUNS} runs");

    measure("prune_orphans", || {
        check_inputs::prune_orphans(&conn).unwrap();
    });
    measure("album_digests", || {
        album_digests(&conn, &library, None).unwrap();
    });
    measure("plan_stale", || {
        plan_stale(&conn, &env, &library, SystemTime::now()).unwrap();
    });
    drop(conn);
    sweep_passes(&db, &env, &library);
}
