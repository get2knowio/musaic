//! The `batches` operations (spec 016). Invented albums, a stub for the
//! catalog, no network.

mod common;
#[path = "../../musaic-services/tests/common/batch.rs"]
mod fixture;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fixture::*;
use musaic_app::ops::OpError;
use musaic_app::ops::batches::{
    ApproveBatch, ApprovedBatch, BatchKind, BatchMember, BatchPage, BatchRunDetail, BatchSelect,
    BatchState, LeftOut, MemberOutcome, PageQuery, PrepareBatch,
};
use musaic_app::ops::editions::PreviewRequest;
use musaic_app::{App, AppBuilder};
use musaic_events::{Event, Subscriber, Topic};
use musaic_net::{Request, Response, Transport, TransportError};
use musaic_scan::py_resolve;
use musaic_services::album_save_record::SaveState;
use musaic_services::error::Details;
use musaic_services::production::{Fingerprinting, Network};

/// A fingerprint of its own for every file, so no two are duplicates.
struct Distinct;

impl musaic_services::fingerprint::Fingerprinter for Distinct {
    fn fingerprint(&self, path: &Path) -> Result<(String, u64), String> {
        Ok((format!("AQAA{}", path.display()), 3))
    }
    fn implementation(&self) -> &str {
        musaic_db::FINGERPRINT_IMPL_RUST
    }
}

struct Shared(Arc<Stub>, Arc<Gate>);

/// Holds the request for a URL until released.
#[derive(Default)]
struct Gate {
    url: Mutex<Option<String>>,
    reached: AtomicBool,
    /// Panic on the next request.
    panics: AtomicBool,
}

impl Gate {
    fn hold(&self, part: &str) {
        self.reached.store(false, Ordering::SeqCst);
        *self.url.lock().unwrap() = Some(part.into());
    }

    fn release(&self) {
        *self.url.lock().unwrap() = None;
    }

    fn wait(&self) {
        until("the held request", || self.reached.load(Ordering::SeqCst));
    }
}

impl Transport for Shared {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        let held = || {
            self.1
                .url
                .lock()
                .unwrap()
                .as_deref()
                .is_some_and(|p| request.url().contains(p))
        };
        while held() {
            self.1.reached.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!self.1.panics.swap(false, Ordering::SeqCst), "as asked");
        self.0.send(request)
    }
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !ready() {
        assert!(Instant::now() < deadline, "{what}: never");
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct World {
    app: App,
    stub: Arc<Stub>,
    scratch: common::Scratch,
    lib: PathBuf,
    events: Arc<Mutex<Vec<Event>>>,
    net: Arc<Gate>,
}

fn settle(app: &App) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.gate().snapshot() != (0, false) {
        assert!(Instant::now() < deadline, "work did not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Reruns in the background can take the work gate after it was seen free.
fn when_free<T>(mut op: impl FnMut() -> Result<T, OpError>) -> T {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match op() {
            Ok(v) => return v,
            Err(OpError::Busy { .. }) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => panic!("the operation failed: {e:?}"),
        }
    }
}

fn run_checks(app: &App) {
    for c in app.ops().checks().list().unwrap() {
        when_free(|| app.ops().checks().run(c.check_id(), "all", None));
    }
}

fn world_with(more: impl FnOnce(AppBuilder) -> AppBuilder) -> World {
    let stub = Arc::new(stub());
    let net: Arc<Gate> = Arc::default();
    let transport: Arc<dyn Transport + Send + Sync> = Arc::new(Shared(stub.clone(), net.clone()));
    let (app, scratch) = common::app_quiet_pool(|b| {
        more(
            b.network(Network::Live(transport.clone()))
                .fingerprinting(Fingerprinting::Local(Arc::new(Distinct))),
        )
    });
    let lib = py_resolve(scratch.tmp.path()).join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    build_library(&lib);
    app.ops()
        .library()
        .set_library_dir(lib.to_str().unwrap())
        .unwrap();
    assert!(common::scan(&app, false).count() > ALBUMS.len());
    settle(&app);
    common::wait_for_fingerprints(&app);
    store_matches(&musaic_db::open_connection(app.db_path()).unwrap(), &lib);
    let world = World {
        app,
        stub,
        scratch,
        lib,
        events: Arc::default(),
        net,
    };
    for title in [NIGHT, SUNDAY, TIDES] {
        world
            .app
            .ops()
            .editions()
            .look_up(&world.id(title), "")
            .unwrap();
    }
    settle(&world.app);
    run_checks(&world.app);
    settle(&world.app);
    let log = world.events.clone();
    world.app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |e| {
            log.lock().unwrap().push(e.clone());
            Ok(())
        })
        .priority(500)
        .name("batches_recorder"),
    );
    world
}

fn world() -> World {
    world_with(|b| b)
}

fn scope(kind: &str) -> PrepareBatch {
    PrepareBatch {
        scope: kind.into(),
        ..PrepareBatch::default()
    }
}

fn category(filter: &str) -> PrepareBatch {
    PrepareBatch {
        filter: Some(filter.into()),
        ..scope("category")
    }
}

impl World {
    fn id(&self, title: &str) -> String {
        musaic_core::album_id(&album_dir(&self.lib, title).to_string_lossy())
    }

    fn conn(&self) -> rusqlite::Connection {
        musaic_db::open_connection(self.app.db_path()).unwrap()
    }

    fn prepare(&self, request: &PrepareBatch) -> BatchPage {
        self.app.ops().batches().prepare(request).unwrap()
    }

    fn page(&self, id: &str, query: &PageQuery) -> BatchPage {
        self.app.ops().batches().page(id, query).unwrap()
    }

    fn titles(&self, page: &BatchPage) -> BTreeSet<String> {
        page.members.iter().map(|m| m.title.clone()).collect()
    }

    fn member<'a>(&self, page: &'a BatchPage, title: &str) -> &'a BatchMember {
        page.members.iter().find(|m| m.title == title).unwrap()
    }

    fn change(&self, page: &BatchPage, title: &str, kind: BatchKind) -> String {
        let m = self.member(page, title);
        m.changes
            .iter()
            .find(|c| c.kind == kind)
            .unwrap()
            .id
            .clone()
    }
}

fn set<const N: usize>(titles: [&str; N]) -> BTreeSet<String> {
    titles.iter().map(|t| t.to_string()).collect()
}

fn gone<T: std::fmt::Debug>(r: Result<T, OpError>) {
    match r {
        Err(OpError::Gone {
            code: Some("batch_gone"),
            ..
        }) => {}
        other => panic!("not gone: {other:?}"),
    }
}

