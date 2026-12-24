//! `run`: equal answers first, then the samples.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::canonical::difference;
use crate::prepare::{read_json, write_json};
use crate::scratch::{self, CAN_EVICT, Copy};
use crate::stores::{Fresh, Input, Store, Workload, catalog};
use crate::{Result, text};

pub const WARMUPS: usize = 3;

/// The answer of one sample of `workload` on a fresh copy of the catalog in
/// `master`: what is compared before any time counts.
pub fn answer(
    store: &mut dyn Store,
    workload: Workload,
    input: &Input,
    work: &Path,
    master: &Path,
) -> Result<Value> {
    let copy = Copy::of(work, &catalog(store, master))?;
    store.before_sample(workload, copy.dir())?;
    let connection = store.connections(workload)[0];
    store.start(workload, copy.dir(), connection)?;
    let measured = store.sample(workload, input, copy.dir(), 0)?;
    // Closed first: a store may lock its file, and reading it for comparison
    // opens it again.
    store.stop();
    (measured.answer)()
}

/// Whether `store` answers `workload` as the reference does.
pub fn check(
    store: &mut dyn Store,
    workload: Workload,
    input: &Input,
    work: &Path,
    master: &Path,
    reference: &Value,
) -> Result<()> {
    let found = answer(store, workload, input, work, master)?;
    match difference(reference, &found) {
        None => Ok(()),
        Some(at) => Err(format!("the answers differ: {at}")),
    }
}

/// The samples of one workload on one store: each connection state, warm and
/// (where the cache can be dropped) cold, `WARMUPS` then `runs`.
pub fn measure(
    store: &mut dyn Store,
    workload: Workload,
    input: &Input,
    work: &Path,
    master: &Path,
    runs: usize,
) -> Result<Vec<Value>> {
    let master = catalog(store, master);
    let caches: &[&str] = if CAN_EVICT {
        &["warm", "cold"]
    } else {
        eprintln!("{}: no cold runs on this system", workload.id());
        &["warm"]
    };
    let mut out = Vec::new();
    for &connection in store.connections(workload) {
        for &cache in caches {
            let cold = cache == "cold";
            let mut copy = Copy::of(work, &master)?;
            let mut started = false;
            for i in 0..WARMUPS + runs {
                if workload.fresh() == Fresh::Sample || (workload.fresh() == Fresh::No && i == 0) {
                    store.stop();
                    started = false;
                    if i > 0 {
                        copy = Copy::of(work, &master)?;
                    }
                }
                if cold {
                    store.stop();
                    started = false;
                }
                if !started {
                    store.before_sample(workload, copy.dir())?;
                    if cold {
                        scratch::evict(&catalog(store, copy.dir()))?;
                    }
                    store.start(workload, copy.dir(), connection)?;
                    started = true;
                }
                let measured = store.sample(workload, input, copy.dir(), i)?;
                let millis = measured.millis;
                drop(measured);
                if i >= WARMUPS {
                    out.push(json!({
                        "workload": workload.id(),
                        "store": store.name(),
                        "run": i - WARMUPS + 1,
                        "cache": cache,
                        "connection": connection.id(),
                        "millis": millis,
                        "file_bytes": size(&catalog(store, copy.dir())),
                    }));
                }
            }
            store.stop();
        }
    }
    Ok(out)
}

/// The file and its write-ahead log.
pub fn size(path: &Path) -> u64 {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    [path.to_path_buf(), PathBuf::from(wal)]
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum()
}

/// The size of the catalog as built and after compaction.
pub fn sizes(store: &mut dyn Store, work: &Path, master: &Path) -> Result<Value> {
    let master = catalog(store, master);
    let copy = Copy::of(work, &master)?;
    let path = catalog(store, copy.dir());
    let closed = size(&path);
    store.compact(&path)?;
    Ok(json!({ "file_bytes": closed, "file_bytes_compacted": size(&path) }))
}

/// The process's peak resident memory (Linux).
pub fn peak_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    line.trim().trim_end_matches(" kB").trim().parse().ok()
}

/// One workload of a run: compare, then measure.
pub trait Job {
    /// The store and setting, to say whose answers failed.
    fn label(&self) -> String;
    fn check(&mut self, workload: Workload) -> Result<()>;
    fn measure(&mut self, workload: Workload) -> Result<Vec<Value>>;
}

/// A workload on one store and setting, as failures are recorded.
pub fn entry(workload: &str, label: &str) -> String {
    format!("{workload} ({label})")
}

/// Put the outcome of the entry `name` on record in `failed.json`. A series may
/// be taken in several calls, so the failures of other entries stay.
pub fn record(work: &Path, name: &str, failed: bool) -> Result<()> {
    let path = work.join("failed.json");
    let mut held: Vec<String> = read_json(&path)
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    held.retain(|n| n != name);
    if failed {
        held.push(name.to_owned());
    }
    write_json(&path, &json!(held))
}

