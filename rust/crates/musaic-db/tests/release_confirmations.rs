//! Who confirmed a release (spec 020): the row beside the chosen mark, the
//! writers that keep the two together, what follows an album through a rename,
//! a merge and a removal, and the rule's one guarded write.

use musaic_db::automation_runs::{self, NewScanRun, Outcome, RunState};
use musaic_db::release_confirmations::{
    self as confirmations, ConfirmResult, ConfirmedBy, CurrentInputs, RuleConfirmation,
};
use musaic_db::renames::{ALBUM_ID_HOLDERS, album_key_in_use, rename_album_directory};
use musaic_db::{Db, mb_anchor};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, params};

const LIB: &str = "/music";
const NOW: &str = "2026-11-18T12:00:00Z";
const RULE: &str = "confirm-unique-release@1";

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
        T { _dir: dir, db }
    }

    fn c(&self) -> &Connection {
        self.db.connection()
    }

    fn album(&self, id: &str) -> &Self {
        self.c()
            .execute(
                "INSERT INTO albums (id, library_path, path, dir_name, track_count, title, artist) \
                 VALUES (?1, ?2, ?3, ?1, 2, 'Title', 'Artist')",
                params![id, LIB, format!("{LIB}/{id}")],
            )
            .unwrap();
        self
    }

    fn rows(&self, sql: &str) -> Vec<String> {
        let mut stmt = self.c().prepare(sql).unwrap();
        let n = stmt.column_count();
        stmt.query_map([], |r| {
            Ok((0..n)
                .map(|i| match r.get_ref(i).unwrap() {
                    ValueRef::Null => "NULL".into(),
                    ValueRef::Integer(v) => v.to_string(),
                    ValueRef::Real(v) => v.to_string(),
                    ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
                    ValueRef::Blob(b) => format!("{b:?}"),
                })
                .collect::<Vec<_>>()
                .join("|"))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    fn who(&self, album: &str) -> Option<(ConfirmedBy, Option<String>)> {
        confirmations::get(self.c(), album)
            .unwrap()
            .map(|c| (c.confirmed_by, c.release_mbid))
    }

    /// A running scan run of this library, with these albums waiting.
    fn run(&self, albums: &[&str]) -> String {
        self.c()
            .execute(
                "INSERT INTO scan_commits (seq, id, library_path, library_epoch, committed_at, \
                 first_scan, album_count, new_count, changed_count, returned_count, \
                 missing_count, last_check_run_id) SELECT 1, 'scan-1', ?1, epoch, 't', 0, 1, 1, \
                 0, 0, 0, 0 FROM library_epoch",
                [LIB],
            )
            .unwrap();
        let run = automation_runs::insert_scan_run(
            self.c(),
            &NewScanRun {
                scan_id: "scan-1",
                consent_id: "consent",
                rule_id: RULE,
                library_path: LIB,
                skipped: None,
            },
            NOW,
        )
        .unwrap()
        .unwrap();
        assert!(automation_runs::set_state(self.c(), &run, RunState::Running, None, NOW).unwrap());
        let albums: Vec<_> = albums
            .iter()
            .map(|a| (a.to_string(), "Title".to_string(), "Artist".to_string()))
            .collect();
        automation_runs::add_albums(self.c(), &run, &albums).unwrap();
        run
    }

    fn confirm(&self, run: &str, album: &str) -> ConfirmResult {
        self.confirm_seen(run, album, "database", None)
    }

    fn confirm_seen(
        &self,
        run: &str,
        album: &str,
        current: &str,
        excluded: Option<&str>,
    ) -> ConfirmResult {
        confirmations::confirm_by_rule(
            self.c(),
            &RuleConfirmation {
                run_id: run,
                album_id: album,
                release_mbid: "rel",
                release_group_mbid: "rg",
                rule_id: RULE,
                evidence: r#"{"compared":1}"#,
                inputs_digest: "inputs",
                database_digest: "database",
            },
            NOW,
            |_| {
                Ok(CurrentInputs {
                    database_digest: current.into(),
                    question_digest: Some("question".into()),
                    excluded: excluded.map(str::to_string),
                })
            },
        )
        .unwrap()
    }

    fn anchor(&self, album: &str) -> Vec<String> {
        self.rows(&format!(
            "SELECT mb_release_group_mbid, mb_release_mbid, mb_match_score, mb_last_checked_at, \
             mb_anchor_chosen FROM albums WHERE id = '{album}'"
        ))
    }

    fn decisions(&self) -> Vec<String> {
        self.rows("SELECT album_id, outcome, reason FROM automation_decisions ORDER BY rowid")
    }
}

#[test]
fn an_approved_match_is_recorded_as_the_collectors() {
    let t = T::new();
    t.album("a");
    assert!(mb_anchor::set_chosen_mb_anchor(t.c(), "a", "rg", "rel", NOW).unwrap());
    let row = confirmations::get(t.c(), "a").unwrap().unwrap();
    assert_eq!(row.confirmed_by, ConfirmedBy::Collector);
    assert_eq!(row.release_mbid.as_deref(), Some("rel"));
    assert_eq!(row.release_group_mbid.as_deref(), Some("rg"));
    assert_eq!(row.rule_id, None);
    assert_eq!(row.confirmed_at.as_deref(), Some(NOW));
    assert_eq!(t.rows("SELECT COUNT(*) FROM release_confirmations"), ["1"]);
    // An album that does not exist gains nothing.
    assert!(!mb_anchor::set_chosen_mb_anchor(t.c(), "gone", "rg", "rel", NOW).unwrap());
    assert_eq!(t.rows("SELECT COUNT(*) FROM release_confirmations"), ["1"]);
}

#[test]
fn a_collector_replaces_a_rules_confirmation() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    assert!(matches!(
        t.confirm(&run, "a"),
        ConfirmResult::Written { .. }
    ));
    mb_anchor::set_chosen_mb_anchor(t.c(), "a", "rg", "other", NOW).unwrap();
    let row = confirmations::get(t.c(), "a").unwrap().unwrap();
    assert_eq!(row.confirmed_by, ConfirmedBy::Collector);
    assert_eq!(row.release_mbid.as_deref(), Some("other"));
    assert_eq!(
        (
            row.rule_id,
            row.evidence_digest,
            row.decision_id,
            row.prior_question_digest
        ),
        (None, None, None, None)
    );
}

#[test]
fn rejecting_a_match_removes_its_confirmation_with_the_mark() {
    let t = T::new();
    t.album("a");
    mb_anchor::set_chosen_mb_anchor(t.c(), "a", "rg", "rel", NOW).unwrap();
    mb_anchor::clear_album_mb_anchor(t.c(), "a").unwrap();
    assert_eq!(t.who("a"), None);
    assert_eq!(t.rows("SELECT COUNT(*) FROM release_confirmations"), ["0"]);
    assert_eq!(t.anchor("a"), ["NULL|NULL|NULL|NULL|0"]);
}

#[test]
fn a_failed_write_leaves_neither_mark_nor_row() {
    let t = T::new();
    t.album("a");
    t.c()
        .execute_batch(
            "CREATE TRIGGER stop BEFORE INSERT ON release_confirmations
             BEGIN SELECT RAISE(ABORT, 'stopped'); END",
        )
        .unwrap();
    assert!(mb_anchor::set_chosen_mb_anchor(t.c(), "a", "rg", "rel", NOW).is_err());
    assert_eq!(t.anchor("a"), ["NULL|NULL|NULL|NULL|0"]);
    assert_eq!(t.rows("SELECT COUNT(*) FROM release_confirmations"), ["0"]);
    // Inside a caller's transaction too.
    let tx = musaic_db::immediate(t.c()).unwrap();
    assert!(mb_anchor::set_chosen_mb_anchor(&tx, "a", "rg", "rel", NOW).is_err());
    tx.commit().unwrap();
    assert_eq!(t.anchor("a"), ["NULL|NULL|NULL|NULL|0"]);
}

#[test]
fn an_ordinary_lookup_changes_neither_whoever_confirmed() {
    let t = T::new();
    t.album("a").album("b");
    mb_anchor::set_chosen_mb_anchor(t.c(), "a", "rg", "rel", NOW).unwrap();
    let run = t.run(&["b"]);
    t.confirm(&run, "b");
    for album in ["a", "b"] {
        let before = (t.anchor(album), t.who(album));
        assert!(
            !mb_anchor::set_album_mb_anchor(t.c(), album, "other", Some("x"), 100, "later")
                .unwrap()
        );
        assert!(
            !mb_anchor::set_album_mb_anchor_if(
                t.c(),
                album,
                Some("rg"),
                "other",
                Some("x"),
                100,
                "later"
            )
            .unwrap()
        );
        assert_eq!((t.anchor(album), t.who(album)), before);
    }
}

#[test]
fn a_chosen_mark_without_a_row_reads_as_the_collectors() {
    let t = T::new();
    t.album("a");
    t.c()
        .execute(
            "UPDATE albums SET mb_anchor_chosen = 1, mb_release_group_mbid = 'rg' WHERE id = 'a'",
            [],
        )
        .unwrap();
    assert_eq!(t.who("a"), Some((ConfirmedBy::Collector, None)));
    assert!(confirmations::consistent(t.c()).unwrap());
    assert_eq!(t.rows("SELECT COUNT(*) FROM release_confirmations"), ["0"]);
}

#[test]
fn a_rule_row_that_disagrees_with_the_mark_is_reported() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    t.confirm(&run, "a");
    assert!(confirmations::consistent(t.c()).unwrap());
    // What a build that does not know the row would do.
    for sql in [
        "UPDATE albums SET mb_release_mbid = 'other' WHERE id = 'a'",
        "UPDATE albums SET mb_release_mbid = 'rel', mb_anchor_chosen = 0 WHERE id = 'a'",
    ] {
        t.c().execute(sql, []).unwrap();
        assert!(!confirmations::consistent(t.c()).unwrap(), "{sql}");
    }
    t.c()
        .execute_batch("DROP TABLE release_confirmations")
        .unwrap();
    assert!(confirmations::consistent(t.c()).is_err());
}

