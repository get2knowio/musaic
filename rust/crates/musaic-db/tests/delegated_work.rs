use std::sync::Barrier;

use musaic_db::delegated_work::{
    self as queue, Claim, Completion, Lease, List, NewWork, Progress, Refusal,
};
use musaic_db::{Db, Opened, open_connection};
use rusqlite::{Connection, params};

#[path = "support/delegation_schema.rs"]
mod delegation_schema;

const NOW: i64 = 10_000;
const OLD_EPOCH: &str = "old";
const CLAIM_MS: i64 = 5 * 60 * 1000;

fn db() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().unwrap();
    let (db, _) = Db::open_or_create(dir.path().join("library.db")).unwrap();
    (dir, db)
}

fn item(id: &str) -> NewWork<'_> {
    NewWork {
        id,
        group_id: "group",
        kind: "metadata.identify",
        album_id: "album",
        base_revision: "album-rev",
        input_json: "{}",
        input_digest: "input",
        max_attempts: queue::DEFAULT_MAX_ATTEMPTS,
    }
}

fn claim<'a>(id: &'a str, principal: &'a str, now: i64) -> Claim<'a> {
    Claim {
        work_id: id,
        principal_id: principal,
        idempotency_key: id,
        request_digest: "claim",
        lease_token_hash: principal,
        now,
    }
}

fn lease<'a>(reply: &queue::ClaimRow, id: &'a str, principal: &'a str, now: i64) -> Lease<'a> {
    Lease {
        work_id: id,
        principal_id: principal,
        claim_generation: reply.claim_generation,
        lease_token_hash: principal,
        now,
    }
}

