//! What is owed for a scan (spec 019): the `scan_dispatches` rows, the one
//! insert a dispatch makes (`enqueue_once`), the batches of a scan and the
//! cancelling of what still waits. Scan records are written by hand, so each
//! case holds exactly what it names.

use musaic_db::Db;
use musaic_db::delegated_work::{self as queue, BatchOrigin, Digests, NewBatch, NewWork, Once};
use musaic_db::scan_dispatches::{
    self as dispatches, LeftOut, Research, SkipReason, State, Waiting,
};
use rusqlite::{Connection, params};

const LIB: &str = "/synthetic/library";
const AT: &str = "2026-03-01T00:00:00Z";
const NOW: i64 = 1_770_000_000_000;
const BATCH: &str = "6f0c2a3e-1b2c-4d5e-8f90-0123456789ab";
const OTHER_BATCH: &str = "7a1d3b4f-2c3d-4e5f-9a01-123456789abc";
const STATES: [&str; 8] = [
    "queued",
    "claimed",
    "running",
    "awaiting_review",
    "applied",
    "discarded",
    "failed",
    "cancelled",
];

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
                "INSERT INTO libraries(path, scanned_at) VALUES (?1, ?2)",
                [LIB, AT],
            )
            .unwrap();
        for n in 0..6 {
            db.connection()
                .execute(
                    "INSERT INTO albums(id, library_path, path, dir_name)
                     VALUES (?1, ?2, ?3, ?1)",
                    params![album(n), LIB, format!("{LIB}/{}", album(n))],
                )
                .unwrap();
        }
        T { _dir: dir, db }
    }

    fn c(&self) -> &Connection {
        self.db.connection()
    }

    fn epoch(&self) -> String {
        queue::epoch(self.c()).unwrap()
    }

    /// A record of `library` in the present epoch, committed after the others.
    fn scan(&self, id: &str, library: &str) {
        self.c()
            .execute(
                "INSERT INTO scan_commits(id, library_path, library_epoch, committed_at,
                     first_scan, album_count, new_count, changed_count, returned_count,
                     missing_count, last_check_run_id)
                 VALUES (?1, ?2, ?3, ?4, 0, 6, 1, 0, 0, 0, 0)",
                params![id, library, self.epoch(), AT],
            )
            .unwrap();
    }

    fn owed(&self, id: &str) {
        self.scan(id, LIB);
        dispatches::insert(self.c(), id, &owed_by("consent"), AT).unwrap();
    }

    fn get(&self, id: &str) -> Option<dispatches::Dispatch> {
        dispatches::get(self.c(), id).unwrap()
    }

    /// Put a request (or every request) into `state`, with the lease a held
    /// one has.
    fn set_state(&self, id: Option<&str>, state: &str) {
        let held = matches!(state, "claimed" | "running");
        self.c()
            .execute(
                "UPDATE delegated_work SET state = ?2, principal_id = ?3, lease_token_hash = ?3,
                     lease_expires_at = ?4 WHERE ?1 IS NULL OR id = ?1",
                params![id, state, held.then_some("holder"), held.then_some(NOW)],
            )
            .unwrap();
    }

    fn count(&self, sql: &str) -> i64 {
        self.c().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn once(&self, scan: &str, batch: &str, w: &Work, question: &str) -> Once {
        self.once_with(scan, batch, w, Some("attempt"), question)
    }

    fn once_with(
        &self,
        scan: &str,
        batch: &str,
        w: &Work,
        attempt: Option<&str>,
        question: &str,
    ) -> Once {
        queue::enqueue_once(
            self.c(),
            &w.item(),
            &after_scan(batch, scan),
            &self.epoch(),
            Digests { attempt, question },
            NOW,
        )
        .unwrap()
    }
}

fn album(n: usize) -> String {
    format!("a{n:015}")
}

fn owed_by(consent: &str) -> Research {
    Research::Owed {
        consent_id: consent.into(),
    }
}

fn after_scan<'a>(id: &'a str, scan: &'a str) -> NewBatch<'a> {
    NewBatch {
        id,
        origin: BatchOrigin::AfterScan,
        check_id: None,
        scan_id: Some(scan),
        started_at: NOW,
    }
}

struct Work {
    id: String,
    album: String,
    kind: &'static str,
}

impl Work {
    fn new(id: &str, n: usize, kind: &'static str) -> Work {
        Work {
            id: id.into(),
            album: album(n),
            kind,
        }
    }