#[test]
fn a_rename_moves_the_confirmation_and_decisions() {
    let mut t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    t.confirm(&run, "a");
    rename_album_directory(t.db.connection_mut(), "a", "b", "/music/b", "b").unwrap();
    assert_eq!(t.who("a"), None);
    assert_eq!(t.who("b"), Some((ConfirmedBy::Rule, Some("rel".into()))));
    assert_eq!(t.decisions(), ["b|confirmed|NULL"]);
    assert!(t.rows("PRAGMA foreign_key_check").is_empty());
    assert!(album_key_in_use(t.c(), "b", "/nowhere").unwrap());
}

#[test]
fn an_adopted_folder_keeps_them() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    t.confirm(&run, "a");
    let tx = musaic_db::immediate(t.c()).unwrap();
    musaic_db::renames::move_album_rows(&tx, "a", "b", "/music/B", "B").unwrap();
    tx.commit().unwrap();
    assert_eq!(t.who("b"), Some((ConfirmedBy::Rule, Some("rel".into()))));
    assert_eq!(t.decisions(), ["b|confirmed|NULL"]);
}

#[test]
fn removing_an_album_drops_its_confirmation_and_keeps_its_decisions() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    t.confirm(&run, "a");
    assert!(musaic_db::albums::delete_album(t.c(), "a").unwrap());
    assert_eq!(t.rows("SELECT COUNT(*) FROM release_confirmations"), ["0"]);
    assert_eq!(t.decisions(), ["NULL|confirmed|NULL"]);
    assert_eq!(
        t.rows("SELECT title, artist FROM automation_decisions"),
        ["Title|Artist"]
    );
}

