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
