//! The `editions` operations (spec 013): what is held, the explicit lookup,
//! staged art, and that none of it stores a match, publishes an event or needs
//! the work guard. Invented albums, a counting stub for the catalog.

mod common;
#[path = "../../musaic-services/tests/common/editions.rs"]
mod fixture;
#[path = "../../musaic-services/tests/common/flac.rs"]
mod svc;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fixture::*;
use musaic_app::ops::OpError;
use musaic_app::ops::editions::{CoverSource, Presence, PreviewRequest};
use musaic_app::{App, AppBuilder};
use musaic_events::{Event, Subscriber, Topic};
use musaic_resolve::compare::{Art, Reading};
use musaic_scan::py_resolve;
use musaic_services::change_plan::ChangeKind;
use musaic_services::error::Details;
use musaic_services::production::Network;

struct World {
    app: App,
    stub: Arc<Stub>,
    scratch: common::Scratch,
    lib: PathBuf,
    night: String,
    tides: String,
    events: Arc<Mutex<Vec<Event>>>,
}

fn id_of(dir: &std::path::Path) -> String {
    musaic_core::album_id(&py_resolve(dir).to_string_lossy())
}

fn world_with(more: impl FnOnce(AppBuilder) -> AppBuilder) -> World {
    let stub = Arc::new(Stub::new());
    let transport = stub.clone();
    let (app, scratch) =
        common::app_quiet_pool(|b| more(b.network(Network::Live(transport.clone()))));
    let lib = py_resolve(scratch.tmp.path()).join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    svc::build_album(&lib, &night_drive());
    svc::build_album(&lib, &tides());
    write_tides_cover(&lib);
    app.ops()
        .library()
        .set_library_dir(lib.to_str().unwrap())
        .unwrap();
    assert!(common::scan(&app, false).count() > 0);
    settle(&app);
    common::wait_for_fingerprints(&app);
    let night = id_of(&lib.join(NIGHT_DIR));
    let tides = id_of(&lib.join(TIDES_DIR));
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let log = events.clone();
    app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |e| {
            log.lock().unwrap().push(e.clone());
            Ok(())
        })
        .priority(500)
        .name("ops_editions_recorder"),
    );
    World {
        app,
        stub,
        scratch,
        lib,
        night,
        tides,
        events,
    }
}

fn world() -> World {
    world_with(|b| b)
}

fn settle(app: &App) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while app.gate().snapshot() != (0, false) {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Runs an operation that needs the library to itself. The reruns that events start run
/// in the background and can take the work gate after `settle` has seen it free, so a
/// refusal for work in progress is asked again.
fn when_free<T>(mut op: impl FnMut() -> Result<T, OpError>) -> T {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        match op() {
            Ok(v) => return v,
            Err(OpError::Busy { .. }) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => panic!("the operation failed: {e:?}"),
        }
    }
}

fn conn(w: &World) -> rusqlite::Connection {
    musaic_db::open_connection(w.app.db_path()).unwrap()
}

fn anchor(w: &World, album: &str, group: &str, release: Option<&str>) {
    assert!(
        musaic_db::mb_anchor::set_album_mb_anchor(
            &conn(w),
            album,
            group,
            release,
            100,
            "2030-01-01T00:00:00Z"
        )
        .unwrap()
    );
}

/// Every row of every table, as text.
fn tables(w: &World) -> Vec<(String, Vec<String>)> {
    let c = conn(w);
    let names: Vec<String> = c
        .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    names
        .into_iter()
        .map(|t| {
            let mut s = c.prepare(&format!("SELECT * FROM \"{t}\"")).unwrap();
            let n = s.column_count();
            let mut rows: Vec<String> = s
                .query_map([], |r| {
                    (0..n)
                        .map(|i| r.get::<_, rusqlite::types::Value>(i))
                        .collect::<Result<Vec<_>, _>>()
                })
                .unwrap()
                .map(|r| format!("{:?}", r.unwrap()))
                .collect();
            rows.sort();
            (t, rows)
        })
        .collect()
}