    fn item(&self) -> NewWork<'_> {
        NewWork {
            id: &self.id,
            group_id: &self.id,
            kind: self.kind,
            album_id: &self.album,
            base_revision: "rev",
            input_json: "{}",
            input_digest: &self.id,
            max_attempts: queue::DEFAULT_MAX_ATTEMPTS,
        }
    }
}

fn identify(id: &str, n: usize) -> Work {
    Work::new(id, n, "metadata.identify")
}

#[test]
fn a_row_goes_from_owed_to_done_and_never_back() {
    let t = T::new();
    t.owed("s1");
    let row = t.get("s1").unwrap();
    assert_eq!((row.state, row.queued), (State::Owed, 0));
    assert_eq!(row.consent_id.as_deref(), Some("consent"));
    assert_eq!((row.batch_id, row.reason, row.waiting), (None, None, None));
    // The first batch id stored is the one a restart continues.
    assert_eq!(
        dispatches::start(t.c(), "s1", BATCH, AT)
            .unwrap()
            .as_deref(),
        Some(BATCH)
    );
    assert_eq!(
        dispatches::start(t.c(), "s1", OTHER_BATCH, AT)
            .unwrap()
            .as_deref(),
        Some(BATCH)
    );
    let left = LeftOut {
        already_asked: 1,
        awaiting_approval: 6,
        settled: 2,
        missing: 3,
        held: 4,
        not_askable: 5,
    };
    assert!(dispatches::finish(t.c(), "s1", &left, AT).unwrap());
    let done = t.get("s1").unwrap();
    assert_eq!((done.state, done.left_out), (State::Done, left));
    // Nothing leaves done.
    assert!(!dispatches::skip(t.c(), "s1", SkipReason::ConsentLapsed, AT).unwrap());
    assert!(!dispatches::finish(t.c(), "s1", &LeftOut::default(), AT).unwrap());
    assert!(!dispatches::set_waiting(t.c(), "s1", Some(Waiting::LookingUp), AT).unwrap());
    assert_eq!(
        dispatches::start(t.c(), "s1", OTHER_BATCH, AT).unwrap(),
        None
    );
    assert_eq!(t.get("s1").unwrap(), done);
}

#[test]
fn a_skipped_row_says_why_and_nothing_leaves_it() {
    let t = T::new();
    for (i, reason) in [
        SkipReason::Off,
        SkipReason::Paused,
        SkipReason::AssistantScan,
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("s{i}");
        t.scan(&id, LIB);
        dispatches::insert(t.c(), &id, &Research::Skipped(reason), AT).unwrap();
        let row = t.get(&id).unwrap();
        assert_eq!((row.state, row.reason), (State::Skipped, Some(reason)));
        assert_eq!(row.consent_id, None);
        assert!(!dispatches::finish(t.c(), &id, &LeftOut::default(), AT).unwrap());
        assert!(!dispatches::skip(t.c(), &id, SkipReason::ScanGone, AT).unwrap());
    }
    t.owed("owed");
    assert!(dispatches::skip(t.c(), "owed", SkipReason::ConsentLapsed, AT).unwrap());
    assert_eq!(
        t.get("owed").unwrap().reason,
        Some(SkipReason::ConsentLapsed)
    );
}

#[test]
fn a_waiting_reason_is_only_on_an_owed_row() {
    let t = T::new();
    t.owed("s1");
    for w in [
        Waiting::ChecksRunning,
        Waiting::ChecksIncomplete,
        Waiting::LookingUp,
        Waiting::LookupsIncomplete,
    ] {
        assert!(dispatches::set_waiting(t.c(), "s1", Some(w), AT).unwrap());
        // The same reason again changes nothing.
        assert!(!dispatches::set_waiting(t.c(), "s1", Some(w), AT).unwrap());
        assert_eq!(t.get("s1").unwrap().waiting, Some(w));
    }
    // Ending the row drops what it waited for.
    assert!(dispatches::finish(t.c(), "s1", &LeftOut::default(), AT).unwrap());
    assert_eq!(t.get("s1").unwrap().waiting, None);
    // The table refuses both reasons out of their states.
    for sql in [
        "UPDATE scan_dispatches SET waiting_reason = 'looking_up' WHERE scan_id = 's1'",
        "UPDATE scan_dispatches SET reason = 'off' WHERE scan_id = 's1'",
        "UPDATE scan_dispatches SET state = 'skipped' WHERE scan_id = 's1'",
    ] {
        assert!(t.c().execute(sql, []).is_err(), "{sql}");
    }
}