fn numbers(p: &BatchPage) -> (usize, usize, usize, usize) {
    let t = &p.totals;
    (t.albums, t.changes, t.music_files, t.cover_files)
}

impl World {
    /// Make the latest scan's record list exactly `titles` as new.
    fn scan_with_new(&self, titles: &[&str]) -> String {
        let id = self.app.ops().scan().summary().unwrap().unwrap().record.id;
        let c = self.conn();
        c.execute("DELETE FROM scan_commit_albums WHERE scan_id = ?1", [&id])
            .unwrap();
        for t in titles {
            c.execute(
                "INSERT INTO scan_commit_albums (scan_id, album_id, kind) VALUES (?1, ?2, 'new')",
                [&id, &self.id(t)],
            )
            .unwrap();
        }
        id
    }
}

fn scoped(request: PrepareBatch, scan: &str) -> PrepareBatch {
    PrepareBatch {
        scan: Some(scan.into()),
        ..request
    }
}

#[test]
fn a_batch_limited_to_a_scan_holds_only_its_new_albums() {
    let w = world();
    let id = w.scan_with_new(&[TIDES, HORIZON, WEST]);

    // Review has no row for Horizon; Sunday and Burn are old.
    let open = w.prepare(&scoped(category("all_open"), &id));
    assert_eq!(w.titles(&open), set([TIDES]));
    assert!(open.scope.label.contains("new albums"), "{:?}", open.scope);

    for kind in ["page", "selection"] {
        let inside = PrepareBatch {
            album_ids: vec![w.id(TIDES), w.id(WEST)],
            ..scope(kind)
        };
        let p = w.prepare(&scoped(inside, &id));
        assert_eq!(w.titles(&p), set([TIDES]), "{kind}");
        let outside = PrepareBatch {
            album_ids: vec![w.id(TIDES), w.id(SUNDAY)],
            ..scope(kind)
        };
        let refused = w.app.ops().batches().prepare(&scoped(outside, &id));
        assert!(
            matches!(refused, Err(OpError::InvalidInput { .. })),
            "{kind}: {refused:?}"
        );
    }

    for bad in [scoped(scope("all"), &id), scoped(category("all_open"), "")] {
        let refused = w.app.ops().batches().prepare(&bad);
        assert!(
            matches!(refused, Err(OpError::InvalidInput { .. })),
            "{bad:?}: {refused:?}"
        );
    }
    let unknown = w
        .app
        .ops()
        .batches()
        .prepare(&scoped(category("all_open"), "no-such-scan"));
    assert!(
        matches!(
            unknown,
            Err(OpError::Gone {
                code: Some("scan_gone"),
                ..
            })
        ),
        "{unknown:?}"
    );

    // Prepared members are unchanged by a later scan.
    let p = w.prepare(&scoped(category("all_open"), &id));
    assert!(common::scan(&w.app, false).count() > 0);
    settle(&w.app);
    assert_eq!(
        w.titles(&w.page(&p.id, &PageQuery::default())),
        set([TIDES])
    );
}

#[test]
fn each_scope_names_its_own_members() {
    let w = world();
    let all = w.prepare(&scope("all"));
    assert_eq!(numbers(&all), (4, 5, 16, 2));
    assert_eq!(w.titles(&all), set([SUNDAY, TIDES, BURN, HORIZON]));
    assert_eq!(all.member_count, 4);
    assert!(!w.member(&all, HORIZON).listed_in_review);
    // Counted over every member, not the page's.
    assert_eq!(all.not_listed, 1);
    let one = w.page(
        &all.id,
        &PageQuery {
            limit: Some(1),
            ..PageQuery::default()
        },
    );
    assert_eq!(one.not_listed, 1);
    assert!(w.member(&all, TIDES).listed_in_review);
    assert!(
        all.members
            .iter()
            .flat_map(|m| &m.changes)
            .all(|c| c.included)
    );
    let tides = w.member(&all, TIDES);
    assert_eq!(tides.changes[0].release_title.as_deref(), Some(TIDES));
    assert_eq!(
        (tides.changes[1].music_files, tides.changes[1].cover_files),
        (8, 1)
    );

    let art = w.prepare(&category("check:no-cover-art"));
    assert_eq!(w.titles(&art), set([SUNDAY, TIDES]));
    assert_eq!(art.scope.kind, "category");
    assert_eq!(art.scope.filter.as_deref(), Some("check:no-cover-art"));

    // Horizon has only an unconfirmed match: Review has no row for it.
    let open = w.prepare(&category("all_open"));
    assert_eq!(w.titles(&open), set([SUNDAY, TIDES, BURN]));
    assert!(w.prepare(&category("proposed")).members.is_empty());
    assert!(w.prepare(&category("failed")).members.is_empty());

    for kind in ["page", "selection"] {
        let request = PrepareBatch {
            album_ids: vec![
                w.id(TIDES),
                w.id(WEST),
                "0000000000000000".into(),
                "g:1".into(),
                "1".into(),
            ],
            ..scope(kind)
        };
        let p = w.prepare(&request);
        assert_eq!(w.titles(&p), set([TIDES]), "{kind}");
        let left: Vec<(String, LeftOut)> = p
            .left_out
            .iter()
            .map(|l| (l.title.clone(), l.reason))
            .collect();
        assert_eq!(left, [(WEST.to_string(), LeftOut::NothingEligible)]);
    }

    let skipping = PrepareBatch {
        skipped: vec![w.id(TIDES)],
        ..scope("all")
    };
    let p = w.prepare(&skipping);
    assert_eq!(w.titles(&p), set([SUNDAY, BURN, HORIZON]));
    assert_eq!(p.left_out[0].reason, LeftOut::SkippedForNow);

    for bad in [
        scope("everything"),
        category("approvals"),
        category("check:nope"),
        scope("category"),
        scope("page"),
    ] {
        let refused = w.app.ops().batches().prepare(&bad);
        assert!(
            matches!(refused, Err(OpError::InvalidInput { .. })),
            "{bad:?}: {refused:?}"
        );
    }
}

fn incomplete(w: &World, expected: &str) {
    match w.app.ops().batches().prepare(&scope("all")) {
        Err(OpError::Conflict {
            details: Some(Details::Incomplete { why }),
            ..
        }) => assert!(why.iter().any(|y| y == expected), "{expected}: {why:?}"),
        other => panic!("{expected}: {other:?}"),
    }
    // The other scopes name what they were shown.
    assert!(!w.prepare(&category("all_open")).members.is_empty());
    for kind in ["page", "selection"] {
        let request = PrepareBatch {
            album_ids: vec![w.id(TIDES)],
            ..scope(kind)
        };
        assert_eq!(w.prepare(&request).members.len(), 1);
    }
}