#[test]
fn opening_shows_nothing_and_contacts_nobody() {
    let w = world();
    let held = w.app.ops().editions().held(&w.night).unwrap();
    assert!(held.editions.is_empty());
    assert_eq!(held.revision, 0);
    assert_eq!(held.presence, Presence::Present);
    assert_eq!(held.files.len(), 8);
    assert!(held.stored_match.is_none());
    assert!(!held.research_waiting);
    assert!(w.stub.sent().is_empty());
}

#[test]
fn a_lookup_holds_editions_and_stores_nothing() {
    let w = world();
    anchor(&w, &w.night, NIGHT_GROUP, None);
    let before = tables(&w);
    let held = w.app.ops().editions().look_up(&w.night, "").unwrap();
    assert_eq!(held.editions.len(), 2);
    assert_eq!(held.comparisons[0].reading, Reading::Complete);
    assert_eq!(held.comparisons[1].reading, Reading::DifferentEdition);
    assert!(held.revision > 0);
    assert!(held.looked_up_at.is_some());
    let stored = held.stored_match.as_ref().unwrap();
    assert_eq!(stored.group_id, NIGHT_GROUP);
    assert_eq!(stored.release_id, None);
    assert_eq!(held.compared_with, None);
    assert_eq!(tables(&w), before);
    let seen = w.events.lock().unwrap().clone();
    assert!(seen.is_empty(), "{seen:?}");

    let asked = w.stub.sent().len();
    let again = w.app.ops().editions().held(&w.night).unwrap();
    assert_eq!(again.editions.len(), 2);
    assert_eq!(again.revision, held.revision);
    assert_eq!(
        w.stub.sent().len(),
        asked,
        "held editions are read, not asked"
    );
}

#[test]
fn no_edition_is_owned_whatever_is_stored() {
    let w = world();
    anchor(&w, &w.night, NIGHT_GROUP, Some(NIGHT_REISSUE));
    let held = w.app.ops().editions().look_up(&w.night, "").unwrap();
    assert_eq!(held.compared_with.as_deref(), Some(NIGHT_REISSUE));
    assert_eq!(held.owned_by_stored_match, None);
}

#[test]
fn refusals() {
    let w = world();
    let ops = w.app.ops();
    let editions = ops.editions();
    assert!(matches!(
        editions.held("nope"),
        Err(OpError::NotFound { .. })
    ));
    assert!(matches!(
        editions.look_up("nope", ""),
        Err(OpError::NotFound { .. })
    ));

    w.stub.set_offline(true);
    let e = editions.look_up(&w.night, "").unwrap_err();
    assert!(matches!(e, OpError::Unavailable { .. }), "{e:?}");
    w.stub.set_offline(false);
    editions.look_up(&w.night, "").unwrap();
    w.stub.set_offline(true);
    assert!(editions.look_up(&w.night, "").is_err());
    assert_eq!(editions.held(&w.night).unwrap().editions.len(), 2);

    let (empty, _scratch) = common::app();
    assert!(matches!(
        empty.ops().editions().held(&w.night),
        Err(OpError::NoLibrary { .. })
    ));
}

#[test]
fn a_missing_album_keeps_its_comparison_readable() {
    let w = world();
    let editions = w.app.ops().editions().look_up(&w.night, "").unwrap();
    assert_eq!(editions.editions.len(), 2);
    conn(&w)
        .execute(
            "UPDATE albums SET missing_since='2030-01-01T00:00:00Z' WHERE id IN (?1, ?2)",
            [&w.night, &w.tides],
        )
        .unwrap();
    let held = w.app.ops().editions().held(&w.night).unwrap();
    assert_eq!(held.presence, Presence::Missing);
    assert!(held.files.is_empty());
    for c in &held.comparisons {
        assert_eq!(c.reading, Reading::CannotTell);
        assert_eq!(
            c.reasons.iter().map(|r| r.code()).collect::<Vec<_>>(),
            ["album_missing"]
        );
    }
    let e = w.app.ops().editions().look_up(&w.tides, "").unwrap_err();
    assert!(matches!(e, OpError::Conflict { .. }), "{e:?}");
    anchor(&w, &w.tides, TIDES_GROUP, None);
    assert_eq!(
        w.app
            .ops()
            .editions()
            .look_up(&w.tides, "")
            .unwrap()
            .editions
            .len(),
        1
    );
}

