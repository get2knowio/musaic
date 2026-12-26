//! The `library` operations with no HTTP in scope: albums, tracks and covers as
//! typed values, and the preconditions each operation owns (the guard before the
//! work, nothing changed when refused).

mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use musaic_app::App;
use musaic_app::ops::OpError;
use musaic_app::ops::Subject;
use musaic_app::ops::library::{CoverImage, CoverSize};
use musaic_events::{Event, EventKind, Subscriber, Topic};

fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

/// A configured app whose library was scanned and saved.
fn scanned() -> (App, common::Scratch) {
    let (app, s) = common::app_quiet_pool(|b| b);
    common::configure(&app, &s);
    let n = common::scan(&app, false).count();
    assert!(n > 2);
    eventually("the work guard released", || {
        app.gate().snapshot() == (0, false)
    });
    (app, s)
}

#[test]
fn albums_tracks_and_covers_are_typed_values() {
    let (app, _s) = scanned();
    let list = app.ops().library().list_albums(false).unwrap();
    assert!(list.count() > 1);
    assert!(!list.scanned_at.is_empty());
    let first = &list.albums[0];
    assert!(!first.id().is_empty());
    assert!(!first.display_artist(true).is_empty());
    assert!(!first.is_missing());

    let one = app.ops().library().album(first.id()).unwrap();
    assert_eq!(one.id(), first.id());
    assert_eq!(one.path(), first.path());

    let tracks = app.ops().library().tracks(first.id()).unwrap();
    assert_eq!(tracks.album_id, first.id());
    assert!(!tracks.tracks.is_empty());
    assert!(tracks.tracks[0].file_name().ends_with(".flac"));
    assert!(tracks.tracks[0].error().is_none());

    // Some album in the synthetic library has a cover; one without is NotFound.
    let mut served = 0;
    for a in &list.albums {
        match app.ops().library().cover(a.id(), CoverSize::Full) {
            Ok(CoverImage::File(p)) => {
                assert!(p.is_file());
                served += 1;
            }
            Ok(CoverImage::Embedded { data, mime }) => {
                assert!(!data.is_empty() && mime.starts_with("image/"));
                served += 1;
            }
            Ok(other) => panic!("a full cover is not {other:?}"),
            Err(OpError::NotFound {
                what: Subject::Cover,
                ..
            }) => {}
            Err(e) => panic!("{e:?}"),
        }
    }
    assert!(served > 0, "the library has covers");
    let thumb = app.ops().library().cover(first.id(), CoverSize::Thumb);
    if let Ok(CoverImage::Thumbnail(p)) = thumb {
        assert!(p.is_file());
    }
}

#[test]
fn an_unknown_album_id_is_not_found_everywhere() {
    let (app, _s) = scanned();
    let ops = app.ops();
    let lib = ops.library();
    let nf = |e: OpError| {
        matches!(
            e,
            OpError::NotFound {
                what: Subject::Album,
                ..
            }
        )
    };
    assert!(nf(lib.album("0000000000000000").unwrap_err()));
    assert!(nf(lib.tracks("0000000000000000").unwrap_err()));
    assert!(nf(lib
        .cover("0000000000000000", CoverSize::Thumb)
        .unwrap_err()));
    assert!(nf(lib.remove_album("0000000000000000").unwrap_err()));
    assert!(nf(lib.clear_mb_anchor("0000000000000000").unwrap_err()));
    assert!(nf(lib
        .resolution("0000000000000000", false, "")
        .unwrap_err()));
}

#[test]
fn reads_without_a_library_are_no_library() {
    let (app, _s) = common::app();
    let ops = app.ops();
    let lib = ops.library();
    assert!(matches!(
        lib.list_albums(false),
        Err(OpError::NoLibrary { .. })
    ));
    assert!(matches!(lib.album("x"), Err(OpError::NoLibrary { .. })));
    assert!(matches!(lib.tracks("x"), Err(OpError::NoLibrary { .. })));
    assert_eq!(lib.config().library_dir, None);
    assert!(!lib.config().exists);
}

