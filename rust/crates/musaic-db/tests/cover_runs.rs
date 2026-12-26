//! The cover rule's runs and the albums of each (spec 021).

use musaic_db::automation_runs as rule_runs;
use musaic_db::cover_runs::{
    self as runs, Answer, CoverRunOwed, Outcome, Reason, RunKind, RunState, SkipReason,
};
use musaic_db::renames::rename_album_directory;
use musaic_db::{Db, albums, scan_commits};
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
        let t = T { _dir: dir, db };
        for id in ["a", "b", "c"] {
            t.album(id);
        }
        t
    }

    fn album(&self, id: &str) {
        self.c()
            .execute(
                "INSERT INTO albums (id, library_path, path, dir_name, title, artist, track_count) \
                 VALUES (?1, ?2, ?3, ?1, ?4, 'Invented Artist', 2)",
                params![id, LIB, format!("{LIB}/{id}"), format!("Title {id}")],
            )
            .unwrap();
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

    fn owe(&self, scan_id: &str, skipped: Option<SkipReason>, albums: &[&str]) {
        let rule = CoverRunOwed {
            consent_id: "consent".into(),
            skipped,
        };
        runs::owe(self.c(), scan_id, &rule, LIB, albums, NOW).unwrap();
    }

    /// The run a scan was owed, with its albums pending.
    fn owed(&self, seq: i64, albums: &[&str]) -> (String, String) {
        let scan = self.scan(seq);
        self.owe(&scan, None, albums);
        let run = runs::for_scan(self.c(), &scan).unwrap().unwrap();
        (scan, run.id)
    }

    fn asked(&self) -> Option<String> {
        runs::insert_asked(self.c(), "library", "consent", LIB, NOW).unwrap()
    }

    fn state(&self, run: &str) -> RunState {
        runs::get(self.c(), run).unwrap().unwrap().state
    }

    fn set(&self, run: &str, state: RunState) -> bool {
        let reason = (state == RunState::Skipped).then_some(SkipReason::Lapsed);
        runs::set_state(self.c(), run, state, reason, NOW).unwrap()
    }

    /// `album_id|title|outcome` of a run's albums, in their order.
    fn listed(&self, run: &str) -> Vec<(Option<String>, String, Option<Outcome>)> {
        runs::albums(self.c(), run)
            .unwrap()
            .into_iter()
            .map(|a| (a.album_id, a.title, a.outcome))
            .collect()
    }
}

/// An album as a scan would read it.
fn scanned(id: &str, path: &str) -> musaic_core::Album {
    musaic_core::Album {
        id: id.into(),
        path: path.into(),
        dir_name: path.rsplit('/').next().unwrap().into(),
        title: None,
        artist: None,
        album_artist: None,
        year: None,
        genre: None,
        track_count: 1,
        total_seconds: 0.0,
        has_embedded_cover: false,
        cover_file: None,
        sample_track: String::new(),
        dir_mtime: 0.0,
        dir_artist: None,
        dir_album: None,
        is_compilation: false,
        disc_number: None,
        disc_total: None,
        sample_rate: None,
        bits_per_sample: None,
        channels: None,
        track_numbers: Vec::new(),
        album_artist_sort: None,
        artist_sort: None,
        album_sort: None,
        track_artists: Vec::new(),
        track_discs: None,
        tag_disc_total: None,
    }
}

fn eligible() -> Answer<'static> {
    Answer {
        outcome: Outcome::Eligible,
        reason: None,
        release_mbid: Some("22222222-2222-4222-8222-222222222222"),
        image_sha256: Some("00ff"),
        facts: Some(r#"[{"file":"01.flac"}]"#),
    }
}

