//! The `research` operations (spec 015): what a preview says, what a
//! confirmation queues, and everything it refuses. Albums are seeded row by
//! row over small folders, each with a recorded lookup, so each case holds
//! exactly what it names.

mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Barrier, Mutex};

use common::{FakeClock, Scratch, app_with, hold_restore};
use musaic_app::App;
use musaic_app::ops::research::{
    Changes, ConfirmEvent, ConfirmRequest, ConfirmResult, Listed, NotConfirmable, Preview,
    PreviewRequest, Scope,
};
use musaic_app::ops::review::{Filter, FilterKind};
use musaic_app::ops::{Listening, OpError, error::Details};
use musaic_commands::{Decision, PermissionKind};
use musaic_db::local_attempts::{self, Attempt, Outcome};
use musaic_events::{AgentWhat, Event, EventKind, Subscriber, Topic};
use musaic_services::research_classify::{QuestionKind, Reason};
use rusqlite::{Connection, params};

const TAKES_WORK: &[PermissionKind] =
    &[PermissionKind::LibraryRead, PermissionKind::ProposalSubmit];

struct World {
    app: App,
    scratch: Scratch,
    clock: FakeClock,
    lib: String,
}

impl World {
    /// A library folder, no album, no assistant.
    fn empty() -> World {
        let clock = FakeClock::new();
        let c = clock.clone();
        let (app, scratch) = app_with(move |b| b.clock(c.wall()));
        let lib = scratch.tmp.path().join("music");
        std::fs::create_dir_all(&lib).unwrap();
        app.ops()
            .library()
            .set_library_dir(lib.to_str().unwrap())
            .unwrap();
        let lib = app.library_dir().unwrap();
        World {
            app,
            scratch,
            clock,
            lib,
        }
    }

    /// `n` unidentified albums `a000..`, each looked up with no match, and
    /// one assistant that may take work.
    fn with_albums(n: usize) -> (World, String) {
        let w = World::empty();
        for i in 0..n {
            w.album(&format!("a{i:03}"));
        }
        let pairing = w.pair("helper", TAKES_WORK);
        (w, pairing)
    }

    fn conn(&self) -> Connection {
        musaic_db::open_connection(self.app.db_path()).unwrap()
    }

    fn folder(&self, id: &str) -> PathBuf {
        PathBuf::from(&self.lib).join(id)
    }

    /// An unidentified album with one file and a completed lookup of it.
    fn album(&self, id: &str) {
        let dir = self.folder(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("01 One.flac"), b"not audio").unwrap();
        self.conn()
            .execute(
                "INSERT OR IGNORE INTO libraries (path) VALUES (?1)",
                [&self.lib],
            )
            .unwrap();
        self.conn()
            .execute(
                "INSERT INTO albums (id, library_path, path, dir_name, artist, title, \
                     track_count) VALUES (?1, ?2, ?3, ?1, 'Artist', ?4, 1)",
                params![id, self.lib, dir.to_str().unwrap(), format!("Title {id}")],
            )
            .unwrap();
        self.looked_up(id, Outcome::NoMatch);
    }

    fn looked_up(&self, id: &str, outcome: Outcome) {
        let c = self.conn();
        let digest = musaic_services::attempt::attempt_digest(&c, id)
            .unwrap()
            .unwrap();
        local_attempts::record(
            &c,
            &Attempt {
                album_id: id.into(),
                inputs_digest: digest,
                outcome,
                reason: None,
                cover_found: Some(false),
                unmatched_tracks: Some(0),
                at: 1,
            },
        )
        .unwrap();
    }

    fn sql(&self, sql: &str) {
        self.conn().execute_batch(sql).unwrap();
    }

    fn matched(&self, id: &str) {
        self.sql(&format!(
            "UPDATE albums SET mb_release_group_mbid = 'rg', mb_release_mbid = 'r' \
             WHERE id = '{id}'"
        ));
    }

    fn finding(&self, check: &str, id: &str) {
        musaic_db::findings::upsert_finding(
            &self.conn(),
            check,
            Some(id),
            "warn",
            check,
            None,
            "2026-01-01T00:00:00Z",
        )
        .unwrap();
    }

    fn pair(&self, name: &str, scopes: &[PermissionKind]) -> String {
        self.app
            .ops()
            .agent()
            .create_pairing(name, scopes)
            .unwrap()
            .pairing
            .id
    }

    fn preview(&self, scope: Scope) -> Preview {
        self.app
            .ops()
            .research()
            .preview(&PreviewRequest {
                scope,
                offset: 0,
                limit: None,
                compare_with: None,
                rows_of: Vec::new(),
                scan: None,
            })
            .unwrap()
    }

    fn compare(&self, scope: Scope, with: &str) -> Result<Preview, OpError> {
        self.app.ops().research().preview(&PreviewRequest {
            scope,
            offset: 0,
            limit: None,
            compare_with: Some(with.into()),
            rows_of: Vec::new(),
            scan: None,
        })
    }

