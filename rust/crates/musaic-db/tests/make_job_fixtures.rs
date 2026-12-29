//! Generator for the committed fixtures `testdata/db/v20-jobs.db`,
//! `v22-jobs.db` and `v23-jobs.db`: databases as the builds that wrote schema
//! v20, v22 and v23 left them, holding old research jobs in every status and
//! type. Synthetic data only. Run once, by hand, when a fixture must be
//! rebuilt (the files are frozen so they keep testing what those builds
//! wrote, even if a step's code changes later):
//!
//! ```text
//! cargo test -p musaic-db --test make_job_fixtures -- --ignored
//! ```

use std::path::Path;

use rusqlite::{Connection, params};

/// `(id, album_id, job_type, status, acted_on_action, error, result_json,
/// hint)`. `created_at` and the other times are derived from the position.
type Job = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
    &'static str,
);

const COVER_RESULT: &str = r#"{"metadata": null, "cover": {"cover_url": "https://coverartarchive.org/release/00000000-0000-4000-8000-000000000001/front", "source": "cover_art_archive", "confidence": 0.9, "reasoning": "synthetic"}}"#;
const METADATA_RESULT: &str = r#"{"metadata": {"album_artist": "Synthetic Artist", "album": "Synthetic Album", "year": "2001", "genre": null, "confidence": 0.8, "reasoning": "synthetic", "tracks": []}, "cover": null}"#;
const BOTH_RESULT: &str = r#"{"metadata": {"album_artist": "Synthetic Artist", "album": "Synthetic Album", "year": "2001", "genre": null, "confidence": 0.8, "reasoning": "synthetic", "tracks": []}, "cover": {"cover_url": "", "source": null, "confidence": 0.0, "reasoning": "none found"}}"#;

const JOBS: &[Job] = &[
    (
        "0000000000000a01",
        "a000000000000001",
        "metadata",
        "queued",
        None,
        None,
        None,
        "a hint",
    ),
    (
        "0000000000000a02",
        "a000000000000002",
        "cover",
        "running",
        None,
        None,
        None,
        "",
    ),
    (
        "0000000000000a03",
        "a000000000000003",
        "metadata+cover",
        "completed",
        None,
        None,
        Some(BOTH_RESULT),
        "",
    ),
    (
        "0000000000000a04",
        "a000000000000004",
        "metadata",
        "failed",
        None,
        Some("synthetic failure"),
        None,
        "",
    ),
    (
        "0000000000000a05",
        "a000000000000005",
        "cover",
        "acted_on",
        Some("applied"),
        None,
        Some(COVER_RESULT),
        "",
    ),
    (
        "0000000000000a06",
        "a000000000000006",
        "metadata+cover",
        "acted_on",
        Some("discarded"),
        None,
        Some(BOTH_RESULT),
        "",
    ),
    (
        "0000000000000a07",
        "a000000000000007",
        "metadata",
        "paused",
        None,
        None,
        None,
        "",
    ),
    (
        "0000000000000a08",
        "a000000000000008",
        "lyrics",
        "completed",
        None,
        None,
        Some(r#"{"lyrics": "la la"}"#),
        "",
    ),
    (
        // Its album row is gone.
        "0000000000000a09",
        "a0000000000000ff",
        "metadata",
        "acted_on",
        Some("applied"),
        None,
        Some(METADATA_RESULT),
        "",
    ),
    (
        // Its stored result is not JSON.
        "0000000000000a10",
        "a000000000000010",
        "cover",
        "failed",
        None,
        Some("synthetic failure"),
        Some("not json {"),
        "",
    ),
];

const LIBRARY: &str = "/var/tmp/musaic-testdata/library";

fn fresh_v16(dest: &Path) -> Connection {
    std::fs::copy(musaic_testdata::public("db/v16-empty.db"), dest).unwrap();
    let conn = Connection::open(dest).unwrap();
    musaic_db::configure_connection(&conn).unwrap();
    conn
}

fn seed(conn: &Connection) {
    conn.execute(
        "INSERT OR IGNORE INTO libraries(path, scanned_at) VALUES (?1, '2026-01-01T00:00:00Z')",
        [LIBRARY],
    )
    .unwrap();
    for (n, job) in JOBS.iter().enumerate() {
        let (id, album, job_type, status, action, error, result, hint) = *job;
        let path = format!("{LIBRARY}/Synthetic Artist - Album {n} [FLAC]");
        let title = format!("Album {n}");
        if album != "a0000000000000ff" {
            conn.execute(
                "INSERT INTO albums(id, library_path, path, dir_name, title, artist)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'Synthetic Artist')",
                params![
                    album,
                    LIBRARY,
                    path,
                    path.rsplit('/').next().unwrap(),
                    title
                ],
            )
            .unwrap();
        }
        let created = format!("2026-01-{:02}T10:00:00Z", n + 1);
        let started = (status != "queued").then(|| format!("2026-01-{:02}T10:00:05Z", n + 1));
        let completed = matches!(status, "completed" | "failed" | "acted_on")
            .then(|| format!("2026-01-{:02}T10:01:00Z", n + 1));
        let acted = (status == "acted_on").then(|| format!("2026-01-{:02}T11:00:00Z", n + 1));
        conn.execute(
            "INSERT INTO ai_jobs(id, album_id, album_path, album_title, job_type, hint, status,
                                 result_json, error, acted_on_action, created_at, started_at,
                                 completed_at, acted_on_at, attach_cover)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![
                id,
                album,
                path,
                title,
                job_type,
                hint,
                status,
                result,
                error,
                action,
                created,
                started,
                completed,
                acted,
                i64::from(n % 2 == 0)
            ],
        )
        .unwrap();
    }
    // The retired provider settings an older build kept.
    for (k, v) in [
        ("ai_provider_id", "\"none\""),
        ("ai_max_parallel", "1"),
        ("ai_queue_paused", "false"),
    ] {
        conn.execute(
            "INSERT OR REPLACE INTO settings(key, value) VALUES (?1, ?2)",
            [k, v],
        )
        .unwrap();
    }
}