#[test]
fn a_removed_albums_decisions_do_not_block_its_id() {
    let t = T::new();
    t.album("a").album("other");
    let run = t.run(&["a"]);
    t.confirm(&run, "a");
    musaic_db::albums::delete_album(t.c(), "a").unwrap();
    for holder in ["release_confirmations", "automation_decisions"] {
        assert!(ALBUM_ID_HOLDERS.contains(&holder), "{holder}");
    }
    assert!(!album_key_in_use(t.c(), "a", "/nowhere").unwrap());
}

// ---------------- confirm_by_rule ----------------

#[test]
fn it_writes_mark_release_row_and_decision_together() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    let ConfirmResult::Written { decision_id } = t.confirm(&run, "a") else {
        panic!("not written");
    };
    assert_eq!(t.anchor("a"), ["rg|rel|NULL|NULL|1"]);
    let row = confirmations::get(t.c(), "a").unwrap().unwrap();
    assert_eq!(row.confirmed_by, ConfirmedBy::Rule);
    assert_eq!(row.rule_id.as_deref(), Some(RULE));
    assert_eq!(row.evidence_digest.as_deref(), Some("inputs"));
    assert_eq!(row.decision_id.as_deref(), Some(decision_id.as_str()));
    assert_eq!(row.prior_question_digest.as_deref(), Some("question"));
    assert_eq!(row.confirmed_at.as_deref(), Some(NOW));
    assert_eq!(
        t.rows(
            "SELECT id, outcome, release_mbid, release_group_mbid, inputs_digest, evidence, \
             refreshed, decided_at FROM automation_decisions"
        ),
        [format!(
            "{decision_id}|confirmed|rel|rg|inputs|{{\"compared\":1}}|0|{NOW}"
        )]
    );
}