    /// Rename an album's row, as a rename does.
    fn rename(&self, old: &str, new: &str) {
        self.sql(&format!(
            "UPDATE albums SET id = '{new}' WHERE id = '{old}'"
        ));
        self.app.bus().publish(&Event::AlbumRenamed {
            old_album_id: old.into(),
            new_album_id: new.into(),
        });
    }

    fn remove(&self, id: &str) {
        self.sql(&format!("DELETE FROM albums WHERE id = '{id}'"));
    }

    fn confirm_with(
        &self,
        preview: &str,
        removed: &[&str],
        hint: Option<&str>,
        sink: &mut dyn FnMut(ConfirmEvent) -> Listening,
    ) -> Result<Option<ConfirmResult>, OpError> {
        self.app.ops().research().confirm(
            &ConfirmRequest {
                preview_id: preview.into(),
                removed: removed.iter().map(|s| s.to_string()).collect(),
                hint: hint.map(str::to_string),
            },
            sink,
        )
    }

    fn confirm(&self, preview: &Preview) -> ConfirmResult {
        self.confirm_with(&preview.preview_id, &[], None, &mut |_| Listening::Yes)
            .unwrap()
            .unwrap()
    }

    fn refused(&self, preview: &str) -> OpError {
        let mut events = 0;
        let e = self
            .confirm_with(preview, &[], None, &mut |_| {
                events += 1;
                Listening::Yes
            })
            .unwrap_err();
        assert_eq!(events, 0, "a refusal comes before the first event");
        e
    }

    /// `(album, kind)` of every request.
    fn requests(&self) -> Vec<(String, String)> {
        let c = self.conn();
        let mut s = c
            .prepare("SELECT album_id, kind FROM delegated_work ORDER BY album_id, kind")
            .unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn albums_asked(&self) -> BTreeSet<String> {
        self.requests().into_iter().map(|(a, _)| a).collect()
    }
}

fn reason(p: &Preview, reason: Reason) -> u64 {
    p.exclusions
        .iter()
        .find(|e| e.reason == reason)
        .map_or(0, |e| e.albums)
}

fn row_ids(p: &Preview) -> Vec<&str> {
    p.rows.iter().map(|r| r.album_id.as_str()).collect()
}

fn blocked(r: &ConfirmResult) -> Vec<(&str, &str)> {
    r.blocked_albums
        .iter()
        .map(|a| (a.album_id.as_str(), a.reason.as_str()))
        .collect()
}

fn is_conflict(e: &OpError, details: &Details) -> bool {
    matches!(e, OpError::Conflict { details: Some(d), .. } if d == details)
}

// ---------- limited to a scan ----------

impl World {
    /// A current scan record listing `new`.
    fn scan_record(&self, id: &str, new: &[&str]) {
        let c = self.conn();
        let library = musaic_scan::py_resolve(std::path::Path::new(&self.lib))
            .to_string_lossy()
            .into_owned();
        let epoch = musaic_db::delegated_work::epoch(&c).unwrap();
        c.execute(
            "INSERT INTO scan_commits (id, library_path, library_epoch, committed_at, first_scan, \
             album_count, new_count, changed_count, returned_count, missing_count, \
             last_check_run_id) VALUES (?1, ?2, ?3, 't', 0, ?4, ?4, 0, 0, 0, 0)",
            params![id, library, epoch, new.len() as i64],
        )
        .unwrap();
        for album in new {
            c.execute(
                "INSERT INTO scan_commit_albums (scan_id, album_id, kind) VALUES (?1, ?2, 'new')",
                [id, album],
            )
            .unwrap();
        }
    }

