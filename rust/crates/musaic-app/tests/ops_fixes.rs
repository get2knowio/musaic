//! The `fixes` operations with no HTTP in scope: fix one finding and see the bus
//! event, the research request a fix falls through to (and the jobs feed it wakes without
//! being asked), quick-fix-all as a run with a sink, the per-check actions, the
//! multi-disc conversion, and the restore gate: every fix is `Busy` during a
//! restore, before the finding is looked up.

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use musaic_app::App;
use musaic_app::ops::checks::{ConversionPreview, FindingsQuery, PlanPreview};
use musaic_app::ops::fixes::{
    BulkRun, ConvertEvent, Listening, PlanEntry, QuickFixEnd, QuickFixEvent, QuickFixOutcome,
};
use musaic_app::ops::{OpError, Subject};
use musaic_services::error::Details;

const SHORT: Duration = Duration::from_millis(300);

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

/// A configured app whose library was scanned, with every check run once.
fn checked_with(
    more: impl FnOnce(musaic_app::AppBuilder) -> musaic_app::AppBuilder,
) -> (App, common::Scratch) {
    checked_after(more, |_| {})
}

/// [`checked_with`], with `prepare` given the library copy before the scan.
fn checked_after(
    more: impl FnOnce(musaic_app::AppBuilder) -> musaic_app::AppBuilder,
    prepare: impl FnOnce(&std::path::Path),
) -> (App, common::Scratch) {
    let (app, s) = common::app_quiet_pool(more);
    let lib = common::configure(&app, &s);
    prepare(&lib);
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

fn checked() -> (App, common::Scratch) {
    checked_with(|b| b)
}

fn finding_ids(app: &App, check: &str) -> Vec<i64> {
    app.ops()
        .checks()
        .list_findings(&FindingsQuery {
            check_id: Some(check.into()),
            ..FindingsQuery::default()
        })
        .unwrap()
        .iter()
        .map(|f| f.id())
        .collect()
}

/// The names of the bus events published since the feed was taken.
fn names(feed: &musaic_app::ops::system::LibraryEvents) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(e) = feed.next(SHORT) {
        out.push(e.name().to_string());
    }
    out
}

fn count(names: &[String], name: &str) -> usize {
    names.iter().filter(|n| n.as_str() == name).count()
}

/// Research requests made (one per job card: a group).
fn job_rows(app: &App) -> i64 {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    conn.query_row(
        "SELECT COUNT(DISTINCT group_id) FROM delegated_work",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn the_fix_of_a_previewed_check_is_refused_and_writes_nothing() {
    let (app, _s) = checked();
    let feed = app.ops().system().library_events();
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    for check in ["tags-out-of-sync", "track-gaps", "no-cover-art"] {
        let id: i64 = conn
            .query_row(
                "SELECT id FROM check_findings WHERE check_id = ?1 LIMIT 1",
                [check],
                |r| r.get(0),
            )
            .unwrap();
        match app.ops().fixes().fix(check, id, "") {
            Err(OpError::Rejected { message, .. }) => {
                assert!(message.contains("Preview changes"), "{message}")
            }
            other => panic!("{check}: {other:?}"),
        }
    }
    assert_eq!(job_rows(&app), 0);
    assert_eq!(count(&names(&feed), "AlbumTagsChanged"), 0);
}

#[test]
fn a_fix_that_is_not_attempted_says_so_instead_of_failing() {
    let (app, _s) = checked();
    let id = finding_ids(&app, "inconsistent-artist-sort")[0];
    let r = app
        .ops()
        .fixes()
        .fix("inconsistent-artist-sort", id, "")
        .unwrap();
    assert!(!r.ok);
    assert!(r.message.contains("Resolve"), "{}", r.message);
    // A finding of another check, an unknown one and a check without a fix.
    match app.ops().fixes().fix("unidentified-album", id, "") {
        Err(OpError::NotFound { what, .. }) => assert_eq!(what, Subject::Finding),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        app.ops().fixes().fix("unidentified-album", 99_999, ""),
        Err(OpError::NotFound { .. })
    ));
}

#[test]
fn with_no_provider_a_fix_queues_assistant_research() {
    let (app, _s) = checked();
    let jobs = app.subscribe_jobs();
    let id = finding_ids(&app, "unidentified-album")[0];
    let r = app.ops().fixes().fix("unidentified-album", id, "").unwrap();
    assert!(r.ok, "{r:?}");
    let group = r.job_id.unwrap();
    let items = app.ops().jobs().research_items(&group).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, "metadata.identify");
    assert_eq!(job_rows(&app), 1);
    assert!(jobs.has_changed().unwrap());
}

#[test]
fn a_fix_that_enqueues_a_job_wakes_the_jobs_feed_unasked() {
    let (app, _s) = checked_with(|b| b);
    let mut jobs = app.subscribe_jobs();
    jobs.mark_unchanged();
    let id = finding_ids(&app, "unidentified-album")[0];
    let first = app.ops().fixes().fix("unidentified-album", id, "").unwrap();
    assert!(first.ok, "{first:?}");
    let job = first.job_id.clone().expect("a job id");
    assert_eq!(job_rows(&app), 1);
    assert!(jobs.has_changed().unwrap(), "the jobs feed was woken");
    jobs.mark_unchanged();
    // The album now has an unresolved request: a second Fix joins it (the
    // same id) and makes no second request.
    let second = app.ops().fixes().fix("unidentified-album", id, "").unwrap();
    assert!(second.ok, "{second:?}");
    assert_eq!(second.job_id.as_deref(), Some(job.as_str()));
    assert_eq!(job_rows(&app), 1);
    // One unresolved request per album, kind and input (FR-011): a Fix with
    // another hint asks something else, so it is a request of its own.
    let third = app
        .ops()
        .fixes()
        .fix("unidentified-album", id, "the 2012 reissue")
        .unwrap();
    assert!(third.ok, "{third:?}");
    assert_ne!(third.job_id.as_deref(), Some(job.as_str()));
    assert_eq!(job_rows(&app), 2);
}

