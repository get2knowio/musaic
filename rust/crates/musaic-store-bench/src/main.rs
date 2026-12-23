//! The command line. It takes `prepare`, `run`, `build` and `summary` and
//! refuses anything else. `run` starts one child process of itself per
//! workload, so that each has its own peak memory.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::SystemTime;

use musaic_store_bench::prepare::{Prepared, write_json};
use musaic_store_bench::run::{self, Job};
use musaic_store_bench::stores::{Workload, sqlite::Sqlite};
use musaic_store_bench::{Result, build, prepare, scratch, summary, text};
use serde_json::{Value, json};

/// Set in a child: `check:<workload>` or `measure:<workload>`.
const CHILD: &str = "MUSAIC_STORE_BENCH_CHILD";

const USAGE: &str = "usage:
  musaic-store-bench prepare --library DIR --work DIR
  musaic-store-bench run --work DIR --store sqlite --runs N [--workloads A,B]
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

/// The commit that holds the redb prototype, which was measured beside SQLite
/// and not kept.
const PROTOTYPE_COMMIT: &str = "c2ef25b1a6fed8dc558aea45d0fa6ca79c92d987";

/// That `--store` names the store this harness measures.
fn known_store(store: &str) -> Result<()> {
    match store {
        "sqlite" => Ok(()),
        "redb" | "both" | "redb-quick-repair" => Err(format!(
            "--store {store} needs the redb prototype, which is only at commit \
             {PROTOTYPE_COMMIT} (see scripts/bench/store/README.md)"
        )),
        other => Err(format!("unknown store {other}\n{USAGE}")),
    }
}

/// A job that runs each half in a child process.
struct Child {
    work: PathBuf,
    runs: usize,
    commit: String,
    machine: String,
}

impl Child {
    fn start(&self, role: &str, workload: Workload) -> Result<String> {
        let out = Command::new(std::env::current_exe().map_err(text)?)
            .args(["run", "--store", "sqlite", "--runs"])
            .arg(self.runs.to_string())
            .arg("--work")
            .arg(&self.work)
            .env(CHILD, format!("{role}:{}", workload.id()))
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
        "sqlite, default".to_owned()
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
                sample["cache_setting"] = json!("default");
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
    let (what, workload) = (next()?, next()?);
    let workload = Workload::from_id(workload).ok_or("an unknown workload")?;
    let prepared = Prepared::open(work)?;
    let input = prepared.input(workload)?;
    let mut store = Sqlite::default();
    if what == "check" {
        return run::check(
            &mut store,
            workload,
            &input,
            &prepared.work,
            &prepared.master,
            &prepared.reference(workload)?,
        );
    }
    let mut lines = run::measure(
        &mut store,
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

fn run_all(work: &Path, runs: usize, workloads: &[Workload]) -> Result<()> {
    let prepared = Prepared::open(work)?;
    prepared.verify()?;
    let (commit, machine) = (run::commit(), run::machine());
    let mut sizes = prepare::read_json(&prepared.work.join("sizes.json")).unwrap_or(json!({}));
    sizes["sqlite"] = run::sizes(&mut Sqlite::default(), &prepared.work, &prepared.master)?;
    write_json(&prepared.work.join("sizes.json"), &sizes)?;
    let mut jobs: Vec<Box<dyn Job>> = vec![Box::new(Child {
        work: prepared.work.clone(),
        runs,
        commit,
        machine,
    })];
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
                    known_store(needed(found[1], "--store")?)?;
                    let chosen = match found[3] {
                        None => Workload::ALL.to_vec(),
                        Some(list) => list
                            .split(',')
                            .map(|id| Workload::from_id(id).ok_or(format!("unknown workload {id}")))
                            .collect::<Result<_>>()?,
                    };
                    run_all(&work, runs, &chosen)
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