#[test]
fn set_library_dir_during_a_restore_is_busy_even_for_a_bad_folder() {
    let (app, s) = common::app();
    let bad = s.tmp.path().join("no-such-folder");
    let bad = bad.to_str().unwrap();
    let refused = |e: OpError| matches!(&e, OpError::Rejected { message, .. } if message.starts_with("Not a directory: "));
    assert!(refused(
        app.ops().library().set_library_dir(bad).unwrap_err()
    ));
    let restore = common::hold_restore(&app);
    // The guard comes before the folder check, as `POST /api/config` has
    // always answered (a deviation from FR-008, kept for byte-identical HTTP).
    let err = app.ops().library().set_library_dir(bad).unwrap_err();
    assert!(matches!(err, OpError::Busy { .. }), "{err:?}");
    // A good folder during a restore is Busy, and nothing is stored.
    let good = s.tmp.path().join("music");
    std::fs::create_dir(&good).unwrap();
    let err = app
        .ops()
        .library()
        .set_library_dir(good.to_str().unwrap())
        .unwrap_err();
    assert!(matches!(err, OpError::Busy { .. }), "{err:?}");
    assert_eq!(app.ops().library().config().library_dir, None);
    drop(restore);
    let choice = app
        .ops()
        .library()
        .set_library_dir(good.to_str().unwrap())
        .unwrap();
    assert!(choice.library_dir.is_some());
    assert!(app.ops().library().config().exists);
}

#[test]
fn remove_album_during_a_restore_is_busy_and_the_row_stays() {
    let (app, _s) = scanned();
    let id = app.ops().library().list_albums(false).unwrap().albums[0]
        .id()
        .to_string();
    let restore = common::hold_restore(&app);
    let err = app.ops().library().remove_album(&id).unwrap_err();
    assert!(matches!(err, OpError::Busy { .. }), "{err:?}");
    assert!(
        app.ops()
            .library()
            .list_albums(false)
            .unwrap()
            .albums
            .iter()
            .any(|a| a.id() == id),
        "the row is still there"
    );
    // The other writers are refused too, and so is a refreshing list.
    assert!(matches!(
        app.ops().library().clear_mb_anchor(&id),
        Err(OpError::Busy { .. })
    ));
    assert!(matches!(
        app.ops().library().resolution(&id, false, ""),
        Err(OpError::Busy { .. })
    ));
    assert!(matches!(
        app.ops().library().list_albums(true),
        Err(OpError::Busy { .. })
    ));
    // A plain list reads on.
    assert!(app.ops().library().list_albums(false).is_ok());
    drop(restore);
}

/// The album's row as a scan leaves it when it no longer finds the folder.
fn mark_missing(app: &App, id: &str) {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    assert!(musaic_db::albums::mark_album_missing(&conn, id, "2026-01-01T00:00:00Z").unwrap());
}

/// The message of the `Conflict` that refused removing `id`; the row stays
/// and nothing is published.
fn removal_refused(app: &App, id: &str) -> String {
    let deleted: Arc<Mutex<usize>> = Arc::default();
    let d2 = Arc::clone(&deleted);
    app.bus().register(
        Topic::Kind(EventKind::AlbumDeleted),
        Subscriber::from_fn(move |_| {
            *d2.lock().unwrap() += 1;
            Ok(())
        }),
    );
    let message = match app.ops().library().remove_album(id) {
        Err(OpError::Conflict {
            message,
            details: None,
        }) => message,
        other => panic!("not a conflict: {other:?}"),
    };
    assert!(app.ops().library().album(id).is_ok(), "the row is gone");
    assert_eq!(*deleted.lock().unwrap(), 0);
    message
}

