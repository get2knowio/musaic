//! The rule's runs and decisions (spec 020).

use musaic_db::automation_runs::{
    self as runs, Decision, NewScanRun, Outcome, RunKind, RunState, SkipReason,
};
use musaic_db::{Db, scan_commits};
use rusqlite::{Connection, params};

const LIB: &str = "/music";
const NOW: &str = "2026-11-18T12:00:00Z";

struct T {
    _dir: tempfile::TempDir,
    db: Db,
}

impl T {
    fn new() -> T {
        let dir = tempfile::tempdir().unwrap();
        let (db, _) = Db::open_or_create(dir.path().join("library.db")).unwrap();
        db.connection()
            .execute(
                "INSERT INTO libraries (path, scanned_at) VALUES (?1, 'x')",
                [LIB],
            )
            .unwrap();
        for id in ["a", "b"] {
            db.connection()
                .execute(
                    "INSERT INTO albums (id, library_path, path, dir_name, track_count) \
                     VALUES (?1, ?2, ?3, ?1, 2)",
                    params![id, LIB, format!("{LIB}/{id}")],
                )
                .unwrap();
        }
        T { _dir: dir, db }
    }

    fn c(&self) -> &Connection {
        self.db.connection()
    }

    /// A scan record that lists one album.
    fn scan(&self, seq: i64) -> String {
        let id = format!("scan-{seq}");
        self.c()
            .execute(
                "INSERT INTO scan_commits (seq, id, library_path, library_epoch, committed_at, \
                 first_scan, album_count, new_count, changed_count, returned_count, \
                 missing_count, last_check_run_id) SELECT ?1, ?2, ?3, epoch, 't', 0, 1, 1, 0, \
                 0, 0, 0 FROM library_epoch",
                params![seq, id, LIB],
            )
            .unwrap();
        id
    }

    fn run(&self, scan_id: &str) -> Option<String> {
        runs::insert_scan_run(
            self.c(),
            &NewScanRun {
                scan_id,
                consent_id: "consent",
                rule_id: "rule@1",
                library_path: LIB,
                skipped: None,
            },
            NOW,
        )
        .unwrap()
    }

    fn state(&self, run: &str) -> RunState {
        runs::get(self.c(), run).unwrap().unwrap().state
    }

    fn set(&self, run: &str, state: RunState) -> bool {
        let reason = (state == RunState::Skipped).then_some(SkipReason::Lapsed);
        runs::set_state(self.c(), run, state, reason, NOW).unwrap()
    }
}

fn decision(outcome: Outcome) -> Decision<'static> {
    Decision {
        outcome,
        reason: None,
        release_mbid: None,
        release_group_mbid: None,
        evidence: None,
        inputs_digest: None,
    }
}

#[test]
fn a_scan_has_at_most_one_run() {
    let t = T::new();
    let scan = t.scan(1);
    let run = t.run(&scan).unwrap();
    assert_eq!(t.run(&scan), None);
    let found = runs::for_scan(t.c(), &scan).unwrap().unwrap();
    assert_eq!(found.id, run);
    assert_eq!(found.kind, RunKind::Scan);
    assert_eq!(found.state, RunState::Owed);
    assert_eq!(runs::list(t.c()).unwrap().len(), 1);
    // A scan committed while the rule was paused.
    let other = t.scan(2);
    let skipped = runs::insert_scan_run(
        t.c(),
        &NewScanRun {
            scan_id: &other,
            consent_id: "consent",
            rule_id: "rule@1",
            library_path: LIB,
            skipped: Some(SkipReason::Paused),
        },
        NOW,
    )
    .unwrap()
    .unwrap();
    let run = runs::get(t.c(), &skipped).unwrap().unwrap();
    assert_eq!(
        (run.state, run.reason),
        (RunState::Skipped, Some(SkipReason::Paused))
    );
}

#[test]
fn nothing_leaves_a_finished_state() {
    let t = T::new();
    for (seq, finished) in [
        RunState::Done,
        RunState::Skipped,
        RunState::Cancelled,
        RunState::Interrupted,
    ]
    .into_iter()
    .enumerate()
    {
        let run = t.run(&t.scan(seq as i64 + 1)).unwrap();
        assert!(t.set(&run, finished));
        assert!(runs::get(t.c(), &run).unwrap().unwrap().ended_at.is_some());
        for next in [
            RunState::Owed,
            RunState::Running,
            RunState::Done,
            RunState::Cancelled,
        ] {
            assert!(!t.set(&run, next), "{finished:?} -> {next:?}");
            assert_eq!(t.state(&run), finished);
        }
    }
}

#[test]
fn owed_runs_come_back_in_commit_order() {
    let t = T::new();
    let (first, second, third) = (t.scan(1), t.scan(2), t.scan(3));
    let c = t.run(&third).unwrap();
    let a = t.run(&first).unwrap();
    let b = t.run(&second).unwrap();
    assert!(t.set(&a, RunState::Running));
    let owed = |t: &T| -> Vec<String> {
        runs::owed(t.c(), LIB)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect()
    };
    assert_eq!(owed(&t), [a.clone(), b.clone(), c.clone()]);
    assert!(t.set(&a, RunState::Done));
    assert_eq!(owed(&t), [b, c]);
    // Another library, and an earlier database, owe nothing here.
    assert!(runs::owed(t.c(), "/elsewhere").unwrap().is_empty());
    t.c()
        .execute("UPDATE library_epoch SET epoch = 'restored'", [])
        .unwrap();
    assert!(owed(&t).is_empty());
}

