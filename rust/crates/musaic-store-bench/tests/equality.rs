//! No time counts before the answers are equal: what "equal" means, and what
//! happens to a workload whose answers are not.

use std::path::{Path, PathBuf};

use musaic_db::{Db, open_connection};
use musaic_store_bench::canonical::{difference, sorted};
use musaic_store_bench::fixture::{Params, generate, invented_albums};
use musaic_store_bench::run::{self, Job};
use musaic_store_bench::stores::redb;
use musaic_store_bench::stores::sqlite::{Sqlite, content};
use musaic_store_bench::stores::{Connection, Input, Measured, Store, Workload};
use serde_json::{Value, json};

#[test]
fn a_field_a_row_or_the_order_makes_two_answers_unequal() {
    let answer = json!({"rows": [{"a": 1}, {"a": 2}]});
    assert_eq!(difference(&answer, &answer.clone()), None);
    for (other, named) in [
        (json!({"rows": [{"a": 1}, {"a": 3}]}), "answer.rows[1].a"),
        (
            json!({"rows": [{"a": 1}]}),
            "answer.rows: 2 items expected, 1",
        ),
        (json!({"rows": [{"a": 2}, {"a": 1}]}), "answer.rows[0].a"),
        (json!({}), "answer.rows is missing"),
    ] {
        let found = difference(&answer, &other).expect("unequal");
        assert!(found.starts_with(named), "{found}");
    }
    // Where the call promises no order, both sides are sorted first.
    let one = sorted(vec![json!({"b": 2, "a": 1}), json!({"a": 0, "b": 1})]);
    let two = sorted(vec![json!({"b": 1, "a": 0}), json!({"a": 1, "b": 2})]);
    assert_eq!(difference(&Value::Array(one), &Value::Array(two)), None);
}

struct Catalog {
    tmp: tempfile::TempDir,
    input: Input,
}

impl Catalog {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let master = tmp.path().join("catalog");
        std::fs::create_dir(&master).unwrap();
        let path = master.join("library.db");
        drop(Db::open_or_create(&path).unwrap());
        let mut conn = open_connection(&path).unwrap();
        let albums = invented_albums("/invented", 200);
        let facts = generate(&mut conn, "/invented", &albums, &Params::for_albums(200), 1).unwrap();
        drop(conn);
        musaic_db::checkpoint_on_close(&path, musaic_db::BUSY_TIMEOUT).unwrap();
        let input = Input::from_facts("/invented", &albums, &facts);
        Self { tmp, input }
    }

    fn master(&self) -> PathBuf {
        self.tmp.path().join("catalog")
    }

    fn reference(&self, workload: Workload) -> Value {
        run::answer(
            &mut Sqlite::default(),
            workload,
            &self.input,
            self.tmp.path(),
            &self.master(),
        )
        .unwrap()
    }
}

#[test]
fn a_write_is_compared_by_the_content_it_leaves() {
    let catalog = Catalog::new();
    for (workload, table) in [
        (Workload::SnapshotSave, "albums"),
        (Workload::WorkChange, "work_attempts"),
        (Workload::EventsTrim, "delegation_events"),
    ] {
        let answer = catalog.reference(workload);
        assert!(answer["content"][table]["digest"].is_string(), "{answer}");
        // The same change on another copy leaves the same content.
        assert_eq!(difference(&answer, &catalog.reference(workload)), None);
    }
}

/// SQLite, but `findings_list` returns one row too few.
#[derive(Default)]
struct OneShort(Sqlite);

impl Store for OneShort {
    fn name(&self) -> &'static str {
        "one-short"
    }
    fn file(&self) -> &'static str {
        self.0.file()
    }
    fn connections(&self, workload: Workload) -> &'static [Connection] {
        self.0.connections(workload)
    }
    fn before_sample(&mut self, workload: Workload, dir: &Path) -> Result<(), String> {
        self.0.before_sample(workload, dir)
    }
    fn start(&mut self, w: Workload, dir: &Path, c: Connection) -> Result<(), String> {
        self.0.start(w, dir, c)
    }
    fn stop(&mut self) {
        self.0.stop();
    }
    fn open(&mut self, i: &Input, d: &Path) -> Result<Measured, String> {
        self.0.open(i, d)
    }
    fn snapshot_save(&mut self, i: &Input, d: &Path) -> Result<Measured, String> {
        self.0.snapshot_save(i, d)
    }
    fn review_read(&mut self, i: &Input, d: &Path) -> Result<Measured, String> {
        self.0.review_read(i, d)
    }
    fn findings_list(&mut self, i: &Input, d: &Path) -> Result<Measured, String> {
        let measured = self.0.findings_list(i, d)?;
        let answer = measured.answer;
        Ok(Measured {
            millis: measured.millis,
            answer: Box::new(move || {
                let mut value = answer()?;
                value["default"].as_array_mut().unwrap().pop();
                Ok(value)
            }),
        })
    }
    fn work_change(&mut self, i: &Input, d: &Path, n: usize) -> Result<Measured, String> {
        self.0.work_change(i, d, n)
    }
    fn events_read(&mut self, i: &Input, d: &Path) -> Result<Measured, String> {
        self.0.events_read(i, d)
    }
    fn events_trim(&mut self, i: &Input, d: &Path) -> Result<Measured, String> {
        self.0.events_trim(i, d)
    }
    fn startup_copy(&mut self, i: &Input, d: &Path) -> Result<Measured, String> {
        self.0.startup_copy(i, d)
    }
    fn compact(&mut self, path: &Path) -> Result<(), String> {
        self.0.compact(path)
    }
}