fn save(conn: &Connection, name: &str) {
    let out = musaic_testdata::public("db").join(name);
    let _ = std::fs::remove_file(&out);
    conn.execute("VACUUM INTO ?1", [out.to_str().unwrap()])
        .unwrap();
}

#[test]
#[ignore = "generator: run by hand to rebuild the committed fixtures"]
fn make_job_fixtures() {
    let dir = tempfile::tempdir().unwrap();

    let mut v20 = fresh_v16(&dir.path().join("v20.db"));
    musaic_db::migrate::upgrade_to(&mut v20, 20).unwrap();
    seed(&v20);
    save(&v20, "v20-jobs.db");

    // Jobs go in before the v21 -> v22 step, so the real step links them.
    let mut later = fresh_v16(&dir.path().join("v22.db"));
    musaic_db::migrate::upgrade_to(&mut later, 21).unwrap();
    seed(&later);
    musaic_db::migrate::upgrade_to(&mut later, 22).unwrap();
    save(&later, "v22-jobs.db");
    musaic_db::migrate::upgrade_to(&mut later, 23).unwrap();
    save(&later, "v23-jobs.db");
}

/// `v24-library.db` (spec 014): synthetic albums with and without a match, a
/// blocked match, a Missing album, findings and a queued request, stopped at
/// v24. Written once, by a build whose schema was v24, and frozen.
#[test]
#[ignore = "generator: run by hand to rebuild the committed fixtures"]
fn make_v24_library_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = fresh_v16(&dir.path().join("v24.db"));
    musaic_db::migrate::upgrade_to(&mut conn, 23).unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO libraries(path, scanned_at) VALUES (?1, '2026-01-01T00:00:00Z')",
        [LIBRARY],
    )
    .unwrap();
    // (id, name, group, release, missing)
    type Row = (
        &'static str,
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        Option<&'static str>,
    );
    let albums: [Row; 5] = [
        ("b000000000000001", "Matched", Some("g1"), Some("r1"), None),
        ("b000000000000002", "Group only", Some("g2"), None, None),
        ("b000000000000003", "Unmatched", None, None, None),
        ("b000000000000004", "Blocked", None, None, None),
        (
            "b000000000000005",
            "Missing",
            Some("g5"),
            Some("r5"),
            Some("2026-02-01T00:00:00Z"),
        ),
    ];
    for (id, name, group, release, missing) in albums {
        conn.execute(
            "INSERT INTO albums(id, library_path, path, dir_name, title, artist,
                 mb_release_group_mbid, mb_release_mbid, mb_match_score, mb_last_checked_at,
                 missing_since)
             VALUES (?1, ?2, ?3, ?4, ?5, 'Synthetic Artist', ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                LIBRARY,
                format!("{LIBRARY}/Synthetic Artist - {name} [FLAC]"),
                format!("Synthetic Artist - {name} [FLAC]"),
                name,
                group,
                release,
                group.map(|_| 90),
                group.map(|_| "2026-01-02T00:00:00Z"),
                missing,
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO album_blocked_mb_release_groups(album_id, release_group_mbid, blocked_at)
         VALUES ('b000000000000004', 'g4', '2026-01-03T00:00:00Z')",
        [],
    )
    .unwrap();
    for (check, album) in [
        ("tags-out-of-sync", "b000000000000001"),
        ("no-cover-art", "b000000000000003"),
    ] {
        conn.execute(
            "INSERT INTO check_findings(check_id, album_id, severity, summary, detail_json,
                                        first_seen_at, last_seen_at)
             VALUES (?1, ?2, 'warn', 'synthetic', '{}', '2026-01-04T00:00:00Z',
                     '2026-01-04T00:00:00Z')",
            [check, album],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO ai_jobs(id, album_id, album_path, album_title, job_type, hint, status,
                             created_at, attach_cover)
         VALUES ('0000000000000b01', 'b000000000000003', ?1, 'Unmatched', 'metadata', '',
                 'queued', '2026-01-05T00:00:00Z', 0)",
        [format!("{LIBRARY}/Synthetic Artist - Unmatched [FLAC]")],
    )
    .unwrap();
    musaic_db::migrate::upgrade_to(&mut conn, 24).unwrap();
    save(&conn, "v24-library.db");
}