#[test]
fn all_matching_waits_for_complete_results() {
    use musaic_services::gate::WorkKind;
    let w = world();
    {
        let _check = w.app.gate().begin(WorkKind::CheckRun).unwrap();
        incomplete(&w, "check_running");
    }
    {
        let _scan = w.app.gate().begin(WorkKind::Scan).unwrap();
        incomplete(&w, "scan_running");
    }
    w.conn()
        .execute("DELETE FROM check_runs WHERE check_id = 'track-gaps'", [])
        .unwrap();
    incomplete(&w, "checks_not_run");
}

#[test]
fn all_matching_waits_for_the_sweep() {
    use musaic_services::gate::WorkKind;
    let w = world_with(|b| {
        b.subscribers(true)
            .check_sweep(true)
            .sweep_settle(Duration::from_millis(10))
    });
    // While other work holds the gate, a woken sweep can only wait.
    settle(&w.app);
    let _other = w.app.gate().begin(WorkKind::Other).unwrap();
    w.app.bus().publish(&Event::SettingsChanged {
        keys: vec!["filename_template".into()],
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    while w.app.ops().batches().prepare(&scope("all")).is_ok() {
        assert!(Instant::now() < deadline, "the sweep never waited");
        std::thread::sleep(Duration::from_millis(20));
    }
    incomplete(&w, "sweep_working");
}

#[test]
fn membership_is_fixed_on_a_large_catalog() {
    let w = world();
    let catalog = add_catalog_albums(&w.conn(), &w.lib, 10_000);
    let first = w.prepare(&category("all_open"));
    let horizon = PrepareBatch {
        album_ids: [TIDES, BURN, HORIZON].map(|t| w.id(t)).to_vec(),
        ..scope("selection")
    };
    let batch = w.prepare(&horizon);
    let before = w.page(&batch.id, &PageQuery::default());
    assert!(!before.new_items_in_review, "reading Review is not news");
    // One more album becomes eligible: it is not a member.
    w.conn()
        .execute(
            "UPDATE albums SET mb_release_group_mbid = 'g', mb_release_mbid = 'r', \
             mb_match_score = 99 WHERE id = ?1",
            [&catalog[0]],
        )
        .unwrap();
    let after = w.page(&batch.id, &PageQuery::default());
    assert_eq!(after.members, before.members);
    assert_eq!(after.totals, before.totals);
    assert!(!after.new_items_in_review);
    assert_eq!(w.page(&first.id, &PageQuery::default()).member_count, 3);
    // A row Review did not have.
    w.conn()
        .execute(
            "INSERT INTO check_findings (check_id, album_id, severity, summary, detail_json, \
             first_seen_at, last_seen_at) VALUES ('track-gaps', ?1, 'warn', 'x', '{}', \
             '2030-01-01T00:00:00Z', '2030-01-01T00:00:00Z')",
            [&catalog[1]],
        )
        .unwrap();
    assert!(w.page(&batch.id, &PageQuery::default()).new_items_in_review);
}

#[test]
fn exclusions_are_kept_across_sorts_and_pages() {
    let w = world();
    let batch = w.prepare(&scope("all"));
    let out = w.change(&batch, SUNDAY, BatchKind::Cover);
    let ops = w.app.ops();
    let totals = ops
        .batches()
        .select(
            &batch.id,
            &BatchSelect {
                exclude: vec![out.clone()],
                include: Vec::new(),
            },
        )
        .unwrap();
    assert_eq!((totals.albums, totals.changes), (3, 4));
    for sort in ["artist", "album", "kind"] {
        let mut seen = Vec::new();
        for offset in 0..4 {
            let p = w.page(
                &batch.id,
                &PageQuery {
                    offset,
                    limit: Some(1),
                    sort: Some(sort.into()),
                },
            );
            assert_eq!(p.totals, totals, "{sort}");
            let m = &p.members[0];
            assert_eq!(
                m.changes.iter().all(|c| c.included),
                m.title != SUNDAY,
                "{sort}"
            );
            seen.push(m.title.clone());
        }
        let distinct: BTreeSet<String> = seen.iter().cloned().collect();
        assert_eq!(distinct.len(), 4, "{sort}: {seen:?}");
        let expected: &[&str] = match sort {
            "artist" => &[SUNDAY, BURN, TIDES, HORIZON],
            "album" => &[BURN, HORIZON, SUNDAY, TIDES],
            _ => &[BURN, HORIZON, TIDES, SUNDAY],
        };
        assert_eq!(seen, expected, "{sort}");
    }
    // An id outside the batch changes nothing.
    let refused = ops.batches().select(
        &batch.id,
        &BatchSelect {
            exclude: vec![
                w.change(&batch, BURN, BatchKind::Match),
                format!("{}:match", w.id(WEST)),
            ],
            include: vec![out.clone()],
        },
    );
    assert!(matches!(refused, Err(OpError::InvalidInput { .. })));
    assert_eq!(w.page(&batch.id, &PageQuery::default()).totals, totals);
    let back = ops
        .batches()
        .select(
            &batch.id,
            &BatchSelect {
                exclude: Vec::new(),
                include: vec![out],
            },
        )
        .unwrap();
    assert_eq!(back, batch.totals);
    for query in [
        PageQuery {
            limit: Some(201),
            ..PageQuery::default()
        },
        PageQuery {
            limit: Some(0),
            ..PageQuery::default()
        },
        PageQuery {
            sort: Some("size".into()),
            ..PageQuery::default()
        },
    ] {
        let refused = ops.batches().page(&batch.id, &query);
        assert!(matches!(refused, Err(OpError::InvalidInput { .. })));
    }
}

/// Every library file's bytes and time, and every table's rows.
fn state(w: &World) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (title, _) in ALBUMS {
        for e in std::fs::read_dir(album_dir(&w.lib, title)).unwrap() {
            let e = e.unwrap();
            let m = e.metadata().unwrap();
            out.insert(
                format!("{title}/{}", e.file_name().to_string_lossy()),
                format!(
                    "{:?} {}",
                    m.modified().unwrap(),
                    musaic_services::approval::content_fingerprint(&e.path()).unwrap()
                ),
            );
        }
    }
    let conn = w.conn();
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for table in tables {
        let mut stmt = conn.prepare(&format!("SELECT * FROM \"{table}\"")).unwrap();
        let columns = stmt.column_count();
        let rows: Vec<String> = stmt
            .query_map([], |r| {
                (0..columns)
                    .map(|i| r.get::<_, rusqlite::types::Value>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map(|v| format!("{v:?}"))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        out.insert(format!("table {table}"), rows.join("\n"));
    }
    for dir in ["album-saves", "album-save-batches"] {
        let records = std::fs::read_dir(w.scratch.config.join(dir))
            .map(|d| d.count())
            .unwrap_or(0);
        out.insert(format!("records {dir}"), records.to_string());
    }
    out
}

#[test]
fn preparing_writes_asks_and_publishes_nothing() {
    let w = world();
    let before = state(&w);
    let sent = w.stub.sent().len();
    w.events.lock().unwrap().clear();
    let mut page = None;
    for request in [
        scope("all"),
        category("all_open"),
        PrepareBatch {
            album_ids: vec![w.id(TIDES)],
            ..scope("page")
        },
        PrepareBatch {
            album_ids: vec![w.id(TIDES)],
            ..scope("selection")
        },
    ] {
        page = Some(w.prepare(&request));
    }
    let batch = page.unwrap();
    let ops = w.app.ops();
    w.page(&batch.id, &PageQuery::default());
    let id = w.change(&batch, TIDES, BatchKind::Match);
    ops.batches()
        .select(
            &batch.id,
            &BatchSelect {
                exclude: vec![id],
                include: Vec::new(),
            },
        )
        .unwrap();
    ops.batches().cover(&batch.id, &w.id(TIDES)).unwrap();
    ops.batches().discard(&batch.id).unwrap();
    assert_eq!(state(&w), before);
    assert_eq!(w.stub.sent().len(), sent);
    assert!(w.events.lock().unwrap().is_empty());
}

#[test]
fn a_batch_ends_with_what_it_was_prepared_from() {
    let w = world();
    let ops = w.app.ops();
    let one = w.prepare(&scope("all"));
    ops.batches().discard(&one.id).unwrap();
    ops.batches().discard(&one.id).unwrap();
    gone(ops.batches().page(&one.id, &PageQuery::default()));
    gone(ops.batches().select(&one.id, &BatchSelect::default()));
    gone(ops.batches().cover(&one.id, &w.id(TIDES)));

    // A fifth batch drops the first.
    let kept: Vec<BatchPage> = (0..5).map(|_| w.prepare(&scope("all"))).collect();
    gone(ops.batches().page(&kept[0].id, &PageQuery::default()));
    for b in &kept[1..] {
        w.page(&b.id, &PageQuery::default());
    }

    // What the batch holds does not go with the held editions.
    let held = kept[4].clone();
    let image = ops.batches().cover(&held.id, &w.id(TIDES)).unwrap();
    assert_eq!(&*image.bytes, ART_ORANGE);
    assert!(matches!(
        ops.batches().cover(&held.id, &w.id(BURN)),
        Err(OpError::NotFound { .. })
    ));
    let others = add_catalog_albums(&w.conn(), &w.lib, 64);
    for (i, id) in others.iter().enumerate() {
        w.stub.answer(
            &musaic_net::MusicBrainzClient::<musaic_net::ReplayTransport>::search_request(
                "Catalog",
                &format!("Catalog {i:05}"),
            ),
            json_response(&serde_json::json!({"release-groups": []})),
        );
        ops.editions().look_up(id, "").unwrap();
    }
    let evicted = ops.editions().preview(
        &w.id(TIDES),
        &PreviewRequest {
            release_id: release_id(TIDES),
            ..PreviewRequest::default()
        },
    );
    assert!(matches!(evicted, Err(OpError::Gone { .. })), "{evicted:?}");
    assert_eq!(w.page(&held.id, &PageQuery::default()).totals, held.totals);
    ops.batches().cover(&held.id, &w.id(TIDES)).unwrap();

    // Manual.
    when_free(|| ops.settings().set_cleanup_mode("manual"));
    gone(ops.batches().page(&held.id, &PageQuery::default()));
    when_free(|| ops.settings().set_cleanup_mode("assisted"));

    // A restore.
    let batch = w.prepare(&category("all_open"));
    let backup = when_free(|| ops.database().backup());
    when_free(|| ops.database().restore_from(&backup.file.path));
    gone(ops.batches().page(&batch.id, &PageQuery::default()));

    // Another library folder.
    let batch = w.prepare(&category("all_open"));
    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir(&other).unwrap();
    when_free(|| ops.library().set_library_dir(other.to_str().unwrap()));
    gone(ops.batches().page(&batch.id, &PageQuery::default()));
}

#[test]
fn manual_mode_refuses_every_scope() {
    let w = world();
    when_free(|| w.app.ops().settings().set_cleanup_mode("manual"));
    for request in [
        scope("all"),
        category("all_open"),
        PrepareBatch {
            album_ids: vec![w.id(TIDES)],
            ..scope("page")
        },
        PrepareBatch {
            album_ids: vec![w.id(TIDES)],
            ..scope("selection")
        },
    ] {
        match w.app.ops().batches().prepare(&request) {
            Err(OpError::Refused { code, .. }) => assert_eq!(code, "manual_mode"),
            other => panic!("{other:?}"),
        }
    }
}

// ---------- Approval and the run (slice 3) ----------

impl World {
    fn approve(&self, id: &str, key: &str, digest: &str) -> Result<ApprovedBatch, OpError> {
        self.app.ops().batches().approve(
            id,
            &ApproveBatch {
                request_key: key.into(),
                totals_digest: digest.into(),
            },
        )
    }

    /// Prepare all matching, waiting out what runs in the background.
    fn all(&self) -> BatchPage {
        settle(&self.app);
        when_free(|| self.app.ops().batches().prepare(&scope("all")))
    }

    fn start(&self, page: &BatchPage) -> String {
        when_free(|| self.approve(&page.id, "batch-key-0001", &page.totals.digest)).batch_id
    }

    fn run_of(&self, id: &str) -> BatchRunDetail {
        self.app.ops().batches().get(id).unwrap()
    }

    fn ended(&self, id: &str) -> BatchRunDetail {
        until("the run", || {
            self.run_of(id).run.state != BatchState::Running
        });
        settle(&self.app);
        self.run_of(id)
    }

    fn outcomes(&self, run: &BatchRunDetail) -> BTreeMap<String, (MemberOutcome, Option<String>)> {
        run.members
            .iter()
            .filter_map(|m| {
                let outcome = m.outcome?;
                Some((m.member.title.clone(), (outcome, m.reason.clone())))
            })
            .collect()
    }

    fn chosen(&self, title: &str) -> bool {
        musaic_db::mb_anchor::get_album_mb_anchor(&self.conn(), &self.id(title))
            .unwrap()
            .is_some_and(|a| a.chosen)
    }

    /// Every file of the eight albums, with its modification time.
    fn files(&self) -> BTreeMap<String, (Vec<u8>, std::time::SystemTime)> {
        let mut out = BTreeMap::new();
        for (title, _) in ALBUMS {
            for e in std::fs::read_dir(album_dir(&self.lib, title))
                .into_iter()
                .flatten()
            {
                let e = e.unwrap();
                out.insert(
                    format!("{title}/{}", e.file_name().to_string_lossy()),
                    (
                        std::fs::read(e.path()).unwrap(),
                        e.metadata().unwrap().modified().unwrap(),
                    ),
                );
            }
        }
        out
    }

    fn record_files(&self) -> usize {
        std::fs::read_dir(self.scratch.config.join("album-save-batches")).map_or(0, |d| d.count())
    }

    fn marks(&self) -> String {
        let conn = self.conn();
        let mut stmt = conn
            .prepare("SELECT id, mb_anchor_chosen, cover_file FROM albums ORDER BY id")
            .unwrap();
        stmt.query_map([], |r| {
            Ok(format!(
                "{} {:?} {:?};",
                r.get::<_, String>(0)?,
                r.get::<_, rusqlite::types::Value>(1)?,
                r.get::<_, rusqlite::types::Value>(2)?
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    fn leave_out(&self, page: &BatchPage, titles: &[&str]) -> BatchPage {
        let exclude = titles
            .iter()
            .flat_map(|t| self.member(page, t).changes.iter().map(|c| c.id.clone()))
            .collect();
        self.app
            .ops()
            .batches()
            .select(
                &page.id,
                &BatchSelect {
                    exclude,
                    include: Vec::new(),
                },
            )
            .unwrap();
        self.page(&page.id, &PageQuery::default())
    }
}

fn saved() -> (MemberOutcome, Option<String>) {
    (MemberOutcome::Saved, None)
}

fn not_reached() -> (MemberOutcome, Option<String>) {
    (MemberOutcome::NotReached, None)
}

fn conflict(r: Result<ApprovedBatch, OpError>) -> Details {
    match r {
        Err(OpError::Conflict {
            details: Some(details),
            ..
        }) => details,
        other => panic!("not a conflict: {other:?}"),
    }
}

/// A scan that stays running until released: it blocks as it marks the
/// folder taken away from it.
fn held_scan(w: &World) -> Arc<AtomicBool> {
    let release = Arc::new(AtomicBool::new(false));
    let reached = Arc::new(AtomicBool::new(false));
    let (go, at) = (release.clone(), reached.clone());
    w.app.bus().register(
        Topic::Event,
        Subscriber::from_fn(move |e| {
            if e.kind().name() == "AlbumMarkedMissing" {
                at.store(true, Ordering::SeqCst);
                while !go.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            Ok(())
        })
        .priority(600)
        .name("scan_hold"),
    );
    std::fs::rename(
        album_dir(&w.lib, MORNING),
        w.lib.parent().unwrap().join("away"),
    )
    .unwrap();
    when_free(|| w.app.ops().scan().start(false));
    until("the held scan", || reached.load(Ordering::SeqCst));
    release
}

#[test]
fn an_approval_is_refused_with_nothing_written() {
    let w = world();
    let page = w.all();
    let digest = page.totals.digest.clone();
    let (files, marks) = (w.files(), w.marks());
    let nothing = |what: &str| {
        assert_eq!(w.files(), files, "{what}");
        assert_eq!(w.marks(), marks, "{what}");
        assert_eq!(w.record_files(), 0, "{what}");
        assert!(w.app.ops().batches().list().unwrap().is_empty(), "{what}");
    };
    let key = "batch-key-0001";

    assert!(matches!(
        w.approve(&page.id, "short", &digest),
        Err(OpError::InvalidInput { .. })
    ));
    gone(w.approve("nothing", key, &digest));
    assert!(matches!(
        conflict(w.approve(&page.id, key, "stale")),
        Details::TotalsChanged
    ));

    // Another exclusion with the same four numbers.
    let ids = [BURN, HORIZON].map(|t| w.change(&page, t, BatchKind::Match));
    let select = |exclude: &[String], include: &[String]| {
        w.app
            .ops()
            .batches()
            .select(
                &page.id,
                &BatchSelect {
                    exclude: exclude.to_vec(),
                    include: include.to_vec(),
                },
            )
            .unwrap()
    };
    let first = select(&ids[..1], &[]);
    let second = select(&ids[1..], &ids[..1]);
    assert_eq!(
        (
            first.albums,
            first.changes,
            first.music_files,
            first.cover_files
        ),
        (
            second.albums,
            second.changes,
            second.music_files,
            second.cover_files
        )
    );
    assert!(matches!(
        conflict(w.approve(&page.id, key, &first.digest)),
        Details::TotalsChanged
    ));
    select(&[], &ids[1..]);
    nothing("stale digests");

    let empty = w.leave_out(&page, &[SUNDAY, TIDES, BURN, HORIZON]);
    assert!(matches!(
        w.approve(&page.id, key, &empty.totals.digest),
        Err(OpError::InvalidInput { .. })
    ));
    let all: Vec<String> = empty
        .members
        .iter()
        .flat_map(|m| m.changes.iter().map(|c| c.id.clone()))
        .collect();
    select(&[], &all);
    nothing("nothing included");

    {
        let _restore = common::hold_restore(&w.app);
        assert!(matches!(
            w.approve(&page.id, key, &digest),
            Err(OpError::Busy { .. })
        ));
    }
    let inner = album_dir(&w.lib, TIDES).join("inner");
    std::fs::create_dir(&inner).unwrap();
    w.conn()
        .execute(
            "INSERT INTO albums (id, library_path, path, dir_name, track_count) \
             VALUES ('inner', ?1, ?2, 'inner', 0)",
            rusqlite::params![w.lib.to_string_lossy(), inner.to_string_lossy()],
        )
        .unwrap();
    assert!(matches!(
        conflict(w.approve(&page.id, key, &digest)),
        Details::SharedFolder
    ));
    w.conn()
        .execute("DELETE FROM albums WHERE id = 'inner'", [])
        .unwrap();
    std::fs::remove_dir(&inner).unwrap();
    nothing("a restore and a shared folder");

    // While another run goes on.
    let other = w.all();
    w.net.hold(&release_id(SUNDAY));
    let running = w.start(&other);
    w.net.wait();
    assert!(matches!(
        conflict(w.approve(&page.id, "batch-key-0002", &digest)),
        Details::BatchBusy
    ));
    w.app.ops().batches().stop(&running).unwrap();
    w.net.release();
    w.ended(&running);
    assert_eq!(w.app.ops().batches().list().unwrap().len(), 1);

    // Another library: the epoch no longer names what was prepared.
    let page = w.all();
    musaic_db::delegated_work::sync_root(&w.conn(), Some("/elsewhere"), 1).unwrap();
    assert!(matches!(
        conflict(w.approve(&page.id, "batch-key-0003", &page.totals.digest)),
        Details::LibraryChanged
    ));

    let manual = w.all();
    w.app.ops().settings().set_cleanup_mode("manual").unwrap();
    assert!(matches!(
        w.approve(&manual.id, "batch-key-0004", &manual.totals.digest),
        Err(OpError::Refused { .. })
    ));
    assert_eq!(w.app.ops().batches().list().unwrap().len(), 1);
}

#[test]
fn an_approval_during_a_scan_is_refused() {
    let w = world();
    let page = w.all();
    let release = held_scan(&w);
    assert!(matches!(
        conflict(w.approve(&page.id, "batch-key-0001", &page.totals.digest)),
        Details::ScanRunning
    ));
    assert_eq!(w.record_files(), 0);
    release.store(true, Ordering::SeqCst);
    settle(&w.app);
}

#[test]
fn the_same_approval_is_the_same_run() {
    let w = world();
    let page = w.all();
    let (key, digest) = ("batch-key-0001", page.totals.digest.clone());
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| w.approve(&page.id, key, &digest));
        let b = s.spawn(|| w.approve(&page.id, key, &digest));
        (a.join().unwrap(), b.join().unwrap())
    });
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a.batch_id, b.batch_id);
    assert_ne!(a.repeated, b.repeated);
    let id = a.batch_id;
    let again = |what: &str| {
        let r = w.approve(&page.id, key, &digest).unwrap();
        assert_eq!(
            (r.batch_id.as_str(), r.repeated),
            (id.as_str(), true),
            "{what}"
        );
    };
    again("at once");
    assert_eq!(w.ended(&id).run.state, BatchState::Finished);
    let files = w.files();
    again("after the end");
    assert!(matches!(
        conflict(w.approve(&page.id, key, "other")),
        Details::KeyReused
    ));
    w.app.ops().settings().set_cleanup_mode("manual").unwrap();
    again("in Manual");
    assert_eq!(w.files(), files);

    let w = restarted(w, |b| b);
    let r = w.approve(&page.id, key, &digest).unwrap();
    assert_eq!((r.batch_id, r.repeated), (id, true));
    assert_eq!(w.files(), files);
    assert_eq!(w.app.ops().batches().list().unwrap().len(), 1);
}

/// The app started again on the same config folder.
fn restarted(w: World, more: impl FnOnce(AppBuilder) -> AppBuilder) -> World {
    w.app.shutdown();
    let World {
        app,
        stub,
        scratch,
        lib,
        events,
        net,
    } = w;
    drop(app);
    let transport: Arc<dyn Transport + Send + Sync> = Arc::new(Shared(stub.clone(), net.clone()));
    let app = more(
        App::builder(&scratch.config)
            .secrets(Arc::new(musaic_secrets::MemoryStore::new()))
            .network(Network::Live(transport))
            .subscribers(false)
            .auto_snapshot(false)
            .check_sweep(false)
            .fingerprinting(Fingerprinting::Local(Arc::new(Distinct)))
            .pool_sleeper(Arc::new(common::NoSleep)),
    )
    .build()
    .unwrap();
    settle(&app);
    World {
        app,
        stub,
        scratch,
        lib,
        events,
        net,
    }
}

#[test]
fn an_album_eligible_after_preparation_is_not_touched() {
    let w = world();
    let catalog = add_catalog_albums(&w.conn(), &w.lib, 10_000);
    let page = w.prepare(&category("all_open"));
    let listed = |w: &World| {
        let review = w.app.ops().review().snapshot().unwrap();
        review
            .albums
            .iter()
            .any(|a| a.album_id == w.id(WEST) || a.album_id == catalog[0])
    };
    let was_listed = listed(&w);
    for id in [w.id(WEST), catalog[0].clone()] {
        w.conn()
            .execute(
                "UPDATE albums SET mb_release_group_mbid = 'g', mb_release_mbid = 'r', \
                 mb_match_score = 99 WHERE id = ?1",
                [id],
            )
            .unwrap();
    }
    let row = |w: &World, id: &str| -> String {
        w.conn()
            .query_row(
                "SELECT COALESCE(mb_anchor_chosen, 0) || ' ' || COALESCE(cover_file, '') \
                 FROM albums WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
    };
    let before = (row(&w, &w.id(WEST)), row(&w, &catalog[0]));
    let files = w.files();
    let id = w.start(&page);
    let run = w.ended(&id);
    assert_eq!(run.run.state, BatchState::Finished);
    assert_eq!((row(&w, &w.id(WEST)), row(&w, &catalog[0])), before);
    let records = w.scratch.config.join("album-save-batches");
    for entry in std::fs::read_dir(records).unwrap() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        let folder = w.lib.file_name().unwrap().to_string_lossy();
        assert!(!text.contains(&format!("/{folder}")), "no path is stored");
        assert!(
            !text.contains(&*w.lib.to_string_lossy()),
            "no path is stored"
        );
    }
    for (name, file) in w.files() {
        if name.starts_with(WEST) {
            assert_eq!(file, files[&name]);
        }
    }
    assert!(run.members.iter().all(|m| m.member.title != WEST));
    assert_eq!(listed(&w), was_listed);
}

#[test]
fn review_holds_what_the_batch_did_not_resolve() {
    let w = world_with(|b| b.subscribers(true));
    let rows = |w: &World| -> BTreeSet<String> {
        let review = w.app.ops().review().snapshot().unwrap();
        ALBUMS
            .iter()
            .map(|(t, _)| *t)
            .filter(|t| review.albums.iter().any(|a| a.album_id == w.id(t)))
            .map(str::to_string)
            .collect()
    };
    let page = w.all();
    assert_eq!(rows(&w), set([NIGHT, SUNDAY, TIDES, BURN]));
    let id = w.start(&page);
    assert_eq!(w.ended(&id).run.state, BatchState::Finished);
    until("Review", || rows(&w) == set([NIGHT, SUNDAY, BURN]));
}

#[test]
fn the_app_around_a_run() {
    let w = world();
    let page = w.all();
    w.net.hold(&release_id(SUNDAY));
    let id = w.start(&page);
    w.net.wait();
    assert!(matches!(
        w.app.ops().database().restore_allowed(),
        Err(OpError::Busy { .. })
    ));
    assert!(matches!(
        w.app
            .ops()
            .library()
            .set_library_dir(w.lib.parent().unwrap().to_str().unwrap()),
        Err(OpError::Busy { .. })
    ));
    assert_eq!(w.run_of(&id).run.state, BatchState::Running);
    assert!(matches!(
        w.app.ops().batches().dismiss(&id),
        Err(OpError::Conflict { .. })
    ));

    // A scan that starts now makes the run wait, not skip.
    let release = held_scan(&w);
    w.app.ops().settings().set_cleanup_mode("manual").unwrap();
    w.net.release();
    std::thread::sleep(Duration::from_millis(300));
    let now = w.run_of(&id);
    assert_eq!(now.run.state, BatchState::Running);
    assert_eq!(w.outcomes(&now).len(), 1, "waiting between members");
    release.store(true, Ordering::SeqCst);
    let run = w.ended(&id);
    assert_eq!(run.run.state, BatchState::Finished, "{:?}", run.members);
    assert_eq!(run.run.counts, BTreeMap::from([(MemberOutcome::Saved, 4)]));
}

#[test]
fn shutting_down_stops_the_run_after_the_album_in_hand() {
    let w = world();
    let page = w.all();
    w.net.hold(&release_id(SUNDAY));
    let id = w.start(&page);
    w.net.wait();
    let net = w.net.clone();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        net.release();
    });
    w.app.shutdown();
    release.join().unwrap();
    let run = w.run_of(&id);
    assert_eq!(run.run.state, BatchState::Stopped);
    let outcomes = w.outcomes(&run);
    assert_eq!(outcomes[SUNDAY], saved());
    assert_eq!(outcomes[BURN], not_reached());
    assert!(!w.chosen(BURN) && !w.chosen(HORIZON));
}

#[test]
fn a_run_cut_short_is_accounted_for_and_not_carried_on() {
    use musaic_services::album_save::StopAt;
    for at in [
        StopAt::BeforeFirstWrite,
        StopAt::AfterFirstFile,
        StopAt::BeforeMatch,
    ] {
        let w = world_with(|b| b.save_stop_at(at));
        let page = w.all();
        let page = w.leave_out(&page, &[BURN]);
        // The first member is skipped, so the second is the first saved.
        let gate = w.app.gate().clone();
        let sunday = w.id(SUNDAY);
        let slot = gate.album_slot(&[&sunday]).unwrap();
        let id = w.start(&page);
        until("the cut", || {
            w.app.gate().snapshot() == (0, false)
                && w.app
                    .ops()
                    .album_saves()
                    .list(None, Some(&id))
                    .unwrap()
                    .saves
                    .len()
                    == 1
        });
        drop(slot);
        let files = w.files();
        let w = restarted(w, |b| b);
        until("the reconcile", || {
            w.app
                .ops()
                .album_saves()
                .list(None, Some(&id))
                .unwrap()
                .saves
                .iter()
                .all(|s| s.record.state != SaveState::Running)
        });
        settle(&w.app);
        let run = w.run_of(&id);
        assert_eq!(run.run.state, BatchState::Interrupted, "{at:?}");
        let outcomes = w.outcomes(&run);
        assert_eq!(
            outcomes[SUNDAY],
            (MemberOutcome::Skipped, Some("busy".into()))
        );
        assert_eq!(outcomes[HORIZON], not_reached(), "{at:?}");
        assert!(!w.chosen(HORIZON));
        assert!(
            !matches!(
                outcomes[TIDES].0,
                MemberOutcome::Saved | MemberOutcome::NotReached
            ),
            "{at:?}: {:?}",
            outcomes[TIDES]
        );
        assert_eq!(w.files(), files, "reading writes nothing");
        let w = restarted(w, |b| b);
        assert_eq!(w.files(), files, "{at:?}: nothing carried out again");
        assert_eq!(w.run_of(&id).run.state, BatchState::Interrupted);
    }
}

#[test]
fn a_save_that_ended_before_its_outcome_was_recorded_is_read_back() {
    let w = world();
    let page = w.all();
    let id = w.start(&page);
    w.ended(&id);
    w.app.shutdown();
    let dir = w.scratch.config.join("album-save-batches");
    // As if the process had died after the second save and before its line.
    let lines = std::fs::read_to_string(dir.join(format!("{id}.outcomes.jsonl"))).unwrap();
    let first: String = lines.lines().take(1).map(|l| format!("{l}\n")).collect();
    std::fs::write(dir.join(format!("{id}.outcomes.jsonl")), first).unwrap();
    let header = dir.join(format!("{id}.json"));
    let text = std::fs::read_to_string(&header)
        .unwrap()
        .replace("\"finished\"", "\"running\"");
    std::fs::write(&header, text).unwrap();
    let w = restarted(w, |b| b);
    let run = w.run_of(&id);
    assert_eq!(run.run.state, BatchState::Interrupted);
    assert_eq!(run.run.counts, BTreeMap::from([(MemberOutcome::Saved, 4)]));
}

#[test]
fn results_are_listed_read_and_dismissed() {
    let w = world();
    let page = w.all();
    let first = w.start(&page);
    w.ended(&first);

    let page = w.prepare(&PrepareBatch {
        album_ids: vec![w.id(NIGHT), w.id(SUNDAY), w.id(TIDES)],
        ..scope("selection")
    });
    assert!(
        page.members.is_empty(),
        "nothing left to do: {:?}",
        w.titles(&page)
    );
    // A batch with a problem, from a fresh world.
    let w = world();
    let page = w.all();
    let gate = w.app.gate().clone();
    let burn = w.id(BURN);
    let slot = gate.album_slot(&[&burn]).unwrap();
    let id = w.start(&page);
    let run = w.ended(&id);
    drop(slot);
    assert_eq!(run.run.state, BatchState::FinishedWithProblems);
    assert!(!run.run.resolved);
    assert_eq!(
        run.run.counts,
        BTreeMap::from([(MemberOutcome::Saved, 3), (MemberOutcome::Skipped, 1)])
    );
    assert!(
        run.members
            .iter()
            .all(|m| { (m.outcome == Some(MemberOutcome::Saved)) == m.save_id.is_some() })
    );

    let ops = w.app.ops();
    let saves = ops.album_saves();
    assert!(saves.list(None, None).unwrap().saves.is_empty());
    assert_eq!(saves.list(None, Some(&id)).unwrap().saves.len(), 3);
    let tides = w.id(TIDES);
    assert_eq!(saves.list(Some(&tides), None).unwrap().saves.len(), 1);

    let page = w.all();
    let later = when_free(|| w.approve(&page.id, "batch-key-0002", &page.totals.digest));
    w.ended(&later.batch_id);
    let ids: Vec<String> = w
        .app
        .ops()
        .batches()
        .list()
        .unwrap()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&id) && ids.contains(&later.batch_id));

    let dismissed = w.app.ops().batches().dismiss(&id).unwrap();
    assert!(dismissed.run.dismissed && dismissed.run.resolved);
    let saves = w.app.ops().album_saves().list(None, Some(&id)).unwrap();
    assert!(saves.saves.iter().all(|s| s.record.dismissed_at.is_some()));
    for unknown in [
        w.app.ops().batches().dismiss("nothing").map(|_| ()),
        w.app.ops().batches().stop("nothing"),
        w.app.ops().batches().get("nothing").map(|_| ()),
    ] {
        assert!(matches!(unknown, Err(OpError::NotFound { .. })));
    }
    // Stop on a run that has ended changes nothing.
    w.app.ops().batches().stop(&id).unwrap();
    assert_eq!(w.run_of(&id).run.state, BatchState::FinishedWithProblems);
    assert!(
        w.events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind().name() == "AlbumBatchChanged")
    );
}

#[test]
fn a_run_with_an_unfinished_save_cannot_be_dismissed() {
    use musaic_services::album_save::StopAt;
    let w = world_with(|b| b.save_stop_at(StopAt::BeforeMatch));
    let page = w.all();
    let page = w.leave_out(&page, &[SUNDAY, TIDES, HORIZON]);
    let id = w.start(&page);
    until("the cut", || {
        w.app.gate().snapshot() == (0, false)
            && w.app
                .ops()
                .album_saves()
                .list(None, Some(&id))
                .unwrap()
                .saves
                .len()
                == 1
    });
    w.app.shutdown();
    // Its folder gone, the save cannot be accounted for.
    std::fs::rename(
        album_dir(&w.lib, BURN),
        w.lib.parent().unwrap().join("away"),
    )
    .unwrap();
    let w = restarted(w, |b| b);
    assert!(matches!(
        w.app.ops().batches().dismiss(&id),
        Err(OpError::Conflict { .. })
    ));
}

#[test]
fn a_run_that_panics_ends_and_leaves_its_album_to_be_accounted_for() {
    let w = world();
    let page = w.all();
    w.net.panics.store(true, Ordering::SeqCst);
    let id = w.start(&page);
    let run = w.ended(&id);
    assert_eq!(run.run.state, BatchState::Interrupted);
    let sunday = w.id(SUNDAY);
    let save = w.app.ops().album_saves().current(&sunday).unwrap().unwrap();
    assert_eq!(save.record.state, SaveState::Unfinished);
    let save = when_free(|| w.app.ops().album_saves().reconcile(&save.record.save_id));
    assert!(!save.record.state.open());
    w.app.ops().batches().dismiss(&id).unwrap();
    // Another batch can be approved.
    let page = w.all();
    let next = when_free(|| w.approve(&page.id, "batch-key-0002", &page.totals.digest));
    assert_ne!(w.ended(&next.batch_id).run.state, BatchState::Interrupted);
}

#[test]
fn a_batch_of_another_library_says_so() {
    let w = world();
    let page = w.all();
    let id = w.start(&page);
    let run = w.ended(&id);
    assert!(!run.run.other_library);

    let other = w.scratch.tmp.path().join("other");
    std::fs::create_dir(&other).unwrap();
    when_free(|| {
        w.app
            .ops()
            .library()
            .set_library_dir(other.to_str().unwrap())
    });
    assert!(w.run_of(&id).run.other_library);
    assert!(w.app.ops().batches().list().unwrap()[0].other_library);

    when_free(|| {
        w.app
            .ops()
            .library()
            .set_library_dir(w.lib.to_str().unwrap())
    });
    assert!(!w.run_of(&id).run.other_library, "back in its own library");
}

#[test]
fn stop_is_obeyed_while_a_run_waits_for_a_scan() {
    let w = world();
    let page = w.all();
    w.net.hold(&release_id(SUNDAY));
    let id = w.start(&page);
    w.net.wait();
    let release = held_scan(&w);
    w.net.release();
    until("the album in hand", || {
        w.outcomes(&w.run_of(&id)).len() == 1
    });
    w.app.ops().batches().stop(&id).unwrap();
    // It ends while the scan is still going.
    until("the stop", || {
        w.run_of(&id).run.state != BatchState::Running
    });
    release.store(true, Ordering::SeqCst);
    let run = w.ended(&id);
    assert_eq!(run.run.state, BatchState::Stopped);
    assert_eq!(
        run.run.counts,
        BTreeMap::from([(MemberOutcome::Saved, 1), (MemberOutcome::NotReached, 3)])
    );
}

#[test]
fn a_reviewed_batch_is_the_same_in_every_state() {
    let mut first = None;
    for state in ["off", "active", "paused"] {
        let w = world();
        if state != "off" {
            let ops = w.app.ops();
            let rule = ops.cover_rule();
            let digest = rule.preview().unwrap().digest;
            when_free(|| rule.activate(&digest));
            if state == "paused" {
                rule.pause().unwrap();
            }
        }
        let page = w.all();
        let approved = w
            .approve(&page.id, "batch-key-0001", &page.totals.digest)
            .unwrap();
        assert_eq!(w.ended(&approved.batch_id).run.state, BatchState::Finished);
        let written: BTreeMap<String, Vec<u8>> = w
            .files()
            .into_iter()
            .map(|(name, (bytes, _))| (name, bytes))
            .collect();
        match &first {
            None => first = Some(written),
            Some(off) => assert!(off == &written, "{state} wrote otherwise"),
        }
    }
}
