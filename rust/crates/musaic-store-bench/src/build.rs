//! `build`: clean and incremental release build times, stripped binary sizes
//! and dependency counts. Each store's crate, one minimal program each, and
//! the app, which only exists with SQLite.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime};

use serde_json::json;

use crate::{Result, scratch, text};

/// Cargo's job count, the same for every build.
const JOBS: &str = "4";

pub struct Target {
    pub target: &'static str,
    pub store: &'static str,
    /// What `cargo build` is given.
    args: &'static [&'static str],
    package: &'static str,
    /// The binary whose size is recorded.
    binary: Option<&'static str>,
    /// The source whose time stamp makes the incremental build.
    touched: &'static str,
}

pub const TARGETS: &[Target] = &[
    Target {
        target: "store-crate",
        store: "sqlite",
        args: &["-p", "musaic-db"],
        package: "musaic-db",
        binary: None,
        touched: "musaic-db/src/lib.rs",
    },
    Target {
        target: "minimal-binary",
        store: "sqlite",
        args: &[
            "-p",
            "musaic-store-bench",
            "--no-default-features",
            "--bin",
            "minimal-sqlite",
        ],
        package: "musaic-store-bench",
        binary: Some("minimal-sqlite"),
        touched: "musaic-db/src/lib.rs",
    },
    Target {
        target: "store-crate",
        store: "redb",
        args: &["-p", "musaic-db-proto"],
        package: "musaic-db-proto",
        binary: None,
        touched: "musaic-db-proto/src/lib.rs",
    },
    Target {
        target: "minimal-binary",
        store: "redb",
        args: &["-p", "musaic-db-proto", "--bin", "minimal-redb"],
        package: "musaic-db-proto",
        binary: Some("minimal-redb"),
        touched: "musaic-db-proto/src/lib.rs",
    },
    Target {
        target: "app",
        store: "sqlite",
        args: &["-p", "musaic-desktop"],
        package: "musaic-desktop",
        binary: Some("musaic-desktop"),
        touched: "musaic-db/src/lib.rs",
    },
];

fn rust_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

fn cargo() -> Command {
    let mut command = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    command.current_dir(rust_root());
    command
}

fn timed_build(target: &Target, dir: &Path) -> Result<f64> {
    let start = Instant::now();
    let done = cargo()
        .args(["build", "--release", "--locked", "--quiet", "-j", JOBS])
        .args(target.args)
        .env("CARGO_TARGET_DIR", dir)
        .status()
        .map_err(text)?;
    if !done.success() {
        return Err(format!("the build of {} failed", target.package));
    }
    Ok(start.elapsed().as_secs_f64())
}

/// How many other packages the target's package needs to run.
fn dependencies(target: &Target) -> Result<usize> {
    let mut command = cargo();
    command.args(["tree", "--locked", "--prefix", "none", "-e", "normal", "-p"]);
    command.arg(target.package);
    if target.args.contains(&"--no-default-features") {
        command.arg("--no-default-features");
    }
    let out = command.output().map_err(text)?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let names: std::collections::BTreeSet<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.split_whitespace().take(2).collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    Ok(names.len().saturating_sub(1))
}

fn stripped_size(binary: &Path) -> Result<u64> {
    let copy = binary.with_extension("stripped");
    std::fs::copy(binary, &copy).map_err(text)?;
    if !Command::new("strip")
        .arg(&copy)
        .status()
        .map_err(text)?
        .success()
    {
        return Err("strip failed".into());
    }
    Ok(std::fs::metadata(&copy).map_err(text)?.len())
}

fn one(target: &Target, dir: &Path) -> Result<serde_json::Value> {
    let _ = std::fs::remove_dir_all(dir);
    let clean = timed_build(target, dir)?;
    // The content stays; only the time stamp moves.
    let source = rust_root().join("crates").join(target.touched);
    std::fs::File::options()
        .write(true)
        .open(&source)
        .and_then(|f| f.set_modified(SystemTime::now()))
        .map_err(text)?;
    let incremental = timed_build(target, dir)?;
    let size = match target.binary {
        Some(name) => Some(stripped_size(
            &dir.join("release")
                .join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
        )?),
        None => None,
    };
    Ok(json!({
        "target": target.target,
        "store": target.store,
        "clean_build_s": clean,
        "incremental_build_s": incremental,
        "binary_bytes": size,
        "dependency_count": dependencies(target)?,
        "commit": crate::run::commit(),
    }))
}

/// Append `runs` builds of each target (or of the one named `target:store`)
/// to `builds.jsonl`. The build directory is removed afterwards.
pub fn build(work: &Path, only: Option<&str>, runs: usize) -> Result<()> {
    // Never marks a folder it did not make: `prepare` empties a marked one.
    let work = scratch::claim(work)?;
    let chosen: Vec<&Target> = TARGETS
        .iter()
        .filter(|t| only.is_none_or(|o| o == format!("{}:{}", t.target, t.store)))
        .collect();
    if chosen.is_empty() {
        return Err("refused: no such build target".into());
    }
    let dir = work.join("build-target");
    for target in chosen {
        for _ in 0..runs {
            let row = one(target, &dir)?;
            eprintln!("{row}");
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(work.join("builds.jsonl"))
                .map_err(text)?;
            writeln!(file, "{row}").map_err(text)?;
        }
        std::fs::remove_dir_all(&dir).map_err(text)?;
    }
    Ok(())
}