#[test]
fn lookups_at_once_share_a_run_and_a_failed_run_frees_the_slot() {
    let w = world();
    anchor(&w, &w.night, NIGHT_GROUP, None);
    w.stub.slow(Duration::from_millis(150));
    let run = |hints: [&'static str; 2]| {
        std::thread::scope(|s| {
            hints
                .map(|h| {
                    let (app, id) = (w.app.clone(), w.night.clone());
                    s.spawn(move || {
                        app.ops()
                            .editions()
                            .look_up(&id, h)
                            .map(|v| v.editions.len())
                    })
                })
                .map(|t| t.join().unwrap())
        })
    };
    let got = run(["", ""]);
    assert!(got.iter().all(|r| matches!(r, Ok(2))), "{got:?}");
    assert_eq!(w.stub.count("/ws/2/release?"), 1);

    let got = run(["inv", "cd"]);
    assert!(got.iter().all(|r| matches!(r, Ok(2))), "{got:?}");
    assert_eq!(
        w.stub.count("/ws/2/release?"),
        3,
        "another hint, another run"
    );

    w.stub.fail("/ws/2/release?");
    let got = run(["", ""]);
    assert!(got.iter().all(Result::is_err), "{got:?}");
    w.stub.recover();
    w.app.ops().editions().look_up(&w.night, "").unwrap();
}

#[test]
fn reads_and_lookups_work_while_a_restore_holds_the_gate() {
    let w = world();
    let _restore = common::hold_restore(&w.app);
    w.app.ops().editions().held(&w.night).unwrap();
    w.app.ops().editions().look_up(&w.night, "").unwrap();
}

#[test]
fn a_waiting_research_proposal_is_reported_without_its_values() {
    let w = world();
    w.app
        .ops()
        .jobs()
        .enqueue(&w.night, "metadata", "Which edition is it?", false)
        .unwrap();
    assert!(
        !w.app
            .ops()
            .editions()
            .held(&w.night)
            .unwrap()
            .research_waiting
    );
    conn(&w)
        .execute("UPDATE delegated_work SET state='awaiting_review'", [])
        .unwrap();
    assert!(
        w.app
            .ops()
            .editions()
            .held(&w.night)
            .unwrap()
            .research_waiting
    );
}

#[test]
fn the_held_set_follows_renames_deletes_restores_and_the_folder() {
    let w = world_with(|b| b.subscribers(true));
    let editions = |id: &str| w.app.ops().editions().held(id).unwrap().editions.len();
    w.app.ops().editions().look_up(&w.night, "").unwrap();
    assert_eq!(editions(&w.night), 2);

    // Renamed: the set moves with the album.
    w.app.bus().publish(&Event::AlbumRenamed {
        old_album_id: w.night.clone(),
        new_album_id: w.tides.clone(),
    });
    settle(&w.app);
    assert_eq!(editions(&w.night), 0);
    assert_eq!(editions(&w.tides), 2);

    w.app.bus().publish(&Event::AlbumDeleted {
        album_id: w.tides.clone(),
    });
    settle(&w.app);
    assert_eq!(editions(&w.tides), 0);

    // A restore and a new folder clear every set.
    let first = w.app.ops().editions().look_up(&w.night, "").unwrap();
    let backup = w.app.ops().database().backup().unwrap();
    when_free(|| w.app.ops().database().restore_from(&backup.file.path));
    assert_eq!(editions(&w.night), 0);
    let second = w.app.ops().editions().look_up(&w.night, "").unwrap();
    assert!(second.revision > first.revision, "a revision never repeats");
    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    when_free(|| {
        w.app
            .ops()
            .library()
            .set_library_dir(other.to_str().unwrap())
    });
    when_free(|| {
        w.app
            .ops()
            .library()
            .set_library_dir(w.lib.to_str().unwrap())
    });
    assert_eq!(editions(&w.night), 0);
}