#[test]
fn a_scan_has_at_most_one_cover_run() {
    let t = T::new();
    let (scan, run) = t.owed(1, &["a"]);
    t.owe(&scan, None, &["b"]);
    assert_eq!(runs::list(t.c()).unwrap().len(), 1);
    assert_eq!(t.listed(&run).len(), 1);
    let found = runs::for_scan(t.c(), &scan).unwrap().unwrap();
    assert_eq!(
        (found.id.as_str(), found.kind),
        (run.as_str(), RunKind::Scan)
    );
    assert_eq!((found.state, found.reason), (RunState::Owed, None));
    // A scan committed while the rule was paused: recorded, nothing listed.
    let other = t.scan(2);
    t.owe(&other, Some(SkipReason::Paused), &["b"]);
    let skipped = runs::for_scan(t.c(), &other).unwrap().unwrap();
    assert_eq!(
        (skipped.state, skipped.reason),
        (RunState::Skipped, Some(SkipReason::Paused))
    );
    assert!(t.listed(&skipped.id).is_empty());
}

#[test]
fn a_scan_can_have_a_run_of_each_rule() {
    let t = T::new();
    let (scan, _) = t.owed(1, &["a"]);
    rule_runs::owe(
        t.c(),
        &scan,
        &rule_runs::ScanRunOwed {
            consent_id: "c".into(),
            rule_id: "rule@1".into(),
            skipped: None,
        },
        LIB,
        &["a"],
        NOW,
    )
    .unwrap();
    assert!(rule_runs::for_scan(t.c(), &scan).unwrap().is_some());
    assert!(runs::for_scan(t.c(), &scan).unwrap().is_some());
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
        let (_, run) = t.owed(seq as i64 + 1, &["a"]);
        assert!(t.set(&run, finished));
        assert!(!t.set(&run, RunState::Running), "{finished:?}");
        assert_eq!(t.state(&run), finished);
        assert!(runs::get(t.c(), &run).unwrap().unwrap().ended_at.is_some());
        assert!(!runs::answer(t.c(), &run, "a", &eligible(), NOW).unwrap());
    }
}

#[test]
fn owed_runs_come_back_in_commit_order() {
    let t = T::new();
    let (first, second) = (t.scan(1), t.scan(2));
    // Written in the other order.
    t.owe(&second, None, &["a"]);
    t.owe(&first, None, &["a"]);
    let scans: Vec<_> = runs::owed(t.c(), LIB)
        .unwrap()
        .into_iter()
        .map(|r| r.scan_id.unwrap())
        .collect();
    assert_eq!(scans, [first, second]);
    assert!(runs::any_unfinished(t.c()).unwrap());
    assert!(runs::owed(t.c(), "/elsewhere").unwrap().is_empty());
}

#[test]
fn an_album_is_listed_once_per_run() {
    let t = T::new();
    let run = t.asked().unwrap();
    runs::add_albums(t.c(), &run, &["a", "b", "a"]).unwrap();
    runs::add_albums(t.c(), &run, &["b"]).unwrap();
    assert_eq!(
        t.listed(&run),
        [
            (Some("a".into()), "Title a".into(), None),
            (Some("b".into()), "Title b".into(), None),
        ]
    );
    assert!(t.set(&run, RunState::Evaluating));
    assert!(runs::answer(t.c(), &run, "a", &eligible(), NOW).unwrap());
    let out = Answer {
        outcome: Outcome::LeftOut,
        reason: Some(Reason::EmbeddedArt),
        release_mbid: None,
        image_sha256: None,
        facts: None,
    };
    assert!(runs::answer(t.c(), &run, "b", &out, NOW).unwrap());
    let albums = runs::albums(t.c(), &run).unwrap();
    assert_eq!(albums[1].reason, Some(Reason::EmbeddedArt));
    assert_eq!(albums[0].image_sha256.as_deref(), Some("00ff"));
    let counts = runs::counts(t.c(), &run).unwrap();
    assert_eq!(
        (counts.eligible, counts.left_out, counts.pending),
        (1, 1, 0)
    );
}

#[test]
fn a_waiting_list_outlives_its_trimmed_scan_record() {
    let t = T::new();
    let (scan, run) = t.owed(1, &["a"]);
    assert!(t.set(&run, RunState::AwaitingApproval));
    // Enough later scans to push the record out.
    save_scans(&t, scan_commits::KEPT_LISTING_RECORDS + 2);
    assert!(scan_commits::get(t.c(), &scan).unwrap().is_none());
    let kept = runs::get(t.c(), &run).unwrap().unwrap();
    assert_eq!(
        (kept.scan_id, kept.state),
        (None, RunState::AwaitingApproval)
    );
    assert_eq!(t.listed(&run).len(), 1);
}