/// `v25-research.db` (spec 015): nine synthetic albums with approved matches
/// and without, research requests in every state, a finished and an unfinished
/// Fix all batch with their items, and an active and a revoked pairing,
/// stopped at v25. Written once and frozen.
#[test]
#[ignore = "generator: run by hand to rebuild the committed fixtures"]
fn make_v25_research_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = fresh_v16(&dir.path().join("v25.db"));
    musaic_db::migrate::upgrade_to(&mut conn, 25).unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO libraries(path, scanned_at) VALUES (?1, '2026-01-01T00:00:00Z')",
        [LIBRARY],
    )
    .unwrap();
    for n in 1..=9 {
        let dir_name = format!("Synthetic Artist - Research {n} [FLAC]");
        conn.execute(
            "INSERT INTO albums(id, library_path, path, dir_name, title, artist, track_count,
                 mb_release_group_mbid, mb_release_mbid, mb_anchor_chosen, missing_since)
             VALUES (?1, ?2, ?3, ?4, ?5, 'Synthetic Artist', 2, ?6, ?7, ?8, ?9)",
            params![
                format!("c00000000000000{n}"),
                LIBRARY,
                format!("{LIBRARY}/{dir_name}"),
                dir_name,
                format!("Research {n}"),
                (n <= 2).then(|| format!("g{n}")),
                (n == 1).then_some("r1"),
                i64::from(n == 1),
                (n == 9).then_some("2026-02-01T00:00:00Z"),
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO check_findings(check_id, album_id, severity, summary, detail_json,
                                    first_seen_at, last_seen_at, ignored_at, ignored_reason)
         VALUES ('no-cover-art', 'c000000000000003', 'warn', 'synthetic', '{}',
                 '2026-01-04T00:00:00Z', '2026-01-04T00:00:00Z', '2026-01-05T00:00:00Z',
                 'synthetic')",
        [],
    )
    .unwrap();
    let epoch: String = conn
        .query_row("SELECT epoch FROM library_epoch", [], |r| r.get(0))
        .unwrap();
    for (id, finished) in [("batch-finished", Some(2000)), ("batch-open", None::<i64>)] {
        conn.execute(
            "INSERT INTO work_batches(id, library_epoch, check_id, started_at, finished_at)
             VALUES (?1, ?2, 'no-cover-art', 1000, ?3)",
            params![id, epoch, finished],
        )
        .unwrap();
    }
    // (state, batch)
    let work = [
        ("applied", Some("batch-finished")),
        ("discarded", Some("batch-finished")),
        ("cancelled", Some("batch-finished")),
        ("queued", Some("batch-open")),
        ("claimed", Some("batch-open")),
        ("running", Some("batch-open")),
        ("awaiting_review", Some("batch-open")),
        ("failed", None),
        ("queued", None),
    ];
    for (i, (state, batch)) in work.into_iter().enumerate() {
        let n = i + 1;
        let leased = matches!(state, "claimed" | "running");
        conn.execute(
            "INSERT INTO delegated_work(id, group_id, kind, album_id, library_epoch,
                 base_revision, state, input_json, input_digest, created_at, updated_at,
                 available_at, principal_id, lease_token_hash, lease_expires_at, attempts,
                 max_attempts, batch_id)
             VALUES (?1, ?1, 'cover.research', ?2, ?3, 'rev', ?4, '{}', ?5, 1000, 1000, 1000,
                 ?6, ?7, ?8, 0, 3, ?9)",
            params![
                format!("work-{n}"),
                format!("c00000000000000{n}"),
                epoch,
                state,
                format!("digest-{n}"),
                leased.then_some("pairing-active"),
                leased.then_some("hash"),
                leased.then_some(4_000_000_000_000_i64),
                batch,
            ],
        )
        .unwrap();
    }
    for (id, revoked) in [
        ("pairing-active", None),
        ("pairing-revoked", Some("2026-01-06T00:00:00Z")),
    ] {
        conn.execute(
            "INSERT INTO agent_pairings(id, name, scopes, secret_fingerprint, created_at,
                 revoked_at)
             VALUES (?1, ?1, '[\"library.read\",\"proposal.submit\"]', 'synthetic',
                 '2026-01-01T00:00:00Z', ?2)",
            params![id, revoked],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO agent_policies(pairing_id, kind, decision)
         VALUES ('pairing-active', 'library.read', 'allow')",
        [],
    )
    .unwrap();
    save(&conn, "v25-research.db");
}