#[test]
fn quick_fix_all_reports_start_progress_and_done_and_publishes_one_batch() {
    let (app, _s) = checked();
    let feed = app.ops().system().library_events();
    let mut seen: Vec<QuickFixEvent> = Vec::new();
    let end = app
        .ops()
        .fixes()
        .quick_fix_all(
            "no-cover-art",
            common::bulk_run(&app, "no-cover-art", false),
            &mut |e| {
                seen.push(e);
                Listening::Yes
            },
        )
        .unwrap();
    assert!(
        matches!(seen[0], QuickFixEvent::Start { total: 1 }),
        "{seen:?}"
    );
    assert!(matches!(
        &seen[1],
        QuickFixEvent::Progress {
            outcome: QuickFixOutcome::Skipped,
            ..
        }
    ));
    let QuickFixEvent::Done(summary) = &seen[2] else {
        panic!("{seen:?}")
    };
    assert_eq!(seen.len(), 3);
    assert_eq!((summary.total, summary.skipped), (1, 1));
    assert_eq!(end, QuickFixEnd::Finished(summary.clone()));
    let published = names(&feed);
    assert_eq!(count(&published, "BulkBatchCompleted"), 1, "{published:?}");
    assert_eq!(app.gate().snapshot(), (0, false));
}

#[test]
fn quick_fix_all_publishes_its_batch_even_when_the_sink_goes_away() {
    let (app, _s) = checked();
    let findings = finding_ids(&app, "unidentified-album").len();
    assert!(findings > 2, "{findings}");
    let feed = app.ops().system().library_events();
    let mut calls = 0;
    let end = app
        .ops()
        .fixes()
        .quick_fix_all(
            "unidentified-album",
            common::bulk_run(&app, "unidentified-album", false),
            &mut |_| {
                calls += 1;
                Listening::Gone
            },
        )
        .unwrap();
    assert_eq!(calls, 1, "not called again once it answered Gone");
    assert_eq!(end, QuickFixEnd::Stopped);
    let published = names(&feed);
    assert_eq!(count(&published, "BulkBatchCompleted"), 1, "{published:?}");
    assert_eq!(app.gate().snapshot(), (0, false));
}

#[test]
fn quick_fix_all_treats_a_panicking_sink_as_gone() {
    let (app, _s) = checked();
    let feed = app.ops().system().library_events();
    let mut calls = 0;
    let end = app
        .ops()
        .fixes()
        .quick_fix_all(
            "unidentified-album",
            common::bulk_run(&app, "unidentified-album", false),
            &mut |_| {
                calls += 1;
                panic!("sink failed");
            },
        )
        .unwrap();
    assert_eq!((calls, end), (1, QuickFixEnd::Stopped));
    assert_eq!(count(&names(&feed), "BulkBatchCompleted"), 1);
}