#[test]
fn an_owed_run_keeps_its_scan_record() {
    for state in [RunState::Owed, RunState::Evaluating] {
        let t = T::new();
        let (scan, run) = t.owed(1, &["a"]);
        if state == RunState::Evaluating {
            assert!(t.set(&run, state));
        }
        save_scans(&t, scan_commits::KEPT_LISTING_RECORDS + 2);
        assert!(
            scan_commits::get(t.c(), &scan).unwrap().is_some(),
            "{state:?}"
        );
    }
}

/// `n` committed scans, each listing one new album, through the snapshot save
/// (which trims the records).
fn save_scans(t: &T, n: usize) {
    let mut conn = Connection::open(t.db.path()).unwrap();
    musaic_db::configure_connection(&conn).unwrap();
    let mut listed: Vec<musaic_core::Album> = Vec::new();
    for i in 0..n {
        let id = format!("n{i:03}");
        listed.push(scanned(&id, &format!("{LIB}/{id}")));
        let keep = ["a", "b", "c"].map(String::from).into_iter().collect();
        albums::save_snapshot_keeping(
            &mut conn,
            LIB,
            NOW,
            NOW,
            &listed,
            &[],
            &albums::Keeping {
                keep: Some(&keep),
                ..Default::default()
            },
        )
        .unwrap();
    }
}

#[test]
fn several_scans_can_each_have_a_waiting_list() {
    let t = T::new();
    for seq in 1..=3 {
        let (_, run) = t.owed(seq, &["a"]);
        assert!(t.set(&run, RunState::AwaitingApproval));
    }
    assert_eq!(runs::waiting(t.c(), LIB).unwrap().len(), 3);
    // An asked-for list is beside them.
    assert!(t.asked().is_some());
}

#[test]
fn only_one_asked_for_list_is_open() {
    let t = T::new();
    let first = t.asked().unwrap();
    assert_eq!(t.asked(), None);
    assert!(t.set(&first, RunState::AwaitingApproval));
    assert_eq!(t.asked(), None);
    assert_eq!(runs::open_asked(t.c(), LIB).unwrap().unwrap().id, first);
    assert!(t.set(&first, RunState::Cancelled));
    assert!(t.asked().is_some());
}

#[test]
fn evaluating_and_running_become_interrupted_at_start() {
    let t = T::new();
    let states = [
        RunState::Owed,
        RunState::Evaluating,
        RunState::AwaitingApproval,
        RunState::Running,
        RunState::Done,
    ];
    let made: Vec<String> = (states.iter().enumerate())
        .map(|(i, state)| {
            let (_, run) = t.owed(i as i64 + 1, &["a"]);
            if *state != RunState::Owed {
                assert!(t.set(&run, *state));
            }
            run
        })
        .collect();
    assert_eq!(runs::interrupt_unfinished(t.c(), NOW).unwrap(), 2);
    let now: Vec<RunState> = made.iter().map(|r| t.state(r)).collect();
    assert_eq!(
        now,
        [
            RunState::Owed,
            RunState::Interrupted,
            RunState::AwaitingApproval,
            RunState::Interrupted,
            RunState::Done,
        ]
    );
}

#[test]
fn runs_of_another_library_or_epoch_end_as_scan_gone() {
    let t = T::new();
    let (_, here) = t.owed(1, &["a"]);
    assert!(runs::skip_gone(t.c(), LIB, NOW).unwrap().is_empty());
    assert_eq!(
        runs::skip_gone(t.c(), "/elsewhere", NOW).unwrap(),
        std::slice::from_ref(&here)
    );
    let gone = runs::get(t.c(), &here).unwrap().unwrap();
    assert_eq!(
        (gone.state, gone.reason),
        (RunState::Skipped, Some(SkipReason::ScanGone))
    );
    let (_, waiting) = t.owed(2, &["a"]);
    assert!(t.set(&waiting, RunState::AwaitingApproval));
    t.c()
        .execute("UPDATE library_epoch SET epoch = 'restored'", [])
        .unwrap();
    assert!(runs::waiting(t.c(), LIB).unwrap().is_empty());
    assert_eq!(runs::skip_gone(t.c(), LIB, NOW).unwrap(), [waiting]);
}