#[test]
fn owed_rows_of_the_current_library_come_back_in_commit_order() {
    let t = T::new();
    for id in ["z-first", "a-second"] {
        t.owed(id);
    }
    t.scan("done", LIB);
    dispatches::insert(t.c(), "done", &Research::Skipped(SkipReason::Off), AT).unwrap();
    t.scan("elsewhere", "/synthetic/other");
    dispatches::insert(t.c(), "elsewhere", &owed_by("consent"), AT).unwrap();
    let owed = |t: &T| -> Vec<String> {
        dispatches::owed(t.c(), LIB)
            .unwrap()
            .into_iter()
            .map(|d| d.scan_id)
            .collect()
    };
    assert_eq!(owed(&t), ["z-first", "a-second"]);
    // What another library or an earlier epoch left owed is gone.
    assert_eq!(dispatches::skip_gone(t.c(), LIB, AT).unwrap().len(), 1);
    assert_eq!(
        t.get("elsewhere").unwrap().reason,
        Some(SkipReason::ScanGone)
    );
    queue::rotate_epoch(t.c(), Some(LIB), NOW).unwrap();
    assert!(owed(&t).is_empty());
    assert_eq!(dispatches::skip_gone(t.c(), LIB, AT).unwrap().len(), 2);
    assert_eq!(dispatches::skip_gone(t.c(), LIB, AT).unwrap().len(), 0);
    let read = dispatches::for_scans(t.c(), &["z-first", "done", "unknown"]).unwrap();
    assert_eq!(read.len(), 2);
}

#[test]
fn a_pruned_record_takes_its_row_and_updates_of_it_do_nothing() {
    let t = T::new();
    t.owed("s1");
    t.c()
        .execute("DELETE FROM scan_commits WHERE id = 's1'", [])
        .unwrap();
    assert_eq!(t.get("s1"), None);
    assert!(!dispatches::set_waiting(t.c(), "s1", Some(Waiting::LookingUp), AT).unwrap());
    assert_eq!(dispatches::start(t.c(), "s1", BATCH, AT).unwrap(), None);
    assert!(!dispatches::finish(t.c(), "s1", &LeftOut::default(), AT).unwrap());
    assert!(!dispatches::skip(t.c(), "s1", SkipReason::ScanGone, AT).unwrap());
    // Nor is a request made for it.
    assert_eq!(t.once("s1", BATCH, &identify("w1", 0), "q"), Once::NotOwed);
    assert_eq!(t.count("SELECT COUNT(*) FROM delegated_work"), 0);
    assert_eq!(t.count("SELECT COUNT(*) FROM work_batches"), 0);
}

#[test]
fn lookup_failures_are_counted_per_album_as_it_is_and_only_while_owed() {
    let t = T::new();
    t.owed("s1");
    let count = |album: &str, digest: &str| {
        dispatches::lookup_failures(t.c(), "s1", album, digest).unwrap()
    };
    let add = |album: &str, digest: &str| {
        dispatches::add_lookup_failure(t.c(), "s1", album, digest).unwrap()
    };
    assert_eq!(count("a", "d1"), 0);
    assert_eq!(add("a", "d1"), Some(1));
    assert_eq!(add("a", "d1"), Some(2));
    assert_eq!(add("b", "d1"), Some(1));
    assert_eq!((count("a", "d1"), count("b", "d1")), (2, 1));
    // A changed album starts again.
    assert_eq!(count("a", "d2"), 0);
    assert_eq!(add("a", "d2"), Some(1));
    assert!(dispatches::finish(t.c(), "s1", &LeftOut::default(), AT).unwrap());
    assert_eq!(add("a", "d2"), None);
}

#[test]
fn the_same_question_blocks_in_every_state_and_epoch() {
    for state in STATES {
        for other_epoch in [false, true] {
            let t = T::new();
            t.owed("s1");
            assert_eq!(t.once("s1", BATCH, &identify("w1", 0), "q"), Once::Queued);
            t.set_state(None, state);
            if other_epoch {
                queue::rotate_epoch(t.c(), Some(LIB), NOW).unwrap();
            }
            t.owed("s2");
            assert_eq!(
                t.once("s2", OTHER_BATCH, &identify("w2", 0), "q"),
                Once::AlreadyAsked,
                "{state} {other_epoch}"
            );
            assert_eq!(t.count("SELECT COUNT(*) FROM delegated_work"), 1);
            assert_eq!(t.count("SELECT COUNT(*) FROM work_batches"), 1);
            assert_eq!(t.get("s2").unwrap().queued, 0);
        }
    }
}