    fn limited(&self, scope: Scope, scan: &str) -> Result<Preview, OpError> {
        self.app.ops().research().preview(&PreviewRequest {
            scope,
            offset: 0,
            limit: None,
            compare_with: None,
            rows_of: Vec::new(),
            scan: Some(scan.into()),
        })
    }
}

fn all_of(check: &str) -> Scope {
    Scope::Matching(Filter {
        kind: FilterKind::Check,
        check: Some(check.into()),
        album: None,
    })
}

fn is_scan_gone(r: &Result<Preview, OpError>) -> bool {
    matches!(
        r,
        Err(OpError::Gone {
            code: Some("scan_gone"),
            ..
        })
    )
}

#[test]
fn research_limited_to_a_scan_asks_only_about_its_new_albums() {
    let (w, _) = World::with_albums(5);
    for a in ["a000", "a001", "a002"] {
        w.finding("no-cover-art", a);
    }
    w.scan_record("s1", &["a001", "a002", "a004"]);

    let p = w.limited(all_of("no-cover-art"), "s1").unwrap();
    assert_eq!(row_ids(&p), ["a001", "a002"]);
    let selected = Scope::Selected(vec!["a004".into(), "a001".into()]);
    assert_eq!(
        row_ids(&w.limited(selected, "s1").unwrap()),
        ["a001", "a004"]
    );
    let outside = w.limited(Scope::Selected(vec!["a000".into(), "a001".into()]), "s1");
    assert!(
        matches!(outside, Err(OpError::InvalidInput { .. })),
        "{outside:?}"
    );
    for scope in [Scope::All, Scope::Album("a001".into())] {
        let refused = w.limited(scope, "s1");
        assert!(
            matches!(refused, Err(OpError::InvalidInput { .. })),
            "{refused:?}"
        );
    }
    let empty = w.limited(all_of("no-cover-art"), "");
    assert!(matches!(empty, Err(OpError::InvalidInput { .. })));
    assert!(is_scan_gone(&w.limited(all_of("no-cover-art"), "nope")));
    w.scan_record("s0", &[]);
    assert_eq!(w.limited(all_of("no-cover-art"), "s0").unwrap().albums, 0);
    assert!(w.requests().is_empty(), "a preview queues nothing");

    let p = w.limited(all_of("no-cover-art"), "s1").unwrap();
    let done = w.confirm(&p);
    assert!(done.queued > 0);
    assert_eq!(
        w.albums_asked(),
        BTreeSet::from(["a001".to_string(), "a002".to_string()])
    );
}

#[test]
fn a_confirmation_checks_the_scan_again() {
    let (w, _) = World::with_albums(2);
    w.finding("no-cover-art", "a000");
    w.scan_record("s1", &["a000"]);
    let p = w.limited(all_of("no-cover-art"), "s1").unwrap();
    w.sql("DELETE FROM scan_commits WHERE id = 's1'");
    let refused = w.refused(&p.preview_id);
    assert!(
        matches!(
            refused,
            OpError::Gone {
                code: Some("scan_gone"),
                ..
            }
        ),
        "{refused:?}"
    );
    assert!(w.requests().is_empty());
}

// ---------- preview ----------

#[test]
fn a_preview_counts_lists_and_says_what_is_left_out() {
    let (w, _) = World::with_albums(10);
    // Artwork on a matched album; one Missing, one never looked up, one with
    // nothing open.
    w.matched("a001");
    w.finding("no-cover-art", "a001");
    w.sql("UPDATE albums SET missing_since = 't' WHERE id = 'a002'");
    w.sql("DELETE FROM local_attempts WHERE album_id = 'a003'");
    w.matched("a004");

    let ops = w.app.ops();
    let research = ops.research();
    let p = w.preview(Scope::All);
    assert_eq!(p.albums, 7);
    assert_eq!(p.questions.identification, 6);
    assert_eq!(p.questions.artwork, 1);
    assert_eq!(p.questions.metadata, 0);
    assert_eq!(p.already_requested, 0);
    assert_eq!(reason(&p, Reason::Missing), 1);
    assert_eq!(reason(&p, Reason::NoAttempt), 1);
    assert_eq!(p.exclusions.len(), 2);
    assert_eq!(
        p.exclusions[0].sample[0],
        ("a002".into(), "Title a002".into())
    );
    assert_eq!(p.not_confirmable, None);
    assert_eq!(p.hint_limit, 1000);
    assert_eq!(
        p.shared,
        [
            "album_title",
            "artist",
            "track_titles",
            "file_names",
            "hint"
        ]
    );

    let window = research
        .preview(&PreviewRequest {
            scope: Scope::All,
            offset: 2,
            limit: Some(3),
            compare_with: None,
            rows_of: Vec::new(),
            scan: None,
        })
        .unwrap();
    assert_eq!(row_ids(&window), &row_ids(&p)[2..5]);
    assert_eq!(window.albums, p.albums);
    assert_eq!(window.questions, p.questions);
    assert_eq!(window.preview_id, p.preview_id);
    assert!(w.requests().is_empty(), "a preview queues nothing");
}

#[test]
fn each_scope_asks_about_its_albums_only() {
    let (w, _) = World::with_albums(5);
    w.matched("a001");
    w.finding("no-cover-art", "a001");
    let filter = Filter {
        kind: FilterKind::Check,
        check: Some("no-cover-art".into()),
        album: None,
    };
    assert_eq!(row_ids(&w.preview(Scope::Matching(filter))), ["a001"]);
    let selected = Scope::Selected(vec!["a003".into(), "a002".into()]);
    assert_eq!(row_ids(&w.preview(selected)), ["a002", "a003"]);
    assert_eq!(row_ids(&w.preview(Scope::Album("a004".into()))), ["a004"]);
    assert_eq!(w.preview(Scope::All).albums, 5);

    let ask = |scope| {
        w.app.ops().research().preview(&PreviewRequest {
            scope,
            offset: 0,
            limit: None,
            compare_with: None,
            rows_of: Vec::new(),
            scan: None,
        })
    };
    for scope in [
        Scope::Album("gone".into()),
        Scope::Selected(vec!["a001".into(), "gone".into()]),
    ] {
        assert!(matches!(ask(scope), Err(OpError::InvalidInput { .. })));
    }
    let (bare, _scratch) = common::app();
    let e = bare
        .ops()
        .research()
        .preview(&PreviewRequest {
            scope: Scope::All,
            offset: 0,
            limit: None,
            compare_with: None,
            rows_of: Vec::new(),
            scan: None,
        })
        .unwrap_err();
    assert!(matches!(e, OpError::NoLibrary { .. }), "{e:?}");
}

#[test]
fn a_preview_that_cannot_be_confirmed_says_why_and_answers_during_other_work() {
    let w = World::empty();
    w.album("a000");
    let none = w.preview(Scope::All);
    assert_eq!(none.not_confirmable, Some(NotConfirmable::NoAssistant));
    assert_eq!(none.albums, 1, "it still says what would be asked");

    w.pair("helper", TAKES_WORK);
    w.confirm(&w.preview(Scope::All));
    let again = w.preview(Scope::All);
    assert_eq!(again.already_requested, 1);
    assert_eq!(again.not_confirmable, Some(NotConfirmable::NothingEligible));

    let _work = w.app.gate().begin_work().unwrap();
    assert_eq!(w.preview(Scope::All).albums, 1);
}

#[test]
fn the_assistants_are_listed_with_what_each_may_do() {
    let w = World::empty();
    w.album("a000");
    let may = w.pair("may", TAKES_WORK);
    let refuses = w.pair("refuses", TAKES_WORK);
    let reads = w.pair("reads", &[PermissionKind::LibraryRead]);
    let gone = w.pair("gone", TAKES_WORK);
    let ops = w.app.ops();
    let agent = ops.agent();
    agent
        .set_policy(
            &refuses,
            &[(PermissionKind::ProposalSubmit, Decision::Refuse)],
        )
        .unwrap();
    agent.revoke_pairing(&gone).unwrap();

    let p = w.preview(Scope::All);
    let listed: Vec<(&str, bool, bool)> = p
        .assistants
        .iter()
        .map(|a| (a.pairing_id.as_str(), a.may_take_work, a.listening))
        .collect();
    assert_eq!(listed.len(), 3, "{listed:?}");
    for (id, expect) in [(&may, true), (&refuses, false), (&reads, false)] {
        assert!(listed.contains(&(id.as_str(), expect, false)), "{listed:?}");
    }
    let permission = |id: &str, kind| {
        let a = p.assistants.iter().find(|a| a.pairing_id == id).unwrap();
        a.permissions.iter().find(|(k, _)| *k == kind).unwrap().1
    };
    assert_eq!(
        permission(&refuses, PermissionKind::ProposalSubmit),
        Decision::Refuse
    );
    assert_eq!(
        permission(&reads, PermissionKind::ProposalSubmit),
        Decision::Refuse
    );
    assert_eq!(
        permission(&may, PermissionKind::ProposalSubmit),
        Decision::Allow
    );
    assert!(
        w.requests().is_empty(),
        "adding an assistant queues nothing"
    );
}

#[test]
fn what_is_stored_for_a_request_is_what_the_preview_says_is_shared_and_no_path() {
    let (w, _) = World::with_albums(1);
    let p = w.preview(Scope::All);
    w.confirm_with(&p.preview_id, &[], Some("the 1990 pressing"), &mut |_| {
        Listening::Yes
    })
    .unwrap();
    let input: String = w
        .conn()
        .query_row("SELECT input_json FROM delegated_work", [], |r| r.get(0))
        .unwrap();
    let stored: serde_json::Value = serde_json::from_str(&input).unwrap();
    let keys = |v: &serde_json::Value| -> BTreeSet<String> {
        v.as_object().unwrap().keys().cloned().collect()
    };
    let expect =
        |names: &[&str]| -> BTreeSet<String> { names.iter().map(|s| s.to_string()).collect() };
    // Beyond the shared fields: the schema, and ids that only name the album
    // and its tracks to the app.
    assert_eq!(
        keys(&stored),
        expect(&[
            "schemaVersion",
            "albumId",
            "title",
            "artist",
            "hint",
            "tracks"
        ])
    );
    assert_eq!(
        keys(&stored["tracks"][0]),
        expect(&["trackId", "fileName", "title"])
    );
    assert_eq!(stored["tracks"][0]["fileName"], "01 One.flac");
    let library = w.scratch.tmp.path().to_string_lossy().into_owned();
    for text in [input, format!("{p:?}")] {
        assert!(!text.contains(&library), "{text}");
        assert!(!text.contains(&w.lib), "{text}");
    }
}

// ---------- confirm ----------

#[test]
fn a_confirmation_queues_what_is_still_to_ask_and_nothing_more() {
    let (w, _) = World::with_albums(5);
    w.sql("DELETE FROM local_attempts WHERE album_id = 'a004'");
    let p = w.preview(Scope::All);
    assert_eq!(row_ids(&p), ["a000", "a001", "a002", "a003"]);
    // After the preview: one more album becomes eligible, one goes Missing,
    // one is identified, one is held by an unfinished conversion.
    w.looked_up("a004", Outcome::NoMatch);
    w.sql("UPDATE albums SET missing_since = 't' WHERE id = 'a001'");
    w.matched("a002");
    unfinished_conversion(&w, "a003");

    let result = w.confirm(&p);
    assert_eq!(
        (result.queued, result.settled, result.blocked, result.failed),
        (1, 1, 2, 0),
        "{result:?}"
    );
    assert_eq!(blocked(&result), [("a001", "missing"), ("a003", "held")]);
    assert_eq!(w.requests(), [("a000".into(), "metadata.identify".into())]);
    let batch = result.batch_id.unwrap();
    let ops = w.app.ops();
    let batches = ops.jobs().research_batches().unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].batch_id, batch);
    assert_eq!(batches[0].check_id, None);
    assert!(!batches[0].unfinished);
}