#[test]
fn rows_hold_no_path() {
    let t = T::new();
    let (_, run) = t.owed(1, &["a", "b"]);
    assert!(t.set(&run, RunState::Evaluating));
    assert!(runs::answer(t.c(), &run, "a", &eligible(), NOW).unwrap());
    let columns: Vec<String> = {
        let mut s = t
            .c()
            .prepare("SELECT name FROM pragma_table_info('cover_run_albums')")
            .unwrap();
        s.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    for column in &columns {
        let held: i64 = t
            .c()
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM cover_run_albums \
                     WHERE instr(CAST({column} AS TEXT), '/') > 0"
                ),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(held, 0, "{column}");
    }
    // Facts that name a path are refused.
    for facts in [r#"[{"file":"sub/01.flac"}]"#, r#"[{"file":"..\\01.flac"}]"#] {
        let answer = Answer {
            facts: Some(facts),
            ..eligible()
        };
        assert!(
            runs::answer(t.c(), &run, "b", &answer, NOW).is_err(),
            "{facts}"
        );
    }
}

#[test]
fn the_release_rules_reads_never_see_a_cover_run() {
    let t = T::new();
    let states = [
        RunState::Owed,
        RunState::Evaluating,
        RunState::AwaitingApproval,
        RunState::Running,
        RunState::Done,
        RunState::Skipped,
        RunState::Cancelled,
        RunState::Interrupted,
    ];
    let mut scans = Vec::new();
    for (i, state) in states.into_iter().enumerate() {
        let (scan, run) = t.owed(i as i64 + 1, &["a"]);
        if state != RunState::Owed {
            assert!(t.set(&run, state));
        }
        scans.push(scan);
    }
    assert!(t.asked().is_some());
    assert!(rule_runs::owed(t.c(), LIB).unwrap().is_empty());
    assert!(rule_runs::open_run_now(t.c(), LIB).unwrap().is_none());
    for scan in scans {
        assert!(rule_runs::for_scan(t.c(), &scan).unwrap().is_none());
    }
    assert!(rule_runs::list(t.c()).unwrap().is_empty());
    assert!(!rule_runs::any_unfinished(t.c()).unwrap());
}

#[test]
fn a_rename_moves_the_listed_album() {
    let t = T::new();
    let (_, run) = t.owed(1, &["a"]);
    let mut conn = Connection::open(t.db.path()).unwrap();
    musaic_db::configure_connection(&conn).unwrap();
    rename_album_directory(&mut conn, "a", "z", "/music/z", "z").unwrap();
    assert_eq!(t.listed(&run), [(Some("z".into()), "Title a".into(), None)]);
}

#[test]
fn an_adopted_folder_keeps_it() {
    let t = T::new();
    let (_, run) = t.owed(1, &["a"]);
    let mut conn = Connection::open(t.db.path()).unwrap();
    musaic_db::configure_connection(&conn).unwrap();
    let moved = scanned("z", "/music/A");
    let keep = ["b", "c"].map(String::from).into_iter().collect();
    albums::save_snapshot_keeping(
        &mut conn,
        LIB,
        NOW,
        NOW,
        std::slice::from_ref(&moved),
        &[albums::Adoption {
            old_id: "a".into(),
            old_path: "/music/a".into(),
            new_id: "z".into(),
            new_path: "/music/A".into(),
            new_dir_name: "A".into(),
        }],
        &albums::Keeping {
            keep: Some(&keep),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t.listed(&run), [(Some("z".into()), "Title a".into(), None)]);
}

#[test]
fn a_removed_album_ends_as_gone_and_keeps_its_name() {
    let t = T::new();
    let (_, run) = t.owed(1, &["a", "b"]);
    albums::delete_album(t.c(), "a").unwrap();
    assert_eq!(runs::close_removed(t.c(), &run, NOW).unwrap(), 1);
    assert_eq!(
        t.listed(&run),
        [
            (None, "Title a".into(), Some(Outcome::Gone)),
            (Some("b".into()), "Title b".into(), None),
        ]
    );
}
