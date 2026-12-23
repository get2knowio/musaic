//! A process that is writing is killed; reopened, the file holds every commit
//! the process reported and no half change. The kill comes after an observed
//! line, never after a time. This is not a power cut: the system still writes
//! its cached pages (`full_disk.rs` drops them).

mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use common::{LIBRARY, NOW, fill, request, scanned};
use musaic_db_proto::{ClaimRequest, Db, Options};
use redb::backends::FileBackend;
use redb::{BackendError, StorageBackend};

const ALBUMS: usize = 60;
const CHILD: &str = "MUSAIC_PROTO_KILL_CHILD";

/// The file, with a stop inside a change: once armed, the write after
/// `left` more reports itself and never returns.
#[derive(Debug)]
struct Pausing {
    file: FileBackend,
    left: Arc<AtomicI64>,
}

impl StorageBackend for Pausing {
    fn len(&self) -> Result<u64, BackendError> {
        self.file.len()
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> Result<(), BackendError> {
        self.file.read(offset, out)
    }
    fn set_len(&self, len: u64) -> Result<(), BackendError> {
        self.file.set_len(len)
    }
    fn sync_data(&self) -> Result<(), BackendError> {
        self.file.sync_data()
    }
    fn write(&self, offset: u64, data: &[u8]) -> Result<(), BackendError> {
        if self.left.fetch_sub(1, Ordering::SeqCst) == 0 {
            say("inside");
            loop {
                std::thread::park();
            }
        }
        self.file.write(offset, data)
    }
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "@{line}").unwrap();
    out.flush().unwrap();
}

fn claim(db: &Db, i: usize) {
    let id = request(i).0;
    db.claim(&ClaimRequest {
        work_id: &id,
        principal_id: "p",
        idempotency_key: &id,
        request_digest: "r",
        lease_token_hash: "t",
        now: NOW,
    })
    .unwrap();
}

/// What the parent starts: claims in a loop, or one save that stops half way.
#[test]
fn child() {
    let Ok(task) = std::env::var(CHILD) else {
        return;
    };
    let mut parts = task.splitn(3, ':');
    let (what, quick, path) = (
        parts.next().unwrap(),
        parts.next().unwrap() == "true",
        parts.next().unwrap(),
    );
    let options = Options {
        cache_bytes: None,
        quick_repair: quick,
    };
    let left = Arc::new(AtomicI64::new(i64::MAX));
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    let backend = Pausing {
        file: FileBackend::new(file),
        left: left.clone(),
    };
    let db = Db::with_backend(backend, &options).unwrap();
    match what.strip_prefix("save-") {
        Some(writes) => {
            left.store(writes.parse().unwrap(), Ordering::SeqCst);
            db.save_snapshot(LIBRARY, "t1", "t1", &scanned(ALBUMS / 2..ALBUMS * 8))
                .unwrap();
            say("saved");
        }
        None => {
            for i in 0..ALBUMS {
                claim(&db, i);
                say(&format!("claimed {i}"));
            }
        }
    }
    loop {
        std::thread::park();
    }
}

fn start(what: &str, quick: bool, path: &Path) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["child", "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, format!("{what}:{quick}:{}", path.display()))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}

/// Kill after `lines` reports; how many there were.
fn kill_after(mut child: Child, lines: usize) -> Vec<String> {
    let mut seen = Vec::new();
    let out = BufReader::new(child.stdout.take().unwrap());
    for line in out.lines() {
        // libtest writes on the same line before the first report.
        if let Some((_, report)) = line.unwrap().split_once('@') {
            seen.push(report.to_owned());
            if seen.len() == lines {
                break;
            }
        }
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(seen.len(), lines, "the child ended early: {seen:?}");
    seen
}

fn new_catalog(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("catalog.redb");
    let db = Db::create(&path, &Options::default()).unwrap();
    fill(&db, ALBUMS);
    path
}

fn rows(db: &Db, table: &str) -> Vec<serde_json::Value> {
    db.dump()
        .unwrap()
        .into_iter()
        .find(|(name, _)| name == table)
        .unwrap()
        .1
}

/// A claim is whole: state, attempt, saved answer, audit, outbox and event.
fn whole(db: &Db, claimed_at_least: usize) {
    db.check_indexes().unwrap();
    let claimed: Vec<usize> = (0..ALBUMS)
        .filter(|&i| db.work(&request(i).0).unwrap().unwrap().state == "claimed")
        .collect();
    assert!(claimed.len() >= claimed_at_least);
    assert_eq!(claimed, (0..claimed.len()).collect::<Vec<_>>());
    for table in ["work_attempts", "work_replays"] {
        assert_eq!(rows(db, table).len(), claimed.len(), "{table}");
    }
    for table in ["delegation_audit", "delegation_outbox", "delegation_events"] {
        assert_eq!(rows(db, table).len(), ALBUMS + claimed.len(), "{table}");
    }
}

#[test]
fn every_reported_claim_survives_a_kill() {
    for quick in [false, true] {
        for lines in [1, 2, 7, 19, 33] {
            let tmp = tempfile::tempdir().unwrap();
            let path = new_catalog(tmp.path());
            let seen = kill_after(start("claim", quick, &path), lines);
            assert_eq!(seen.last().unwrap(), &format!("claimed {}", lines - 1));
            let options = Options {
                cache_bytes: None,
                quick_repair: quick,
            };
            whole(&Db::open(&path, &options).unwrap(), lines);
        }
    }
}

#[test]
fn a_save_killed_half_way_is_all_or_nothing() {
    for quick in [false, true] {
        for writes in [0, 1, 5, 20] {
            let tmp = tempfile::tempdir().unwrap();
            let path = new_catalog(tmp.path());
            let before = Db::open(&path, &Options::default())
                .unwrap()
                .dump()
                .unwrap();
            let seen = kill_after(start(&format!("save-{writes}"), quick, &path), 1);
            assert_eq!(seen, ["inside"], "the save ended before write {writes}");
            let db = Db::open(&path, &Options::default()).unwrap();
            db.check_indexes().unwrap();
            let albums = rows(&db, "albums").len();
            if albums == ALBUMS {
                assert_eq!(db.dump().unwrap(), before);
            } else {
                // Every write had been made: recovery may take the commit.
                assert_eq!(albums, ALBUMS * 8, "half a save");
                let missing = rows(&db, "albums")
                    .iter()
                    .filter(|a| a["missing_since"] == "t1")
                    .count();
                assert_eq!(missing, ALBUMS / 2);
            }
        }
    }
}