#[test]
fn score_and_last_checked_stay() {
    let t = T::new();
    t.album("a");
    mb_anchor::set_album_mb_anchor(t.c(), "a", "rg", None, 41, "earlier").unwrap();
    let run = t.run(&["a"]);
    t.confirm(&run, "a");
    assert_eq!(t.anchor("a"), ["rg|rel|41|earlier|1"]);
}

/// A refusal writes its decision and nothing else.
fn refused(t: &T, run: &str, album: &str, result: ConfirmResult, outcome: Outcome, reason: &str) {
    assert_eq!(
        result,
        ConfirmResult::Refused {
            outcome,
            reason: reason.into()
        }
    );
    assert_eq!(
        t.rows(&format!(
            "SELECT outcome, reason FROM automation_decisions WHERE run_id = '{run}'"
        )),
        [format!("{}|{reason}", outcome.as_str())]
    );
    assert_eq!(
        t.rows("SELECT COUNT(*) FROM release_confirmations WHERE confirmed_by = 'rule'"),
        ["0"],
        "{album}"
    );
}

#[test]
fn refuses_a_missing_album() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    musaic_db::albums::mark_album_missing(t.c(), "a", NOW).unwrap();
    let before = t.anchor("a");
    let r = t.confirm(&run, "a");
    refused(&t, &run, "a", r, Outcome::Excluded, "missing");
    assert_eq!(t.anchor("a"), before);
}

#[test]
fn refuses_a_chosen_album() {
    let t = T::new();
    t.album("a");
    t.c()
        .execute("UPDATE albums SET mb_anchor_chosen = 1 WHERE id = 'a'", [])
        .unwrap();
    let run = t.run(&["a"]);
    let before = t.anchor("a");
    let r = t.confirm(&run, "a");
    refused(&t, &run, "a", r, Outcome::Excluded, "collector_choice");
    assert_eq!(t.anchor("a"), before);
}