/// Requests made after a scan are requests like any other to Research all: an
/// answered one settles by the album's facts alone, whatever match it was
/// about, and a waiting one is named as already requested.
#[test]
fn requests_made_after_a_scan_change_nothing_about_research_all() {
    let (w, _) = World::with_albums(3);
    let conn = w.conn();
    let epoch = musaic_db::delegated_work::epoch(&conn).unwrap();
    for (album, state) in [("a000", "discarded"), ("a001", "queued")] {
        let digest = musaic_services::attempt::attempt_digest(&conn, album)
            .unwrap()
            .unwrap();
        let batch = musaic_db::delegated_work::NewBatch {
            id: "after",
            origin: musaic_db::delegated_work::BatchOrigin::AfterScan,
            check_id: None,
            scan_id: Some("s"),
            started_at: 1,
        };
        let work = musaic_db::delegated_work::NewWork {
            id: album,
            group_id: album,
            kind: "metadata.identify",
            album_id: album,
            base_revision: "r",
            input_json: "{}",
            input_digest: "d",
            max_attempts: 3,
        };
        musaic_db::delegated_work::enqueue_new(
            &conn,
            &work,
            &batch,
            &epoch,
            Some(&digest),
            Some("another stored match"),
            1,
        )
        .unwrap();
        w.sql(&format!(
            "UPDATE delegated_work SET state = '{state}' WHERE id = '{album}'"
        ));
    }
    let p = w.preview(Scope::All);
    assert_eq!(row_ids(&p), ["a001", "a002"]);
    assert_eq!(reason(&p, Reason::Settled), 1);
    let result = w.confirm(&p);
    assert_eq!((result.queued, result.settled), (1, 0), "{result:?}");
    assert_eq!(w.requests().len(), 3);
}