#[test]
fn an_unknown_check_is_not_found_before_any_event() {
    let (app, _s) = common::app();
    let mut calls = 0;
    match app.ops().fixes().quick_fix_all(
        "no-such-check",
        BulkRun {
            research: false,
            confirmed: 0,
        },
        &mut |_| {
            calls += 1;
            Listening::Yes
        },
    ) {
        Err(OpError::NotFound {
            what, id, message, ..
        }) => {
            assert_eq!(what, Subject::Check);
            assert_eq!(id, "no-such-check");
            assert_eq!(message, "Unknown check_id: 'no-such-check'");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(calls, 0);
    assert_eq!(app.gate().snapshot(), (0, false));
}

/// FR-030. The gate refuses writing work only while a restore runs, so a second
/// quick-fix-all started while one runs is admitted and runs to its end beside
/// it, as a second HTTP client's does: nothing is `Busy`, each run publishes its
/// own `BulkBatchCompleted`, and the gate is free when both are done.
#[test]
fn a_second_quick_fix_all_runs_beside_the_first() {
    let hold = Arc::new(AtomicBool::new(true));
    let entered = Arc::new(AtomicUsize::new(0));
    let (h, e) = (hold.clone(), entered.clone());
    let (app, _s) = checked_with(move |b| {
        b.quick_fix_pause(Arc::new(move || {
            e.fetch_add(1, Ordering::SeqCst);
            while h.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }))
    });
    struct Release(Arc<AtomicBool>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _release = Release(hold.clone());
    let feed = app.ops().system().library_events();
    let first = {
        let app = app.clone();
        std::thread::spawn(move || {
            app.ops().fixes().quick_fix_all(
                "unidentified-album",
                common::bulk_run(&app, "unidentified-album", false),
                &mut |_| Listening::Yes,
            )
        })
    };
    eventually("the first run between two findings", || {
        entered.load(Ordering::SeqCst) > 0
    });
    assert_eq!(app.gate().snapshot(), (1, false));
    let second = app.ops().fixes().quick_fix_all(
        "no-cover-art",
        common::bulk_run(&app, "no-cover-art", false),
        &mut |_| Listening::Yes,
    );
    assert!(matches!(second, Ok(QuickFixEnd::Finished(_))), "{second:?}");
    assert_eq!(app.gate().snapshot(), (1, false), "the first still runs");
    hold.store(false, Ordering::SeqCst);
    let first = first.join().unwrap();
    assert!(matches!(first, Ok(QuickFixEnd::Finished(_))), "{first:?}");
    assert_eq!(app.gate().snapshot(), (0, false));
    assert_eq!(count(&names(&feed), "BulkBatchCompleted"), 2);
}

#[test]
fn the_filename_rename_applies_a_plan_and_publishes_the_rename() {
    let (app, _s) = checked();
    let finding = app
        .ops()
        .checks()
        .list_findings(&FindingsQuery {
            check_id: Some("filename-mismatch".into()),
            ..FindingsQuery::default()
        })
        .unwrap()
        .into_iter()
        .find(|f| f.summary().contains("Legacy Folder Name"))
        .expect("the legacy folder finding");
    let PlanPreview::Derived { plan, .. } = app
        .ops()
        .checks()
        .filename_plan_preview(finding.id())
        .unwrap()
    else {
        panic!("not derived")
    };
    let dir = plan.dir_rename.expect("a folder rename");
    // Neither a plan nor a folder rename is refused, as is a finding of another check.
    assert!(matches!(
        app.ops()
            .fixes()
            .apply_filename_rename(finding.id(), &[], None),
        Err(OpError::Rejected { .. })
    ));
    let other = finding_ids(&app, "duplicate-tracks")[0];
    assert!(matches!(
        app.ops().fixes().apply_filename_rename(other, &[], None),
        Err(OpError::NotFound { .. })
    ));
    let feed = app.ops().system().library_events();
    let out = app
        .ops()
        .fixes()
        .apply_filename_rename(
            finding.id(),
            &[],
            Some(&PlanEntry {
                old: dir.old,
                new: dir.new,
            }),
        )
        .unwrap();
    assert!(out.ok, "{out:?}");
    assert!(out.detail.is_some_and(|d| d.dir_renamed));
    assert!(count(&names(&feed), "AlbumRenamed") >= 1);
}

#[test]
fn a_duplicate_file_goes_to_the_trash_and_the_album_is_rescanned() {
    let (app, _s) = checked();
    let id = finding_ids(&app, "duplicate-tracks")[0];
    let preview = app.ops().checks().cluster_preview(id).unwrap();
    let album = preview.album_id().to_string();
    let name = preview.filenames()[0].to_string();
    // A name the finding does not list is refused, and nothing moves.
    assert!(matches!(
        app.ops()
            .fixes()
            .delete_duplicate_file(id, "not-a-duplicate.flac"),
        Err(OpError::Rejected { .. })
    ));
    let feed = app.ops().system().library_events();
    let done = app.ops().fixes().delete_duplicate_file(id, &name).unwrap();
    assert!(done.trashed_to.is_some(), "{done:?}");
    let path = std::path::PathBuf::from(app.ops().library().album(&album).unwrap().path());
    assert!(!path.join(&name).exists());
    assert!(count(&names(&feed), "AlbumTagsChanged") >= 1);
}

#[test]
fn an_artist_sort_value_is_written_across_the_cluster() {
    let (app, _s) = checked();
    let id = finding_ids(&app, "inconsistent-artist-sort")[0];
    assert!(matches!(
        app.ops().fixes().apply_cluster_sort(id, "  "),
        Err(OpError::Rejected { message, .. }) if message == "sort_value is required"
    ));
    let feed = app.ops().system().library_events();
    let r = app
        .ops()
        .fixes()
        .apply_cluster_sort(id, "Sorted, Artist")
        .unwrap();
    assert!(r.ok && r.applied >= 1, "{r:?}");
    assert_eq!(r.sort_value, "Sorted, Artist");
    assert!(
        r.message.starts_with("Wrote sort='Sorted, Artist' to "),
        "{}",
        r.message
    );
    let seen = names(&feed);
    assert!(count(&seen, "BulkBatchCompleted") >= 1, "{seen:?}");
}

#[test]
fn a_conversion_is_refused_when_the_plan_changed_and_carries_the_fresh_digest() {
    let (app, _s) = checked();
    let id = finding_ids(&app, "multi-disc-layout")[0];
    let ConversionPreview::Derived { preview, .. } =
        app.ops().checks().conversion_preview(id).unwrap()
    else {
        panic!("not derived")
    };
    let mut seen = Vec::new();
    let err = app
        .ops()
        .fixes()
        .convert_multi_disc(
            id,
            "stale",
            Some(&mut |e| {
                seen.push(e);
                Listening::Yes
            }),
        )
        .unwrap_err();
    // After `Started` (the guard is held), the refusal is the return value.
    assert_eq!(seen, [ConvertEvent::Started]);
    match err {
        OpError::Conflict {
            details: Some(Details::Refusal(r)),
            ..
        } => {
            assert_eq!(r.reason_code, "plan_changed");
            assert_eq!(r.digest.as_deref(), Some(preview.digest().as_str()));
        }
        other => panic!("{other:?}"),
    }
    // Unknown finding; and nothing to abandon.
    assert!(matches!(
        app.ops().fixes().convert_multi_disc(99_999, "x", None),
        Err(OpError::NotFound { .. })
    ));
    match app.ops().fixes().abandon_multi_disc(id).unwrap_err() {
        OpError::Conflict {
            details: Some(Details::Refusal(r)),
            ..
        } => assert_eq!(r.reason_code, "no_conversion"),
        other => panic!("{other:?}"),
    }
    assert_eq!(app.gate().snapshot(), (0, false));
}

#[test]
fn a_conversion_carries_out_the_plan_it_was_shown() {
    let (app, _s) = checked();
    let id = finding_ids(&app, "multi-disc-layout")[0];
    let ConversionPreview::Derived { preview, .. } =
        app.ops().checks().conversion_preview(id).unwrap()
    else {
        panic!("not derived")
    };
    let steps = Mutex::new(Vec::new());
    let feed = app.ops().system().library_events();
    let out = app
        .ops()
        .fixes()
        .convert_multi_disc(
            id,
            &preview.digest(),
            Some(&mut |e| {
                steps.lock().unwrap().push(e);
                Listening::Yes
            }),
        )
        .unwrap();
    assert!(out.ok(), "{}", out.user_message());
    let steps = steps.into_inner().unwrap();
    assert_eq!(steps[0], ConvertEvent::Started);
    assert!(
        steps[1..]
            .iter()
            .all(|e| matches!(e, ConvertEvent::Progress(_)))
    );
    assert!(count(&names(&feed), "BulkBatchCompleted") >= 1);
    assert_eq!(app.gate().snapshot(), (0, false));
}

#[test]
fn every_fix_is_busy_during_a_restore_even_for_something_unknown() {
    let (app, _s) = checked();
    let finding = finding_ids(&app, "tags-out-of-sync")[0];
    let _restore = common::hold_restore(&app);
    let busy = |r: Result<(), OpError>| assert!(matches!(r, Err(OpError::Busy { .. })), "{r:?}");
    busy(
        app.ops()
            .fixes()
            .fix("tags-out-of-sync", finding, "")
            .map(|_| ()),
    );
    busy(
        app.ops()
            .fixes()
            .fix("no-such-check", 99_999, "")
            .map(|_| ()),
    );
    let mut called = false;
    busy(
        app.ops()
            .fixes()
            .quick_fix_all(
                "no-such-check",
                BulkRun {
                    research: false,
                    confirmed: 0,
                },
                &mut |_| {
                    called = true;
                    Listening::Yes
                },
            )
            .map(|_| ()),
    );
    busy(
        app.ops()
            .fixes()
            .quick_fix_all(
                "tags-out-of-sync",
                BulkRun {
                    research: false,
                    confirmed: 0,
                },
                &mut |_| {
                    called = true;
                    Listening::Yes
                },
            )
            .map(|_| ()),
    );
    assert!(!called);
    busy(
        app.ops()
            .fixes()
            .apply_filename_rename(99_999, &[], None)
            .map(|_| ()),
    );
    busy(
        app.ops()
            .fixes()
            .delete_duplicate_file(99_999, "x")
            .map(|_| ()),
    );
    busy(
        app.ops()
            .fixes()
            .apply_cluster_sort(99_999, "x")
            .map(|_| ()),
    );
    busy(
        app.ops()
            .fixes()
            .convert_multi_disc(
                99_999,
                "x",
                Some(&mut |_| {
                    called = true;
                    Listening::Yes
                }),
            )
            .map(|_| ()),
    );
    busy(app.ops().fixes().abandon_multi_disc(99_999).map(|_| ()));
    assert!(!called, "a refusal before the sink is called");
}

// ---------- a bulk run starts only for the confirmed number (spec 008) ----------

/// The SHA-256 of every file under `dir`, by path.
fn hashes(dir: &std::path::Path) -> std::collections::BTreeMap<std::path::PathBuf, String> {
    use sha2::Digest;
    let mut out = std::collections::BTreeMap::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for entry in std::fs::read_dir(&d).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                dirs.push(entry.path());
            } else {
                let digest = sha2::Sha256::digest(std::fs::read(entry.path()).unwrap());
                out.insert(entry.path(), format!("{digest:x?}"));
            }
        }
    }
    out
}

