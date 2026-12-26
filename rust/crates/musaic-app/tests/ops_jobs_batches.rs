//! Research batches through the `jobs` operations (spec 006): list, detail
//! and cancel of the batch a bulk Fix all made, its absence once Clear leaves
//! it no request, Missing albums and an epoch rotation, the album's active
//! request, the delegated work list the Library reads, and the cancel of one
//! job card's research (FR-036).

mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use musaic_app::App;
use musaic_app::ops::OpError;
use musaic_app::ops::checks::FindingsQuery;
use musaic_app::ops::fixes::{Listening, QuickFixEvent};
use musaic_commands::PermissionKind as K;
use musaic_db::delegated_work as queue;
use musaic_events::{AgentWhat, Event, EventKind, Subscriber, Topic};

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

fn checked() -> (App, common::Scratch) {
    let (app, s) = common::app_quiet_pool(|b| b);
    common::configure(&app, &s);
    common::scan(&app, false).count();
    eventually("the work guard released", || {
        app.gate().snapshot() == (0, false)
    });
    common::wait_for_fingerprints(&app);
    for c in app.ops().checks().list().unwrap() {
        app.ops().checks().run(c.check_id(), "all", None).unwrap();
    }
    (app, s)
}

/// Bulk research over unidentified albums: the batch id.
fn bulk(app: &App) -> String {
    let n = app
        .ops()
        .checks()
        .list_findings(&FindingsQuery {
            check_id: Some("unidentified-album".into()),
            ..FindingsQuery::default()
        })
        .unwrap()
        .len();
    assert!(n > 2, "{n}");
    let mut batch = None;
    app.ops()
        .fixes()
        .quick_fix_all(
            "unidentified-album",
            common::bulk_run(app, "unidentified-album", true),
            &mut |e| {
                if let QuickFixEvent::Done(s) = &e {
                    batch = s.research.as_ref().and_then(|r| r.batch_id.clone());
                }
                Listening::Yes
            },
        )
        .unwrap();
    batch.expect("a batch")
}

fn conn(app: &App) -> rusqlite::Connection {
    musaic_db::open_connection(app.db_path()).unwrap()
}