#[test]
fn remove_album_refuses_while_a_scan_runs() {
    let park = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let p2 = Arc::clone(&park);
    let held = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let h2 = Arc::clone(&held);
    let (app, s) = common::app_quiet_pool(|b| {
        b.on_scan_album(Arc::new(move |_album, _fresh| {
            let deadline = Instant::now() + Duration::from_secs(30);
            while p2.load(std::sync::atomic::Ordering::SeqCst) {
                h2.store(true, std::sync::atomic::Ordering::SeqCst);
                assert!(Instant::now() < deadline, "the scan was never released");
                std::thread::sleep(Duration::from_millis(2));
            }
        }))
    });
    common::configure(&app, &s);
    assert!(common::scan(&app, false).count() > 2);
    let id = app.ops().library().list_albums(false).unwrap().albums[0]
        .id()
        .to_string();
    mark_missing(&app, &id);
    park.store(true, std::sync::atomic::Ordering::SeqCst);
    app.ops().scan().start(true).unwrap();
    let message = removal_refused(&app, &id);
    assert!(message.contains("scan is running"), "{message}");
    // An unknown album is still NotFound: it is looked up first.
    assert!(matches!(
        app.ops().library().remove_album("0000000000000000"),
        Err(OpError::NotFound { .. })
    ));
    // A scan asked to stop still runs until it ends. It is held at an album
    // first: one cancelled before it reads any would already be over.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !held.load(std::sync::atomic::Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "the scan never reached an album");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.ops().scan().cancel();
    let message = removal_refused(&app, &id);
    assert!(message.contains("scan is running"), "{message}");
    park.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(app.scan().wait_until_stopped(Duration::from_secs(30)));
    app.ops().library().remove_album(&id).unwrap();
    // The removal let go of the folders: a scan runs to its end again.
    assert!(common::scan(&app, false).count() > 2);
}

#[test]
fn remove_album_refuses_while_its_research_is_unresolved() {
    let (app, _s) = scanned();
    let albums = app.ops().library().list_albums(false).unwrap().albums;
    let (id, other) = (albums[0].id().to_string(), albums[1].id().to_string());
    let job = app.ops().jobs().enqueue(&id, "metadata", "", true).unwrap();
    mark_missing(&app, &id);
    mark_missing(&app, &other);
    let message = removal_refused(&app, &id);
    assert!(message.contains("research"), "{message}");
    // Another album's research does not matter; a resolved request does not either.
    app.ops().library().remove_album(&other).unwrap();
    app.ops().jobs().cancel_research_group(&job.id).unwrap();
    app.ops().library().remove_album(&id).unwrap();
}

#[test]
fn remove_album_when_free_publishes_album_deleted_unasked() {
    let (app, _s) = scanned();
    let id = app.ops().library().list_albums(false).unwrap().albums[0]
        .id()
        .to_string();
    mark_missing(&app, &id);
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let s2 = Arc::clone(&seen);
    app.bus().register(
        Topic::Kind(EventKind::AlbumDeleted),
        Subscriber::from_fn(move |e| {
            if let Event::AlbumDeleted { album_id } = e {
                s2.lock().unwrap().push(album_id.clone());
            }
            Ok(())
        }),
    );
    let removed = app.ops().library().remove_album(&id).unwrap();
    assert_eq!(removed.album_id, id);
    assert!(app.bus().wait_background_idle(Duration::from_secs(30)));
    assert_eq!(seen.lock().unwrap().as_slice(), std::slice::from_ref(&id));
    assert!(
        !app.ops()
            .library()
            .list_albums(false)
            .unwrap()
            .albums
            .iter()
            .any(|a| a.id() == id)
    );
    // Gone from the library: removing it again is NotFound.
    assert!(matches!(
        app.ops().library().remove_album(&id),
        Err(OpError::NotFound { .. })
    ));
}

#[test]
fn clear_mb_anchor_publishes_the_tags_change() {
    let (app, _s) = scanned();
    let id = app.ops().library().list_albums(false).unwrap().albums[0]
        .id()
        .to_string();
    let seen: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let s2 = Arc::clone(&seen);
    app.bus().register(
        Topic::Kind(EventKind::AlbumTagsChanged),
        Subscriber::from_fn(move |e| {
            if let Event::AlbumTagsChanged { fields, .. } = e {
                s2.lock().unwrap().push(fields.clone());
            }
            Ok(())
        }),
    );
    let cleared = app.ops().library().clear_mb_anchor(&id).unwrap();
    assert_eq!(cleared.blocked_mbid, None, "no anchor to block");
    assert!(app.bus().wait_background_idle(Duration::from_secs(30)));
    assert_eq!(
        *seen.lock().unwrap(),
        [vec!["mb_release_group_mbid".to_string()]]
    );
}