fn table_rows(app: &App, table: &str) -> i64 {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn a_run_confirmed_for_the_open_findings_starts_with_that_number() {
    let (app, _s) = checked();
    let open = common::open_count(&app, "unidentified-album");
    assert!(open > 2, "{open}");
    let mut seen = Vec::new();
    app.ops()
        .fixes()
        .quick_fix_all(
            "unidentified-album",
            BulkRun {
                research: false,
                confirmed: open,
            },
            &mut |e| {
                seen.push(e);
                Listening::Yes
            },
        )
        .unwrap();
    assert_eq!(seen[0], QuickFixEvent::Start { total: open });
}

#[test]
fn a_run_confirmed_for_another_number_is_refused_and_changes_nothing() {
    let (app, s) = checked();
    let open = common::open_count(&app, "no-cover-art");
    assert_eq!(open, 1, "the public library has one album without a cover");
    let many = common::open_count(&app, "unidentified-album");
    assert!(many > 2, "{many}");
    let before = hashes(&s.tmp.path().join("library"));
    let feed = app.ops().system().library_events();
    for (check, open, confirmed) in [
        ("unidentified-album", many, many - 1),
        ("unidentified-album", many, many + 1),
        ("unidentified-album", many, 0),
        ("no-cover-art", open, 0),
    ] {
        for research in [false, true] {
            let mut calls = 0;
            let got = app.ops().fixes().quick_fix_all(
                check,
                BulkRun {
                    research,
                    confirmed,
                },
                &mut |_| {
                    calls += 1;
                    Listening::Yes
                },
            );
            match got {
                Err(OpError::Conflict {
                    details: Some(Details::OpenFindings { open: now }),
                    message,
                }) => {
                    assert_eq!(now, open);
                    assert!(!message.is_empty());
                }
                other => panic!("{other:?}"),
            }
            assert_eq!(calls, 0, "the sink is never called");
        }
    }
    let published = names(&feed);
    assert!(published.is_empty(), "no event: {published:?}");
    assert_eq!(table_rows(&app, "delegated_work"), 0);
    assert_eq!(table_rows(&app, "work_batches"), 0);
    assert_eq!(hashes(&s.tmp.path().join("library")), before);
    assert_eq!(app.gate().snapshot(), (0, false));
}

#[test]
fn the_guard_and_the_check_are_refused_before_the_number() {
    let (app, _s) = checked();
    let wrong = BulkRun {
        research: false,
        confirmed: 4_000,
    };
    assert!(matches!(
        app.ops()
            .fixes()
            .quick_fix_all("no-such-check", wrong, &mut |_| Listening::Yes),
        Err(OpError::NotFound { .. })
    ));
    let _restore = common::hold_restore(&app);
    for check in ["no-such-check", "no-cover-art"] {
        assert!(matches!(
            app.ops()
                .fixes()
                .quick_fix_all(check, wrong, &mut |_| Listening::Yes),
            Err(OpError::Busy { .. })
        ));
    }
}

#[test]
fn a_missing_albums_finding_counts_and_is_still_skipped() {
    let (app, _s) = checked();
    let ids = finding_ids(&app, "unidentified-album");
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    conn.execute(
        "UPDATE albums SET missing_since='2026-01-01T00:00:00Z' \
         WHERE id=(SELECT album_id FROM check_findings WHERE id=?1)",
        [ids[0]],
    )
    .unwrap();
    let (seen, _) = bulk::run(&app, "unidentified-album", false);
    assert_eq!(seen[0], QuickFixEvent::Start { total: ids.len() });
    assert_eq!(bulk::summary(&seen).not_applicable, 1, "{seen:?}");
}

// ---------- bulk research (spec 006) ----------

mod bulk {
    use super::*;
    use musaic_events::{AgentWhat, Event, EventKind, Subscriber, Topic};

    /// Every `AgentStateChanged(work)` id list published from now on.
    pub fn work_events(app: &App) -> Arc<Mutex<Vec<Vec<String>>>> {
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
            .key("bulk-research-work-events")
            .name("bulk-research-work-events"),
        );
        seen
    }

    pub fn run(app: &App, check: &str, research: bool) -> (Vec<QuickFixEvent>, QuickFixEnd) {
        let mut seen = Vec::new();
        let end = app
            .ops()
            .fixes()
            .quick_fix_all(check, common::bulk_run(app, check, research), &mut |e| {
                seen.push(e);
                Listening::Yes
            })
            .unwrap();
        (seen, end)
    }

    pub fn rows(app: &App, sql: &str) -> Vec<(String, Option<String>)> {
        let conn = musaic_db::open_connection(app.db_path()).unwrap();
        let mut stmt = conn.prepare(sql).unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    pub fn summary(seen: &[QuickFixEvent]) -> musaic_app::ops::fixes::QuickFixSummary {
        match seen.last() {
            Some(QuickFixEvent::Done(s)) => s.clone(),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn bulk_research_sends_the_one_unsettled_album_in_one_batch() {
    let (app, _s) = checked();
    let feed = app.ops().system().library_events();
    let (seen, end) = bulk::run(&app, "no-cover-art", true);
    assert!(matches!(
        &seen[1],
        QuickFixEvent::Progress {
            outcome: QuickFixOutcome::SentForResearch,
            ..
        }
    ));
    let s = bulk::summary(&seen);
    assert_eq!(end, QuickFixEnd::Finished(s.clone()));
    let r = s.research.clone().expect("research counts");
    assert_eq!(
        (s.total, r.sent_for_research, r.already_requested),
        (1, 1, 0)
    );
    let batch = r.batch_id.clone().expect("a batch");
    let rows = bulk::rows(&app, "SELECT kind, batch_id FROM delegated_work");
    assert_eq!(rows, vec![("cover.research".into(), Some(batch.clone()))]);
    let batches = app.ops().jobs().research_batches().unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].batch_id, batch);
    assert_eq!(batches[0].check_id.as_deref(), Some("no-cover-art"));
    assert!(batches[0].finished_at.is_some(), "the run reached its end");
    assert!(!batches[0].unfinished);
    assert_eq!((batches[0].size, batches[0].counts.queued), (1, 1));
    // One card per batch, not per album: the jobs list leaves it out.
    assert!(app.ops().jobs().list(None).unwrap().is_empty());
    let published = names(&feed);
    assert_eq!(count(&published, "BulkBatchCompleted"), 1, "{published:?}");
    // No assistant is paired: the request waits all the same.
    assert_eq!(app.ops().jobs().delegated_work().unwrap().len(), 1);
}

#[test]
fn bulk_research_off_makes_no_batch_and_keeps_the_resolver_only_summary() {
    let (app, _s) = checked();
    let (seen, _) = bulk::run(&app, "no-cover-art", false);
    let s = bulk::summary(&seen);
    assert!(s.research.is_none());
    assert_eq!((s.total, s.skipped), (1, 1));
    assert_eq!(job_rows(&app), 0);
    assert!(app.ops().jobs().research_batches().unwrap().is_empty());
}

#[test]
fn bulk_research_skips_missing_albums_and_counts_an_existing_request() {
    let (app, _s) = checked();
    let ids = finding_ids(&app, "unidentified-album");
    assert!(ids.len() > 2);
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    let album_of = |fid: i64| -> String {
        conn.query_row(
            "SELECT album_id FROM check_findings WHERE id=?1",
            [fid],
            |r| r.get(0),
        )
        .unwrap()
    };
    let missing = album_of(ids[0]);
    let requested = album_of(ids[1]);
    conn.execute(
        "UPDATE albums SET missing_since='2026-01-01T00:00:00Z' WHERE id=?1",
        [&missing],
    )
    .unwrap();
    // A request made on its own before the run.
    let single = app
        .ops()
        .fixes()
        .fix("unidentified-album", ids[1], "")
        .unwrap();
    assert!(single.ok, "{single:?}");
    let (seen, _) = bulk::run(&app, "unidentified-album", true);
    let s = bulk::summary(&seen);
    let r = s.research.clone().unwrap();
    assert_eq!(s.not_applicable, 1, "{seen:?}");
    assert_eq!(r.already_requested, 1, "{seen:?}");
    assert_eq!(
        r.sent_for_research,
        ids.len() - 2 - s.fixed - s.still_open - s.skipped - s.errors
    );
    let rows = bulk::rows(
        &app,
        "SELECT album_id, batch_id FROM delegated_work ORDER BY created_at, id",
    );
    assert!(rows.iter().all(|(album, _)| *album != missing), "{rows:?}");
    // The existing request was not moved into the batch.
    let existing: Vec<_> = rows.iter().filter(|(a, _)| *a == requested).collect();
    assert_eq!(existing.len(), 1);
    assert_eq!(existing[0].1, None);
    assert!(
        rows.iter()
            .filter(|(a, _)| *a != requested)
            .all(|(_, b)| b == &r.batch_id)
    );
}

#[test]
fn a_bulk_research_run_stopped_part_way_keeps_what_it_made_as_unfinished() {
    let (app, _s) = checked();
    assert!(finding_ids(&app, "unidentified-album").len() > 2);
    let mut progress = 0;
    let end = app
        .ops()
        .fixes()
        .quick_fix_all(
            "unidentified-album",
            common::bulk_run(&app, "unidentified-album", true),
            &mut |e| {
                if matches!(e, QuickFixEvent::Progress { .. }) {
                    progress += 1;
                    if progress == 2 {
                        return Listening::Gone;
                    }
                }
                Listening::Yes
            },
        )
        .unwrap();
    assert_eq!(end, QuickFixEnd::Stopped);
    let made = job_rows(&app);
    assert!((1..=2).contains(&made), "{made}");
    let batches = app.ops().jobs().research_batches().unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].finished_at, None);
    assert!(batches[0].unfinished, "no run holds it any more");
    assert_eq!(batches[0].size, made);
}