#[test]
fn staged_art_is_held_replaced_and_never_written() {
    let w = world();
    let ops = w.app.ops();
    let editions = ops.editions();
    let folder = w.lib.join(NIGHT_DIR);
    let listing = || {
        let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| {
                let p = e.unwrap().path();
                (
                    p.file_name().unwrap().to_string_lossy().into_owned(),
                    std::fs::read(&p).unwrap(),
                )
            })
            .collect();
        v.sort();
        v
    };
    let before = listing();
    let bytes = |b: &[u8]| CoverSource::Bytes(b.to_vec());

    // Bytes work offline, before anything is held.
    w.stub.set_offline(true);
    let first = editions.stage_cover(&w.night, bytes(ART_BLUE)).unwrap();
    assert_eq!((first.width, first.height), (8, 6));
    assert_eq!(first.mime, "image/jpeg");
    assert_eq!(
        editions.cover(&w.night, &first.token).unwrap().bytes,
        ART_BLUE
    );
    let second = editions.stage_cover(&w.night, bytes(ART_ORANGE)).unwrap();
    assert!(matches!(
        editions.cover(&w.night, &first.token),
        Err(OpError::NotFound { .. })
    ));
    assert_eq!(
        editions.cover(&w.night, &second.token).unwrap().bytes,
        ART_ORANGE
    );
    let e = editions
        .stage_cover(
            &w.night,
            CoverSource::Url("https://images.example.org/a.jpg".into()),
        )
        .unwrap_err();
    assert!(matches!(e, OpError::Unavailable { .. }), "{e:?}");
    w.stub.set_offline(false);

    let sent = w.stub.sent().len();
    for url in ["http://images.example.org/a.jpg", "https://127.0.0.1/a.jpg"] {
        let e = editions
            .stage_cover(&w.night, CoverSource::Url(url.into()))
            .unwrap_err();
        assert!(matches!(e, OpError::InvalidInput { .. }), "{url}: {e:?}");
    }
    assert_eq!(w.stub.sent().len(), sent, "refused before asking");
    let hop = musaic_net::preview::preview_request("https://images.example.org/r.jpg").unwrap();
    w.stub.answer(
        &hop,
        musaic_net::Response {
            status: 302,
            headers: vec![("location".into(), "https://10.0.0.1/x.jpg".into())],
            body: Vec::new(),
        },
    );
    let e = editions
        .stage_cover(
            &w.night,
            CoverSource::Url("https://images.example.org/r.jpg".into()),
        )
        .unwrap_err();
    assert!(matches!(e, OpError::InvalidInput { .. }), "{e:?}");
    let e = editions
        .stage_cover(&w.night, bytes(b"not an image"))
        .unwrap_err();
    assert!(matches!(e, OpError::InvalidInput { .. }), "{e:?}");
    let mut huge = ART_BLUE.to_vec();
    huge.resize(25 * 1024 * 1024 + 1, 0);
    let e = editions
        .stage_cover(&w.night, CoverSource::Bytes(huge))
        .unwrap_err();
    assert!(matches!(e, OpError::TooLarge { .. }), "{e:?}");
    // What was staged is still there after every refusal.
    assert!(editions.cover(&w.night, &second.token).is_ok());

    let ok = musaic_net::preview::preview_request("https://images.example.org/ok.jpg").unwrap();
    w.stub.answer(&ok, image_response(ART_GREEN));
    let third = editions
        .stage_cover(
            &w.night,
            CoverSource::Url("https://images.example.org/ok.jpg".into()),
        )
        .unwrap();
    assert_eq!(
        editions.cover(&w.night, &third.token).unwrap().bytes,
        ART_GREEN
    );

    // A held release's art is served from memory.
    editions.look_up(&w.night, "").unwrap();
    let sent = w.stub.sent().len();
    assert_eq!(
        editions.cover(&w.night, NIGHT_ORIGINAL).unwrap().bytes,
        ART_BLUE
    );
    assert!(matches!(
        editions.cover(&w.night, TIDES_EDITION),
        Err(OpError::NotFound { .. })
    ));
    assert_eq!(w.stub.sent().len(), sent);
    let held = editions.held(&w.night).unwrap();
    assert!(matches!(held.editions[0].art, Art::Held { .. }));
    assert_eq!(listing(), before);
}

