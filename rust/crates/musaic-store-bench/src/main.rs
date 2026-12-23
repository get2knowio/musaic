//! The command line. It takes `prepare`, `run`, `build` and `summary` and
//! refuses anything else. `run` starts one child process of itself per
//! workload, store and setting, so that each has its own peak memory.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::SystemTime;

use musaic_db_proto::Options;
use musaic_store_bench::prepare::{Prepared, write_json};
use musaic_store_bench::run::{self, Job};
use musaic_store_bench::stores::{Store, Workload, redb::Redb, sqlite::Sqlite};
use musaic_store_bench::{Result, build, prepare, scratch, summary, text};
use serde_json::{Value, json};

/// Set in a child: `check:<workload>:<store>:<setting>` or `measure:...`.
const CHILD: &str = "MUSAIC_STORE_BENCH_CHILD";

const USAGE: &str = "usage:
  musaic-store-bench prepare --library DIR --work DIR
  musaic-store-bench run --work DIR --store sqlite|redb|both|redb-quick-repair --runs N [--workloads A,B]
  musaic-store-bench build --work DIR [--only TARGET:STORE] [--runs N]
  musaic-store-bench summary --work DIR";

fn options<'a>(args: &'a [String], known: &[&str]) -> Result<Vec<Option<&'a str>>> {
    let mut out = vec![None; known.len()];
    let mut args = args.iter();
    while let Some(name) = args.next() {
        let at = known
            .iter()
            .position(|k| k == name)
            .ok_or_else(|| format!("unknown option {name}\n{USAGE}"))?;
        let value = args
            .next()
            .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))?;
        out[at] = Some(value.as_str());
    }
    Ok(out)
}

fn needed<'a>(value: Option<&'a str>, name: &str) -> Result<&'a str> {
    value.ok_or_else(|| format!("{name} is needed\n{USAGE}"))
}

fn number(value: &str) -> Result<usize> {
    value
        .parse()
        .map_err(|_| format!("{value} is not a number"))
}

/// The stores and settings a `--store` value stands for, in the order they
/// take turns.
fn settings(store: &str) -> Result<Vec<(&'static str, &'static str)>> {
    const SQLITE: (&str, &str) = ("sqlite", "default");
    const REDB: [(&str, &str); 2] = [("redb", "default"), ("redb", "64MiB")];
    match store {
        "sqlite" => Ok(vec![SQLITE]),
        "redb" => Ok(REDB.to_vec()),
        "both" => Ok([SQLITE].into_iter().chain(REDB).collect()),
        "redb-quick-repair" => Ok(vec![("redb", "quick_repair")]),
        other => Err(format!("unknown store {other}\n{USAGE}")),
    }
}

fn store_of(name: &str, setting: &str) -> Result<Box<dyn Store>> {
    let options = match setting {
        "64MiB" => Options {
            cache_bytes: Some(64 * 1024 * 1024),
            quick_repair: false,
        },
        "quick_repair" => Options {
            cache_bytes: None,
            quick_repair: true,
        },
        _ => Options::default(),
    };
    match name {
        "sqlite" => Ok(Box::new(Sqlite::default())),
        "redb" => Ok(Box::new(Redb::with(options))),
        other => Err(format!("unknown store {other}")),
    }
}

/// A job that runs each half in a child process.
struct Child {
    work: PathBuf,
    store: &'static str,
    setting: &'static str,
    runs: usize,
    commit: String,
    machine: String,
}