fn unfinished_conversion(w: &World, album: &str) {
    let logs = musaic_services::multi_disc_convert::log_dir(&w.scratch.config);
    std::fs::create_dir_all(&logs).unwrap();
    musaic_fsops::conversion_log::Record {
        path: logs.join("invented.json"),
        kind: "folder".into(),
        started_at: "2030-01-01T00:00:00Z".into(),
        finished_at: None,
        library_path: w.lib.clone(),
        album_id_before: album.into(),
        album_id_expected: album.into(),
        album_id_after: None,
        folder_before: w.folder(album).to_string_lossy().into_owned(),
        folder_name_before: "x".into(),
        folder_name_after: "x".into(),
        template: String::new(),
        dir_template: String::new(),
        track_total: 0,
        files: Vec::new(),
        attempts: Vec::new(),
        members: Vec::new(),
        folders: Vec::new(),
        orphan_rows: Vec::new(),
        abandoned_at: None,
    }
    .save()
    .unwrap();
}

#[test]
fn a_change_of_who_may_take_work_refuses_and_queues_nothing() {
    let (w, helper) = World::with_albums(2);
    let ops = w.app.ops();
    let agent = ops.agent();
    let changed = |w: &World, id: &str| {
        let e = w.refused(id);
        assert!(is_conflict(&e, &Details::AssistantsChanged), "{e:?}");
        assert!(w.requests().is_empty());
    };

    let p = w.preview(Scope::All);
    agent
        .set_policy(&helper, &[(PermissionKind::LibraryRead, Decision::Refuse)])
        .unwrap();
    changed(&w, &p.preview_id);
    agent
        .set_policy(&helper, &[(PermissionKind::LibraryRead, Decision::Allow)])
        .unwrap();

    let p = w.preview(Scope::All);
    let second = w.pair("second", TAKES_WORK);
    changed(&w, &p.preview_id);

    let p = w.preview(Scope::All);
    agent.revoke_pairing(&second).unwrap();
    changed(&w, &p.preview_id);

    let p = w.preview(Scope::All);
    agent.revoke_pairing(&helper).unwrap();
    changed(&w, &p.preview_id);
    // With nobody to take it, a preview of that state cannot be confirmed
    // either.
    changed(&w, &w.preview(Scope::All).preview_id);

    // One that cannot take work, added after, changes nothing.
    w.pair("third", TAKES_WORK);
    let p = w.preview(Scope::All);
    w.pair("reader", &[PermissionKind::LibraryRead]);
    assert_eq!(w.confirm(&p).queued, 2);
}