#[test]
fn a_thousand_unsettled_albums_make_one_batch_of_a_thousand() {
    const N: usize = 1000;
    let (app, s) = checked();
    let lib = s.tmp.path().join("library");
    common::clone_finding_albums(&app, &lib, "no-cover-art", N - 1);
    let work = bulk::work_events(&app);
    let feed = app.ops().system().library_events();
    let started = Instant::now();
    // Offline every MusicBrainz request fails, and a resolution reached
    // that way is never memoized (the next call asks again), so the memo hit
    // of the request's second resolve is not observable here; the run's
    // shape and scale are.
    let (seen, _) = bulk::run(&app, "no-cover-art", true);
    let s = bulk::summary(&seen);
    let r = s.research.clone().unwrap();
    assert_eq!((s.total, r.sent_for_research), (N, N), "{s:?}");
    let batch = r.batch_id.unwrap();
    let rows = bulk::rows(&app, "SELECT album_id, batch_id FROM delegated_work");
    assert_eq!(rows.len(), N);
    assert!(
        rows.iter()
            .all(|(_, b)| b.as_deref() == Some(batch.as_str()))
    );
    let summary = app.ops().jobs().research_batch(&batch).unwrap();
    assert_eq!(summary.summary.size, N as i64);
    assert_eq!(summary.items.len(), N);
    // Deferred publishing: a handful of relay events, not one per request.
    // The run publishes once per full page and once at its end. The app's
    // 30-second upkeep publishes what is pending too, so each time it ran
    // meanwhile it split one page in two: one more event per 30 seconds of
    // the run, which on a slow machine is more than one.
    let events = work.lock().unwrap().clone();
    let upkeep_runs = started.elapsed().as_secs() as usize / 30 + 1;
    let most = N.div_ceil(128) + upkeep_runs;
    assert!(events.len() <= most, "{} work events", events.len());
    assert!(events.iter().all(|ids| ids.len() <= 128));
    assert_eq!(events.iter().map(Vec::len).sum::<usize>(), N);
    assert_eq!(count(&names(&feed), "BulkBatchCompleted"), 1);
}