#[test]
fn a_decision_is_written_once_per_album() {
    let t = T::new();
    let run = t.run(&t.scan(1)).unwrap();
    assert!(t.set(&run, RunState::Running));
    let decide =
        |album: &str, outcome| runs::decide(t.c(), &run, album, &decision(outcome), NOW).unwrap();
    assert!(decide("a", Outcome::NotUnique));
    assert!(!decide("a", Outcome::Confirmed));
    assert!(!decide("a", Outcome::NotUnique));
    // A list to approve takes its final outcome in place, once.
    assert!(decide("b", Outcome::WouldConfirm));
    assert!(!decide("b", Outcome::WouldConfirm));
    assert!(decide("b", Outcome::Confirmed));
    assert!(!decide("b", Outcome::Changed));
    let counts = runs::counts(t.c(), &run).unwrap();
    assert_eq!(
        (counts.confirmed, counts.not_unique, counts.pending),
        (1, 1, 0)
    );
    // Nothing is decided in a run that has ended.
    assert!(t.set(&run, RunState::Done));
    assert!(!decide("c", Outcome::Gone));
    assert_eq!(runs::decisions(t.c(), &run).unwrap().len(), 2);
}

#[test]
fn tries_are_counted_across_connections() {
    let t = T::new();
    let run = t.run(&t.scan(1)).unwrap();
    assert!(t.set(&run, RunState::Running));
    assert_eq!(runs::count_try(t.c(), &run, "a").unwrap(), 1);
    let other = Db::open(t.db.path()).unwrap().0;
    assert_eq!(runs::count_try(other.connection(), &run, "a").unwrap(), 2);
    assert_eq!(runs::count_try(t.c(), &run, "a").unwrap(), 3);
    assert_eq!(runs::counts(t.c(), &run).unwrap().pending, 1);
    assert!(runs::decide(t.c(), &run, "a", &decision(Outcome::CouldNotEvaluate), NOW).unwrap());
    assert_eq!(runs::decisions(t.c(), &run).unwrap()[0].tries, 3);
}

#[test]
fn evaluating_runs_become_interrupted_at_start() {
    let t = T::new();
    let owed = t.run(&t.scan(1)).unwrap();
    let evaluating = runs::insert_run_now(t.c(), "library", "consent", "rule@1", LIB, NOW).unwrap();
    assert_eq!(t.state(&evaluating), RunState::Evaluating);
    assert_eq!(runs::interrupt_evaluating(t.c(), NOW).unwrap(), 1);
    assert_eq!(t.state(&evaluating), RunState::Interrupted);
    assert_eq!(t.state(&owed), RunState::Owed);
    assert_eq!(runs::interrupt_evaluating(t.c(), NOW).unwrap(), 0);
}

#[test]
fn trimming_scan_records_keeps_one_with_an_unfinished_run() {
    let t = T::new();
    let waiting = t.scan(1);
    let run = t.run(&waiting).unwrap();
    let finished = t.scan(2);
    let done = t.run(&finished).unwrap();
    assert!(t.set(&done, RunState::Done));
    for seq in 3..(3 + scan_commits::KEPT_LISTING_RECORDS as i64) {
        t.scan(seq);
    }
    // The save that trims: one more scan, through the library's own writer.
    let mut conn = Connection::open(t.db.path()).unwrap();
    musaic_db::configure_connection(&conn).unwrap();
    musaic_db::albums::save_snapshot(&mut conn, LIB, NOW, NOW, &[]).unwrap();
    assert!(scan_commits::get(t.c(), &waiting).unwrap().is_some());
    assert!(runs::get(t.c(), &run).unwrap().is_some());
    assert!(scan_commits::get(t.c(), &finished).unwrap().is_none());
    assert!(runs::get(t.c(), &done).unwrap().is_none());
}

#[test]
fn finished_run_now_runs_go_after_ninety_days() {
    let t = T::new();
    // Written first: a later write is what drops finished runs.
    let scan = t.run(&t.scan(1)).unwrap();
    t.set(&scan, RunState::Done);
    let run_at =
        |at: &str| runs::insert_run_now(t.c(), "library", "consent", "rule@1", LIB, at).unwrap();
    let old = run_at("2026-01-01T00:00:00Z");
    runs::set_state(
        t.c(),
        &old,
        RunState::Cancelled,
        None,
        "2026-01-01T00:00:00Z",
    )
    .unwrap();
    let recent = run_at("2026-03-01T00:00:00Z");
    runs::set_state(t.c(), &recent, RunState::Done, None, "2026-03-01T00:00:00Z").unwrap();
    let waiting = run_at("2026-01-02T00:00:00Z");
    assert_eq!(runs::list(t.c()).unwrap().len(), 4);
    runs::prune(t.c(), "2026-04-02T00:00:00Z").unwrap();
    let left: Vec<String> = runs::list(t.c())
        .unwrap()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert!(!left.contains(&old));
    for kept in [&recent, &waiting, &scan] {
        assert!(left.contains(kept), "{kept}");
    }
}

#[test]
fn decisions_hold_no_path() {
    let t = T::new();
    let run = t.run(&t.scan(1)).unwrap();
    assert!(t.set(&run, RunState::Running));
    runs::add_albums(
        t.c(),
        &run,
        &[("a".into(), "Title".into(), "Artist".into())],
    )
    .unwrap();
    runs::decide(t.c(), &run, "a", &decision(Outcome::NoFit), NOW).unwrap();
    let mut stmt = t
        .c()
        .prepare("SELECT name FROM pragma_table_info('automation_decisions') ORDER BY name")
        .unwrap();
    let columns: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(columns.contains(&"album_id".to_string()));
    assert!(
        columns
            .iter()
            .all(|c| !c.contains("path") && !c.contains("dir")),
        "{columns:?}"
    );
}