impl Child {
    fn start(&self, role: &str, workload: Workload) -> Result<String> {
        let out = Command::new(std::env::current_exe().map_err(text)?)
            .args(["run", "--store", "both", "--runs"])
            .arg(self.runs.to_string())
            .arg("--work")
            .arg(&self.work)
            .env(
                CHILD,
                format!("{role}:{}:{}:{}", workload.id(), self.store, self.setting),
            )
            .output()
            .map_err(text)?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

impl Job for Child {
    fn label(&self) -> String {
        format!("{}, {}", self.store, self.setting)
    }

    fn check(&mut self, workload: Workload) -> Result<()> {
        self.start("check", workload).map(drop)
    }

    fn measure(&mut self, workload: Workload) -> Result<Vec<Value>> {
        let out = self.start("measure", workload)?;
        let at = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        out.lines()
            .map(|line| {
                let mut sample: Value = serde_json::from_str(line).map_err(text)?;
                sample["cache_setting"] = json!(self.setting);
                sample["commit"] = json!(self.commit);
                sample["machine"] = json!(self.machine);
                sample["at_unix"] = json!(at);
                Ok(sample)
            })
            .collect()
    }
}

fn child(role: &str, work: &Path, runs: usize) -> Result<()> {
    let mut parts = role.split(':');
    let mut next = || parts.next().ok_or("a child without its role");
    let (what, workload, name, setting) = (next()?, next()?, next()?, next()?);
    let workload = Workload::from_id(workload).ok_or("an unknown workload")?;
    let prepared = Prepared::open(work)?;
    let input = prepared.input(workload)?;
    let mut store = store_of(name, setting)?;
    if what == "check" {
        return run::check(
            store.as_mut(),
            workload,
            &input,
            &prepared.work,
            &prepared.master,
            &prepared.reference(workload)?,
        );
    }
    let mut lines = run::measure(
        store.as_mut(),
        workload,
        &input,
        &prepared.work,
        &prepared.master,
        runs,
    )?;
    let peak = run::peak_kib();
    for line in &mut lines {
        line["rss_peak_kib"] = json!(peak);
        println!("{line}");
    }
    Ok(())
}

fn run_all(work: &Path, store: &str, runs: usize, workloads: &[Workload]) -> Result<()> {
    let prepared = Prepared::open(work)?;
    prepared.verify()?;
    let chosen = settings(store)?;
    let (commit, machine) = (run::commit(), run::machine());
    let mut sizes = prepare::read_json(&prepared.work.join("sizes.json")).unwrap_or(json!({}));
    let mut jobs: Vec<Box<dyn Job>> = Vec::new();
    for (name, setting) in chosen {
        if setting == "default" {
            let mut measured = store_of(name, setting)?;
            sizes[name] = run::sizes(measured.as_mut(), &prepared.work, &prepared.master)?;
        }
        jobs.push(Box::new(Child {
            work: prepared.work.clone(),
            store: name,
            setting,
            runs,
            commit: commit.clone(),
            machine: machine.clone(),
        }));
    }
    write_json(&prepared.work.join("sizes.json"), &sizes)?;
    let failed = run::all(workloads, &mut jobs, &prepared.work)?;
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("failed: {}", failed.join(", ")))
    }
}

fn command(args: &[String]) -> Result<()> {
    let (name, rest) = args.split_first().ok_or(USAGE)?;
    match name.as_str() {
        "prepare" => {
            let found = options(rest, &["--library", "--work"])?;
            let work = Path::new(needed(found[1], "--work")?);
            scratch::check(work)?;
            prepare::prepare(Path::new(needed(found[0], "--library")?), work)
        }
        "run" => {
            let found = options(rest, &["--work", "--store", "--runs", "--workloads"])?;
            let work = Path::new(needed(found[0], "--work")?);
            let work = scratch::check(work)?;
            let runs = number(needed(found[2], "--runs")?)?;
            match std::env::var(CHILD) {
                Ok(role) => child(&role, &work, runs),
                Err(_) => {
                    let chosen = match found[3] {
                        None => Workload::ALL.to_vec(),
                        Some(list) => list
                            .split(',')
                            .map(|id| Workload::from_id(id).ok_or(format!("unknown workload {id}")))
                            .collect::<Result<_>>()?,
                    };
                    run_all(&work, needed(found[1], "--store")?, runs, &chosen)
                }
            }
        }
        "build" => {
            let found = options(rest, &["--work", "--only", "--runs"])?;
            let work = Path::new(needed(found[0], "--work")?);
            let runs = found[2].map_or(Ok(3), number)?;
            build::build(work, found[1], runs)
        }
        "summary" => {
            let found = options(rest, &["--work"])?;
            summary::summary(Path::new(needed(found[0], "--work")?))
        }
        _ => Err(format!("unknown command {name}\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match command(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