// ---------- bulk research over a partly settled tags fix ----------

/// The album whose only tags-out-of-sync trigger offline is its article-led
/// artist with no sort tags: the resolver settles it in full.
const LANTERNS: &str = "The Lanterns - Porchlight [FLAC]";

/// A checked library where The Lanterns also lack their genre: the sort tags
/// are settled, the genre is not.
fn lanterns_without_genre() -> (App, common::Scratch) {
    checked_after(
        |b| b,
        |lib| {
            for entry in std::fs::read_dir(lib.join(LANTERNS)).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_some_and(|e| e == "flac") {
                    let mut flac = musaic_tags::FlacFile::open(&path).unwrap();
                    flac.tags_mut().remove("GENRE");
                    flac.save().unwrap();
                }
            }
        },
    )
}

/// The Lanterns' album id and its open tags-out-of-sync finding.
fn lanterns_finding(app: &App) -> (String, i64) {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    conn.query_row(
        "SELECT a.id, f.id FROM albums a JOIN check_findings f ON f.album_id = a.id \
         WHERE a.dir_name = ?1 AND f.check_id = 'tags-out-of-sync' AND f.resolved_at IS NULL",
        [LANTERNS],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

fn album_text(app: &App, album: &str, column: &str) -> Option<String> {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    conn.query_row(
        &format!("SELECT {column} FROM albums WHERE id=?1"),
        [album],
        |r| r.get(0),
    )
    .unwrap()
}

fn progress_of(seen: &[QuickFixEvent], finding: i64) -> (QuickFixOutcome, String) {
    seen.iter()
        .find_map(|e| match e {
            QuickFixEvent::Progress {
                finding_id,
                outcome,
                message,
            } if *finding_id == finding => Some((*outcome, message.clone())),
            _ => None,
        })
        .expect("a progress item for the finding")
}

#[test]
fn bulk_research_writes_what_is_settled_and_requests_the_rest_once() {
    let (app, _s) = lanterns_without_genre();
    let (album, finding) = lanterns_finding(&app);
    assert_eq!(album_text(&app, &album, "album_artist_sort"), None);
    assert_eq!(album_text(&app, &album, "genre"), None);

    let (seen, _) = bulk::run(&app, "tags-out-of-sync", true);
    let (outcome, message) = progress_of(&seen, finding);
    assert_eq!(outcome, QuickFixOutcome::SentForResearch, "{message}");
    assert!(message.starts_with("Wrote "), "{message}");
    assert!(message.ends_with("Sent for research."), "{message}");
    // The settled field is written; the genre is left to the research.
    assert_eq!(
        album_text(&app, &album, "album_artist_sort").as_deref(),
        Some("Lanterns, The")
    );
    assert_eq!(album_text(&app, &album, "genre"), None);
    let s = bulk::summary(&seen);
    let r = s.research.clone().expect("research counts");
    assert_eq!((r.sent_for_research, r.already_requested), (1, 0), "{s:?}");
    let batch = r.batch_id.clone().expect("a batch");
    let rows = bulk::rows(&app, "SELECT album_id, batch_id FROM delegated_work");
    assert_eq!(rows, vec![(album.clone(), Some(batch))]);
    assert_eq!(app.ops().jobs().research_batches().unwrap().len(), 1);

    // A second run finds the genre still missing and joins the request.
    app.ops()
        .checks()
        .run("tags-out-of-sync", "all", None)
        .unwrap();
    let (_, finding) = lanterns_finding(&app);
    let (seen, _) = bulk::run(&app, "tags-out-of-sync", true);
    let (outcome, message) = progress_of(&seen, finding);
    assert_eq!(outcome, QuickFixOutcome::AlreadyRequested, "{message}");
    let r = bulk::summary(&seen).research.unwrap();
    assert_eq!((r.sent_for_research, r.already_requested), (0, 1));
    assert_eq!(
        r.batch_id, None,
        "a run that makes no request makes no batch"
    );
    assert_eq!(job_rows(&app), 1);
    assert_eq!(app.ops().jobs().research_batches().unwrap().len(), 1);
}

#[test]
fn bulk_research_off_writes_what_is_settled_and_requests_nothing() {
    let (app, _s) = lanterns_without_genre();
    let (album, finding) = lanterns_finding(&app);
    let (seen, _) = bulk::run(&app, "tags-out-of-sync", false);
    let (outcome, message) = progress_of(&seen, finding);
    assert_eq!(outcome, QuickFixOutcome::Fixed, "{message}");
    assert!(message.starts_with("Wrote "), "{message}");
    assert_eq!(
        album_text(&app, &album, "album_artist_sort").as_deref(),
        Some("Lanterns, The")
    );
    assert!(bulk::summary(&seen).research.is_none());
    assert_eq!(job_rows(&app), 0);
    assert!(app.ops().jobs().research_batches().unwrap().is_empty());
}

#[test]
fn bulk_research_over_a_fully_settled_tags_fix_requests_nothing() {
    let (app, _s) = checked();
    let (album, finding) = lanterns_finding(&app);
    let (seen, _) = bulk::run(&app, "tags-out-of-sync", true);
    let (outcome, message) = progress_of(&seen, finding);
    assert_eq!(outcome, QuickFixOutcome::Fixed, "{message}");
    assert_eq!(
        album_text(&app, &album, "album_artist_sort").as_deref(),
        Some("Lanterns, The")
    );
    let r = bulk::summary(&seen).research.unwrap();
    assert_eq!((r.sent_for_research, r.already_requested), (0, 0));
    assert_eq!(r.batch_id, None);
    assert_eq!(job_rows(&app), 0);
}

// ---------- three albums without a cover (spec 008) ----------

/// Every lookup finds the same verified cover; nothing else is known.
struct FindsACover;

impl musaic_services::check_fixes::FixSources for FindsACover {
    fn fingerprint_available(&self) -> bool {
        false
    }
    fn fingerprint_album(
        &self,
        _conn: &mut rusqlite::Connection,
        _album_id: &str,
        _album_path: &str,
    ) -> Result<
        Vec<musaic_services::check_fixes::Fingerprinted>,
        musaic_services::check_fixes::FingerprintFailure,
    > {
        Ok(Vec::new())
    }
    fn resolve_anchor(
        &self,
        _conn: &mut rusqlite::Connection,
        _album_id: &str,
    ) -> Result<Option<musaic_services::check_fixes::Anchor>, String> {
        Ok(None)
    }
    fn find_cover(
        &self,
        _conn: &mut rusqlite::Connection,
        _album_id: &str,
    ) -> musaic_services::check_fixes::CoverMatch {
        musaic_services::check_fixes::CoverMatch {
            confident: true,
            cover_url: Some("https://coverartarchive.org/release/synthetic/front".into()),
            cover_url_verified: true,
        }
    }
    fn find_tracklist(
        &self,
        _conn: &mut rusqlite::Connection,
        _album_id: &str,
    ) -> musaic_services::check_fixes::TracklistMatch {
        Default::default()
    }
}

/// Serves one image from the synthetic library for the cover host; every other
/// request fails as it does offline. Nothing leaves the process.
struct OneImage(Vec<u8>);

impl musaic_net::Transport for OneImage {
    fn send(
        &self,
        request: &musaic_net::Request,
    ) -> Result<musaic_net::Response, musaic_net::TransportError> {
        if request.host() != "coverartarchive.org" {
            return Err(musaic_net::TransportError::Dns {
                host: request.host().to_string(),
            });
        }
        Ok(musaic_net::Response {
            status: 200,
            headers: vec![("content-type".into(), "image/jpeg".into())],
            body: self.0.clone(),
        })
    }
}

/// Per album folder: every file's hash, the stored catalog match and the
/// research requests.
fn album_states(
    app: &App,
    lib: &std::path::Path,
    albums: &[&str],
) -> Vec<(
    std::collections::BTreeMap<std::path::PathBuf, String>,
    String,
    i64,
)> {
    let conn = musaic_db::open_connection(app.db_path()).unwrap();
    albums
        .iter()
        .map(|dir| {
            let (matched, requests) = conn
                .query_row(
                    "SELECT quote(mb_release_group_mbid)||quote(mb_release_mbid)||\
                     quote(mb_match_score), \
                     (SELECT COUNT(*) FROM delegated_work w WHERE w.album_id = a.id) \
                     FROM albums a WHERE dir_name = ?1",
                    [dir],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            (hashes(&lib.join(dir)), matched, requests)
        })
        .collect()
}

const COVERLESS: [&str; 3] = [
    "Aurora Fields - First Light [FLAC]",
    "Aurora Fields - Second Light [FLAC]",
    "Mono Harbor - Sorted [FLAC]",
];

/// Takes the embedded and folder cover off the albums of [`COVERLESS`].
fn strip_three_covers(lib: &std::path::Path) {
    for dir in COVERLESS {
        for entry in std::fs::read_dir(lib.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "flac") {
                let mut flac = musaic_tags::FlacFile::open(&path).unwrap();
                flac.clear_pictures();
                flac.save().unwrap();
            } else if path.extension().is_some_and(|e| e == "jpg") {
                std::fs::remove_file(path).unwrap();
            }
        }
    }
}

/// The app over a library with those three albums without a cover, with the
/// synthetic cover to find.
fn three_without_a_cover() -> (App, common::Scratch) {
    let image = std::fs::read(
        musaic_testdata::synthetic_library()
            .join("Aurora Fields - Folder Art [FLAC]")
            .join("folder.jpg"),
    )
    .expect("a synthetic cover");
    checked_after(
        |b| {
            b.fix_sources(Arc::new(FindsACover)).network(
                musaic_services::production::Network::Live(Arc::new(OneImage(image))),
            )
        },
        strip_three_covers,
    )
}

#[test]
fn a_bulk_run_of_three_albums_without_a_cover_needs_their_number() {
    const ALBUMS: [&str; 3] = COVERLESS;
    let (app, s) = three_without_a_cover();
    let lib = s.tmp.path().join("library");
    let findings = app
        .ops()
        .checks()
        .list_findings(&FindingsQuery {
            check_id: Some("no-cover-art".into()),
            ..FindingsQuery::default()
        })
        .unwrap();
    assert_eq!(findings.len(), 3, "{findings:?}");
    let before = album_states(&app, &lib, &ALBUMS);

    // A bulk run confirmed for another number changes nothing.
    for confirmed in [1, 2, 4] {
        let got = app.ops().fixes().quick_fix_all(
            "no-cover-art",
            BulkRun {
                research: true,
                confirmed,
            },
            &mut |_| Listening::Yes,
        );
        assert!(matches!(got, Err(OpError::Conflict { .. })), "{got:?}");
    }
    assert_eq!(album_states(&app, &lib, &ALBUMS), before);

    // An accepted run, confirmed for what is open, covers all three.
    app.ops()
        .fixes()
        .quick_fix_all(
            "no-cover-art",
            BulkRun {
                research: true,
                confirmed: 3,
            },
            &mut |_| Listening::Yes,
        )
        .unwrap();
    for (dir, state) in ALBUMS.iter().zip(album_states(&app, &lib, &ALBUMS)) {
        assert!(
            state.0.contains_key(&lib.join(dir).join("cover.jpg")),
            "{dir}"
        );
    }
}

// Spec 014: Manual refuses the several-album operations where they are carried out.

#[test]
fn manual_refuses_quick_fix_all_and_the_artist_sort_apply_and_changes_nothing() {
    let (app, s) = checked();
    let lib = s.tmp.path().join("library");
    let sort = finding_ids(&app, "inconsistent-artist-sort")[0];
    let open = finding_ids(&app, "tags-out-of-sync").len();
    app.ops().settings().set_cleanup_mode("manual").unwrap();
    eventually("the work guard released", || {
        app.gate().snapshot() == (0, false)
    });
    let files = snapshot(&lib);
    let jobs = job_rows(&app);
    let mut heard = 0;
    for research in [false, true] {
        let e = app
            .ops()
            .fixes()
            .quick_fix_all(
                "tags-out-of-sync",
                BulkRun {
                    research,
                    confirmed: open,
                },
                &mut |_| {
                    heard += 1;
                    Listening::Yes
                },
            )
            .unwrap_err();
        assert!(
            matches!(&e, OpError::Refused { code, .. } if code == "manual_mode"),
            "{e:?}"
        );
    }
    let e = app
        .ops()
        .fixes()
        .apply_cluster_sort(sort, "Sorted, Artist")
        .unwrap_err();
    assert!(
        matches!(&e, OpError::Refused { code, .. } if code == "manual_mode"),
        "{e:?}"
    );
    assert_eq!(heard, 0);
    assert_eq!(snapshot(&lib), files);
    assert_eq!(job_rows(&app), jobs);
}

#[test]
fn a_bulk_run_already_going_finishes_when_the_mode_changes() {
    let (app, _s) = checked();
    let open = finding_ids(&app, "tags-out-of-sync").len();
    let mut switched = false;
    let end = app
        .ops()
        .fixes()
        .quick_fix_all(
            "tags-out-of-sync",
            BulkRun {
                research: false,
                confirmed: open,
            },
            &mut |_| {
                if !std::mem::replace(&mut switched, true) {
                    app.ops().settings().set_cleanup_mode("manual").unwrap();
                }
                Listening::Yes
            },
        )
        .unwrap();
    assert!(switched);
    assert!(matches!(end, QuickFixEnd::Finished(_)), "{end:?}");
}

/// Every file under `root` with its bytes and modification time.
fn snapshot(root: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>, std::time::SystemTime)> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                let at = std::fs::metadata(&path).unwrap().modified().unwrap();
                out.push((path, bytes, at));
            }
        }
    }
    out.sort();
    out
}