#[test]
fn another_digest_asks_again_unless_a_request_is_still_open() {
    for state in STATES {
        let t = T::new();
        t.owed("s1");
        t.once("s1", BATCH, &identify("w1", 0), "q");
        t.set_state(None, state);
        t.owed("s2");
        let open = matches!(state, "queued" | "claimed" | "running" | "awaiting_review");
        let want = if open {
            Once::AlreadyAsked
        } else {
            Once::Queued
        };
        assert_eq!(
            t.once("s2", OTHER_BATCH, &identify("w2", 0), "changed"),
            want,
            "{state}"
        );
        // Another kind of question is another question.
        assert_eq!(
            t.once(
                "s2",
                OTHER_BATCH,
                &Work::new("w3", 0, "cover.research"),
                "q"
            ),
            Once::Queued,
            "{state}"
        );
    }
}

#[test]
fn an_open_request_of_either_metadata_kind_blocks() {
    let t = T::new();
    t.owed("s1");
    t.once("s1", BATCH, &Work::new("w1", 0, "metadata.correct"), "q");
    t.owed("s2");
    assert_eq!(
        t.once("s2", OTHER_BATCH, &identify("w2", 0), "changed"),
        Once::AlreadyAsked
    );
}

#[test]
fn a_row_without_a_question_digest_is_compared_by_its_attempt_digest() {
    let t = T::new();
    t.owed("s1");
    t.once_with("s1", BATCH, &identify("w1", 0), Some("facts"), "q");
    t.c()
        .execute(
            "UPDATE delegated_work SET state = 'applied', question_digest = NULL",
            [],
        )
        .unwrap();
    t.owed("s2");
    assert_eq!(
        t.once_with(
            "s2",
            OTHER_BATCH,
            &identify("w2", 0),
            Some("facts"),
            "other"
        ),
        Once::AlreadyAsked
    );
    assert_eq!(
        t.once_with(
            "s2",
            OTHER_BATCH,
            &identify("w2", 0),
            Some("new facts"),
            "q"
        ),
        Once::Queued
    );
    // A row with a question digest is not compared by the attempt's.
    t.c()
        .execute("UPDATE delegated_work SET state = 'applied'", [])
        .unwrap();
    t.owed("s3");
    assert_eq!(
        t.once_with(
            "s3",
            "batch-3",
            &identify("w3", 0),
            Some("new facts"),
            "third"
        ),
        Once::Queued
    );
}

#[test]
fn what_the_batch_already_asked_is_not_asked_again_whatever_the_digest() {
    for state in ["queued", "applied", "cancelled"] {
        let t = T::new();
        t.owed("s1");
        t.once("s1", BATCH, &identify("w1", 0), "q");
        t.set_state(None, state);
        assert_eq!(
            t.once("s1", BATCH, &identify("w2", 0), "changed"),
            Once::ThisBatch,
            "{state}"
        );
        assert_eq!(t.get("s1").unwrap().queued, 1);
    }
}

#[test]
fn the_request_and_the_count_change_together_or_not_at_all() {
    let t = T::new();
    t.owed("s1");
    t.once("s1", BATCH, &identify("w1", 0), "q");
    assert_eq!(t.once("s1", BATCH, &identify("w2", 1), "q"), Once::Queued);
    assert_eq!(t.get("s1").unwrap().queued, 2);
    t.c()
        .execute_batch(
            "CREATE TRIGGER stop BEFORE UPDATE ON scan_dispatches
             BEGIN SELECT RAISE(ABORT, 'stopped'); END",
        )
        .unwrap();
    let w = identify("w3", 2);
    assert!(
        queue::enqueue_once(
            t.c(),
            &w.item(),
            &after_scan(BATCH, "s1"),
            &t.epoch(),
            Digests {
                attempt: None,
                question: "q"
            },
            NOW,
        )
        .is_err()
    );
    assert_eq!(t.count("SELECT COUNT(*) FROM delegated_work"), 2);
    assert_eq!(t.count("SELECT COUNT(*) FROM delegation_outbox"), 2);
    // Another epoch than the one the run read writes nothing.
    t.c().execute_batch("DROP TRIGGER stop").unwrap();
    assert_eq!(
        queue::enqueue_once(
            t.c(),
            &w.item(),
            &after_scan(BATCH, "s1"),
            "another",
            Digests {
                attempt: None,
                question: "q"
            },
            NOW,
        )
        .unwrap(),
        Once::OtherEpoch
    );
    assert_eq!(t.count("SELECT COUNT(*) FROM delegated_work"), 2);
    // A row that ended takes no more requests.
    dispatches::skip(t.c(), "s1", SkipReason::ConsentLapsed, AT).unwrap();
    assert_eq!(t.once("s1", BATCH, &w, "q"), Once::NotOwed);
    assert_eq!(t.get("s1").unwrap().queued, 2);
}

