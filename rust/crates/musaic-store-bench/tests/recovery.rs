//! How long the first open takes after a writer was killed, on the prepared
//! catalog. By hand only, after `prepare`:
//!
//! ```text
//! MUSAIC_STORE_BENCH_WORK=DIR cargo test --release -p musaic-store-bench \
//!     --test recovery -- --ignored --nocapture
//! ```
//!
//! It appends its samples to `samples.jsonl` in that folder.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use musaic_db::delegated_work::{self, Claim};
use musaic_db_proto::{ClaimRequest, Db, Options};
use musaic_store_bench::prepare::Prepared;
use musaic_store_bench::scratch::{self, CAN_EVICT, Copy};
use musaic_store_bench::stores::{Input, Workload};
use musaic_store_bench::{run, text};
use serde_json::json;

const WORK: &str = "MUSAIC_STORE_BENCH_WORK";
const CHILD: &str = "MUSAIC_STORE_BENCH_RECOVERY_CHILD";
const RUNS: usize = 15;
/// Commits made before the kill.
const CLAIMS: usize = 3;

fn options(setting: &str) -> Options {
    Options {
        cache_bytes: None,
        quick_repair: setting == "quick_repair",
    }
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "@{line}").unwrap();
    out.flush().unwrap();
}

/// What the parent starts: a few claims, then waiting to be killed.
#[test]
fn child() {
    let Ok(task) = std::env::var(CHILD) else {
        return;
    };
    let mut parts = task.splitn(3, ':');
    let (store, setting, dir) = (
        parts.next().unwrap(),
        parts.next().unwrap(),
        Path::new(parts.next().unwrap()),
    );
    let prepared = Prepared::open(Path::new(&std::env::var(WORK).unwrap())).unwrap();
    let input: Input = prepared.input(Workload::WorkChange).unwrap();
    let ids = &input.queued[..CLAIMS];
    if store == "sqlite" {
        let conn = musaic_db::open_connection(dir.join("library.db")).unwrap();
        for id in ids {
            delegated_work::claim(
                &conn,
                Claim {
                    work_id: id,
                    principal_id: &input.principal,
                    idempotency_key: id,
                    request_digest: "recovery",
                    lease_token_hash: "recovery",
                    now: input.now_ms,
                },
            )
            .unwrap()
            .unwrap();
        }
        say("ready");
        std::thread::park();
    } else {
        let db = Db::open(&dir.join("catalog.redb"), &options(setting)).unwrap();
        for id in ids {
            db.claim(&ClaimRequest {
                work_id: id,
                principal_id: &input.principal,
                idempotency_key: id,
                request_digest: "recovery",
                lease_token_hash: "recovery",
                now: input.now_ms,
            })
            .unwrap();
        }
        say("ready");
        std::thread::park();
    }
}

fn kill_a_writer(store: &str, setting: &str, dir: &Path) {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["child", "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, format!("{store}:{setting}:{}", dir.display()))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let ready = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .any(|line| line.unwrap().ends_with("@ready"));
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(ready, "the writer ended early");
}

/// The time of the first open and read, and a check that the claims are there.
fn first_open(store: &str, setting: &str, dir: &Path, first: &str) -> Result<f64, String> {
    let start = Instant::now();
    let (millis, state) = if store == "sqlite" {
        let (db, _) = musaic_db::Db::open_or_create(dir.join("library.db")).map_err(text)?;
        delegated_work::epoch(db.connection()).map_err(text)?;
        let millis = start.elapsed().as_secs_f64() * 1000.0;
        let row = delegated_work::get(db.connection(), first).map_err(text)?;
        (millis, row.map(|r| r.state))
    } else {
        let db = Db::open(&dir.join("catalog.redb"), &options(setting)).map_err(text)?;
        db.epoch().map_err(text)?;
        let millis = start.elapsed().as_secs_f64() * 1000.0;
        (millis, db.work(first).map_err(text)?.map(|w| w.state))
    };
    assert_eq!(state.as_deref(), Some("claimed"));
    Ok(millis)
}

#[test]
#[ignore = "needs a prepared catalog; run by hand"]
fn recovery_times() {
    let work = std::env::var(WORK).expect("set MUSAIC_STORE_BENCH_WORK to a prepared folder");
    let prepared = Prepared::open(Path::new(&work)).unwrap();
    let input = prepared.input(Workload::WorkChange).unwrap();
    let (commit, machine) = (run::commit(), run::machine());
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(prepared.work.join("samples.jsonl"))
        .unwrap();
    let caches: &[&str] = if CAN_EVICT {
        &["warm", "cold"]
    } else {
        &["warm"]
    };
    for &cache in caches {
        for i in 0..RUNS {
            // The stores take turns.
            for (store, setting, name) in [
                ("sqlite", "default", "library.db"),
                ("redb", "default", "catalog.redb"),
                ("redb", "quick_repair", "catalog.redb"),
            ] {
                let copy = Copy::of(&prepared.work, &prepared.master.join(name)).unwrap();
                kill_a_writer(store, setting, copy.dir());
                let path = copy.dir().join(name);
                if cache == "cold" {
                    scratch::evict(&path).unwrap();
                }
                let millis = first_open(store, setting, copy.dir(), &input.queued[0]).unwrap();
                let line = json!({
                    "workload": "recovery_open",
                    "store": store,
                    "run": i + 1,
                    "cache": cache,
                    "cache_setting": setting,
                    "connection": "per_op",
                    "millis": millis,
                    "rss_peak_kib": null,
                    "file_bytes": run::size(&path),
                    "commit": commit,
                    "machine": machine,
                });
                writeln!(file, "{line}").unwrap();
            }
        }
    }
}