struct InProcess<'a> {
    catalog: &'a Catalog,
}

impl Job for InProcess<'_> {
    fn label(&self) -> String {
        "one-short".into()
    }

    fn check(&mut self, workload: Workload) -> Result<(), String> {
        let reference = self.catalog.reference(workload);
        run::check(
            &mut OneShort::default(),
            workload,
            &self.catalog.input,
            self.catalog.tmp.path(),
            &self.catalog.master(),
            &reference,
        )
    }

    fn measure(&mut self, workload: Workload) -> Result<Vec<Value>, String> {
        run::measure(
            &mut OneShort::default(),
            workload,
            &self.catalog.input,
            self.catalog.tmp.path(),
            &self.catalog.master(),
            1,
        )
    }
}

#[test]
fn a_workload_that_differs_gets_no_sample_and_the_others_do() {
    let catalog = Catalog::new();
    let work = catalog.tmp.path();
    let mut jobs: Vec<Box<dyn Job + '_>> = vec![Box::new(InProcess { catalog: &catalog })];
    let workloads = [Workload::Open, Workload::FindingsList, Workload::EventsRead];
    let failed = run::all(&workloads, &mut jobs, work).unwrap();
    assert_eq!(failed, ["findings_list (one-short)"]);
    let written = std::fs::read_to_string(work.join("samples.jsonl")).unwrap();
    assert!(!written.contains("findings_list"));
    assert!(written.contains("\"workload\":\"open\""));
    assert!(written.contains("\"workload\":\"events_read\""));
}

/// A job whose answers are always wrong, or always right.
struct Fixed(&'static str, bool);

impl Job for Fixed {
    fn label(&self) -> String {
        self.0.into()
    }
    fn check(&mut self, _: Workload) -> Result<(), String> {
        if self.1 { Ok(()) } else { Err("wrong".into()) }
    }
    fn measure(&mut self, _: Workload) -> Result<Vec<Value>, String> {
        Ok(Vec::new())
    }
}

/// Dies as a call that is cut off does.
struct CutOff;

impl Job for CutOff {
    fn label(&self) -> String {
        "cut-off".into()
    }
    fn check(&mut self, _: Workload) -> Result<(), String> {
        panic!("cut off")
    }
    fn measure(&mut self, _: Workload) -> Result<Vec<Value>, String> {
        Ok(Vec::new())
    }
}

#[test]
fn a_failure_stays_on_record_until_the_same_entry_passes() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path();
    let call = |jobs: Vec<Box<dyn Job>>| {
        let mut jobs = jobs;
        run::all(&[Workload::FindingsList], &mut jobs, work).unwrap();
    };
    let held = || -> Vec<String> {
        serde_json::from_slice(&std::fs::read(work.join("failed.json")).unwrap()).unwrap()
    };
    // The call does not reach its end.
    let cut = std::panic::catch_unwind(|| {
        call(vec![
            Box::new(Fixed("redb, default", false)),
            Box::new(CutOff),
        ]);
    });
    assert!(cut.is_err());
    assert_eq!(held(), ["findings_list (redb, default)"]);
    // Another store passing the same workload says nothing about this one.
    call(vec![Box::new(Fixed("sqlite, default", true))]);
    assert_eq!(held(), ["findings_list (redb, default)"]);
    call(vec![Box::new(Fixed("redb, default", false))]);
    assert_eq!(held().len(), 1);
    call(vec![Box::new(Fixed("redb, default", true))]);
    assert!(held().is_empty());
}

#[test]
fn the_candidate_answers_every_workload_as_sqlite_does() {
    let catalog = Catalog::new();
    let master = catalog.master();
    redb::fill(&master.join("library.db"), &master.join("catalog.redb")).unwrap();
    assert_eq!(
        difference(
            &content(&master.join("library.db")).unwrap(),
            &redb::content(&master.join("catalog.redb")).unwrap()
        ),
        None
    );
    for workload in Workload::ALL {
        let reference = catalog.reference(workload);
        // For a write the answer holds the content afterwards.
        run::check(
            &mut redb::Redb::default(),
            workload,
            &catalog.input,
            catalog.tmp.path(),
            &master,
            &reference,
        )
        .unwrap_or_else(|why| panic!("{}: {why}", workload.id()));
        // The one series whose samples share a handle and a copy.
        if workload != Workload::WorkChange {
            continue;
        }
        let samples = run::measure(
            &mut redb::Redb::default(),
            workload,
            &catalog.input,
            catalog.tmp.path(),
            &master,
            1,
        )
        .unwrap_or_else(|why| panic!("{}: {why}", workload.id()));
        assert!(!samples.is_empty());
    }
}