fn completion() -> Completion<'static> {
    Completion {
        key: "complete",
        request_digest: "request",
        input_digest: "input",
        id: "result",
        digest: "result-digest",
        result_json: r#"{"outcome":"no_match"}"#,
        validation: "verified",
    }
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn upgrades_every_legacy_state_grouped_once_and_retains_raw_history() {
    let (dir, db) = db();
    let file = dir.path().join("library.db");
    let conn = db.connection();
    // The v23 and v24 tables arrived after this upgrade path; a v21 file
    // has none, and it still has the old job table v24 drops.
    conn.execute_batch(
        "DROP TABLE delegation_events; DROP TABLE delegation_event_state;
         DROP TABLE agent_host_observations; DROP TABLE research_history;
         DROP TABLE local_attempts;
         DROP TABLE cover_run_albums; DROP TABLE cover_runs;
             DROP TABLE automation_decisions; DROP TABLE automation_runs;
         DROP TABLE release_confirmations;
         DROP TABLE scan_dispatches;
         DROP TABLE scan_commit_albums; DROP TABLE scan_commits;
         ALTER TABLE check_runs DROP COLUMN unevaluated_json;
         ALTER TABLE albums DROP COLUMN mb_anchor_chosen;
         ALTER TABLE agent_pairings DROP COLUMN last_listened_at;",
    )
    .unwrap();
    for (_, name, _) in delegation_schema::OBJECTS
        .iter()
        .rev()
        .filter(|(ty, _, _)| *ty == "table")
    {
        conn.execute(&format!("DROP TABLE {name}"), []).unwrap();
    }
    conn.execute_batch(
        "DROP TABLE work_batches;
         CREATE TABLE ai_jobs (
             id TEXT PRIMARY KEY, album_id TEXT NOT NULL, album_path TEXT NOT NULL,
             album_title TEXT, job_type TEXT NOT NULL, hint TEXT NOT NULL DEFAULT '',
             status TEXT NOT NULL, result_json TEXT, error TEXT, acted_on_action TEXT,
             created_at TEXT NOT NULL, started_at TEXT, completed_at TEXT, acted_on_at TEXT,
             attach_cover INTEGER NOT NULL DEFAULT 1);",
    )
    .unwrap();
    conn.execute("UPDATE schema_version SET version=21", [])
        .unwrap();
    let legacy = [
        ("queued", "metadata", None, "queued"),
        ("running", "cover", None, "queued"),
        ("completed", "metadata+cover", None, "awaiting_review"),
        ("failed", "cover", None, "failed"),
        ("acted_on", "metadata", Some("applied"), "applied"),
        ("acted_on", "metadata", Some("discarded"), "discarded"),
    ];
    let created = "2026-11-22T14:00:00Z";
    let updated = "2026-11-22T14:01:00Z";
    for (id, (state, kind, action, _)) in legacy.iter().enumerate() {
        conn.execute(
            r#"INSERT INTO ai_jobs(id,album_id,album_path,job_type,status,acted_on_action,
              result_json,created_at,started_at,completed_at,acted_on_at)
             VALUES (?1,'album','/old/alb',?2,?3,?4,'{"old":true}',?5,?6,?6,?6)"#,
            params![id.to_string(), kind, state, action, created, updated],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO agent_pairings(id,name,scopes,secret_fingerprint,created_at)
         VALUES ('old-pairing','Previous assistant','[]','fingerprint',?1)",
        [created],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO agent_changes(id,pairing_id,proposal_id,album_id,created_at,state,before,outcome,after)
         VALUES ('old-change','old-pairing','old-proposal','album',?1,'applied','{}','{}','{}')",
        [created],
    ).unwrap();
    // Crash after migrating every row but before committing its schema version.
    conn.execute_batch(
        "CREATE TRIGGER migration_interrupt BEFORE UPDATE ON schema_version
         WHEN NEW.version=22 BEGIN SELECT RAISE(ABORT,'interrupted upgrade'); END;",
    )
    .unwrap();
    drop(db);
    assert!(
        Db::open(&file)
            .err()
            .unwrap()
            .to_string()
            .contains("interrupted upgrade")
    );
    let old = Connection::open(&file).unwrap();
    assert_eq!(count(&old, "ai_jobs"), 6);
    assert_eq!(
        old.query_row("SELECT version FROM schema_version", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        21
    );
    assert_eq!(
        old.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='delegated_work'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    old.execute_batch("DROP TRIGGER migration_interrupt;")
        .unwrap();
    drop(old);

    let (db, outcome) = Db::open(&file).unwrap();
    assert_eq!(
        outcome,
        Opened::Migrated {
            from: 21,
            backup: None
        }
    );
    let conn = db.connection();
    let change = musaic_db::agent::get_change(conn, "old-change")
        .unwrap()
        .unwrap();
    assert_eq!(change.pairing_id.as_deref(), Some("old-pairing"));
    assert_eq!(change.after.as_deref(), Some("{}"));
    let rows = queue::desktop_list(conn).unwrap();
    assert_eq!(rows.len(), 7);
    for (id, (_, _, _, expected)) in legacy.iter().enumerate() {
        let id = id.to_string();
        let child: Vec<_> = rows
            .iter()
            .filter(|w| w.legacy_job_id.as_deref() == Some(&id))
            .collect();
        assert_eq!(child.len(), if id == "2" { 2 } else { 1 });
        assert!(child.iter().all(|w| w.state == *expected
            && w.group_id == child[0].group_id
            && w.created_at == 1_795_356_000_000
            && w.updated_at == 1_795_356_060_000));
        assert_eq!(
            musaic_db::research_history::get(conn, &id)
                .unwrap()
                .unwrap()
                .result_json
                .as_deref(),
            Some(r#"{"old":true}"#)
        );
    }
    let group: Vec<_> = rows
        .iter()
        .filter(|w| w.legacy_job_id.as_deref() == Some("2"))
        .collect();
    assert_ne!(group[0].kind, group[1].kind);
    assert!(group.iter().all(|w| w.result_id.is_none()));
    assert_eq!(count(conn, "delegation_audit"), 7);
    assert_eq!(queue::outbox(conn, 20).unwrap().len(), 7);
    drop(db);
    let (reopened, outcome) = Db::open(&file).unwrap();
    assert_eq!(outcome, Opened::Current);
    assert_eq!(queue::desktop_list(reopened.connection()).unwrap(), rows);
}

#[test]
fn concurrent_claims_and_restarts_preserve_fencing_and_replay() {
    let (dir, db) = db();
    let file = dir.path().join("library.db");
    let conn = db.connection();
    queue::enqueue(conn, &[item("work")], NOW).unwrap();
    let duplicates = queue::enqueue(conn, &[item("duplicate")], NOW).unwrap();
    assert_eq!(duplicates[0].id, "work");
    let barrier = Barrier::new(2);
    let (a, b) = std::thread::scope(|s| {
        let race = |principal| {
            let conn = open_connection(&file).unwrap();
            barrier.wait();
            queue::claim(&conn, claim("work", principal, NOW)).unwrap()
        };
        let first = s.spawn(move || race("alpha"));
        let second = s.spawn(move || race("beta"));
        (first.join().unwrap(), second.join().unwrap())
    });
    let (winner, loser, first) = match (a, b) {
        (Ok(a), Err(Refusal::AlreadyClaimed)) => ("alpha", "beta", a),
        (Err(Refusal::AlreadyClaimed), Ok(b)) => ("beta", "alpha", b),
        other => panic!("unexpected claim outcomes {other:?}"),
    };
    assert_eq!(first.lease_expires_at, NOW + CLAIM_MS);
    assert!(
        queue::list(
            conn,
            List {
                principal_id: loser,
                state: None,
                kind: None,
                batch_id: None,
                after: None,
                limit: 10
            }
        )
        .unwrap()
        .is_empty()
    );
    assert_eq!(
        queue::claim(conn, claim("work", winner, NOW + 1))
            .unwrap()
            .unwrap(),
        first
    );
    assert_eq!(
        queue::renew(conn, lease(&first, "work", loser, NOW + 1)).unwrap(),
        Err(Refusal::NotFound)
    );
    drop(db);
    let (db, _) = Db::open(&file).unwrap();
    let conn = db.connection();
    let old = lease(&first, "work", winner, NOW + CLAIM_MS);
    assert_eq!(queue::renew(conn, old).unwrap(), Err(Refusal::LeaseExpired));
    assert_eq!(queue::expire(conn, NOW + CLAIM_MS).unwrap(), ["work"]);
    assert_eq!(queue::renew(conn, old).unwrap(), Err(Refusal::LeaseExpired));
    let second = queue::claim(conn, claim("work", loser, NOW + CLAIM_MS))
        .unwrap()
        .unwrap();
    assert!(second.claim_generation > first.claim_generation);
    assert_eq!(
        queue::complete(conn, old, completion()).unwrap(),
        Err(Refusal::StaleGeneration)
    );
    let current = lease(&second, "work", loser, NOW + CLAIM_MS + 1);
    let running = queue::progress(
        conn,
        current,
        Progress {
            sequence: 3,
            stage: "research",
            completed: Some(2),
            total: Some(3),
            message: None,
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(running.state, "running");
    assert_eq!(
        queue::progress(
            conn,
            current,
            Progress {
                sequence: 2,
                stage: "old",
                completed: None,
                total: None,
                message: None
            }
        )
        .unwrap()
        .unwrap(),
        running
    );
    let outcome = queue::complete(conn, current, completion())
        .unwrap()
        .unwrap();
    assert_eq!(outcome.state, "awaiting_review");
    assert!(outcome.lease_expires_at.is_none());
    drop(db);
    let (db, _) = Db::open(&file).unwrap();
    let conn = db.connection();
    assert_eq!(
        queue::complete(conn, current, completion())
            .unwrap()
            .unwrap(),
        outcome
    );
    assert_eq!(
        queue::complete(
            conn,
            current,
            Completion {
                request_digest: "changed",
                ..completion()
            }
        )
        .unwrap(),
        Err(Refusal::IdempotencyConflict)
    );
    assert_eq!(count(conn, "work_results"), 1);
    assert_eq!(
        queue::enqueue(conn, &[item("third")], NOW).unwrap()[0].id,
        "work"
    );
}

#[test]
fn failed_writes_rollback_the_whole_transition_and_unsent_outbox() {
    let (_dir, db) = db();
    let c = db.connection();
    c.execute_batch(
        "CREATE TRIGGER abort_outbox BEFORE INSERT ON delegation_outbox
      BEGIN SELECT RAISE(ABORT,'crash after audit'); END;",
    )
    .unwrap();
    assert!(queue::enqueue(c, &[item("one")], NOW).is_err());
    for table in ["delegated_work", "delegation_audit", "delegation_outbox"] {
        assert_eq!(count(c, table), 0);
    }
    c.execute_batch("DROP TRIGGER abort_outbox;").unwrap();
    queue::enqueue(c, &[item("one")], NOW).unwrap();
    c.execute_batch(
        "CREATE TRIGGER abort_replay BEFORE INSERT ON work_replays
      BEGIN SELECT RAISE(ABORT,'crash before replay'); END;",
    )
    .unwrap();
    assert!(queue::claim(c, claim("one", "owner", NOW)).is_err());
    assert_eq!(queue::get(c, "one").unwrap().unwrap().state, "queued");
    assert_eq!(count(c, "work_attempts"), 0);
    assert_eq!(count(c, "delegation_outbox"), 1);
    c.execute_batch("DROP TRIGGER abort_replay;").unwrap();
    let reply = queue::claim(c, claim("one", "owner", NOW))
        .unwrap()
        .unwrap();
    c.execute_batch(
        "CREATE TRIGGER abort_replay BEFORE INSERT ON work_replays WHEN NEW.operation='complete'
      BEGIN SELECT RAISE(ABORT,'crash after result'); END;",
    )
    .unwrap();
    assert!(queue::complete(c, lease(&reply, "one", "owner", NOW), completion()).is_err());
    assert_eq!(queue::get(c, "one").unwrap().unwrap().state, "claimed");
    assert_eq!(count(c, "work_results"), 0);
    assert_eq!(count(c, "delegation_outbox"), 2);
}

#[test]
fn retry_budget_and_epoch_invalidation_survive_root_changes() {
    let (_dir, db) = db();
    let c = db.connection();
    c.execute("UPDATE library_epoch SET epoch=?1", [OLD_EPOCH])
        .unwrap();
    assert!(!queue::sync_root(c, Some("/old"), NOW).unwrap());
    let mut work = item("one");
    work.max_attempts = 2;
    queue::enqueue(c, &[work], NOW).unwrap();
    let first = queue::claim(c, claim("one", "owner", NOW))
        .unwrap()
        .unwrap();
    let next = queue::fail(
        c,
        lease(&first, "one", "owner", NOW),
        "unavailable",
        "later",
        true,
    )
    .unwrap()
    .unwrap();
    assert_eq!(next.state, "queued");
    assert_eq!(
        queue::claim(
            c,
            Claim {
                idempotency_key: "next",
                ..claim("one", "owner", NOW)
            }
        )
        .unwrap(),
        Err(Refusal::RateLimited)
    );
    let second = queue::claim(
        c,
        Claim {
            idempotency_key: "next",
            ..claim("one", "owner", next.available_at)
        },
    )
    .unwrap()
    .unwrap();
    let failed = queue::release(c, lease(&second, "one", "owner", next.available_at), "done")
        .unwrap()
        .unwrap();
    assert_eq!(failed.state, "failed");
    assert_eq!(
        queue::retry(c, "one", failed.revision, next.available_at)
            .unwrap()
            .unwrap()
            .attempts,
        0
    );
    let third = queue::claim(
        c,
        Claim {
            idempotency_key: "third",
            ..claim("one", "owner", next.available_at)
        },
    )
    .unwrap()
    .unwrap();
    assert!(queue::sync_root(c, Some("/new"), next.available_at).unwrap());
    assert_eq!(
        queue::check_lease(c, lease(&third, "one", "owner", next.available_at)).unwrap(),
        Err(Refusal::StaleContext)
    );
    assert!(
        queue::claim_replay(c, "owner", "third", "claim")
            .unwrap()
            .unwrap()
            .is_none()
    );
    let rows = queue::outbox(c, 100).unwrap();
    assert_eq!(rows.len(), 1);
    assert_ne!(rows[0].library_epoch, OLD_EPOCH);
    let newer = queue::enqueue(c, &[item("new")], NOW).unwrap();
    assert_ne!(newer[0].library_epoch, OLD_EPOCH);
    queue::ack_outbox(c, OLD_EPOCH, i64::MAX).unwrap();
    assert_eq!(queue::outbox(c, 100).unwrap().len(), 2);
}

#[test]
fn review_reservation_is_single_use_and_interruption_never_replays_writes() {
    let (_dir, db) = db();
    let c = db.connection();
    queue::enqueue(c, &[item("one")], NOW).unwrap();
    let reply = queue::claim(c, claim("one", "owner", NOW))
        .unwrap()
        .unwrap();
    let result = queue::complete(
        c,
        lease(&reply, "one", "owner", NOW),
        Completion {
            validation: "pending",
            ..completion()
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        queue::reserve_review(c, "one", "result-digest", result.revision, NOW).unwrap(),
        Err(Refusal::InvalidResult)
    );
    let result = queue::set_verification(c, "one", "result-digest", "verified", NOW)
        .unwrap()
        .unwrap();
    let reserved = queue::reserve_review(c, "one", "result-digest", result.revision, NOW)
        .unwrap()
        .unwrap();
    assert!(reserved.review_reserved);
    assert_eq!(
        queue::reserve_review(c, "one", "result-digest", result.revision, NOW).unwrap(),
        Err(Refusal::StaleContext)
    );
    assert_eq!(
        queue::discard(c, "one", Some("result-digest"), reserved.revision, NOW).unwrap(),
        Err(Refusal::StaleContext)
    );
    queue::recover_reserved(c, NOW + 1).unwrap();
    let interrupted = queue::get(c, "one").unwrap().unwrap();
    assert_eq!(interrupted.state, "failed");
    assert!(interrupted.last_error.unwrap().contains("check_backup"));
    assert_eq!(count(c, "work_results"), 1);
}

#[test]
fn concurrent_enqueues_share_the_only_unresolved_row() {
    let (dir, db) = db();
    let file = dir.path().join("library.db");
    let barrier = Barrier::new(2);
    let (one, two) = std::thread::scope(|scope| {
        let enqueue = |id| {
            let c = open_connection(&file).unwrap();
            barrier.wait();
            queue::enqueue(&c, &[item(id)], NOW).unwrap().remove(0)
        };
        let first = scope.spawn(move || enqueue("first"));
        let second = scope.spawn(move || enqueue("second"));
        (first.join().unwrap(), second.join().unwrap())
    });
    assert_eq!(one, two);
    assert_eq!(count(db.connection(), "delegated_work"), 1);
    assert_eq!(count(db.connection(), "delegation_outbox"), 1);
}

#[test]
fn restore_rotates_the_epoch_before_publishing_the_database() {
    use std::time::{Duration, UNIX_EPOCH};

    let (dir, db) = db();
    let snapshot_dir = dir.path().join("snapshots");
    let conn = db.connection();
    let old = queue::epoch(conn).unwrap();
    queue::sync_root(conn, Some("/synthetic"), NOW).unwrap();
    queue::enqueue(conn, &[item("work")], NOW).unwrap();
    let claim = queue::claim(conn, claim("work", "owner", NOW))
        .unwrap()
        .unwrap();
    let now = UNIX_EPOCH + Duration::from_millis(NOW as u64);
    let snapshot =
        musaic_db::backup::create_snapshot(&db, &snapshot_dir, 0, "fixture", now).unwrap();
    let (db, _) =
        musaic_db::backup::restore_from(db, &snapshot_dir.join(snapshot.filename), "restored", now)
            .unwrap();
    let conn = db.connection();
    let current = queue::epoch(conn).unwrap();
    assert_ne!(old, current);
    assert!(!queue::sync_root(conn, Some("/synthetic"), NOW).unwrap());
    assert_eq!(
        queue::check_lease(conn, lease(&claim, "work", "owner", NOW)).unwrap(),
        Err(Refusal::StaleContext)
    );
    assert_eq!(
        queue::get(conn, "work").unwrap().unwrap().state,
        "cancelled"
    );
    let outbox = queue::outbox(conn, 100).unwrap();
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].library_epoch, current);
    assert_eq!(outbox[0].work_id, None);
}

#[test]
fn a_context_change_refuses_the_transaction_but_does_not_override_replay() {
    let (_dir, db) = db();
    let c = db.connection();
    queue::enqueue(c, &[item("work")], NOW).unwrap();
    assert_eq!(
        queue::claim_with_context(c, claim("work", "owner", NOW), |_, _| Ok(
            queue::Context::Unknown
        ))
        .unwrap(),
        Err(Refusal::StaleContext),
    );
    assert_eq!(count(c, "work_attempts"), 0);
    let first = queue::claim(c, claim("work", "owner", NOW))
        .unwrap()
        .unwrap();
    let lease = lease(&first, "work", "owner", NOW);
    assert_eq!(
        queue::complete_with_context(c, lease, completion(), |_, _| Ok(queue::Context::Unknown))
            .unwrap(),
        Err(Refusal::StaleContext),
    );
    assert_eq!(count(c, "work_results"), 0);
    let complete = queue::complete(c, lease, completion()).unwrap().unwrap();
    assert_eq!(
        queue::complete_with_context(c, lease, completion(), |_, _| Ok(queue::Context::Unknown))
            .unwrap()
            .unwrap(),
        complete,
    );
}

#[test]
fn combined_enqueue_adopts_separate_claimed_children_under_one_card() {
    let (_dir, db) = db();
    let conn = db.connection();
    let metadata = NewWork {
        group_id: "metadata-card",
        ..item("metadata")
    };
    let cover = NewWork {
        group_id: "cover-card",
        kind: "cover.research",
        ..item("cover")
    };
    queue::enqueue(conn, &[metadata], NOW).unwrap();
    queue::enqueue(conn, &[cover], NOW + 1).unwrap();
    let cover_claim = queue::claim(conn, claim("cover", "assistant", NOW + 2))
        .unwrap()
        .unwrap();
    let combined = queue::enqueue(
        conn,
        &[
            NewWork {
                group_id: "new-card",
                ..item("new-metadata")
            },
            NewWork {
                group_id: "new-card",
                kind: "cover.research",
                ..item("new-cover")
            },
        ],
        NOW + 3,
    )
    .unwrap();
    assert_eq!(
        combined.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["metadata", "cover"]
    );
    assert!(combined.iter().all(|r| r.group_id == "metadata-card"));
    assert_eq!(count(conn, "delegated_work"), 2);
    assert_eq!(
        musaic_db::research_jobs::group(conn, "cover-card")
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        musaic_db::research_jobs::group(conn, "metadata-card")
            .unwrap()
            .len(),
        2
    );
    assert!(
        queue::check_lease(conn, lease(&cover_claim, "cover", "assistant", NOW + 4))
            .unwrap()
            .is_ok()
    );
}

// ---------- batches, multi-item claim and renew (spec 006) ----------

struct Owned {
    id: String,
    album: String,
    digest: String,
}

fn owned(id: &str) -> Owned {
    Owned {
        id: id.to_owned(),
        album: format!("album-{id}"),
        digest: format!("input-{id}"),
    }
}

fn new_work<'a>(o: &'a Owned, kind: &'a str) -> NewWork<'a> {
    NewWork {
        id: &o.id,
        group_id: &o.id,
        kind,
        album_id: &o.album,
        base_revision: "album-rev",
        input_json: "{}",
        input_digest: &o.digest,
        max_attempts: queue::DEFAULT_MAX_ATTEMPTS,
    }
}

const BATCH: &str = "6f0c2a3e-1b2c-4d5e-8f90-0123456789ab";
const OTHER_BATCH: &str = "7a1d3b4f-2c3d-4e5f-9a01-123456789abc";

fn batch(id: &str) -> queue::NewBatch<'_> {
    queue::NewBatch {
        id,
        origin: queue::BatchOrigin::FixAll,
        check_id: Some("unidentified-album"),
        scan_id: None,
        started_at: NOW - 5,
    }
}

/// `n` queued, hydrated items `prefix-0 ..`, one per album, in `batch_id`
/// (or none), created one millisecond apart.
fn seed(
    conn: &Connection,
    prefix: &str,
    n: usize,
    batch_id: Option<&str>,
    kind: &str,
) -> Vec<String> {
    (0..n)
        .map(|i| {
            let o = owned(&format!("{prefix}-{i:04}"));
            let w = new_work(&o, kind);
            let now = NOW + i as i64;
            match batch_id {
                Some(b) => queue::enqueue_batched(conn, &[w], &batch(b), now).unwrap(),
                None => queue::enqueue(conn, &[w], now).unwrap(),
            };
            o.id
        })
        .collect()
}

fn many<'a>(principal: &'a str, key: &'a str, digest: &'a str, max: i64) -> queue::ClaimMany<'a> {
    queue::ClaimMany {
        principal_id: principal,
        idempotency_key: key,
        request_digest: digest,
        batch_id: None,
        kind: None,
        max,
        now: NOW + 10_000,
    }
}

fn claim_many(conn: &Connection, c: queue::ClaimMany<'_>) -> Result<Vec<String>, Refusal> {
    let principal = c.principal_id.to_owned();
    queue::claim_many_with_context(
        conn,
        c,
        |_| principal.clone(),
        |_, _| Ok(queue::Context::Current),
    )
    .unwrap()
    .map(|r| r.claims.into_iter().map(|c| c.work_id).collect())
}

#[test]
fn claim_many_wins_what_is_eligible_and_fewer_is_not_an_error() {
    let (_dir, db) = db();
    let c = db.connection();
    let ids = seed(c, "w", 3, Some(BATCH), "metadata.identify");
    let won = claim_many(c, many("agent", "burst-0001", "d1", 25)).unwrap();
    assert_eq!(won, ids, "oldest first, all three of the 25 asked for");
    for id in &ids {
        let row = queue::get(c, id).unwrap().unwrap();
        assert_eq!(row.state, "claimed");
        assert_eq!(row.principal_id.as_deref(), Some("agent"));
        assert_eq!(row.batch_id.as_deref(), Some(BATCH));
    }
    assert_eq!(count(c, "work_attempts"), 3);
    // Nothing left: an empty answer, never an error.
    assert!(
        claim_many(c, many("agent", "burst-0002", "d2", 25))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn claim_many_skips_stale_items_and_honours_the_filters() {
    let (_dir, db) = db();
    let c = db.connection();
    let batched = seed(c, "b", 4, Some(BATCH), "metadata.identify");
    let other = seed(c, "o", 2, Some(OTHER_BATCH), "metadata.identify");
    let covers = seed(c, "c", 2, Some(BATCH), "cover.research");
    let loose = seed(c, "l", 2, None, "metadata.identify");
    // An unhydrated item is never eligible.
    c.execute(
        "UPDATE delegated_work SET base_revision='' WHERE id=?1",
        [&batched[3]],
    )
    .unwrap();

    // The item whose album changed is skipped, ends as cancelled and does not
    // hide the ones after it (spec 017).
    let stale = batched[0].clone();
    let got = queue::claim_many_with_context(
        c,
        queue::ClaimMany {
            batch_id: Some(BATCH),
            kind: Some("metadata.identify"),
            ..many("agent", "filter-0001", "f1", 25)
        },
        |_| "agent".into(),
        |_, row| {
            Ok(if row.id == stale {
                queue::Context::Changed
            } else {
                queue::Context::Current
            })
        },
    )
    .unwrap()
    .unwrap();
    let won: Vec<_> = got.claims.iter().map(|c| c.work_id.clone()).collect();
    assert_eq!(won, vec![batched[1].clone(), batched[2].clone()]);
    let ended = queue::get(c, &stale).unwrap().unwrap();
    assert_eq!(
        (ended.state.as_str(), ended.last_error.as_deref()),
        ("cancelled", Some("stale_context"))
    );
    for id in other.iter().chain(&covers).chain(&loose) {
        assert_eq!(queue::get(c, id).unwrap().unwrap().state, "queued", "{id}");
    }
    // Kind alone reaches every batch and the unbatched queue; max bounds it.
    let won = claim_many(
        c,
        queue::ClaimMany {
            kind: Some("cover.research"),
            ..many("agent", "filter-0002", "f2", 1)
        },
    )
    .unwrap();
    assert_eq!(won, vec![covers[0].clone()]);
    // An unknown batch: nothing, not an error.
    let won = claim_many(
        c,
        queue::ClaimMany {
            batch_id: Some("00000000-0000-4000-8000-000000000000"),
            ..many("agent", "filter-0003", "f3", 25)
        },
    )
    .unwrap();
    assert!(won.is_empty());
}

#[test]
fn claim_many_replays_its_answer_and_refuses_a_changed_input() {
    let (_dir, db) = db();
    let c = db.connection();
    seed(c, "w", 5, Some(BATCH), "metadata.identify");
    let first = queue::claim_many_with_context(
        c,
        many("agent", "replay-0001", "digest-a", 3),
        |id| format!("hash-{id}"),
        |_, _| Ok(queue::Context::Current),
    )
    .unwrap()
    .unwrap();
    assert_eq!(first.claims.len(), 3);
    let again = queue::claim_many_with_context(
        c,
        many("agent", "replay-0001", "digest-a", 3),
        |_| panic!("a replay derives no new lease"),
        |_, _| Ok(queue::Context::Current),
    )
    .unwrap()
    .unwrap();
    assert_eq!(again, first, "same ids, generations and expiries");
    // The saved answer holds no token or verifier.
    let saved: String = c
        .query_row(
            "SELECT response_json FROM work_replays WHERE operation='claim_many'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!saved.contains("hash-"), "{saved}");
    assert_eq!(
        claim_many(c, many("agent", "replay-0001", "digest-b", 3)),
        Err(Refusal::IdempotencyConflict)
    );
    // Another principal's key space is its own.
    assert_eq!(
        claim_many(c, many("other", "replay-0001", "digest-b", 3))
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn racing_claim_many_never_holds_an_item_twice() {
    let (dir, db) = db();
    let file = dir.path().join("library.db");
    let ids = seed(db.connection(), "r", 40, Some(BATCH), "metadata.identify");
    let barrier = Barrier::new(2);
    let won: Vec<Vec<String>> = std::thread::scope(|scope| {
        let run = |principal: &'static str| {
            let conn = open_connection(&file).unwrap();
            let barrier = &barrier;
            move || {
                barrier.wait();
                let mut all = Vec::new();
                for round in 0..4 {
                    let key = format!("race-{principal}-{round}");
                    all.extend(claim_many(&conn, many(principal, &key, &key, 25)).unwrap());
                }
                all
            }
        };
        let a = scope.spawn(run("alpha"));
        let b = scope.spawn(run("beta"));
        vec![a.join().unwrap(), b.join().unwrap()]
    });
    let mut every: Vec<String> = won.concat();
    every.sort();
    let before = every.len();
    every.dedup();
    assert_eq!(before, every.len(), "an item was claimed twice");
    assert_eq!(every.len(), ids.len());
}

#[test]
fn an_epoch_rotation_leaves_nothing_to_claim_and_refuses_the_old_batch() {
    let (_dir, db) = db();
    let c = db.connection();
    seed(c, "w", 3, Some(BATCH), "metadata.identify");
    queue::rotate_epoch(c, Some("/elsewhere"), NOW + 1).unwrap();
    assert!(
        claim_many(c, many("agent", "epoch-0001", "e", 25))
            .unwrap()
            .is_empty()
    );
    let cancelled: i64 = c
        .query_row(
            "SELECT count(*) FROM delegated_work WHERE batch_id=?1 AND state='cancelled'",
            [BATCH],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(cancelled, 3);
    // The batch belongs to the old epoch: a new request cannot join it.
    let o = owned("late");
    let refused = queue::enqueue_batched(
        c,
        &[new_work(&o, "metadata.identify")],
        &batch(BATCH),
        NOW + 2,
    );
    assert!(matches!(refused, Err(musaic_db::Error::ForeignBatch(_))));
    assert!(queue::get(c, "late").unwrap().is_none());
    // Still listed, with its items in their (invalidated) state.
    let listed = queue::batch(c, BATCH).unwrap().unwrap();
    assert_eq!(listed.count("cancelled"), 3);
}

#[test]
fn renew_many_renews_each_lease_on_its_own() {
    let (_dir, db) = db();
    let c = db.connection();
    let ids = seed(c, "w", 3, Some(BATCH), "metadata.identify");
    let claimed = queue::claim_many_with_context(
        c,
        many("agent", "renew-0001", "r", 25),
        |_| "agent".into(),
        |_, _| Ok(queue::Context::Current),
    )
    .unwrap()
    .unwrap();
    let at = NOW + 10_000 + 1_000;
    let mut leases: Vec<Lease<'_>> = claimed
        .claims
        .iter()
        .map(|r| lease(r, &r.work_id, "agent", at))
        .collect();
    leases[1].lease_token_hash = "someone-else";
    leases[2].claim_generation += 1;
    let stale = ids[0].clone();
    let answers = queue::renew_many(c, &leases, |_, row| {
        Ok(if row.id == stale {
            queue::Context::Changed
        } else {
            queue::Context::Current
        })
    })
    .unwrap();
    assert_eq!(answers[0], Err(Refusal::StaleContext));
    assert_eq!(answers[1], Err(Refusal::NotFound));
    assert_eq!(answers[2], Err(Refusal::StaleGeneration));
    let ok = queue::renew_many(c, &leases[..1], |_, _| Ok(queue::Context::Current)).unwrap();
    assert_eq!(ok, vec![Ok(at + CLAIM_MS)]);
    assert_eq!(
        queue::get(c, &ids[0]).unwrap().unwrap().lease_expires_at,
        Some(at + CLAIM_MS)
    );
    // An expired lease is refused as expired.
    let late = Lease {
        now: at + 2 * CLAIM_MS,
        ..leases[0]
    };
    let answers = queue::renew_many(c, &[late], |_, _| Ok(queue::Context::Current)).unwrap();
    assert_eq!(answers, vec![Err(Refusal::LeaseExpired)]);
}

#[test]
fn the_list_filters_by_batch_and_single_claims_still_work_on_batched_items() {
    let (_dir, db) = db();
    let c = db.connection();
    let batched = seed(c, "b", 2, Some(BATCH), "metadata.identify");
    seed(c, "l", 2, None, "metadata.identify");
    let listed = queue::list(
        c,
        List {
            principal_id: "agent",
            state: None,
            kind: None,
            batch_id: Some(BATCH),
            after: None,
            limit: 100,
        },
    )
    .unwrap();
    let mut got: Vec<_> = listed.iter().map(|r| r.id.clone()).collect();
    got.sort();
    assert_eq!(got, batched);
    let all = queue::list(
        c,
        List {
            principal_id: "agent",
            state: None,
            kind: None,
            batch_id: None,
            after: None,
            limit: 100,
        },
    )
    .unwrap();
    assert_eq!(all.len(), 4);
    // FR-035: the single-item claim is unchanged for a batched item.
    let reply = queue::claim(c, claim(&batched[0], "agent", NOW + 100))
        .unwrap()
        .unwrap();
    assert_eq!(reply.work_id, batched[0]);
}

#[test]
fn batch_ids_stay_on_event_rows_after_clear_and_clear_drops_the_batch_and_its_replays() {
    let (_dir, db) = db();
    let c = db.connection();
    let ids = seed(c, "w", 2, Some(BATCH), "metadata.identify");
    let won = claim_many(c, many("agent", "clear-0001", "c", 1)).unwrap();
    assert_eq!(won.len(), 1);
    assert_eq!(
        queue::cancel_batch(c, BATCH, NOW + 20_000).unwrap(),
        Some(2)
    );
    let epoch = queue::epoch(c).unwrap();
    let before = musaic_db::delegation_events::page(c, &epoch, 0, &[], &[], 100).unwrap();
    assert!(before.iter().all(|e| e.batch_id.as_deref() == Some(BATCH)));
    assert_eq!(count(c, "work_replays"), 1);

    let removed =
        musaic_db::research_jobs::clear(c, &["failed".to_string()], NOW + 30_000).unwrap();
    assert_eq!(removed, 2);
    for id in &ids {
        assert!(queue::get(c, id).unwrap().is_none());
    }
    assert_eq!(
        count(c, "work_replays"),
        0,
        "the multi-item claim's answer goes too"
    );
    assert!(queue::batch(c, BATCH).unwrap().is_none());
    assert_eq!(count(c, "work_batches"), 0);
    let after = musaic_db::delegation_events::page(c, &epoch, 0, &[], &[], 100).unwrap();
    assert_eq!(after.len(), before.len());
    assert!(after.iter().all(|e| e.batch_id.as_deref() == Some(BATCH)));
}

#[test]
fn a_batch_counts_its_items_and_cancel_leaves_review_alone() {
    let (_dir, db) = db();
    let c = db.connection();
    let ids = seed(c, "w", 4, Some(BATCH), "metadata.identify");
    // One awaiting review, one claimed, two queued.
    queue::claim(c, claim(&ids[0], "agent", NOW + 100))
        .unwrap()
        .unwrap();
    c.execute(
        "UPDATE delegated_work SET state='awaiting_review', lease_token_hash=NULL,
           lease_expires_at=NULL WHERE id=?1",
        [&ids[0]],
    )
    .unwrap();
    queue::claim(c, claim(&ids[1], "agent", NOW + 100))
        .unwrap()
        .unwrap();
    let b = queue::batch(c, BATCH).unwrap().unwrap();
    assert_eq!(b.check_id.as_deref(), Some("unidentified-album"));
    assert_eq!(b.started_at, NOW - 5);
    assert_eq!(b.finished_at, None);
    assert_eq!(b.size(), 4);
    assert_eq!(
        (
            b.count("awaiting_review"),
            b.count("claimed"),
            b.count("queued")
        ),
        (1, 1, 2)
    );
    assert_eq!(queue::cancel_batch(c, BATCH, NOW + 200).unwrap(), Some(3));
    let b = queue::batch(c, BATCH).unwrap().unwrap();
    assert_eq!((b.count("awaiting_review"), b.count("cancelled")), (1, 3));
    assert_eq!(queue::cancel_batch(c, OTHER_BATCH, NOW).unwrap(), None);
    queue::finish_batch(c, BATCH, NOW + 300).unwrap();
    assert_eq!(
        queue::batch(c, BATCH).unwrap().unwrap().finished_at,
        Some(NOW + 300)
    );
    assert_eq!(queue::batches(c).unwrap().len(), 1);
    assert_eq!(queue::batch_items(c, BATCH).unwrap().len(), 4);
}

// ---------- research all (spec 015): insert-only enqueue and batch origin ----------

fn research(id: &str) -> queue::NewBatch<'_> {
    queue::NewBatch {
        id,
        origin: queue::BatchOrigin::ResearchAll,
        check_id: None,
        scan_id: None,
        started_at: NOW - 5,
    }
}

fn epoch(conn: &Connection) -> String {
    queue::epoch(conn).unwrap()
}

#[test]
fn the_insert_only_enqueue_reuses_an_unresolved_request_of_the_album_and_kind() {
    let (_dir, db) = db();
    let c = db.connection();
    let e = epoch(c);
    let first = NewWork {
        input_json: r#"{"hint":"one"}"#,
        input_digest: "one",
        group_id: "g1",
        ..item("w1")
    };
    assert_eq!(
        queue::enqueue_new(c, &first, &research(BATCH), &e, Some("digest"), None, NOW).unwrap(),
        queue::Inserted::Queued
    );
    // Another hint, batch and group: the same album and kind is one request.
    let second = NewWork {
        input_json: r#"{"hint":"two"}"#,
        input_digest: "two",
        group_id: "g2",
        ..item("w2")
    };
    assert_eq!(
        queue::enqueue_new(
            c,
            &second,
            &research(OTHER_BATCH),
            &e,
            Some("digest"),
            None,
            NOW + 1
        )
        .unwrap(),
        queue::Inserted::AlreadyRequested
    );
    let kept = queue::get(c, "w1").unwrap().unwrap();
    assert_eq!(kept.batch_id.as_deref(), Some(BATCH));
    assert_eq!(kept.group_id, "g1");
    assert_eq!(kept.input_json, r#"{"hint":"one"}"#);
    let digest: String = c
        .query_row("SELECT attempt_digest FROM delegated_work", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(digest, "digest");
    // Another kind is another request.
    let cover = NewWork {
        kind: "cover.research",
        group_id: "g3",
        ..item("w3")
    };
    assert_eq!(
        queue::enqueue_new(c, &cover, &research(BATCH), &e, None, None, NOW + 2).unwrap(),
        queue::Inserted::Queued
    );
    assert_eq!(count(c, "delegated_work"), 2);
    // The run that made nothing made no batch.
    assert_eq!(count(c, "work_batches"), 1);
    assert_eq!(count(c, "delegation_audit"), 2);
    assert_eq!(count(c, "delegation_outbox"), 2);
    assert_eq!(count(c, "delegation_events"), 2);
    let row = queue::batch(c, BATCH).unwrap().unwrap();
    assert_eq!(row.origin, queue::BatchOrigin::ResearchAll);
    assert_eq!(row.check_id, None);
    assert_eq!(row.size(), 2);
}

#[test]
fn the_insert_only_enqueue_refuses_another_epoch_and_writes_nothing() {
    let (_dir, db) = db();
    let c = db.connection();
    assert_eq!(
        queue::enqueue_new(c, &item("w"), &research(BATCH), "another", None, None, NOW).unwrap(),
        queue::Inserted::OtherEpoch
    );
    for table in [
        "delegated_work",
        "work_batches",
        "delegation_audit",
        "delegation_outbox",
        "delegation_events",
    ] {
        assert_eq!(count(c, table), 0, "{table}");
    }
}

#[test]
fn two_connections_leave_one_unresolved_request_per_album_and_kind() {
    let (dir, db) = db();
    let file = dir.path().join("library.db");
    let e = epoch(db.connection());
    for round in 0..20 {
        let album = format!("album-{round}");
        let barrier = Barrier::new(2);
        let answers: Vec<queue::Inserted> = std::thread::scope(|s| {
            let handles: Vec<_> = ["one", "two"]
                .into_iter()
                .map(|hint| {
                    let (file, e, album, barrier) = (&file, &e, &album, &barrier);
                    s.spawn(move || {
                        let c = open_connection(file).unwrap();
                        let id = format!("{album}-{hint}");
                        let work = NewWork {
                            album_id: album,
                            input_digest: hint,
                            group_id: &id,
                            ..item(&id)
                        };
                        let batch_id = format!("batch-{id}");
                        barrier.wait();
                        queue::enqueue_new(&c, &work, &research(&batch_id), e, None, None, NOW)
                            .unwrap()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let queued = answers
            .iter()
            .filter(|a| **a == queue::Inserted::Queued)
            .count();
        assert_eq!(queued, 1, "{answers:?}");
    }
    assert_eq!(count(db.connection(), "delegated_work"), 20);
    assert_eq!(count(db.connection(), "work_batches"), 20);
}

#[test]
fn a_batch_read_has_its_origin_and_cancel_leaves_finished_and_reused_items() {
    let (_dir, db) = db();
    let c = db.connection();
    // A request made before, on its own: the run only reuses it.
    seed(c, "old", 1, Some(OTHER_BATCH), "metadata.identify");
    assert_eq!(
        queue::batch(c, OTHER_BATCH).unwrap().unwrap().origin,
        queue::BatchOrigin::FixAll
    );
    let e = epoch(c);
    let reused = owned("old-0000");
    let again = NewWork {
        id: "again",
        ..new_work(&reused, "metadata.identify")
    };
    assert_eq!(
        queue::enqueue_new(c, &again, &research(BATCH), &e, None, None, NOW).unwrap(),
        queue::Inserted::AlreadyRequested
    );
    let made: Vec<Owned> = (0..3).map(|n| owned(&format!("new-{n}"))).collect();
    for o in &made {
        queue::enqueue_new(
            c,
            &new_work(o, "metadata.identify"),
            &research(BATCH),
            &e,
            None,
            None,
            NOW,
        )
        .unwrap();
    }
    c.execute(
        "UPDATE delegated_work SET state='applied' WHERE id='new-0'",
        [],
    )
    .unwrap();
    assert_eq!(queue::cancel_batch(c, BATCH, NOW + 9).unwrap(), Some(2));
    let states: Vec<(String, String)> = c
        .prepare("SELECT id, state FROM delegated_work ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let states: Vec<(&str, &str)> = states.iter().map(|(a, b)| (&a[..], &b[..])).collect();
    assert_eq!(
        states,
        [
            ("new-0", "applied"),
            ("new-1", "cancelled"),
            ("new-2", "cancelled"),
            ("old-0000", "queued"),
        ]
    );
}

fn events_of(conn: &Connection, id: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT state FROM delegation_events WHERE work_id=?1 ORDER BY sequence")
        .unwrap();
    stmt.query_map([id], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn a_changed_album_ends_a_claim_or_a_completion_and_an_unreadable_one_does_not() {
    let (_dir, db) = db();
    let c = db.connection();
    queue::enqueue(c, &[item("work")], NOW).unwrap();
    for (context, state) in [
        (queue::Context::Unknown, "queued"),
        (queue::Context::Changed, "cancelled"),
    ] {
        assert_eq!(
            queue::claim_with_context(c, claim("work", "owner", NOW), |_, _| Ok(context)).unwrap(),
            Err(Refusal::StaleContext),
        );
        assert_eq!(queue::get(c, "work").unwrap().unwrap().state, state);
    }
    assert_eq!(events_of(c, "work"), ["queued", "cancelled"]);

    // A completion, by the context callback and by the check made before it.
    for (n, before) in [("late", false), ("early", true)] {
        let new = NewWork {
            album_id: n,
            ..item(n)
        };
        queue::enqueue(c, &[new], NOW).unwrap();
        let won = queue::claim(c, claim(n, n, NOW)).unwrap().unwrap();
        let held = lease(&won, n, n, NOW);
        let refused = |context| {
            if before {
                queue::end_stale(c, held, |_, _| Ok(context)).unwrap();
            } else {
                assert_eq!(
                    queue::complete_with_context(c, held, completion(), |_, _| Ok(context))
                        .unwrap(),
                    Err(Refusal::StaleContext),
                );
            }
        };
        refused(queue::Context::Unknown);
        assert_eq!(queue::get(c, n).unwrap().unwrap().state, "claimed", "{n}");
        refused(queue::Context::Changed);
        let row = queue::get(c, n).unwrap().unwrap();
        assert_eq!(
            (row.state.as_str(), row.last_error.as_deref()),
            ("cancelled", Some("stale_context")),
            "{n}"
        );
        assert_eq!(events_of(c, n), ["queued", "claimed", "cancelled"]);
        assert_eq!(
            queue::check_lease(c, held).unwrap(),
            Err(Refusal::StaleContext)
        );
    }
    assert_eq!(count(c, "work_results"), 0);
}

#[test]
fn releasing_what_a_principal_holds_requeues_or_fails_it_and_fences_the_lease() {
    let (_dir, db) = db();
    let c = db.connection();
    for id in ["first", "spent", "theirs"] {
        let new = NewWork {
            album_id: id,
            max_attempts: if id == "spent" { 1 } else { 3 },
            ..item(id)
        };
        queue::enqueue(c, &[new], NOW).unwrap();
    }
    let first = queue::claim(c, claim("first", "gone", NOW))
        .unwrap()
        .unwrap();
    let spent = queue::claim(
        c,
        Claim {
            idempotency_key: "claim-spent",
            ..claim("spent", "gone", NOW)
        },
    )
    .unwrap()
    .unwrap();
    queue::claim(c, claim("theirs", "stays", NOW))
        .unwrap()
        .unwrap();
    let tx = musaic_db::immediate(c).unwrap();
    assert_eq!(queue::release_held_by(&tx, "gone", NOW + 1).unwrap(), 2);
    tx.commit().unwrap();

    let state = |id: &str| queue::get(c, id).unwrap().unwrap();
    assert_eq!(state("first").state, "queued");
    assert_eq!(state("first").principal_id, None);
    assert_eq!(state("first").claim_generation, first.claim_generation + 1);
    assert_eq!(state("spent").state, "failed");
    assert_eq!(state("theirs").state, "claimed");
    assert_eq!(events_of(c, "first"), ["queued", "claimed", "queued"]);
    assert_eq!(events_of(c, "spent"), ["queued", "claimed", "failed"]);
    for (id, won) in [("first", &first), ("spent", &spent)] {
        let reason: String = c
            .query_row(
                "SELECT terminal_reason FROM work_attempts WHERE work_id=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(reason, "revoked", "{id}");
        assert!(
            queue::complete(c, lease(won, id, "gone", NOW + 2), completion())
                .unwrap()
                .is_err()
        );
    }
    assert_eq!(count(c, "work_results"), 0);
    // Another takes it at once.
    queue::claim(
        c,
        Claim {
            idempotency_key: "claim-again",
            ..claim("first", "stays", NOW + 2)
        },
    )
    .unwrap()
    .unwrap();
}

/// The rights are read before the claim's transaction, so a revoke can commit
/// in between: the claim itself must see it, or a removed assistant holds work.
#[test]
fn a_revoked_pairing_takes_no_work() {
    let (_dir, db) = db();
    let c = db.connection();
    queue::enqueue(c, &[item("one")], NOW).unwrap();
    c.execute(
        "INSERT INTO agent_pairings(id,name,secret_fingerprint,scopes,created_at,revoked_at)
         VALUES ('gone','gone','f','[]','2030-01-01T00:00:00Z','2030-01-01T00:00:01Z')",
        [],
    )
    .unwrap();
    assert_eq!(
        queue::claim(c, claim("one", "gone", NOW)).unwrap(),
        Err(Refusal::PolicyDenied)
    );
    let many = queue::claim_many_with_context(
        c,
        queue::ClaimMany {
            principal_id: "gone",
            idempotency_key: "many",
            request_digest: "d",
            batch_id: None,
            kind: None,
            max: 5,
            now: NOW,
        },
        |_| "hash".into(),
        |_, _| Ok(queue::Context::Current),
    );
    assert_eq!(many.unwrap(), Err(Refusal::PolicyDenied));
    assert_eq!(queue::get(c, "one").unwrap().unwrap().state, "queued");
}

// What wakes the background check sweep: a pass of it reads the whole
// library, and claims, renewals and progress reports come every few seconds.
#[test]
fn only_an_attempt_to_find_a_cover_that_a_check_reads_is_marked_as_one() {
    let (_dir, db) = db();
    let conn = db.connection();
    let marked = || {
        let page = queue::outbox(conn, 100).unwrap();
        if let Some(last) = page.last() {
            queue::ack_outbox(conn, &last.library_epoch, last.sequence).unwrap();
        }
        assert!(!page.is_empty(), "every change is announced");
        page.iter().filter(|r| r.cover_attempts).count()
    };
    for (kind, counts) in [("metadata.identify", 0), ("cover.research", 1)] {
        let new = NewWork {
            kind,
            input_digest: kind,
            ..item(kind)
        };
        queue::enqueue(conn, &[new], NOW).unwrap();
        assert_eq!(marked(), 0, "{kind} asked");
        let held = queue::claim(conn, claim(kind, "agent", NOW))
            .unwrap()
            .unwrap();
        assert_eq!(marked(), 0, "{kind} claimed");
        queue::renew(conn, lease(&held, kind, "agent", NOW))
            .unwrap()
            .unwrap();
        assert_eq!(marked(), 0, "{kind} renewed");
        let failed = queue::fail(conn, lease(&held, kind, "agent", NOW), "no", "", false)
            .unwrap()
            .unwrap();
        assert_eq!(failed.state, "failed");
        assert_eq!(marked(), counts, "{kind} failed");
        queue::retry(conn, kind, failed.revision, NOW)
            .unwrap()
            .unwrap();
        assert_eq!(marked(), counts, "{kind} asked again");
    }
    conn.execute(
        "INSERT INTO research_history(id, album_id, album_path, job_type, hint, status,
             created_at, attach_cover, migrated_at)
         VALUES ('old', 'album', '', 'cover', '', 'failed', '2001-01-01T00:00:00Z', 1, 0)",
        [],
    )
    .unwrap();
    assert!(musaic_db::research_history::delete(conn, "old", NOW).unwrap());
    assert_eq!(marked(), 1, "an old record removed");
    assert!(!musaic_db::research_history::delete(conn, "old", NOW).unwrap());
    assert!(queue::outbox(conn, 100).unwrap().is_empty());
}