/// `v26-pairings.db` (spec 017): invented albums, three pairings (both research
/// rights; only `library.read`; revoked), research requests in every state with
/// their attempts and a result, and one batch of each origin, stopped at v26.
/// Written once, by a build whose schema was v26, and frozen.
#[test]
#[ignore = "generator: run by hand to rebuild the committed fixtures"]
fn make_v26_pairings_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = fresh_v16(&dir.path().join("v26.db"));
    musaic_db::migrate::upgrade_to(&mut conn, 26).unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO libraries(path, scanned_at) VALUES (?1, '2026-01-01T00:00:00Z')",
        [LIBRARY],
    )
    .unwrap();
    let epoch: String = conn
        .query_row("SELECT epoch FROM library_epoch", [], |r| r.get(0))
        .unwrap();
    for (id, scopes, last_used, revoked) in [
        (
            "p_both",
            r#"["library.read","proposal.submit"]"#,
            Some("2026-01-05T00:00:00Z"),
            None,
        ),
        ("p_read", r#"["library.read"]"#, None, None),
        (
            "p_gone",
            r#"["library.read","proposal.submit"]"#,
            Some("2026-01-04T00:00:00Z"),
            Some("2026-01-06T00:00:00Z"),
        ),
    ] {
        conn.execute(
            "INSERT INTO agent_pairings(id, name, scopes, secret_fingerprint, created_at,
                 last_used_at, revoked_at)
             VALUES (?1, ?1, ?2, 'synthetic', '2026-01-01T00:00:00Z', ?3, ?4)",
            params![id, scopes, last_used, revoked],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO agent_policies(pairing_id, kind, decision)
         VALUES ('p_read', 'library.read', 'allow')",
        [],
    )
    .unwrap();
    for (id, check, origin) in [
        ("batch-fix", "no-cover-art", "fix_all"),
        ("batch-research", "", "research_all"),
    ] {
        conn.execute(
            "INSERT INTO work_batches(id, library_epoch, check_id, started_at, finished_at, origin)
             VALUES (?1, ?2, ?3, 1000, 2000, ?4)",
            params![id, epoch, check, origin],
        )
        .unwrap();
    }
    let states = [
        ("queued", Some("batch-research")),
        ("claimed", Some("batch-research")),
        ("running", Some("batch-research")),
        ("awaiting_review", Some("batch-research")),
        ("applied", Some("batch-fix")),
        ("discarded", Some("batch-fix")),
        ("failed", Some("batch-fix")),
        ("cancelled", None),
    ];
    for (i, (state, batch)) in states.into_iter().enumerate() {
        let n = i + 1;
        let album = format!("d00000000000000{n}");
        let dir_name = format!("Synthetic Artist - Follow {n} [FLAC]");
        conn.execute(
            "INSERT INTO albums(id, library_path, path, dir_name, title, artist, track_count)
             VALUES (?1, ?2, ?3, ?4, ?5, 'Synthetic Artist', 2)",
            params![
                album,
                LIBRARY,
                format!("{LIBRARY}/{dir_name}"),
                dir_name,
                format!("Follow {n}"),
            ],
        )
        .unwrap();
        let leased = matches!(state, "claimed" | "running");
        let attempted = state != "queued" && state != "cancelled";
        conn.execute(
            "INSERT INTO delegated_work(id, group_id, kind, album_id, library_epoch,
                 base_revision, state, input_json, input_digest, created_at, updated_at,
                 available_at, principal_id, lease_token_hash, lease_expires_at, claim_generation,
                 attempts, max_attempts, batch_id, result_id)
             VALUES (?1, ?1, 'cover.research', ?2, ?3, 'rev', ?4, '{}', ?5, 1000, 1000, 1000,
                 ?6, ?7, ?8, ?9, ?9, 3, ?10, ?11)",
            params![
                format!("work-{n}"),
                album,
                epoch,
                state,
                format!("digest-{n}"),
                (leased || attempted).then_some("p_both"),
                leased.then_some("hash"),
                leased.then_some(4_000_000_000_000_i64),
                i64::from(attempted),
                batch,
                (state == "awaiting_review").then_some("result-4"),
            ],
        )
        .unwrap();
        if attempted {
            let finished = (!leased).then_some(1500_i64);
            conn.execute(
                "INSERT INTO work_attempts(work_id, generation, principal_id, lease_token_hash,
                     started_at, expires_at, finished_at, terminal_reason)
                 VALUES (?1, 1, 'p_both', 'hash', 1200, 4000000000000, ?2, ?3)",
                params![
                    format!("work-{n}"),
                    finished,
                    finished.map(|_| if state == "failed" {
                        "attempt_failed"
                    } else {
                        "completed"
                    }),
                ],
            )
            .unwrap();
        }
    }
    conn.execute(
        "INSERT INTO work_results(id, work_id, input_digest, digest, result_json, validation,
             created_at)
         VALUES ('result-4', 'work-4', 'digest-4', 'r', '{\"outcome\":\"no_match\"}',
             'verified', 1500)",
        [],
    )
    .unwrap();
    save(&conn, "v26-pairings.db");
}

/// `v27-scans.db` (spec 018): invented albums (Present and one Missing), an
/// open finding, a completed and a failed check run and a queued research
/// request, stopped at v27. Written once, by a build whose schema was v27,
/// and frozen.
#[test]
#[ignore = "generator: run by hand to rebuild the committed fixtures"]
fn make_v27_scans_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = fresh_v16(&dir.path().join("v27.db"));
    musaic_db::migrate::upgrade_to(&mut conn, 27).unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO libraries(path, scanned_at) VALUES (?1, '2026-01-01T00:00:00Z')",
        [LIBRARY],
    )
    .unwrap();
    for n in 1..=4 {
        let dir_name = format!("Synthetic Artist - Scan {n} [FLAC]");
        conn.execute(
            "INSERT INTO albums(id, library_path, path, dir_name, title, artist, track_count,
                 dir_mtime, missing_since)
             VALUES (?1, ?2, ?3, ?4, ?5, 'Synthetic Artist', 2, 1.5, ?6)",
            params![
                format!("e00000000000000{n}"),
                LIBRARY,
                format!("{LIBRARY}/{dir_name}"),
                dir_name,
                format!("Scan {n}"),
                (n == 4).then_some("2026-02-01T00:00:00Z"),
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO check_findings(check_id, album_id, severity, summary, detail_json,
                                    first_seen_at, last_seen_at)
         VALUES ('no-cover-art', 'e000000000000002', 'warn', 'synthetic', '{}',
                 '2026-01-04T00:00:00Z', '2026-01-04T00:00:00Z')",
        [],
    )
    .unwrap();
    for (check, status, error) in [
        ("no-cover-art", "completed", None),
        ("track-gaps", "failed", Some("synthetic failure")),
    ] {
        conn.execute(
            "INSERT INTO check_runs(check_id, started_at, completed_at, status, library_path,
                                    scope, issue_count, error, duration_ms)
             VALUES (?1, '2026-01-04T00:00:00Z', '2026-01-04T00:00:01Z', ?2, ?3, 'all', 1, ?4, 5)",
            params![check, status, LIBRARY, error],
        )
        .unwrap();
    }
    let epoch: String = conn
        .query_row("SELECT epoch FROM library_epoch", [], |r| r.get(0))
        .unwrap();
    conn.execute(
        "INSERT INTO delegated_work(id, group_id, kind, album_id, library_epoch,
             base_revision, state, input_json, input_digest, created_at, updated_at,
             available_at, attempts, max_attempts)
         VALUES ('work-scan', 'work-scan', 'cover.research', 'e000000000000002', ?1, 'rev',
             'queued', '{}', 'digest', 1000, 1000, 1000, 0, 3)",
        [&epoch],
    )
    .unwrap();
    save(&conn, "v27-scans.db");
}