/// Every file a refused folder choice could touch, with its bytes.
fn stored(app: &App, s: &common::Scratch) -> Vec<(std::path::PathBuf, Option<Vec<u8>>)> {
    let db = app.db_path().to_path_buf();
    let mut wal = db.clone().into_os_string();
    wal.push("-wal");
    [s.config.join("config.json"), db, wal.into()]
        .into_iter()
        .map(|p| {
            let bytes = std::fs::read(&p).ok();
            (p, bytes)
        })
        .collect()
}

/// [`stored`] once the app's background work has gone quiet. A scan is
/// followed by fingerprinting and check runs that write to the database on
/// their own threads; a comparison of bytes taken while they still run would
/// blame the operation under test for their writes.
fn stored_at_rest(app: &App, s: &common::Scratch) -> Vec<(std::path::PathBuf, Option<Vec<u8>>)> {
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    let mut last = stored(app, s);
    let mut same_since = std::time::Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        let quiet = app.bus().wait_background_idle(Duration::from_secs(1))
            && app.gate().snapshot() == (0, false);
        let now = stored(app, s);
        if now != last || !quiet {
            last = now;
            same_since = std::time::Instant::now();
        } else if same_since.elapsed() >= Duration::from_secs(2) {
            return last;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the app's background work kept writing"
        );
    }
}

/// A folder that cannot be used changes nothing: the folder in use stays in
/// use, with `config.json` and the database as they were.
#[test]
fn a_refused_folder_choice_changes_nothing() {
    let (app, s) = scanned();
    // The pool pass the scan started writes fingerprints; let it finish.
    common::wait_for_fingerprints(&app);
    let in_use = app.ops().library().config().library_dir;
    let file = s.tmp.path().join("a-file");
    std::fs::write(&file, b"x").unwrap();
    // Only Unix adds a third folder below.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut bad = vec![s.tmp.path().join("no-such-folder"), file];
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = s.tmp.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads it regardless; there is nothing to refuse then.
        if std::fs::read_dir(&locked).is_err() {
            bad.push(locked);
        }
    }
    let before = stored_at_rest(&app, &s);
    for path in bad {
        let err = app
            .ops()
            .library()
            .set_library_dir(path.to_str().unwrap())
            .unwrap_err();
        assert!(
            matches!(err, OpError::Rejected { .. }),
            "{}: {err:?}",
            path.display()
        );
        assert!(
            stored(&app, &s) == before,
            "{} changed state",
            path.display()
        );
        assert_eq!(app.ops().library().config().library_dir, in_use);
    }
}

#[test]
fn set_library_dir_while_a_scan_runs_is_busy_and_saves_nothing() {
    let park = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let p2 = Arc::clone(&park);
    let held = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let h2 = Arc::clone(&held);
    let (app, s) = common::app_quiet_pool(|b| {
        b.on_scan_album(Arc::new(move |_album, _fresh| {
            let deadline = Instant::now() + Duration::from_secs(30);
            while p2.load(std::sync::atomic::Ordering::SeqCst) {
                h2.store(true, std::sync::atomic::Ordering::SeqCst);
                assert!(Instant::now() < deadline, "the scan was never released");
                std::thread::sleep(Duration::from_millis(2));
            }
        }))
    });
    common::configure(&app, &s);
    let in_use = app.ops().library().config().library_dir;
    let other = s.tmp.path().join("other");
    std::fs::create_dir(&other).unwrap();
    let sub = common::scan(&app, false);
    eventually("the first album", || app.ops().scan().status().scanned >= 1);
    let config = std::fs::read(s.config.join("config.json")).unwrap();
    let err = app
        .ops()
        .library()
        .set_library_dir(other.to_str().unwrap())
        .unwrap_err();
    assert!(matches!(err, OpError::Busy { .. }), "{err:?}");
    assert_eq!(app.ops().library().config().library_dir, in_use);
    assert_eq!(std::fs::read(s.config.join("config.json")).unwrap(), config);
    park.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(sub.count() > 0);
}