#[test]
fn a_batch_of_a_scan_reads_as_after_scan_and_outlives_its_record() {
    let t = T::new();
    t.owed("s1");
    t.once("s1", BATCH, &identify("w1", 0), "q");
    let check = |t: &T| {
        let batch = queue::batch(t.c(), BATCH).unwrap().unwrap();
        assert_eq!(batch.origin, BatchOrigin::AfterScan);
        assert_eq!(batch.origin.as_str(), "after_scan");
        assert_eq!(batch.scan_id.as_deref(), Some("s1"));
        let items = queue::desktop_items(t.c()).unwrap();
        assert_eq!(items[0].batch_origin, Some(BatchOrigin::AfterScan));
        assert_eq!(items[0].scan_id.as_deref(), Some("s1"));
    };
    check(&t);
    t.c()
        .execute("DELETE FROM scan_commits WHERE id = 's1'", [])
        .unwrap();
    check(&t);
}

#[test]
fn an_unknown_stored_origin_is_an_error_not_a_fix_all() {
    let t = T::new();
    t.owed("s1");
    t.once("s1", BATCH, &identify("w1", 0), "q");
    t.c()
        .execute_batch(
            "PRAGMA ignore_check_constraints = ON;
             UPDATE work_batches SET scan_id = NULL, origin = 'something_new';",
        )
        .unwrap();
    assert!(queue::batch(t.c(), BATCH).is_err());
    assert!(queue::batches(t.c()).is_err());
    assert!(queue::desktop_items(t.c()).is_err());
}

#[test]
fn cancel_waiting_takes_only_the_queued_requests_of_after_scan_batches() {
    let t = T::new();
    t.owed("s1");
    t.owed("s2");
    for (n, state) in STATES.iter().take(5).enumerate() {
        let w = identify(&format!("w{n}"), n);
        assert_eq!(t.once("s1", BATCH, &w, "q"), Once::Queued);
        t.set_state(Some(&w.id), state);
    }
    t.once("s2", OTHER_BATCH, &identify("other-scan", 5), "q");
    // A queued request of another origin, and one of no batch.
    let fix = NewBatch {
        id: "fix",
        origin: BatchOrigin::FixAll,
        check_id: Some("no-cover-art"),
        scan_id: None,
        started_at: NOW,
    };
    queue::enqueue_batched(
        t.c(),
        &[Work::new("in-fix", 0, "cover.research").item()],
        &fix,
        NOW,
    )
    .unwrap();
    queue::enqueue(
        t.c(),
        &[Work::new("alone", 1, "cover.research").item()],
        NOW,
    )
    .unwrap();
    let states = |t: &T| -> Vec<(String, String)> {
        let mut s = t
            .c()
            .prepare("SELECT id, state FROM delegated_work ORDER BY id")
            .unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let before = states(&t);
    let cancelled = |before: &[(String, String)], ids: &[&str]| {
        before
            .iter()
            .map(|(id, s)| {
                let s = if ids.contains(&id.as_str()) {
                    "cancelled".into()
                } else {
                    s.clone()
                };
                (id.clone(), s)
            })
            .collect::<Vec<_>>()
    };
    // One scan's.
    assert_eq!(
        queue::cancel_waiting_after_scan(t.c(), Some("s2"), NOW).unwrap(),
        1
    );
    assert_eq!(states(&t), cancelled(&before, &["other-scan"]));
    // Every scan's.
    assert_eq!(
        queue::cancel_waiting_after_scan(t.c(), None, NOW).unwrap(),
        1
    );
    assert_eq!(states(&t), cancelled(&before, &["other-scan", "w0"]));
    // A queued request of an earlier epoch is left as it is.
    t.c()
        .execute(
            "UPDATE delegated_work SET state = 'queued' WHERE id = 'w0'",
            [],
        )
        .unwrap();
    queue::rotate_epoch(t.c(), Some(LIB), NOW).unwrap();
    assert_eq!(
        queue::cancel_waiting_after_scan(t.c(), None, NOW).unwrap(),
        0
    );
}