#[test]
fn another_library_or_a_restored_database_refuses() {
    let (w, _) = World::with_albums(2);
    let p = w.preview(Scope::All);
    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    w.app
        .ops()
        .library()
        .set_library_dir(other.to_str().unwrap())
        .unwrap();
    let e = w.refused(&p.preview_id);
    assert!(is_conflict(&e, &Details::LibraryChanged), "{e:?}");

    let (w, _) = World::with_albums(2);
    let ops = w.app.ops();
    let database = ops.database();
    let snapshot = database.create_snapshot().unwrap();
    let p = w.preview(Scope::All);
    database.restore_snapshot(&snapshot.filename).unwrap();
    let e = w.refused(&p.preview_id);
    assert!(is_conflict(&e, &Details::LibraryChanged), "{e:?}");
    assert!(w.requests().is_empty());
}

#[test]
fn an_unknown_expired_or_evicted_preview_is_gone_and_a_restore_is_busy() {
    let (w, _) = World::with_albums(10);
    let gone = |e: OpError| assert!(matches!(e, OpError::Gone { .. }), "{e:?}");
    gone(w.refused("nothing"));

    let p = w.preview(Scope::All);
    w.clock.advance(15 * 60);
    gone(w.refused(&p.preview_id));

    let first = w.preview(Scope::Album("a000".into()));
    for i in 1..9 {
        w.preview(Scope::Album(format!("a{i:03}")));
    }
    gone(w.refused(&first.preview_id));

    let p = w.preview(Scope::All);
    {
        let _restore = hold_restore(&w.app);
        let e = w.refused(&p.preview_id);
        assert!(matches!(e, OpError::Busy { .. }), "{e:?}");
    }
    assert!(w.requests().is_empty());
    w.clock.advance(14 * 60);
    assert_eq!(w.confirm(&p).queued, 10);
}

#[test]
fn removed_albums_are_not_sent_and_a_renamed_album_is_the_same_album() {
    let (w, _) = World::with_albums(4);
    let p = w.preview(Scope::All);
    for (old, new) in [("a001", "b001"), ("a002", "b002")] {
        w.sql(&format!(
            "UPDATE albums SET id = '{new}' WHERE id = '{old}'"
        ));
        w.app.bus().publish(&Event::AlbumRenamed {
            old_album_id: old.into(),
            new_album_id: new.into(),
        });
    }
    // Removed by the old id and by the new one.
    let result = w
        .confirm_with(&p.preview_id, &["a002", "a003"], None, &mut |_| {
            Listening::Yes
        })
        .unwrap()
        .unwrap();
    assert_eq!(result.queued, 2, "{result:?}");
    assert_eq!(
        w.albums_asked(),
        BTreeSet::from(["a000".to_string(), "b001".to_string()])
    );
    assert_eq!(result.blocked + result.settled + result.failed, 0);
}

#[test]
fn a_hint_is_stored_whole_or_refused() {
    let (w, _) = World::with_albums(1);
    let p = w.preview(Scope::All);
    let long = "é".repeat(1001);
    let e = w
        .confirm_with(&p.preview_id, &[], Some(&long), &mut |_| Listening::Yes)
        .unwrap_err();
    assert!(
        matches!(&e, OpError::InvalidInput { field, message } if field == "hint" && message.contains("1000")),
        "{e:?}"
    );
    assert!(w.requests().is_empty());
    let whole = "é".repeat(1000);
    w.confirm_with(&p.preview_id, &[], Some(&whole), &mut |_| Listening::Yes)
        .unwrap();
    let input: String = w
        .conn()
        .query_row("SELECT input_json FROM delegated_work", [], |r| r.get(0))
        .unwrap();
    let stored: serde_json::Value = serde_json::from_str(&input).unwrap();
    assert_eq!(stored["hint"], serde_json::json!(whole));
}

// ---------- repeated and concurrent ----------