fn ask(release: &str) -> PreviewRequest {
    PreviewRequest {
        release_id: release.into(),
        ..PreviewRequest::default()
    }
}

#[test]
fn a_preview_reads_only_and_asks_nobody() {
    let w = world();
    let ops = w.app.ops();
    let editions = ops.editions();
    assert!(matches!(
        editions.preview(&w.night, &ask(NIGHT_REISSUE)),
        Err(OpError::Gone { .. })
    ));
    w.stub.fail("coverartarchive.org");
    editions.look_up(&w.night, "").unwrap();
    let asked = w.stub.sent().len();
    let before = tables(&w);
    let plan = editions.preview(&w.night, &ask(NIGHT_REISSUE)).unwrap();
    assert!(!plan.changes.is_empty() && !plan.missing);
    assert_eq!(w.stub.sent().len(), asked, "unknown art is not asked again");
    assert_eq!(tables(&w), before);
    assert!(w.events.lock().unwrap().is_empty());

    let mut unknown = ask(NIGHT_REISSUE);
    unknown.kinds = Some(vec!["genre".into()]);
    assert!(matches!(
        editions.preview(&w.night, &unknown),
        Err(OpError::InvalidInput { .. })
    ));
    let mut gone = ask(NIGHT_REISSUE);
    gone.staged_art = Some("staged-0".into());
    assert!(matches!(
        editions.preview(&w.night, &gone),
        Err(OpError::Gone { .. })
    ));
    assert!(matches!(
        editions.preview("nope", &ask(NIGHT_REISSUE)),
        Err(OpError::NotFound { .. })
    ));
    let _restore = common::hold_restore(&w.app);
    assert!(editions.preview(&w.night, &ask(NIGHT_REISSUE)).is_ok());
}

#[test]
fn a_preview_of_a_missing_album_changes_nothing() {
    let w = world();
    w.app.ops().editions().look_up(&w.night, "").unwrap();
    let c = conn(&w);
    musaic_db::albums::mark_album_missing(&c, &w.night, "2030-01-02T00:00:00Z").unwrap();
    let plan = w
        .app
        .ops()
        .editions()
        .preview(&w.night, &ask(NIGHT_ORIGINAL))
        .unwrap();
    assert!(plan.missing);
    assert!(
        plan.changes
            .iter()
            .all(|c| !c.ticked && c.effects.is_empty())
    );
}

// Spec 014: the preview follows the cleanup mode.
#[test]
fn a_preview_in_manual_ticks_only_what_the_request_names() {
    let w = world();
    let ops = w.app.ops();
    anchor(&w, &w.night, NIGHT_GROUP, None);
    ops.editions().look_up(&w.night, "").unwrap();
    let assisted = ops
        .editions()
        .preview(&w.night, &ask(NIGHT_REISSUE))
        .unwrap();
    assert!(assisted.changes.iter().any(|c| c.ticked));
    when_free(|| ops.settings().set_cleanup_mode("manual"));
    let none = ops
        .editions()
        .preview(&w.night, &ask(NIGHT_REISSUE))
        .unwrap();
    assert!(none.changes.iter().all(|c| !c.ticked));
    let one = none.changes[0].id.clone();
    let some = ops
        .editions()
        .preview(
            &w.night,
            &PreviewRequest {
                ticked: vec![one.clone()],
                ..ask(NIGHT_REISSUE)
            },
        )
        .unwrap();
    let ticked: Vec<&String> = some
        .changes
        .iter()
        .filter(|c| c.ticked)
        .map(|c| &c.id)
        .collect();
    assert_eq!(ticked, [&one]);
    let both = ops.editions().preview(
        &w.night,
        &PreviewRequest {
            ticked: vec![one.clone()],
            unticked: vec![one],
            ..ask(NIGHT_REISSUE)
        },
    );
    assert!(
        matches!(both, Err(OpError::InvalidInput { .. })),
        "{both:?}"
    );
}