/// Albums with a recorded lookup.
fn looked_up(s: &common::Scratch) -> std::collections::BTreeSet<String> {
    let c = musaic_db::open_connection(s.config.join("library.db")).unwrap();
    let mut stmt = c.prepare("SELECT album_id FROM local_attempts").unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn forget_lookups(s: &common::Scratch) {
    let c = musaic_db::open_connection(s.config.join("library.db")).unwrap();
    c.execute("DELETE FROM local_attempts", []).unwrap();
}

#[test]
fn a_single_fix_and_fix_all_with_research_leave_attempts() {
    let (app, s) = checked();
    let findings = finding_ids(&app, "unidentified-album");
    forget_lookups(&s);
    app.ops()
        .fixes()
        .fix("unidentified-album", findings[0], "")
        .unwrap();
    assert_eq!(looked_up(&s).len(), 1, "the single fix");
    forget_lookups(&s);
    app.ops()
        .fixes()
        .quick_fix_all(
            "unidentified-album",
            common::bulk_run(&app, "unidentified-album", true),
            &mut |_| Listening::Yes,
        )
        .unwrap();
    assert!(!looked_up(&s).is_empty(), "Fix all with research");
}

#[test]
fn a_check_run_leaves_an_attempt_for_each_album_it_looks_up() {
    let (app, s) = checked();
    forget_lookups(&s);
    let id = app.ops().library().list_albums(false).unwrap().albums[0]
        .id()
        .to_string();
    let c = musaic_db::open_connection(s.config.join("library.db")).unwrap();
    c.execute(
        "UPDATE albums SET mb_release_group_mbid = '11111111-1111-4111-8111-111111111111',
             mb_match_score = 100, mb_last_checked_at = '2030-01-01T00:00:00Z' WHERE id = ?1",
        [&id],
    )
    .unwrap();
    app.ops()
        .checks()
        .run("tags-out-of-sync", "all", None)
        .unwrap();
    assert!(looked_up(&s).contains(&id));
}

// An offline Fix all with research asks exactly as it did before attempts
// were recorded: the failed lookup does not stop the request.
#[test]
fn an_offline_fix_all_with_research_still_asks_about_every_unsettled_album() {
    let (app, _s) = checked();
    let n = finding_ids(&app, "unidentified-album").len();
    assert!(n > 0);
    app.ops()
        .fixes()
        .quick_fix_all(
            "unidentified-album",
            common::bulk_run(&app, "unidentified-album", true),
            &mut |_| Listening::Yes,
        )
        .unwrap();
    assert_eq!(job_rows(&app), i64::try_from(n).unwrap());
}