/// MusicBrainz finds nothing: a complete answer, which the resolver keeps.
#[derive(Default)]
struct NothingFound(std::sync::atomic::AtomicUsize);

impl musaic_net::Transport for NothingFound {
    fn send(
        &self,
        _request: &musaic_net::Request,
    ) -> Result<musaic_net::Response, musaic_net::TransportError> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(musaic_net::Response {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: br#"{"count":0,"release-groups":[],"releases":[]}"#.to_vec(),
        })
    }
}

#[test]
fn stored_resolution_only_reads_what_is_held() {
    let stub = Arc::new(NothingFound::default());
    let park = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (t, p2) = (stub.clone(), park.clone());
    let (app, s) = common::app_quiet_pool(move |b| {
        b.network(musaic_services::production::Network::Live(t))
            .on_scan_album(Arc::new(move |_album, _fresh| {
                let deadline = Instant::now() + Duration::from_secs(30);
                while p2.load(std::sync::atomic::Ordering::SeqCst) {
                    assert!(Instant::now() < deadline, "the scan was never released");
                    std::thread::sleep(Duration::from_millis(2));
                }
            }))
    });
    let ops = app.ops();
    let lib = ops.library();
    assert!(matches!(
        lib.stored_resolution("0000000000000000"),
        Err(OpError::NoLibrary { .. })
    ));
    common::configure(&app, &s);
    assert!(common::scan(&app, false).count() > 2);
    eventually("the work guard released", || {
        app.gate().snapshot() == (0, false)
    });
    assert!(matches!(
        lib.stored_resolution("0000000000000000"),
        Err(OpError::NotFound {
            what: Subject::Album,
            ..
        })
    ));
    // The pool pass the scan started writes fingerprints; let it finish.
    common::wait_for_fingerprints(&app);
    let id = lib.list_albums(false).unwrap().albums[0].id().to_string();
    let sent = || stub.0.load(std::sync::atomic::Ordering::SeqCst);

    assert!(
        lib.stored_resolution(&id).unwrap().is_none(),
        "nothing held"
    );
    assert_eq!(sent(), 0);
    let looked_up = lib.resolution(&id, false, "").unwrap();
    assert!(!looked_up.incomplete);
    let asked = sent();
    assert!(asked > 0);
    eventually("the work guard released", || {
        app.gate().snapshot() == (0, false)
    });

    let before = stored_at_rest(&app, &s);
    let held = lib.stored_resolution(&id).unwrap().expect("memoized");
    assert_eq!(held.to_dict(), looked_up.resolution.to_dict());
    assert_eq!(sent(), asked, "the stored read asks nothing");
    assert!(stored(&app, &s) == before, "the stored read wrote");

    // Neither a running scan nor a restore refuses it.
    park.store(true, std::sync::atomic::Ordering::SeqCst);
    app.ops().scan().start(true).unwrap();
    assert!(lib.stored_resolution(&id).is_ok());
    park.store(false, std::sync::atomic::Ordering::SeqCst);
    let restore = common::hold_restore(&app);
    assert!(lib.stored_resolution(&id).is_ok());
    drop(restore);
}