/// `v28-research.db` (spec 019): invented albums (Present and Missing), two
/// scan records with their lists, a Fix all and a Research all batch, and a
/// research request in every state, some without an `attempt_digest`, stopped
/// at v28. Written once, by a build whose schema was v28, and frozen.
#[test]
#[ignore = "generator: run by hand to rebuild the committed fixtures"]
fn make_v28_dispatch_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = fresh_v16(&dir.path().join("v28.db"));
    musaic_db::migrate::upgrade_to(&mut conn, 28).unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO libraries(path, scanned_at) VALUES (?1, '2026-01-01T00:00:00Z')",
        [LIBRARY],
    )
    .unwrap();
    let epoch: String = conn
        .query_row("SELECT epoch FROM library_epoch", [], |r| r.get(0))
        .unwrap();
    for n in 1..=9 {
        let dir_name = format!("Synthetic Artist - Dispatch {n} [FLAC]");
        conn.execute(
            "INSERT INTO albums(id, library_path, path, dir_name, title, artist, track_count,
                 missing_since)
             VALUES (?1, ?2, ?3, ?4, ?5, 'Synthetic Artist', 2, ?6)",
            params![
                format!("f00000000000000{n}"),
                LIBRARY,
                format!("{LIBRARY}/{dir_name}"),
                dir_name,
                format!("Dispatch {n}"),
                (n == 9).then_some("2026-02-01T00:00:00Z"),
            ],
        )
        .unwrap();
    }
    for (seq, id, first, new, missing) in [(1, "scan-first", 1, 0, 0), (2, "scan-new", 0, 2, 1)] {
        conn.execute(
            "INSERT INTO scan_commits(seq, id, library_path, library_epoch, committed_at,
                 first_scan, album_count, new_count, changed_count, returned_count,
                 missing_count, last_check_run_id)
             VALUES (?1, ?2, ?3, ?4, '2026-01-02T00:00:00Z', ?5, 9, ?6, 0, 0, ?7, 0)",
            params![seq, id, LIBRARY, epoch, first, new, missing],
        )
        .unwrap();
    }
    for (album, kind) in [(1, "new"), (2, "new"), (9, "missing")] {
        conn.execute(
            "INSERT INTO scan_commit_albums(scan_id, album_id, kind) VALUES ('scan-new', ?1, ?2)",
            params![format!("f00000000000000{album}"), kind],
        )
        .unwrap();
    }
    for (id, check, origin) in [
        ("batch-fix", "no-cover-art", "fix_all"),
        ("batch-research", "", "research_all"),
    ] {
        conn.execute(
            "INSERT INTO work_batches(id, library_epoch, check_id, started_at, finished_at, origin)
             VALUES (?1, ?2, ?3, 1000, 2000, ?4)",
            params![id, epoch, check, origin],
        )
        .unwrap();
    }
    let states = [
        ("queued", Some("batch-research")),
        ("claimed", Some("batch-research")),
        ("running", Some("batch-research")),
        ("awaiting_review", Some("batch-research")),
        ("applied", Some("batch-fix")),
        ("discarded", Some("batch-fix")),
        ("failed", Some("batch-fix")),
        ("cancelled", None),
    ];
    for (i, (state, batch)) in states.into_iter().enumerate() {
        let n = i + 1;
        let leased = matches!(state, "claimed" | "running");
        conn.execute(
            "INSERT INTO delegated_work(id, group_id, kind, album_id, library_epoch,
                 base_revision, state, input_json, input_digest, created_at, updated_at,
                 available_at, principal_id, lease_token_hash, lease_expires_at, attempts,
                 max_attempts, batch_id, attempt_digest)
             VALUES (?1, ?1, 'metadata.identify', ?2, ?3, 'rev', ?4, '{}', ?5, 1000, 1000, 1000,
                 ?6, ?7, ?8, 0, 3, ?9, ?10)",
            params![
                format!("work-{n}"),
                format!("f00000000000000{n}"),
                epoch,
                state,
                format!("digest-{n}"),
                leased.then_some("p_both"),
                leased.then_some("hash"),
                leased.then_some(4_000_000_000_000_i64),
                batch,
                (n % 2 == 1).then(|| format!("attempt-{n}")),
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO agent_pairings(id, name, scopes, secret_fingerprint, created_at)
         VALUES ('p_both', 'p_both', '[\"library.read\",\"proposal.submit\"]', 'synthetic',
             '2026-01-01T00:00:00Z')",
        [],
    )
    .unwrap();
    save(&conn, "v28-research.db");
}

