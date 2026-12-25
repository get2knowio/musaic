//! The record a snapshot save writes (spec 018): what it holds, what counts
//! as a change, how it follows its albums and how long it is kept.

use std::collections::HashSet;

use musaic_core::{Album, TrackArtist};
use musaic_db::albums::{self, Adoption, SnapshotResult};
use musaic_db::merge::{MergeRequest, merge_album_rows};
use musaic_db::scan_commits::{self, Counts, Kind, ScanRecord};
use musaic_db::{Db, delegated_work, renames};
use rusqlite::Connection;

const LIB: &str = "/music";
const OTHER: &str = "/elsewhere";
const NOW: &str = "2026-03-01T10:00:00Z";

struct T {
    _dir: tempfile::TempDir,
    db: Db,
}

impl T {
    fn new() -> T {
        let dir = tempfile::tempdir().unwrap();
        let (db, _) = Db::open_or_create(dir.path().join("library.db")).unwrap();
        T { _dir: dir, db }
    }

    fn c(&self) -> &Connection {
        self.db.connection()
    }

    fn save_at(&mut self, lib: &str, now: &str, albums: &[Album]) -> SnapshotResult {
        let conn = self.db.connection_mut();
        albums::save_snapshot(conn, lib, now, now, albums).unwrap()
    }

    fn save(&mut self, albums: &[Album]) -> SnapshotResult {
        self.save_at(LIB, NOW, albums)
    }

    fn record(&self, id: &str) -> ScanRecord {
        scan_commits::get(self.c(), id).unwrap().expect("record")
    }

    fn list(&self, id: &str, kind: Kind) -> Vec<String> {
        let mut ids = scan_commits::albums(self.c(), id, kind).unwrap();
        ids.sort();
        ids
    }

    /// The four lists of a record, `new | changed | returned | missing`.
    fn kinds(&self, id: &str) -> [Vec<String>; 4] {
        Kind::ALL.map(|k| self.list(id, k))
    }