// ---------- T076: the other sources (spec 014) ----------

#[test]
fn the_stored_match_is_never_looked_up_by_a_preview() {
    let w = world();
    let request = PreviewRequest {
        stored_match: true,
        ..PreviewRequest::default()
    };
    let asked = w.stub.sent().len();
    let refused = w.app.ops().editions().preview(&w.night, &request);
    assert!(
        matches!(
            refused,
            Err(OpError::Conflict {
                details: Some(Details::LookupNeeded),
                ..
            })
        ),
        "{refused:?}"
    );
    assert_eq!(w.stub.sent().len(), asked, "nobody was asked");

    // After a lookup the corrections are held, and the preview asks no one.
    answer_listing(&w.stub);
    for _ in 0..2 {
        when_free(|| w.app.ops().library().resolution(&w.night, false, ""));
        settle(&w.app);
    }
    let asked = w.stub.sent().len();
    let plan = w.app.ops().editions().preview(&w.night, &request).unwrap();
    assert!(!plan.changes.is_empty(), "{plan:#?}");
    assert!(plan.release_id.is_empty());
    assert_eq!(w.stub.sent().len(), asked);
}

#[test]
fn a_supplied_cover_and_the_file_names_are_previewed_and_nothing_is_written() {
    let w = world();
    let folder = w.lib.join(NIGHT_DIR);
    let listing = || {
        let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| {
                let p = e.unwrap().path();
                (
                    p.file_name().unwrap().to_string_lossy().into_owned(),
                    std::fs::read(&p).unwrap(),
                )
            })
            .collect();
        v.sort();
        v
    };
    let before = listing();
    let ops = w.app.ops();
    let editions = ops.editions();

    let cover = PreviewRequest {
        supplied_cover: true,
        ..PreviewRequest::default()
    };
    assert!(matches!(
        editions.preview(&w.night, &cover),
        Err(OpError::InvalidInput { .. })
    ));
    // From a link, under the rule every remote image obeys.
    assert!(matches!(
        editions.stage_cover(&w.night, CoverSource::Url("http://127.0.0.1/x.jpg".into())),
        Err(OpError::InvalidInput { .. })
    ));
    let staged = editions
        .stage_cover(&w.night, CoverSource::Bytes(ART_BLUE.to_vec()))
        .unwrap();
    let plan = editions
        .preview(
            &w.night,
            &PreviewRequest {
                staged_art: Some(staged.token),
                ..cover
            },
        )
        .unwrap();
    assert_eq!(plan.changes.len(), 1);
    assert_eq!(plan.changes[0].kind, ChangeKind::Cover);

    let names = editions
        .preview(
            &w.night,
            &PreviewRequest {
                file_names: true,
                ..PreviewRequest::default()
            },
        )
        .unwrap();
    let derived = musaic_fsops::plan::derive_plan(&conn(&w), &w.night)
        .unwrap()
        .unwrap();
    let expected: Vec<(String, String)> = derived
        .renames
        .iter()
        .map(|r| (r.filename.clone(), r.expected.clone()))
        .collect();
    let shown: Vec<(String, String)> = names
        .changes
        .iter()
        .map(|c| (c.old.clone().unwrap(), c.new.clone().unwrap()))
        .collect();
    assert_eq!(shown, expected, "the folder rename stays separate");
    assert_eq!(listing(), before);
}

#[test]
fn a_preview_names_a_source() {
    let w = world();
    assert!(matches!(
        w.app
            .ops()
            .editions()
            .preview(&w.night, &PreviewRequest::default()),
        Err(OpError::InvalidInput { .. })
    ));
}

/// The resolver's own release listing, which the editions stub does not hold.
fn answer_listing(stub: &Stub) {
    stub.answer(
        &musaic_net::MusicBrainzClient::<musaic_net::ReplayTransport>::browse_request(NIGHT_GROUP),
        json_response(&serde_json::json!({"releases": night_releases()})),
    );
}