#[test]
fn two_confirmations_at_once_leave_one_request_per_album_and_kind() {
    let (w, _) = World::with_albums(40);
    let p = w.preview(Scope::All);
    let barrier = Barrier::new(2);
    let results: Vec<ConfirmResult> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..2)
            .map(|_| {
                s.spawn(|| {
                    barrier.wait();
                    w.confirm(&p)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(w.requests().len(), 40);
    assert_eq!(results.iter().map(|r| r.queued).sum::<u64>(), 40);
    assert_eq!(results.iter().map(|r| r.already_requested).sum::<u64>(), 40);
}

#[test]
fn a_run_that_loses_its_listener_stops_and_confirming_again_completes_it() {
    let (w, _) = World::with_albums(8);
    let p = w.preview(Scope::All);
    let mut events = Vec::new();
    let answer = w
        .confirm_with(&p.preview_id, &[], None, &mut |e| {
            events.push(e.clone());
            match e {
                ConfirmEvent::Progress { done: 3, .. } => Listening::Gone,
                _ => Listening::Yes,
            }
        })
        .unwrap();
    assert_eq!(answer, None);
    assert!(matches!(
        &events[0],
        ConfirmEvent::Start {
            batch_id: Some(_),
            total: 8
        }
    ));
    assert_eq!(events.len(), 4);
    assert_eq!(w.requests().len(), 3);
    let ops = w.app.ops();
    let batches = ops.jobs().research_batches().unwrap();
    assert!(batches[0].unfinished);

    let rest = w.confirm(&p);
    assert_eq!((rest.queued, rest.already_requested), (5, 3), "{rest:?}");
    assert_eq!(rest.queued + rest.already_requested, p.questions.total());
    assert_eq!(w.requests().len(), 8);
}

#[test]
fn a_long_run_publishes_by_the_page_and_stops_when_the_assistants_change() {
    let (w, _) = World::with_albums(130);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    w.app.bus().register(
        Topic::Kind(EventKind::AgentStateChanged),
        Subscriber::from_fn(move |event| {
            if let Event::AgentStateChanged {
                what: AgentWhat::Work,
                ids,
            } = event
            {
                sink.lock().unwrap().push(ids.len());
            }
            Ok(())
        })
        .key("research-work-events")
        .name("research-work-events"),
    );
    let p = w.preview(Scope::All);
    assert_eq!(w.confirm(&p).queued, 130);
    // One event per page of the outbox, not one per request: all 130 requests
    // are named, by a handful of events, none naming more than a page (128).
    // The exact split is not fixed: the notice left by setting the library
    // folder may or may not be unsent when the run starts, and the 30-second
    // background tick publishes whatever is pending when it fires, which on a
    // slow machine happens in the middle of the run.
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.iter().sum::<usize>(), 130, "{seen:?}");
    assert!(
        seen.len() <= 8 && seen.iter().all(|n| *n <= 128),
        "{seen:?}"
    );

    let (w, helper) = World::with_albums(6);
    let p = w.preview(Scope::All);
    let result = w
        .confirm_with(&p.preview_id, &[], None, &mut |e| {
            if matches!(e, ConfirmEvent::Progress { done: 2, .. }) {
                w.app.ops().agent().revoke_pairing(&helper).unwrap();
            }
            Listening::Yes
        })
        .unwrap()
        .unwrap();
    assert_eq!((result.queued, result.blocked), (2, 4), "{result:?}");
    assert!(
        blocked(&result)
            .iter()
            .all(|(_, why)| *why == "assistants_changed")
    );
    assert_eq!(w.requests().len(), 2);
}

#[test]
fn a_question_asked_already_is_counted_and_not_asked_twice() {
    let (w, _) = World::with_albums(2);
    w.matched("a001");
    w.finding("no-cover-art", "a001");
    let first = w.preview(Scope::Album("a001".into()));
    assert_eq!(first.rows[0].questions[0].kind, QuestionKind::Artwork);
    w.confirm(&first);
    let all = w.preview(Scope::All);
    assert_eq!(all.already_requested, 1);
    let result = w.confirm(&all);
    assert_eq!((result.queued, result.already_requested), (1, 1));
}

fn named(listed: &Listed) -> (u64, Vec<&str>) {
    (
        listed.count,
        listed.names.iter().map(String::as_str).collect(),
    )
}

#[test]
fn a_comparison_names_what_left_and_what_came() {
    let (w, _) = World::with_albums(4);
    let first = w.preview(Scope::All);
    assert_eq!(first.changes, None);
    w.matched("a000");
    w.sql("UPDATE albums SET missing_since = 't' WHERE id = 'a001'");
    w.album("a004");
    w.rename("a002", "b002");

    let changes = w.compare(Scope::All, &first.preview_id).unwrap().changes;
    let changes = changes.expect("asked for");
    assert!(changes.comparable);
    let (left, came) = (
        named(&changes.no_longer_listed),
        named(&changes.newly_listed),
    );
    assert_eq!(left.0, 2, "{changes:?}");
    assert_eq!(left.1, ["Artist - Title a000", "Artist - Title a001"]);
    assert_eq!(came, (1, vec!["Artist - Title a004"]));
    assert_eq!(changes.no_longer_listed.ids, ["a000", "a001"]);
    assert_eq!(changes.renamed, [("a002".to_string(), "b002".to_string())]);
}

#[test]
fn a_comparison_names_at_most_a_hundred_and_counts_all() {
    let (w, _) = World::with_albums(1);
    let first = w.preview(Scope::All);
    for i in 1..=120 {
        w.album(&format!("a{i:03}"));
    }
    let changes = w
        .compare(Scope::All, &first.preview_id)
        .unwrap()
        .changes
        .unwrap();
    assert_eq!(changes.newly_listed.count, 120);
    assert_eq!(changes.newly_listed.names.len(), 100);
}

#[test]
fn a_selection_never_grows_and_a_removed_album_is_reported_only_when_comparing() {
    let (w, _) = World::with_albums(3);
    let selected = || Scope::Selected(vec!["a000".into(), "a001".into()]);
    let first = w.preview(selected());
    w.album("a003");
    w.remove("a001");
    w.rename("a000", "b000");
    let refused = w
        .app
        .ops()
        .research()
        .preview(&PreviewRequest {
            scope: selected(),
            offset: 0,
            limit: None,
            compare_with: None,
            rows_of: Vec::new(),
            scan: None,
        })
        .unwrap_err();
    assert!(
        matches!(refused, OpError::InvalidInput { .. }),
        "{refused:?}"
    );

    let again = w.compare(selected(), &first.preview_id).unwrap();
    assert_eq!(row_ids(&again), ["b000"]);
    let changes = again.changes.unwrap();
    assert_eq!(
        named(&changes.no_longer_listed),
        (1, vec!["Artist - Title a001"])
    );
    assert_eq!(changes.newly_listed.count, 0);
}

#[test]
fn an_old_preview_can_be_compared_but_not_confirmed_until_it_is_evicted() {
    let (w, _) = World::with_albums(10);
    let first = w.preview(Scope::All);
    w.clock.advance(20 * 60);
    w.album("a010");
    let later = w.compare(Scope::All, &first.preview_id).unwrap();
    let changes = later.changes.unwrap();
    assert!(changes.comparable);
    assert_eq!(changes.newly_listed.count, 1);
    assert!(matches!(w.refused(&first.preview_id), OpError::Gone { .. }));

    for i in 0..8 {
        w.preview(Scope::Album(format!("a{i:03}")));
    }
    let gone = w.compare(Scope::All, &first.preview_id).unwrap();
    assert_eq!(gone.changes, Some(Changes::default()));
    let unknown = w.compare(Scope::All, "nothing").unwrap();
    assert!(!unknown.changes.unwrap().comparable);
}

#[test]
fn a_preview_made_before_setup_is_refused_and_setup_queues_nothing() {
    let w = World::empty();
    w.album("a000");
    let before = w.preview(Scope::All);
    let id = w.pair("narrow", &[PermissionKind::LibraryRead]);
    w.app.ops().agent().grant_research_rights(&id).unwrap();
    let after = w.compare(Scope::All, &before.preview_id).unwrap();
    assert_eq!(after.not_confirmable, None);
    let changes = after.changes.unwrap();
    assert!(changes.comparable);
    assert_eq!(
        (changes.no_longer_listed.count, changes.newly_listed.count),
        (0, 0)
    );
    let e = w.refused(&before.preview_id);
    assert!(is_conflict(&e, &Details::AssistantsChanged), "{e:?}");
    assert!(w.requests().is_empty());
}

/// An album taken out of the list keeps being counted out as it is now, though
/// it may be outside the window of rows (spec 017).
#[test]
fn a_comparison_gives_the_present_questions_of_the_albums_named() {
    let (w, _) = World::with_albums(3);
    let first = w.preview(Scope::All);
    assert!(!first.rows[0].questions[0].already_requested);
    w.app
        .ops()
        .jobs()
        .enqueue("a000", "metadata", "", false)
        .unwrap();
    w.rename("a001", "b001");
    let next = w
        .app
        .ops()
        .research()
        .preview(&PreviewRequest {
            scope: Scope::All,
            offset: 2,
            limit: Some(1),
            compare_with: Some(first.preview_id.clone()),
            rows_of: vec!["a000".into(), "a001".into(), "gone".into()],
            scan: None,
        })
        .unwrap();
    let held = next.changes.unwrap().rows;
    let ids: Vec<&str> = held.iter().map(|r| r.album_id.as_str()).collect();
    assert_eq!(ids, ["a000", "b001"]);
    assert!(held[0].questions.iter().any(|q| q.already_requested));
}