    fn count(&self, sql: &str) -> i64 {
        self.c().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// Whether a save of `after` over `before` records `after` as changed.
    fn changes(before: Album, after: Album) -> bool {
        let mut t = T::new();
        t.save(std::slice::from_ref(&before));
        let r = t.save(std::slice::from_ref(&after));
        let kinds = t.kinds(&r.scan_id);
        assert!(kinds[0].is_empty() && kinds[2].is_empty() && kinds[3].is_empty());
        kinds[1] == [after.id]
    }
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// An invented album of `library`.
fn album_in(library: &str, id: &str) -> Album {
    let dir_name = format!("Invented Artist - {id} [FLAC]");
    Album {
        id: id.into(),
        path: format!("{library}/{dir_name}"),
        dir_name: dir_name.clone(),
        title: Some(id.into()),
        artist: Some("Invented Artist".into()),
        album_artist: None,
        year: Some("2001".into()),
        genre: Some("Rock".into()),
        track_count: 2,
        total_seconds: 12.5,
        has_embedded_cover: false,
        cover_file: Some("cover.jpg".into()),
        sample_track: format!("{library}/{dir_name}/01.flac"),
        dir_mtime: 100.5,
        dir_artist: Some("Invented Artist".into()),
        dir_album: Some(id.into()),
        is_compilation: false,
        disc_number: None,
        disc_total: None,
        sample_rate: Some(44_100),
        bits_per_sample: Some(16),
        channels: Some(2),
        track_numbers: vec![Some(1), Some(2)],
        album_artist_sort: None,
        artist_sort: None,
        album_sort: None,
        track_artists: vec![TrackArtist {
            filename: "01.flac".into(),
            artist: "Invented Artist".into(),
            artist_sort: String::new(),
        }],
        track_discs: Some(vec![None, None]),
        tag_disc_total: None,
    }
}

fn album(id: &str) -> Album {
    album_in(LIB, id)
}

fn with(mut a: Album, f: impl FnOnce(&mut Album)) -> Album {
    f(&mut a);
    a
}

#[test]
fn a_save_records_each_album_once_by_kind() {
    let mut t = T::new();
    t.c()
        .execute(
            "INSERT INTO check_runs (check_id, started_at, status, library_path, scope) \
             VALUES ('no-cover-art', ?1, 'completed', ?2, 'all')",
            [NOW, LIB],
        )
        .unwrap();
    let run = t.c().last_insert_rowid();
    t.save(&[album("a"), album("b"), album("c"), album("r")]);
    t.save(&[album("a"), album("b"), album("c")]);
    let saved = t.save_at(
        LIB,
        "2026-03-02T08:00:00Z",
        &[
            with(album("a"), |a| a.genre = Some("Jazz".into())),
            album("b"),
            album("e"),
            album("r"),
        ],
    );
    assert_eq!(
        t.kinds(&saved.scan_id),
        [ids(&["e"]), ids(&["a"]), ids(&["r"]), ids(&["c"])]
    );
    let record = t.record(&saved.scan_id);
    let counts = Counts {
        new: 1,
        changed: 1,
        returned: 1,
        missing: 1,
    };
    assert_eq!((record.counts, saved.counts), (counts, counts));
    assert_eq!(record.id.len(), 36);
    assert_eq!(record.library_path, LIB);
    assert_eq!(record.library_epoch, delegated_work::epoch(t.c()).unwrap());
    assert_eq!(record.committed_at, "2026-03-02T08:00:00Z");
    assert_eq!((record.album_count, record.first_scan), (4, false));
    assert_eq!(record.last_check_run_id, run);
    assert_eq!(t.count("SELECT COUNT(*) FROM scan_commit_albums WHERE album_id = 'b' AND scan_id IN (SELECT id FROM scan_commits ORDER BY seq DESC LIMIT 1)"), 0);
}

#[test]
fn a_save_that_fails_leaves_no_record_and_changes_nothing() {
    let mut t = T::new();
    t.save(&[album("a")]);
    t.c()
        .execute_batch(
            "CREATE TRIGGER stop BEFORE INSERT ON scan_commit_albums
             BEGIN SELECT RAISE(ABORT, 'stopped'); END",
        )
        .unwrap();
    let conn = t.db.connection_mut();
    let failed =
        albums::save_snapshot(conn, LIB, NOW, NOW, &[with(album("b"), |a| a.genre = None)]);
    assert!(failed.is_err());
    assert_eq!(t.count("SELECT COUNT(*) FROM scan_commits"), 1);
    assert_eq!(t.count("SELECT COUNT(*) FROM albums"), 1);
    assert_eq!(
        t.count("SELECT COUNT(*) FROM albums WHERE missing_since IS NULL"),
        1
    );
}

#[test]
fn a_recorded_tag_or_the_track_count_is_a_change() {
    type Edit = fn(&mut Album);
    let edits: [(&str, Edit); 7] = [
        ("genre", |a| a.genre = Some("Jazz".into())),
        ("year", |a| a.year = None),
        ("track_count", |a| a.track_count = 3),
        ("total_seconds", |a| a.total_seconds = 14.0),
        ("sample file", |a| {
            a.sample_track = a.sample_track.replace("01.flac", "00.flac")
        }),
        ("track artist", |a| {
            a.track_artists[0].artist = "Someone".into()
        }),
        ("track numbers", |a| {
            a.track_numbers = vec![Some(1), Some(3)]
        }),
    ];
    for (what, edit) in edits {
        assert!(T::changes(album("a"), with(album("a"), edit)), "{what}");
    }
}

#[test]
fn what_is_not_a_change() {
    type Edit = fn(&mut Album);
    let quiet = |what: &str, before: Edit, after: Edit| {
        assert!(
            !T::changes(with(album("a"), before), with(album("a"), after)),
            "{what}"
        );
    };
    quiet("directory time", |_| {}, |a| a.dir_mtime = 999.0);
    quiet(
        "NULL against empty text",
        |_| {},
        |a| a.album_artist = Some(String::new()),
    );
    quiet(
        "track discs read for the first time",
        |a| a.track_discs = None,
        |a| {
            a.track_discs = Some(vec![Some(1), Some(1)]);
            a.tag_disc_total = Some(1);
        },
    );
    quiet(
        "a folder under another spelling of the path",
        |_| {},
        |a| a.sample_track = a.sample_track.replace(LIB, "/mnt/music"),
    );
}

#[test]
fn a_rescan_after_drop_snapshot_or_other_json_spacing_is_no_change() {
    let mut t = T::new();
    t.save(&[album("a")]);
    albums::drop_snapshot(t.db.connection_mut(), LIB).unwrap();
    t.c()
        .execute(
            r#"UPDATE albums SET track_numbers_json = '[1,2]', track_discs_json = '[null,null]',
               track_artists_json = '[{"artist_sort":"","artist":"Invented Artist","filename":"01.flac"}]'"#,
            [],
        )
        .unwrap();
    let r = t.save(&[album("a")]);
    assert_eq!(r.counts, Counts::default());
}

/// A row an older version wrote holds NULL where the scanner writes a value.
#[test]
fn a_column_a_row_never_held_is_no_change() {
    let mut t = T::new();
    t.save(&[album("a")]);
    t.c()
        .execute(
            "UPDATE albums SET sample_rate = NULL, bits_per_sample = NULL, channels = NULL, \
             track_numbers_json = NULL, track_artists_json = NULL",
            [],
        )
        .unwrap();
    assert_eq!(t.save(&[album("a")]).counts, Counts::default());
}

/// A JSON list column that the stored row holds as NULL and the new one as
/// nothing at all.
#[test]
fn no_track_artists_is_no_change() {
    let empty = with(album("a"), |a| a.track_artists = Vec::new());
    assert!(!T::changes(empty.clone(), empty));
}

#[test]
fn folder_name_fields_that_only_the_parser_changed_are_no_change() {
    let before = with(album("a"), |a| {
        a.title = Some("Set CD2".into());
        a.dir_album = Some("Set CD2".into());
    });
    let after = with(before.clone(), |a| {
        a.title = Some("Set".into());
        a.dir_album = Some("Set".into());
        a.disc_number = Some(2);
    });
    let save = |reparsed: &[&str]| {
        let mut t = T::new();
        t.save(std::slice::from_ref(&before));
        let reparsed: HashSet<String> = reparsed.iter().map(|s| s.to_string()).collect();
        albums::save_snapshot_keeping(
            t.db.connection_mut(),
            LIB,
            NOW,
            NOW,
            std::slice::from_ref(&after),
            &[],
            &albums::Keeping {
                reparsed: Some(&reparsed),
                ..Default::default()
            },
        )
        .unwrap()
        .counts
        .changed
    };
    assert_eq!(save(&["a"]), 0);
    // The control: the same difference in a row the parser agreed with.
    assert_eq!(save(&[]), 1);
}

#[test]
fn what_the_app_wrote_itself_is_no_change_for_the_next_scan() {
    let mut t = T::new();
    t.save(&[album("a")]);
    let edited = with(album("a"), |a| a.genre = Some("Jazz".into()));
    albums::upsert_album(t.db.connection_mut(), LIB, NOW, &edited).unwrap();
    assert_eq!(t.save(&[edited]).counts, Counts::default());
}

#[test]
fn an_adopted_folder_is_neither_new_nor_changed() {
    let mut t = T::new();
    let old = album("old");
    t.save(std::slice::from_ref(&old));
    // The same folder under another spelling: its path, its name and what is
    // read from the name differ.
    let new = with(album("new"), |a| {
        a.path = old.path.to_uppercase();
        a.dir_name = old.dir_name.to_uppercase();
        a.sample_track = format!("{}/01.flac", a.path);
        a.title = Some("OLD".into());
        a.dir_artist = Some("INVENTED ARTIST".into());
        a.dir_album = Some("OLD".into());
    });
    let adoption = Adoption {
        old_id: "old".into(),
        old_path: old.path.clone(),
        new_id: "new".into(),
        new_path: new.path.clone(),
        new_dir_name: new.dir_name.clone(),
    };
    let r =
        albums::save_snapshot_adopting(t.db.connection_mut(), LIB, NOW, NOW, &[new], &[adoption])
            .unwrap();
    assert_eq!(r.counts, Counts::default());
    // The first scan's record follows the row.
    let first = scan_commits::list(t.c()).unwrap().pop().unwrap();
    assert_eq!(t.list(&first.id, Kind::New), ids(&["new"]));
}

/// A folder respelled since a build whose parser read its name differently:
/// the stored fields are named under the id the row had.
#[test]
fn an_adopted_folder_whose_name_is_read_differently_now_is_not_changed() {
    let mut t = T::new();
    let old = album("old");
    t.save(std::slice::from_ref(&old));
    let new = with(album("new"), |a| {
        a.path = old.path.to_uppercase();
        a.dir_name = old.dir_name.to_uppercase();
        a.sample_track = format!("{}/01.flac", a.path);
        a.title = Some("OLD".into());
        a.dir_album = Some("OLD".into());
        a.disc_number = Some(2);
    });
    let adoption = Adoption {
        old_id: "old".into(),
        old_path: old.path.clone(),
        new_id: "new".into(),
        new_path: new.path.clone(),
        new_dir_name: new.dir_name.clone(),
    };
    let r = albums::save_snapshot_keeping(
        t.db.connection_mut(),
        LIB,
        NOW,
        NOW,
        &[new],
        &[adoption],
        &albums::Keeping {
            reparsed: Some(&HashSet::from(["old".to_string()])),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.counts, Counts::default());
}

/// A row of a kept album gets no kind (another operation is writing it).
#[test]
fn a_kept_row_gets_no_kind() {
    let mut t = T::new();
    t.save(&[album("a"), album("b")]);
    let keep: HashSet<String> = ["a", "b"].map(str::to_string).into();
    let r = albums::save_snapshot_keeping(
        t.db.connection_mut(),
        LIB,
        NOW,
        NOW,
        &[with(album("a"), |a| a.genre = None)],
        &[],
        &albums::Keeping {
            keep: Some(&keep),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.counts, Counts::default());
    assert_eq!(t.kinds(&r.scan_id), <[Vec<String>; 4]>::default());
}

#[test]
fn first_scan_means_no_record_and_no_album() {
    let mut t = T::new();
    let first = t.save(&[album("a")]);
    assert!(t.record(&first.scan_id).first_scan);

    // An upgraded library: rows, but no record yet.
    let mut t = T::new();
    albums::upsert_album(t.db.connection_mut(), LIB, NOW, &album("a")).unwrap();
    let r = t.save(&[album("a"), album("b")]);
    assert!(!t.record(&r.scan_id).first_scan);
    assert_eq!(r.counts.new, 1);

    // A folder that was empty at its first scan.
    let mut t = T::new();
    let empty = t.save(&[]);
    assert!(t.record(&empty.scan_id).first_scan);
    let second = t.save(&[album("a")]);
    assert!(!t.record(&second.scan_id).first_scan);
    // Another library has its own first scan.
    let other = t.save_at(OTHER, NOW, &[album_in(OTHER, "o")]);
    assert!(t.record(&other.scan_id).first_scan);
}

#[test]
fn going_back_to_a_library_does_not_make_its_albums_new() {
    let mut t = T::new();
    t.save(&[album("a")]);
    t.save_at(OTHER, NOW, &[album_in(OTHER, "o")]);
    assert_eq!(t.save(&[album("a")]).counts, Counts::default());
}

#[test]
fn a_record_follows_a_rename_and_shrinks_with_a_removal() {
    let mut t = T::new();
    let r = t.save(&[album("a"), album("b")]);
    renames::rename_album_directory(t.db.connection_mut(), "a", "a2", "/music/a2", "a2").unwrap();
    assert_eq!(t.list(&r.scan_id, Kind::New), ids(&["a2", "b"]));
    assert!(albums::delete_album(t.c(), "b").unwrap());
    assert_eq!(t.list(&r.scan_id, Kind::New), ids(&["a2"]));
    assert_eq!(t.record(&r.scan_id).counts.new, 2, "what the scan found");
}

#[test]
fn a_merge_moves_the_members_rows_and_new_wins() {
    let mut t = T::new();
    let one = t.save(&[album("t"), album("x1")]);
    let changed = |a: &str| with(album(a), |a| a.genre = Some("Jazz".into()));
    let two = t.save(&[changed("t"), changed("x1"), album("x2")]);
    let report = merge_album_rows(
        t.c(),
        &MergeRequest {
            from_ids: &ids(&["x1", "x2"]),
            into_id: "t",
            emptied: &[],
            now: NOW,
        },
    )
    .unwrap();
    assert_eq!(t.list(&one.scan_id, Kind::New), ids(&["t"]));
    // Disc two was new in the second scan: the set counts as new there.
    assert_eq!(
        t.kinds(&two.scan_id),
        [ids(&["t"]), ids(&[]), ids(&[]), ids(&[])]
    );
    assert_eq!(report.scan_albums, 3);
    assert_eq!(t.record(&two.scan_id).counts.new, 1);
    assert_eq!(t.record(&two.scan_id).counts.changed, 2);
}

/// Each save lists one album: a new one.
fn listing(t: &mut T, n: usize, now: &str) -> String {
    let albums: Vec<Album> = (0..=n).map(|i| album(&format!("a{i:03}"))).collect();
    t.save_at(LIB, now, &albums).scan_id
}

#[test]
fn the_newest_record_and_the_twenty_newest_that_list_an_album_are_kept() {
    let mut t = T::new();
    let other = t.save_at(OTHER, NOW, &[album_in(OTHER, "o")]).scan_id;
    // The clock goes backwards: order is the order of the commits.
    let made: Vec<String> = (0..25)
        .map(|n| listing(&mut t, n, &format!("2026-01-{:02}T00:00:00Z", 28 - n)))
        .collect();
    let kept = |t: &T| -> Vec<String> {
        scan_commits::list(t.c())
            .unwrap()
            .into_iter()
            .filter(|r| r.library_path == LIB)
            .map(|r| r.id)
            .collect()
    };
    let newest: Vec<String> = made.iter().rev().take(20).cloned().collect();
    assert_eq!(kept(&t), newest);

    let all: Vec<Album> = (0..25).map(|i| album(&format!("a{i:03}"))).collect();
    let mut empty = String::new();
    for _ in 0..30 {
        empty = t.save(&all).scan_id;
    }
    let mut expected = vec![empty];
    expected.extend(newest);
    assert_eq!(kept(&t), expected);
    assert!(scan_commits::get(t.c(), &other).unwrap().is_some());
    assert_eq!(
        t.count("SELECT COUNT(*) FROM scan_commit_albums WHERE scan_id NOT IN (SELECT id FROM scan_commits)"),
        0
    );
}

#[test]
fn a_record_is_current_only_for_its_library_and_epoch() {
    let mut t = T::new();
    let r = t.save(&[album("a")]);
    let record = t.record(&r.scan_id);
    assert!(scan_commits::is_current(t.c(), &record, LIB).unwrap());
    assert!(!scan_commits::is_current(t.c(), &record, OTHER).unwrap());
    assert_eq!(
        scan_commits::latest_current(t.c(), LIB).unwrap(),
        Some(record.clone())
    );
    assert_eq!(scan_commits::latest_current(t.c(), OTHER).unwrap(), None);
    t.c()
        .execute("UPDATE library_epoch SET epoch = 'another'", [])
        .unwrap();
    assert!(!scan_commits::is_current(t.c(), &record, LIB).unwrap());
    assert_eq!(scan_commits::latest_current(t.c(), LIB).unwrap(), None);
    assert_eq!(scan_commits::list(t.c()).unwrap(), [record]);
}