fn batch_ids(app: &App, batch: &str) -> Vec<String> {
    let c = conn(app);
    let mut stmt = c
        .prepare("SELECT id FROM delegated_work WHERE batch_id=?1 ORDER BY created_at, id")
        .unwrap();
    stmt.query_map([batch], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn set_state(app: &App, id: &str, state: &str) {
    conn(app)
        .execute(
            "UPDATE delegated_work SET state=?2 WHERE id=?1",
            [id, state],
        )
        .unwrap();
}

fn work_events(app: &App) -> Arc<Mutex<Vec<Vec<String>>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    app.bus().register(
        Topic::Kind(EventKind::AgentStateChanged),
        Subscriber::from_fn(move |event| {
            if let Event::AgentStateChanged {
                what: AgentWhat::Work,
                ids,
            } = event
            {
                sink.lock().unwrap().push(ids.clone());
            }
            Ok(())
        })
        .key("batches-work-events")
        .name("batches-work-events"),
    );
    seen
}

#[test]
fn a_batch_is_listed_read_and_cancelled_leaving_review_alone() {
    let (app, _s) = checked();
    let batch = bulk(&app);
    let ids = batch_ids(&app, &batch);
    let n = ids.len() as i64;
    assert!(n >= 2);
    set_state(&app, &ids[0], "awaiting_review");

    let ops = app.ops();
    let jobs = ops.jobs();
    let list = jobs.research_batches().unwrap();
    assert_eq!(list.len(), 1);
    let summary = &list[0];
    assert_eq!(summary.check_id.as_deref(), Some("unidentified-album"));
    assert_eq!(summary.size, n);
    assert_eq!(
        (summary.counts.queued, summary.counts.awaiting_review),
        (n - 1, 1)
    );
    assert!(!summary.unfinished);
    let detail = jobs.research_batch(&batch).unwrap();
    assert_eq!(detail.items.len(), ids.len());
    assert!(
        detail
            .items
            .iter()
            .all(|i| i.batch_id.as_deref() == Some(batch.as_str()))
    );

    let events = work_events(&app);
    let done = jobs.cancel_research_batch(&batch).unwrap();
    assert_eq!(done.cancelled as i64, n - 1);
    assert_eq!(
        (
            done.summary.counts.cancelled,
            done.summary.counts.awaiting_review
        ),
        (n - 1, 1)
    );
    assert_eq!(
        queue::get(&conn(&app), &ids[0]).unwrap().unwrap().state,
        "awaiting_review"
    );
    let published = events.lock().unwrap().clone();
    assert_eq!(published.len(), 1, "one page, one event: {published:?}");
    assert_eq!(published[0].len() as i64, n - 1);
    // Nothing left to cancel is still an answer.
    assert_eq!(jobs.cancel_research_batch(&batch).unwrap().cancelled, 0);
    assert!(matches!(
        jobs.research_batch("00000000-0000-4000-8000-000000000000"),
        Err(OpError::NotFound { .. })
    ));
    assert!(matches!(
        jobs.cancel_research_batch("00000000-0000-4000-8000-000000000000"),
        Err(OpError::NotFound { .. })
    ));
    let _guard = common::hold_restore(&app);
    assert!(matches!(
        jobs.cancel_research_batch(&batch),
        Err(OpError::Busy { .. })
    ));
}

#[test]
fn a_batch_is_gone_once_clear_leaves_it_no_request() {
    let (app, _s) = checked();
    let batch = bulk(&app);
    let ops = app.ops();
    let jobs = ops.jobs();
    jobs.cancel_research_batch(&batch).unwrap();
    let n = batch_ids(&app, &batch).len();
    let cleared = jobs.delete_many(&["failed".to_string()]).unwrap();
    assert_eq!(cleared.count, n);
    assert!(jobs.research_batches().unwrap().is_empty());
    assert!(matches!(
        jobs.research_batch(&batch),
        Err(OpError::NotFound { .. })
    ));
    let left: i64 = conn(&app)
        .query_row("SELECT count(*) FROM work_batches", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn missing_albums_and_an_epoch_rotation_keep_the_batch_listed() {
    let (app, _s) = checked();
    let batch = bulk(&app);
    let ids = batch_ids(&app, &batch);
    let c = conn(&app);
    let album = queue::get(&c, &ids[0]).unwrap().unwrap().album_id;
    c.execute(
        "UPDATE albums SET missing_since='2026-01-01T00:00:00Z' WHERE id=?1",
        [&album],
    )
    .unwrap();
    let detail = app.ops().jobs().research_batch(&batch).unwrap();
    assert!(detail.items.iter().any(|i| i.album_id == album));

    queue::rotate_epoch(&c, Some("/another/library"), 1_900_000_000_000).unwrap();
    let list = app.ops().jobs().research_batches().unwrap();
    assert_eq!(list.len(), 1, "a batch of an earlier epoch is still listed");
    assert_eq!(list[0].counts.cancelled, ids.len() as i64);
    assert_eq!(list[0].counts.queued, 0);
}

#[test]
fn the_album_panel_and_the_library_see_batched_requests() {
    let (app, _s) = checked();
    let batch = bulk(&app);
    let ids = batch_ids(&app, &batch);
    set_state(&app, &ids[0], "awaiting_review");
    let c = conn(&app);
    let first = queue::get(&c, &ids[0]).unwrap().unwrap();
    let second = queue::get(&c, &ids[1]).unwrap().unwrap();

    let ops = app.ops();
    let jobs = ops.jobs();
    let active = jobs
        .active_for_album(&second.album_id)
        .unwrap()
        .expect("active");
    assert_eq!(active.id, second.group_id);
    assert_eq!(active.status, "queued");
    let active = jobs
        .active_for_album(&first.album_id)
        .unwrap()
        .expect("active");
    assert_eq!(active.status, "completed");

    // T062a: what the Library derives its pills and its review filter from.
    let work = jobs.delegated_work().unwrap();
    assert_eq!(work.len(), ids.len());
    let reviewed = work.iter().find(|i| i.work_id == ids[0]).unwrap();
    assert_eq!(reviewed.album_id, first.album_id);
    assert_eq!(reviewed.kind, first.kind);
    assert_eq!(reviewed.state, "awaiting_review");
    assert_eq!(reviewed.group_id, first.group_id);
    assert_eq!(reviewed.batch_id.as_deref(), Some(batch.as_str()));
    let json = serde_json::to_value(reviewed).unwrap();
    for key in ["workId", "groupId", "batchId", "albumId", "kind", "state"] {
        assert!(json.get(key).is_some(), "{key}: {json}");
    }
    // The jobs list is cards; the batch is not one of them.
    assert!(jobs.list(None).unwrap().is_empty());
}

#[test]
fn cancelling_a_card_cancels_its_waiting_and_held_research_only() {
    let (app, _s) = checked();
    let album = app.ops().library().list_albums(false).unwrap().albums[0]
        .id()
        .to_string();
    let ops = app.ops();
    let jobs = ops.jobs();
    let job = jobs.enqueue(&album, "metadata+cover", "", true).unwrap();
    let c = conn(&app);
    let items = musaic_db::research_jobs::group(&c, &job.id).unwrap();
    assert_eq!(items.len(), 2, "{items:?}");
    for i in &items {
        assert_eq!(i.state, "queued", "{i:?}");
    }
    // One held by an assistant.
    let claimed = queue::claim(
        &c,
        queue::Claim {
            work_id: &items[1].id,
            principal_id: "assistant",
            idempotency_key: "claim-0001",
            request_digest: "d",
            lease_token_hash: "h",
            now: app
                .now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64,
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(claimed.work_id, items[1].id);

    let events = work_events(&app);
    let done = jobs.cancel_research_group(&job.id).unwrap();
    assert_eq!((done.id.as_str(), done.cancelled), (job.id.as_str(), 2));
    for i in &items {
        assert_eq!(queue::get(&c, &i.id).unwrap().unwrap().state, "cancelled");
    }
    assert_eq!(events.lock().unwrap().len(), 1);
    // Nothing waiting or held any more.
    assert!(matches!(
        jobs.cancel_research_group(&job.id),
        Err(OpError::Conflict { .. })
    ));
    assert!(matches!(
        jobs.cancel_research_group("no-such-job"),
        Err(OpError::NotFound { .. })
    ));
}

#[test]
fn cancelling_a_card_leaves_a_proposal_awaiting_review() {
    let (app, _s) = checked();
    let albums = app.ops().library().list_albums(false).unwrap().albums;
    let ops = app.ops();
    let jobs = ops.jobs();
    let job = jobs
        .enqueue(albums[1].id(), "metadata+cover", "", true)
        .unwrap();
    let c = conn(&app);
    let items = musaic_db::research_jobs::group(&c, &job.id).unwrap();
    set_state(&app, &items[0].id, "awaiting_review");
    let done = jobs.cancel_research_group(&job.id).unwrap();
    assert_eq!(done.cancelled, 1);
    assert_eq!(
        queue::get(&c, &items[0].id).unwrap().unwrap().state,
        "awaiting_review"
    );
    assert_eq!(
        queue::get(&c, &items[1].id).unwrap().unwrap().state,
        "cancelled"
    );
    // An old job's history record has nothing to cancel.
    let mut old = musaic_db::research_history::JobRow::seed(
        "old-1",
        albums[2].id(),
        "lyrics",
        "completed",
        "2026-01-01T00:00:00Z",
    );
    old.album_title = "T".into();
    let tx = musaic_db::immediate(&c).unwrap();
    musaic_db::research_history::import_legacy_job(&tx, &old).unwrap();
    tx.commit().unwrap();
    assert!(matches!(
        jobs.cancel_research_group("old-1"),
        Err(OpError::Conflict { .. })
    ));
    let _guard = common::hold_restore(&app);
    assert!(matches!(
        jobs.cancel_research_group(&job.id),
        Err(OpError::Busy { .. })
    ));
}

#[test]
fn a_research_all_batch_has_no_check_and_cancelling_it_keeps_the_answers() {
    use musaic_app::ops::research::{ConfirmEvent, ConfirmRequest, PreviewRequest, Scope};
    use musaic_commands::PermissionKind;
    use musaic_db::delegated_work::BatchOrigin;
    use musaic_db::local_attempts::{self, Attempt, Outcome};

    let (app, _s) = common::app_quiet_pool(|b| b);
    let lib = _s.tmp.path().join("music");
    std::fs::create_dir_all(&lib).unwrap();
    app.ops()
        .library()
        .set_library_dir(lib.to_str().unwrap())
        .unwrap();
    let lib = app.library_dir().unwrap();
    let c = conn(&app);
    c.execute("INSERT OR IGNORE INTO libraries (path) VALUES (?1)", [&lib])
        .unwrap();
    for i in 0..10 {
        let id = format!("a{i}");
        let dir = std::path::Path::new(&lib).join(&id);
        std::fs::create_dir_all(&dir).unwrap();
        c.execute(
            "INSERT INTO albums (id, library_path, path, title, track_count) \
             VALUES (?1, ?2, ?3, ?1, 1)",
            [&id, &lib, dir.to_str().unwrap()],
        )
        .unwrap();
        let attempt = Attempt {
            album_id: id.clone(),
            inputs_digest: musaic_services::attempt::attempt_digest(&c, &id)
                .unwrap()
                .unwrap(),
            outcome: Outcome::NoMatch,
            reason: None,
            cover_found: None,
            unmatched_tracks: None,
            at: 1,
        };
        local_attempts::record(&c, &attempt).unwrap();
    }
    app.ops()
        .agent()
        .create_pairing(
            "helper",
            &[PermissionKind::LibraryRead, PermissionKind::ProposalSubmit],
        )
        .unwrap();
    let ops = app.ops();
    let research = ops.research();
    let preview = research
        .preview(&PreviewRequest {
            scope: Scope::All,
            offset: 0,
            limit: None,
            compare_with: None,
            rows_of: Vec::new(),
            scan: None,
        })
        .unwrap();
    let mut running = Vec::new();
    let result = research
        .confirm(
            &ConfirmRequest {
                preview_id: preview.preview_id,
                removed: Vec::new(),
                hint: None,
            },
            &mut |event| {
                if matches!(event, ConfirmEvent::Progress { done: 4, .. }) {
                    running = app.ops().jobs().research_batches().unwrap();
                }
                Listening::Yes
            },
        )
        .unwrap()
        .unwrap();
    let batch = result.batch_id.unwrap();
    assert_eq!(running.len(), 1);
    assert!(!running[0].unfinished, "it is being made");
    assert_eq!(running[0].origin, BatchOrigin::ResearchAll);
    assert_eq!(running[0].check_id, None);

    for id in &batch_ids(&app, &batch)[..3] {
        set_state(&app, id, "awaiting_review");
    }
    let cancelled = app.ops().jobs().cancel_research_batch(&batch).unwrap();
    assert_eq!(cancelled.cancelled, 7);
    assert_eq!(cancelled.summary.counts.awaiting_review, 3);
    assert_eq!(cancelled.summary.counts.cancelled, 7);
    assert_eq!(cancelled.summary.origin, BatchOrigin::ResearchAll);
}

#[test]
fn a_part_finished_batch_says_who_is_waiting_and_cancel_keeps_the_answers() {
    let w = common::agent_world_scanned();
    let ids: Vec<String> = (0..10)
        .map(|n| format!("3ef3f326-6a82-406c-a473-6015620001{n:02}"))
        .collect();
    let albums: Vec<String> = (0..10).map(|n| format!("album-{n}")).collect();
    let items: Vec<queue::NewWork<'_>> = ids
        .iter()
        .zip(&albums)
        .map(|(id, album)| queue::NewWork {
            id,
            group_id: id,
            kind: "metadata.identify",
            album_id: album,
            base_revision: "revision",
            input_json: "{}",
            input_digest: "digest",
            max_attempts: 3,
        })
        .collect();
    let now = w
        .app
        .now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    queue::enqueue_batched(
        &conn(&w.app),
        &items,
        &queue::NewBatch {
            id: "batch",
            origin: queue::BatchOrigin::ResearchAll,
            check_id: None,
            scan_id: None,
            started_at: now,
        },
        now,
    )
    .unwrap();
    let pairing = w
        .pair("Researcher", &[K::LibraryRead, K::ProposalSubmit])
        .pairing
        .id;
    for (n, id) in ids.iter().take(5).enumerate() {
        let (idempotency_key, lease_token_hash) = (format!("claim-{n}"), format!("hash-{n}"));
        queue::claim(
            &conn(&w.app),
            queue::Claim {
                work_id: id,
                principal_id: &pairing,
                idempotency_key: &idempotency_key,
                request_digest: &idempotency_key,
                lease_token_hash: &lease_token_hash,
                now,
            },
        )
        .unwrap()
        .unwrap();
    }
    let held = |n: usize| queue::Lease {
        work_id: &ids[n],
        principal_id: &pairing,
        claim_generation: 1,
        lease_token_hash: ["hash-0", "hash-1", "hash-2", "hash-3", "hash-4"][n],
        now: now + 1,
    };
    let completion = |key: &'static str| queue::Completion {
        key,
        request_digest: key,
        input_digest: "digest",
        id: key,
        digest: key,
        result_json: "{\"outcome\":\"no_match\"}",
        validation: "verified",
    };
    for (n, key) in ["done-0", "done-1", "done-2"].into_iter().enumerate() {
        queue::complete(&conn(&w.app), held(n), completion(key))
            .unwrap()
            .unwrap();
    }

    let ops = w.app.ops();
    let jobs = ops.jobs();
    let summary = jobs.research_batches().unwrap().remove(0);
    let c = &summary.counts;
    assert_eq!((c.awaiting_review, c.claimed, c.queued), (3, 2, 5));
    assert_eq!(summary.waiting, 5);
    let p = w.login(&pairing);
    w.app
        .ops()
        .agent()
        .events_poll(
            &p,
            &musaic_commands::events::PollParams {
                name: musaic_commands::events::EVENT_REQUESTED.into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(jobs.research_batch("batch").unwrap().summary.waiting, 0);

    assert_eq!(jobs.cancel_research_batch("batch").unwrap().cancelled, 7);
    let after = jobs.research_batch("batch").unwrap().summary;
    assert_eq!(
        (after.counts.awaiting_review, after.counts.cancelled),
        (3, 7)
    );
    assert_eq!(after.waiting, 0);
    assert!(
        queue::complete(&conn(&w.app), held(3), completion("late"))
            .unwrap()
            .is_err()
    );
    let results: i64 = conn(&w.app)
        .query_row("SELECT count(*) FROM work_results", [], |r| r.get(0))
        .unwrap();
    assert_eq!(results, 3);
}