/// Each workload in turn on each job (one per store and setting, so the
/// stores alternate). A workload whose answers differ, or that fails, is
/// reported and gets no sample; the others are still measured. Each outcome is
/// in `samples.jsonl` or `failed.json` before the next job starts, so a call
/// that is cut off loses none. Returns what failed, as [`entry`] names it.
pub fn all(
    workloads: &[Workload],
    jobs: &mut [Box<dyn Job + '_>],
    work: &Path,
) -> Result<Vec<String>> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(work.join("samples.jsonl"))
        .map_err(text)?;
    let mut failed = Vec::new();
    for &workload in workloads {
        for job in jobs.iter_mut() {
            let name = entry(workload.id(), &job.label());
            match job.check(workload).and_then(|()| job.measure(workload)) {
                Ok(lines) => {
                    eprintln!("{name}: equal, {} samples", lines.len());
                    for line in lines {
                        writeln!(file, "{line}").map_err(text)?;
                    }
                    record(work, &name, false)?;
                }
                Err(why) => {
                    eprintln!("{name}: FAILED, not timed: {why}");
                    record(work, &name, true)?;
                    failed.push(name);
                }
            }
        }
    }
    Ok(failed)
}

/// What decides the code that is measured, from `rust/`.
const SOURCES: [&str; 4] = ["crates", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml"];

/// The commit of the sources measured, with a digest of what is not committed.
pub fn commit() -> String {
    commit_of(&crate::build::rust_root())
}

/// [`commit`] of the workspace at `rust`. The digest is of every change to
/// `SOURCES`, so that no two variants of the store share a name.
fn commit_of(rust: &Path) -> String {
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(rust)
            .args(args)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let on_sources = |args: &[&str]| git(&[args, &["--"], &SOURCES].concat());
    let (Some(head), Some(changed), Some(new)) = (
        git(&["rev-parse", "--short", "HEAD"]),
        on_sources(&["diff", "HEAD", "--binary", "--no-color", "--no-ext-diff"]),
        on_sources(&["ls-files", "--others", "--exclude-standard", "-z"]),
    ) else {
        return "unknown".into();
    };
    let head = head.trim();
    if changed.is_empty() && new.is_empty() {
        return head.to_owned();
    }
    let mut parts = vec![changed];
    for name in new.split('\0').filter(|n| !n.is_empty()) {
        let data = std::fs::read(rust.join(name)).unwrap_or_default();
        parts.push(name.to_owned());
        parts.push(String::from_utf8_lossy(&data).into_owned());
    }
    let digest = crate::canonical::digest(parts.iter().map(String::as_str));
    format!("{head}+uncommitted-{digest}")
}

/// The measuring machine, without its name.
pub fn machine() -> String {
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    let processor = read("/proc/cpuinfo")
        .lines()
        .find_map(|l| l.strip_prefix("model name"))
        .map(|l| l.trim_start_matches([' ', '\t', ':']).to_owned());
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    let kernel = read("/proc/sys/kernel/osrelease");
    format!(
        "{cores}x {}, {} {}",
        processor.unwrap_or_else(|| std::env::consts::ARCH.to_owned()),
        std::env::consts::OS,
        kernel.trim()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_uncommitted_variant_of_the_sources_has_its_own_name() {
        let tmp = tempfile::tempdir().unwrap();
        let rust = tmp.path();
        let git = |args: &[&str]| {
            let done = std::process::Command::new("git")
                .arg("-C")
                .arg(rust)
                .args(["-c", "user.name=t", "-c", "user.email=t@example.org"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                // Set when the tests run from a hook: another repository.
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env_remove("GIT_INDEX_FILE")
                .output()
                .unwrap();
            assert!(done.status.success(), "{args:?}");
        };
        let store = rust.join("crates/musaic-db/src");
        std::fs::create_dir_all(&store).unwrap();
        let write = |path: &Path, text: &str| std::fs::write(path, text).unwrap();
        write(&store.join("lib.rs"), "// one\n");
        write(&rust.join("Cargo.toml"), "[workspace]\n");
        git(&["init", "--quiet"]);
        git(&["add", "."]);
        git(&["commit", "--quiet", "-m", "one"]);

        let clean = commit_of(rust);
        assert!(!clean.contains("uncommitted"), "{clean}");
        // What is measured is not touched by another file.
        write(&rust.join("notes.txt"), "beside");
        assert_eq!(commit_of(rust), clean);

        let mut names = vec![clean];
        for (path, text) in [
            (store.join("lib.rs"), "// two\n"),
            (store.join("lib.rs"), "// three\n"),
            (rust.join("Cargo.toml"), "[workspace]\n# two\n"),
            (store.join("new.rs"), "// new\n"),
            (store.join("new.rs"), "// newer\n"),
        ] {
            write(&path, text);
            let name = commit_of(rust);
            assert!(!names.contains(&name), "{} changed: {name}", path.display());
            names.push(name);
        }
    }
}