/// The fixture for the v30 upgrade: albums in each state a match can be in.
/// Ids, release groups and releases are made up.
#[test]
#[ignore = "writes rust/testdata/db/v29-matches.db"]
fn make_v29_automation_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = fresh_v16(&dir.path().join("v29.db"));
    musaic_db::migrate::upgrade_to(&mut conn, 29).unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO libraries(path, scanned_at) VALUES (?1, '2026-01-01T00:00:00Z')",
        [LIBRARY],
    )
    .unwrap();
    let epoch: String = conn
        .query_row("SELECT epoch FROM library_epoch", [], |r| r.get(0))
        .unwrap();
    let group = "11111111-1111-4111-8111-111111111111";
    let release = "22222222-2222-4222-8222-222222222222";
    // (number, name, group, release, chosen, last checked, missing since)
    type Row<'a> = (
        u32,
        &'a str,
        Option<&'a str>,
        Option<&'a str>,
        bool,
        Option<&'a str>,
        Option<&'a str>,
    );
    let checked = Some("2026-01-03T00:00:00Z");
    let albums: [Row<'_>; 8] = [
        (1, "No Match", None, None, false, None, None),
        (2, "Observed Group", Some(group), None, false, checked, None),
        (
            3,
            "Observed Release",
            Some(group),
            Some(release),
            false,
            checked,
            None,
        ),
        (
            4,
            "Chosen Release",
            Some(group),
            Some(release),
            true,
            checked,
            None,
        ),
        (
            5,
            "Chosen Without Release",
            Some(group),
            None,
            true,
            checked,
            None,
        ),
        (
            6,
            "Chosen Unchecked",
            Some(group),
            Some(release),
            true,
            None,
            None,
        ),
        (7, "Blocked Group", None, None, false, None, None),
        (
            8,
            "Missing",
            Some(group),
            Some(release),
            true,
            checked,
            Some("2026-02-01T00:00:00Z"),
        ),
    ];
    for (n, name, rg, rel, chosen, checked, missing) in albums {
        let dir_name = format!("Synthetic Artist - {name} [FLAC]");
        conn.execute(
            "INSERT INTO albums(id, library_path, path, dir_name, title, artist, track_count,
                 mb_release_group_mbid, mb_release_mbid, mb_match_score, mb_last_checked_at,
                 mb_anchor_chosen, missing_since)
             VALUES (?1, ?2, ?3, ?4, ?5, 'Synthetic Artist', 2, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                format!("e00000000000000{n}"),
                LIBRARY,
                format!("{LIBRARY}/{dir_name}"),
                dir_name,
                name,
                rg,
                rel,
                rg.map(|_| 90),
                checked,
                chosen,
                missing,
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO album_blocked_mb_release_groups(album_id, release_group_mbid, blocked_at)
         VALUES ('e000000000000007', ?1, '2026-01-04T00:00:00Z')",
        [group],
    )
    .unwrap();
    for (seq, id, first, new, missing) in [(1, "scan-first", 1, 0, 0), (2, "scan-new", 0, 2, 1)] {
        conn.execute(
            "INSERT INTO scan_commits(seq, id, library_path, library_epoch, committed_at,
                 first_scan, album_count, new_count, changed_count, returned_count,
                 missing_count, last_check_run_id)
             VALUES (?1, ?2, ?3, ?4, '2026-01-02T00:00:00Z', ?5, 8, ?6, 0, 0, ?7, 0)",
            params![seq, id, LIBRARY, epoch, first, new, missing],
        )
        .unwrap();
    }
    for (album, kind) in [(1, "new"), (2, "new"), (8, "missing")] {
        conn.execute(
            "INSERT INTO scan_commit_albums(scan_id, album_id, kind) VALUES ('scan-new', ?1, ?2)",
            params![format!("e00000000000000{album}"), kind],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO scan_dispatches(scan_id, state, consent_id, updated_at)
         VALUES ('scan-new', 'owed', 'synthetic-consent', '2026-01-02T00:00:00Z')",
        [],
    )
    .unwrap();
    for (i, state) in [
        "queued",
        "claimed",
        "running",
        "awaiting_review",
        "applied",
        "discarded",
        "failed",
        "cancelled",
    ]
    .into_iter()
    .enumerate()
    {
        let n = i + 1;
        let leased = matches!(state, "claimed" | "running");
        conn.execute(
            "INSERT INTO delegated_work(id, group_id, kind, album_id, library_epoch,
                 base_revision, state, input_json, input_digest, created_at, updated_at,
                 available_at, principal_id, lease_token_hash, lease_expires_at, attempts,
                 max_attempts, attempt_digest, question_digest)
             VALUES (?1, ?1, 'metadata.identify', ?2, ?3, 'rev', ?4, '{}', ?5, 1000, 1000, 1000,
                 ?6, ?7, ?8, 0, 3, ?9, ?10)",
            params![
                format!("work-{n}"),
                format!("e00000000000000{n}"),
                epoch,
                state,
                format!("digest-{n}"),
                leased.then_some("p_both"),
                leased.then_some("hash"),
                leased.then_some(4_000_000_000_000_i64),
                format!("attempt-{n}"),
                format!("question-{n}"),
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO agent_pairings(id, name, scopes, secret_fingerprint, created_at)
         VALUES ('p_both', 'p_both', '[\"library.read\",\"proposal.submit\"]', 'synthetic',
             '2026-01-01T00:00:00Z')",
        [],
    )
    .unwrap();
    save(&conn, "v29-matches.db");
}

/// `v30-rules.db`: a v30 database for the cover-rule upgrade tests (spec
/// 021): albums in each state a match can be in (none, a chosen release
/// confirmed by the collector and by the release rule, a Missing one), scan
/// records with dispatches, a run of the release rule in every state of both
/// kinds, a decision of every outcome and a research request in each state.
#[test]
#[ignore = "regenerates rust/testdata/db/v30-rules.db; only while the build's schema is v30"]
fn make_v30_cover_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = fresh_v16(&dir.path().join("v30.db"));
    musaic_db::migrate::upgrade_to(&mut conn, 30).unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO libraries(path, scanned_at) VALUES (?1, '2026-01-01T00:00:00Z')",
        [LIBRARY],
    )
    .unwrap();
    let epoch: String = conn
        .query_row("SELECT epoch FROM library_epoch", [], |r| r.get(0))
        .unwrap();
    let group = "11111111-1111-4111-8111-111111111111";
    let release = "22222222-2222-4222-8222-222222222222";
    // (number, name, release chosen, missing since)
    let albums: [(u32, &str, bool, Option<&str>); 6] = [
        (1, "No Match", false, None),
        (2, "Collector Confirmed", true, None),
        (3, "Rule Confirmed", true, None),
        (4, "Chosen Unrecorded", true, None),
        (5, "Undecided", false, None),
        (6, "Missing", true, Some("2026-02-01T00:00:00Z")),
    ];
    for (n, name, chosen, missing) in albums {
        let dir_name = format!("Synthetic Artist - {name} [FLAC]");
        conn.execute(
            "INSERT INTO albums(id, library_path, path, dir_name, title, artist, track_count,
                 mb_release_group_mbid, mb_release_mbid, mb_anchor_chosen, missing_since)
             VALUES (?1, ?2, ?3, ?4, ?5, 'Synthetic Artist', 2, ?6, ?7, ?8, ?9)",
            params![
                format!("f00000000000000{n}"),
                LIBRARY,
                format!("{LIBRARY}/{dir_name}"),
                dir_name,
                name,
                chosen.then_some(group),
                chosen.then_some(release),
                chosen,
                missing,
            ],
        )
        .unwrap();
    }
    for (album, by, rule) in [
        (2, "collector", None),
        (3, "rule", Some("confirm-unique-release")),
        (6, "collector", None),
    ] {
        conn.execute(
            "INSERT INTO release_confirmations(album_id, release_mbid, release_group_mbid,
                 confirmed_by, rule_id, confirmed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, '2026-01-03T00:00:00Z')",
            params![format!("f00000000000000{album}"), release, group, by, rule],
        )
        .unwrap();
    }
    for (seq, id, dispatch) in [
        (1, "scan-owed", Some("owed")),
        (2, "scan-running", Some("done")),
        (3, "scan-done", Some("skipped")),
        (4, "scan-skipped", None),
    ] {
        conn.execute(
            "INSERT INTO scan_commits(seq, id, library_path, library_epoch, committed_at,
                 first_scan, album_count, new_count, changed_count, returned_count,
                 missing_count, last_check_run_id)
             VALUES (?1, ?2, ?3, ?4, '2026-01-02T00:00:00Z', 0, 6, 1, 0, 0, 0, 0)",
            params![seq, id, LIBRARY, epoch],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO scan_commit_albums(scan_id, album_id, kind)
             VALUES (?1, 'f000000000000005', 'new')",
            [id],
        )
        .unwrap();
        if let Some(state) = dispatch {
            conn.execute(
                "INSERT INTO scan_dispatches(scan_id, state, reason, consent_id, updated_at)
                 VALUES (?1, ?2, ?3, 'synthetic-consent', '2026-01-02T00:00:00Z')",
                params![id, state, (state == "skipped").then_some("off")],
            )
            .unwrap();
        }
    }
    let runs: [(&str, &str, Option<&str>, &str); 10] = [
        ("run-scan-owed", "scan", Some("scan-owed"), "owed"),
        ("run-scan-running", "scan", Some("scan-running"), "running"),
        ("run-scan-done", "scan", Some("scan-done"), "done"),
        ("run-scan-skipped", "scan", Some("scan-skipped"), "skipped"),
        ("run-now-evaluating", "run_now", None, "evaluating"),
        ("run-now-awaiting", "run_now", None, "awaiting_approval"),
        ("run-now-running", "run_now", None, "running"),
        ("run-now-done", "run_now", None, "done"),
        ("run-now-cancelled", "run_now", None, "cancelled"),
        ("run-now-interrupted", "run_now", None, "interrupted"),
    ];
    for (id, kind, scan, state) in runs {
        let finished = matches!(state, "done" | "skipped" | "cancelled" | "interrupted");
        conn.execute(
            "INSERT INTO automation_runs(id, kind, scan_id, scope, consent_id, rule_id,
                 library_path, library_epoch, state, reason, list_digest, created_at,
                 updated_at, ended_at)
             VALUES (?1, ?2, ?3, ?4, 'synthetic-consent', 'confirm-unique-release', ?5, ?6, ?7,
                 ?8, ?9, '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z', ?10)",
            params![
                id,
                kind,
                scan,
                (kind == "run_now").then_some("library"),
                LIBRARY,
                epoch,
                state,
                (state == "skipped").then_some("paused"),
                (state == "awaiting_approval").then_some("synthetic-list-digest"),
                finished.then_some("2026-01-02T00:00:00Z"),
            ],
        )
        .unwrap();
    }
    for (i, outcome) in [
        None,
        Some("confirmed"),
        Some("would_confirm"),
        Some("not_unique"),
        Some("incomplete"),
        Some("no_fit"),
        Some("excluded"),
        Some("gone"),
        Some("could_not_evaluate"),
        Some("changed"),
    ]
    .into_iter()
    .enumerate()
    {
        // Spread over runs; one album a run.
        let run = runs[i].0;
        let album = (outcome != Some("gone")).then(|| format!("f00000000000000{}", i % 5 + 1));
        conn.execute(
            "INSERT INTO automation_decisions(id, run_id, album_id, title, artist, outcome,
                 tries, refreshed, decided_at)
             VALUES (?1, ?2, ?3, 'Synthetic', 'Synthetic Artist', ?4, 0, 0, ?5)",
            params![
                format!("decision-{i}"),
                run,
                album,
                outcome,
                outcome.map(|_| "2026-01-02T00:00:00Z"),
            ],
        )
        .unwrap();
    }
    for (i, state) in [
        "queued",
        "claimed",
        "running",
        "awaiting_review",
        "applied",
        "discarded",
        "failed",
        "cancelled",
    ]
    .into_iter()
    .enumerate()
    {
        let n = i + 1;
        let leased = matches!(state, "claimed" | "running");
        conn.execute(
            "INSERT INTO delegated_work(id, group_id, kind, album_id, library_epoch,
                 base_revision, state, input_json, input_digest, created_at, updated_at,
                 available_at, principal_id, lease_token_hash, lease_expires_at, attempts,
                 max_attempts, attempt_digest, question_digest)
             VALUES (?1, ?1, 'metadata.identify', ?2, ?3, 'rev', ?4, '{}', ?5, 1000, 1000, 1000,
                 ?6, ?7, ?8, 0, 3, ?9, ?10)",
            params![
                format!("work-{n}"),
                format!("f00000000000000{}", i % 5 + 1),
                epoch,
                state,
                format!("digest-{n}"),
                leased.then_some("p_both"),
                leased.then_some("hash"),
                leased.then_some(4_000_000_000_000_i64),
                format!("attempt-{n}"),
                format!("question-{n}"),
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO agent_pairings(id, name, scopes, secret_fingerprint, created_at)
         VALUES ('p_both', 'p_both', '[\"library.read\",\"proposal.submit\"]', 'synthetic',
             '2026-01-01T00:00:00Z')",
        [],
    )
    .unwrap();
    save(&conn, "v30-rules.db");
}