#[test]
fn refuses_any_existing_confirmation() {
    let t = T::new();
    t.album("a");
    confirmations::put_collector(t.c(), "a", Some("rg"), "rel", NOW).unwrap();
    let run = t.run(&["a"]);
    let r = t.confirm(&run, "a");
    refused(&t, &run, "a", r, Outcome::Excluded, "collector_choice");
    assert_eq!(t.anchor("a"), ["NULL|NULL|NULL|NULL|0"]);
}

#[test]
fn refuses_a_blocked_group() {
    let t = T::new();
    t.album("a");
    // Any rejected match keeps the rule away, not only this group.
    mb_anchor::add_blocked_mb_release_group(t.c(), "a", "another", NOW).unwrap();
    let run = t.run(&["a"]);
    let r = t.confirm(&run, "a");
    refused(&t, &run, "a", r, Outcome::Excluded, "rejected");
    assert_eq!(t.anchor("a"), ["NULL|NULL|NULL|NULL|0"]);
}

#[test]
fn refuses_an_album_with_an_unresolved_request() {
    let t = T::new();
    t.album("a");
    t.c()
        .execute(
            "INSERT INTO delegated_work (id, group_id, kind, album_id, library_epoch, \
             base_revision, state, input_json, input_digest, created_at, updated_at, \
             available_at, attempts, max_attempts) SELECT 'w', 'w', 'metadata.identify', 'a', \
             epoch, 'r', 'awaiting_review', '{}', 'd', 1, 1, 1, 0, 3 FROM library_epoch",
            [],
        )
        .unwrap();
    let run = t.run(&["a"]);
    let r = t.confirm(&run, "a");
    refused(&t, &run, "a", r, Outcome::Excluded, "open_request");
    assert_eq!(t.anchor("a"), ["NULL|NULL|NULL|NULL|0"]);
}

#[test]
fn refuses_changed_inputs() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    let r = t.confirm_seen(&run, "a", "database now", None);
    refused(&t, &run, "a", r, Outcome::Changed, "inputs_changed");
    assert_eq!(t.anchor("a"), ["NULL|NULL|NULL|NULL|0"]);
}

#[test]
fn refuses_what_the_caller_excludes_inside_the_transaction() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    let r = t.confirm_seen(&run, "a", "database", Some("prior_decision"));
    refused(&t, &run, "a", r, Outcome::Excluded, "prior_decision");
}

#[test]
fn refuses_another_epoch() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    t.c()
        .execute("UPDATE library_epoch SET epoch = 'restored'", [])
        .unwrap();
    let r = t.confirm(&run, "a");
    refused(&t, &run, "a", r, Outcome::Changed, "database_changed");
    assert_eq!(t.anchor("a"), ["NULL|NULL|NULL|NULL|0"]);
}

#[test]
fn refuses_a_run_that_is_not_running() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    assert!(automation_runs::set_state(t.c(), &run, RunState::Cancelled, None, NOW).unwrap());
    let before = t.decisions();
    assert_eq!(
        t.confirm(&run, "a"),
        ConfirmResult::NotWritten("run_not_running")
    );
    // A finished run's history is not touched.
    assert_eq!(t.decisions(), before);
    assert_eq!(t.anchor("a"), ["NULL|NULL|NULL|NULL|0"]);
}

#[test]
fn a_second_decision_for_the_same_run_and_album_is_refused() {
    let t = T::new();
    t.album("a");
    let run = t.run(&["a"]);
    t.confirm(&run, "a");
    // Even after the collector took the match back.
    mb_anchor::clear_album_mb_anchor(t.c(), "a").unwrap();
    let before = t.decisions();
    assert_eq!(t.confirm(&run, "a"), ConfirmResult::NotWritten("decided"));
    assert_eq!(t.decisions(), before);
    assert_eq!(t.anchor("a"), ["NULL|NULL|NULL|NULL|0"]);
    assert_eq!(t.who("a"), None);
}