/// Removing a Missing album deletes that row and its records, publishes one
/// `AlbumDeleted` and touches no file. If the folder comes back, a scan adds it
/// as a new album without its old match, fingerprints or rejected matches.
/// **My Tags come back**: they are also kept in the small file in the album's
/// folder, which a scan imports for a row it inserts. The removal
/// confirmation says so (`frontend/src/lib/actionEffects.ts`).
#[test]
fn a_removed_album_that_returns_is_new_but_keeps_its_my_tags() {
    let (app, s) = scanned();
    common::wait_for_fingerprints(&app);
    let ops = app.ops();
    let lib = ops.library();
    let albums = lib.list_albums(false).unwrap().albums;
    let (id, folder) = (
        albums[0].id().to_owned(),
        std::path::PathBuf::from(albums[0].path()),
    );
    ops.tags().add_album_tag(&id, "Keepsake", None).unwrap();
    let count = |table: &str| -> i64 {
        musaic_db::open_connection(app.db_path())
            .unwrap()
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE album_id = ?1"),
                [&id],
                |r| r.get(0),
            )
            .unwrap()
    };
    {
        let conn = musaic_db::open_connection(app.db_path()).unwrap();
        let now = "2026-01-01T00:00:00Z";
        musaic_db::mb_anchor::set_album_mb_anchor(&conn, &id, "rg-kept", None, 100, now).unwrap();
        musaic_db::mb_anchor::add_blocked_mb_release_group(&conn, &id, "rg-rejected", now).unwrap();
    }
    assert!(count("track_fingerprints") > 0);
    assert!(count("track_tags") > 0);

    let files = |dir: &std::path::Path| -> std::collections::BTreeMap<_, Vec<u8>> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.is_file())
            .map(|p| {
                (
                    p.file_name().unwrap().to_owned(),
                    std::fs::read(&p).unwrap(),
                )
            })
            .collect()
    };
    let before = files(&folder);
    let away = s.tmp.path().join("away");
    let rescan = || {
        eventually("the work guard released", || {
            app.gate().snapshot() == (0, false)
        });
        assert!(common::scan(&app, false).count() > 0);
        eventually("the work guard released", || {
            app.gate().snapshot() == (0, false)
        });
    };
    std::fs::rename(&folder, &away).unwrap();
    rescan();
    assert!(lib.album(&id).unwrap().is_missing());

    let events = ops.system().library_events();
    lib.remove_album(&id).unwrap();
    let mut deleted = 0;
    while let Some(e) = events.next(Duration::from_millis(300)) {
        deleted += usize::from(e.name() == "AlbumDeleted");
    }
    assert_eq!(deleted, 1);
    assert!(matches!(lib.album(&id), Err(OpError::NotFound { .. })));
    assert_eq!(files(&away), before, "a file changed");
    for table in [
        "track_fingerprints",
        "track_tags",
        "album_blocked_mb_release_groups",
    ] {
        assert_eq!(count(table), 0, "{table}");
    }

    std::fs::rename(&away, &folder).unwrap();
    rescan();
    let back = lib.album(&id).unwrap();
    assert!(!back.is_missing());
    // A new row: no match, no rejected match.
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    assert!(
        musaic_db::mb_anchor::get_album_mb_anchor(&conn, &id)
            .unwrap()
            .is_none_or(|a| a.release_group_mbid.is_empty())
    );
    assert_eq!(count("album_blocked_mb_release_groups"), 0);
    // My Tags are back, from the file in the folder.
    let tags: Vec<String> = conn
        .prepare("SELECT DISTINCT tag FROM track_tags WHERE album_id = ?1")
        .unwrap()
        .query_map([&id], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(tags, ["Keepsake"]);
}

/// The recorded lookups of an album, as `(outcome, reason)`.
fn lookups(s: &common::Scratch, id: &str) -> Vec<(String, Option<String>)> {
    let c = musaic_db::open_connection(s.config.join("library.db")).unwrap();
    let mut stmt = c
        .prepare("SELECT outcome, reason FROM local_attempts WHERE album_id = ?1")
        .unwrap();
    stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn the_collectors_lookup_leaves_an_attempt() {
    let (app, s) = scanned();
    let id = app.ops().library().list_albums(false).unwrap().albums[0]
        .id()
        .to_string();
    assert_eq!(lookups(&s, &id), []);
    app.ops().library().resolution(&id, false, "").unwrap();
    assert_eq!(
        lookups(&s, &id),
        [("failed".to_string(), Some("offline".to_string()))],
        "offline, so it did not complete"
    );
}