/// `v31-dispatches.db`: a v31 database for the upgrade that adds a waiting
/// reason (v32): what became of the research owed for a scan in every state,
/// every reason and every waiting reason, with each column filled somewhere,
/// one album a scan listed as new, a batch that names its scan, and what
/// refers to the same scans (a run of the release rule and one of the cover
/// rule).
#[test]
#[ignore = "regenerates rust/testdata/db/v31-dispatches.db; only while the build's schema is v31"]
fn make_v31_dispatches_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = fresh_v16(&dir.path().join("v31.db"));
    musaic_db::migrate::upgrade_to(&mut conn, 31).unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO libraries(path, scanned_at) VALUES (?1, '2026-01-01T00:00:00Z')",
        [LIBRARY],
    )
    .unwrap();
    let epoch: String = conn
        .query_row("SELECT epoch FROM library_epoch", [], |r| r.get(0))
        .unwrap();
    for n in 1..=2 {
        let dir_name = format!("Synthetic Artist - Album {n} [FLAC]");
        conn.execute(
            "INSERT INTO albums(id, library_path, path, dir_name, title, artist, track_count)
             VALUES (?1, ?2, ?3, ?4, ?5, 'Synthetic Artist', 2)",
            params![
                format!("a10000000000000{n}"),
                LIBRARY,
                format!("{LIBRARY}/{dir_name}"),
                dir_name,
                format!("Album {n}"),
            ],
        )
        .unwrap();
    }
    // (scan, state, reason, waiting reason)
    let dispatches: [(&str, &str, Option<&str>, Option<&str>); 10] = [
        ("scan-waits-nothing", "owed", None, None),
        ("scan-waits-checks", "owed", None, Some("checks_incomplete")),
        ("scan-waits-looking", "owed", None, Some("looking_up")),
        (
            "scan-waits-lookups",
            "owed",
            None,
            Some("lookups_incomplete"),
        ),
        ("scan-done", "done", None, None),
        ("scan-off", "skipped", Some("off"), None),
        ("scan-paused", "skipped", Some("paused"), None),
        ("scan-assistant", "skipped", Some("assistant_scan"), None),
        ("scan-gone", "skipped", Some("scan_gone"), None),
        ("scan-lapsed", "skipped", Some("consent_lapsed"), None),
    ];
    for (i, (scan, state, reason, waiting)) in dispatches.into_iter().enumerate() {
        let n = i as i64 + 1;
        conn.execute(
            "INSERT INTO scan_commits(seq, id, library_path, library_epoch, committed_at,
                 first_scan, album_count, new_count, changed_count, returned_count,
                 missing_count, last_check_run_id, origin)
             VALUES (?1, ?2, ?3, ?4, '2026-01-02T00:00:00Z', 0, 2, 1, 0, 0, 0, 0, ?5)",
            params![
                n,
                scan,
                LIBRARY,
                epoch,
                if reason == Some("assistant_scan") {
                    "assistant"
                } else {
                    "desktop"
                },
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO scan_commit_albums(scan_id, album_id, kind)
             VALUES (?1, 'a100000000000001', 'new')",
            [scan],
        )
        .unwrap();
        let done = state == "done";
        let counts = |k: i64| if done { k } else { 0 };
        conn.execute(
            "INSERT INTO scan_dispatches(scan_id, state, consent_id, batch_id, queued,
                 left_out_already_asked, left_out_awaiting, left_out_settled, left_out_missing,
                 left_out_held, left_out_not_askable, reason, waiting_reason, updated_at,
                 lookup_failures)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                scan,
                state,
                (state != "skipped" || reason == Some("consent_lapsed"))
                    .then_some("synthetic-consent"),
                done.then_some("batch-after-scan"),
                counts(7),
                counts(1),
                counts(2),
                counts(3),
                counts(4),
                counts(5),
                counts(6),
                reason,
                waiting,
                format!("2026-01-02T00:00:{n:02}Z"),
                (waiting == Some("lookups_incomplete"))
                    .then_some(r#"{"a100000000000001":["synthetic-digest",2]}"#),
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO work_batches(id, library_epoch, check_id, started_at, finished_at, origin,
             scan_id)
         VALUES ('batch-after-scan', ?1, '', 1000, 2000, 'research_all', 'scan-done')",
        [&epoch],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO automation_runs(id, kind, scan_id, consent_id, rule_id, library_path,
             library_epoch, state, created_at, updated_at, ended_at)
         VALUES ('run-release', 'scan', 'scan-done', 'synthetic-consent',
             'confirm-unique-release', ?1, ?2, 'done', '2026-01-02T00:00:00Z',
             '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z')",
        params![LIBRARY, epoch],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO cover_runs(id, kind, scan_id, consent_id, library_path, library_epoch,
             state, created_at, updated_at)
         VALUES ('run-cover', 'scan', 'scan-done', 'synthetic-consent', ?1, ?2,
             'awaiting_approval', '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z')",
        params![LIBRARY, epoch],
    )
    .unwrap();
    save(&conn, "v31-dispatches.db");
}
