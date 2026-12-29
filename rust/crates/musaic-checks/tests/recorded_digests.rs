//! The digests an installed app has recorded stay the ones this build
//! computes. A digest that came out otherwise for unchanged inputs would rerun
//! every check of every album once for everyone, the network ones included.
//!
//! The expected values were computed by the build that last changed what a
//! digest covers. They change only with a deliberate change of that
//! (`INPUTS_VERSION`, a column of `albums`, a check's `input_extras`), which
//! says so here.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use musaic_checks::inputs::{album_digests, plan_stale, run_digests};
use musaic_checks::{
    CheckCtx, CheckEnv, CheckScope, Resolution, ResolutionSource, ScopeAlbum, ScopeKind,
};
use musaic_db::check_inputs::{self, LIBRARY_ROW};
use rusqlite::{Connection, params};

const LIBRARY: &str = "/pinned/library";

struct Unused;

impl ResolutionSource for Unused {
    fn resolve(&self, _: &Connection, _: &str) -> Result<Resolution, String> {
        Err("no digest looks anything up".into())
    }
}

/// Written in another order than their ids sort in: every column filled, the
/// least a row can hold, a Missing one, one in another library, one with
/// research that ended.
fn catalog(conn: &Connection) {
    conn.execute_batch(
        r#"
        INSERT INTO libraries(path, scanned_at) VALUES
            ('/pinned/library', '2026-01-01T00:00:00Z'), ('/other', '2026-01-01T00:00:00Z');
        INSERT INTO albums(id, library_path, path, dir_name, title, artist, album_artist, year,
            genre, track_count, total_seconds, has_embedded_cover, cover_file, sample_track,
            dir_mtime, dir_artist, dir_album, is_compilation, disc_number, disc_total,
            sample_rate, bits_per_sample, channels, track_numbers_json, mb_release_group_mbid,
            mb_release_mbid, mb_match_score, mb_last_checked_at, album_artist_sort, artist_sort,
            album_sort, track_artists_json, metadata_ai_acted_on_at, missing_since,
            track_discs_json, tag_disc_total, mb_anchor_chosen) VALUES
            ('c000000000000003', '/pinned/library', '/pinned/library/Björk - Début [FLAC]',
             'Björk - Début [FLAC]', 'Début', 'Björk', 'Björk', '1993', 'Electronic', 2, 512.25,
             1, 'cover.jpg', '01 - Human.flac', 1700000000.125, 'Björk', 'Début', 0, 1, 2,
             44100, 16, 2, '[1, 2]', '11111111-1111-4111-8111-111111111111',
             '22222222-2222-4222-8222-222222222222', 97, '2026-01-01T00:00:00Z', 'Björk',
             'Björk', 'Début', '[{"filename":"01 - Human.flac","artist":"Björk"}]',
             '2026-01-01T00:00:00Z', NULL, '[1, 2]', 2, 1);
        INSERT INTO albums(id, library_path, path) VALUES
            ('a000000000000001', '/pinned/library', '/pinned/library/Plain'),
            ('e000000000000005', '/other', '/other/Elsewhere');
        INSERT INTO albums(id, library_path, path, title, missing_since) VALUES
            ('d000000000000004', '/pinned/library', '/pinned/library/Gone', 'Gone',
             '2026-01-01T00:00:00Z'),
            ('b000000000000002', '/pinned/library', '/pinned/library/Researched', 'Researched',
             '');
        INSERT INTO track_fingerprints(album_id, filename, fingerprint, duration_s,
            acoustid_recording_mbid, acoustid_score, last_computed_at, fingerprint_impl) VALUES
            ('c000000000000003', '02 - Crying.flac', 'AQAB', 200.5, NULL, NULL,
             '2026-01-01T00:00:02Z', 'rust'),
            ('c000000000000003', '01 - Human.flac', 'AQAA', 311.75,
             '33333333-3333-4333-8333-333333333333', 0.875, '2026-01-01T00:00:01Z', 'rust'),
            ('b000000000000002', '01.flac', 'AQAC', 100.0, NULL, NULL,
             '2026-01-01T00:00:03Z', 'fpcalc'),
            ('d000000000000004', '01.flac', 'AQAD', 100.0, NULL, NULL,
             '2026-01-01T00:00:04Z', 'rust');
        INSERT INTO album_blocked_mb_release_groups(album_id, release_group_mbid, blocked_at)
            VALUES ('b000000000000002', '55555555-5555-4555-8555-555555555555',
                    '2026-01-01T00:00:00Z'),
                   ('b000000000000002', '44444444-4444-4444-8444-444444444444',
                    '2026-01-01T00:00:00Z');
        INSERT INTO research_history(id, album_id, album_path, job_type, status, created_at,
            acted_on_at, migrated_at) VALUES
            ('history-1', 'b000000000000002', '/pinned/library/Researched', 'cover', 'acted_on',
             '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z', 1000);
        "#,
    )
    .unwrap();
    for (id, album, kind, state, result) in [
        (
            "w-2",
            "b000000000000002",
            "cover.research",
            "applied",
            Some("r-2"),
        ),
        ("w-1", "b000000000000002", "cover.research", "failed", None),
        ("w-3", "b000000000000002", "cover.research", "queued", None),
        (
            "w-4",
            "b000000000000002",
            "metadata.identify",
            "failed",
            None,
        ),
        (
            "w-5",
            "d000000000000004",
            "cover.research",
            "discarded",
            None,
        ),
    ] {
        conn.execute(
            "INSERT INTO delegated_work(id, group_id, kind, album_id, library_epoch,
                 base_revision, state, input_json, input_digest, created_at, updated_at,
                 available_at, max_attempts, result_id)
             VALUES (?1, ?1, ?3, ?2, (SELECT epoch FROM library_epoch), 'r', ?4, '{}', 'd',
                 1000, 1000, 1000, 3, ?5)",
            params![id, album, kind, state, result],
        )
        .unwrap();
    }
}

/// The digest of each Present album before a check is folded in.
const BASES: &str = "
a000000000000001 e3ed2933f9ec96f791848199f38b399df8c351515cffbc75cbacf038ca289e86
b000000000000002 53ffaf192a86947c8f383e8d9e3429f69bda57412b8b04be71081cfbb8c62884
c000000000000003 93347bcbef478425627bb95bd58806c13e89940d202a8c5c5daf2e4b40e1ebdd
";

/// By check, then album; a check of the whole library has one row, `-`.
const RECORDED: &str = "
unidentified-album - fed0bacf646b5330986ab470d7bc470d4ac59c870e48d7aea4710b8f0bf43297
tags-out-of-sync a000000000000001 091ed40e5a2f406e8d8caeb8108e38a132ea0d23b66bfe782cd634b493580b24
tags-out-of-sync b000000000000002 ee436dbb4decfc05c707f019f3431b276fe7484719fa2499110d1db02d500a8f
tags-out-of-sync c000000000000003 0b2af1e4ce8b8e01fc3a4382a54a9b9d93f6123a815432f04d7c5446bbfd112f
track-gaps a000000000000001 39887366a8ff3a1074633ff3e36469297a422d5d5722b14c85383d70260908f1
track-gaps b000000000000002 82e0298f204f9f7bd02110f7ddf1ad3cd7eb129106bbdd61ad0b2d756d783c2c
track-gaps c000000000000003 5348336f44f8b9f9dff2181573cacd37dc814c7e3f601f457fc00e44edd2249b
inconsistent-artist-sort - 9f7f3735c91f86677a0d51ab1174a6108f9a0b10ba1f09e8f9703a443df3aea2
no-cover-art - 052852886eaeaa976e396a5d8ee04155abcc9e1a7f7a2329b1faad1e6a48b6d6
duplicate-tracks a000000000000001 0c9b07317cc20bc8ddcf3c24559fd83e0996777d7020f984a8eab5c21ab59a37
duplicate-tracks b000000000000002 2b1a7f828810096fcdcc60146755b153969a0a85228b61e04b84b3ea40cd1ac3
duplicate-tracks c000000000000003 e855aacf0eb98c48a02110c72863d36279089697de430fa30e14dd197c199c00
multi-disc-layout - 7d5059eeb5389868b2e10f4ef28e7664afc5b28bb1f5ed8fec70951ddb0afb69
filename-mismatch a000000000000001 5db2043868dbc366f15910aae37d15001d1cbbc2dc77098ba6dd9100b0251273
filename-mismatch b000000000000002 4cc31699b8552c1449c26fcdd1d30af9168efea6a5e71ed957544e5dfbd4294b
filename-mismatch c000000000000003 b20a1b0751a3dbdaceb4662fec6dcf0cd1ed7b434f7d82038a4b92c243aa615d
";

/// The two checks that read the templates, with one of them set.
const RECORDED_WITH_TEMPLATE: &str = "
multi-disc-layout - f3d8a33ceb3d23da4b3ea94f35ba5d9ee673e5b05044ae0ef3501d53df3e959b
filename-mismatch a000000000000001 f14fb2b4bf06a957af0820af3ffea60015616284240145ab9017c962fcf0171f
filename-mismatch b000000000000002 d393d49b55109e46da76479b6af73dca960415a5476d47b2eacd3332a8bfa134
filename-mismatch c000000000000003 149e7d7d30e1c4f429c13ef76e09c2352742a6efe7fc356cc228df1db6b83545
";

fn lines(text: &str) -> Vec<Vec<&str>> {
    text.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|l| !l.is_empty())
        .collect()
}

/// What a run of each check over the whole library records.
fn recorded(conn: &Connection, env: &CheckEnv, checks: &[&str]) -> String {
    let albums = ["a000000000000001", "b000000000000002", "c000000000000003"]
        .map(|id| ScopeAlbum {
            id: id.into(),
            path: String::new(),
            dir_name: None,
            track_count: 0,
            track_numbers: Vec::new(),
        })
        .to_vec();
    let scope = CheckScope {
        library_path: LIBRARY.into(),
        kind: ScopeKind::All,
        albums,
    };
    let mut out = String::new();
    for check in env.registry.iter() {
        let id = check.meta().id;
        if !checks.is_empty() && !checks.contains(&id) {
            continue;
        }
        let ctx = CheckCtx::new(conn, env);
        for (album, digest) in run_digests(&ctx, check.as_ref(), &scope).unwrap().unwrap() {
            let album = if album == LIBRARY_ROW { "-" } else { &album };
            out += &format!("{id} {album} {digest}\n");
        }
    }
    out
}

/// Nothing is stale against the pinned rows, stored as an installed app has
/// them, and each of them is what decides that.
fn assert_plan_accepts(conn: &Connection, env: &CheckEnv, pinned: &str) {
    let now = UNIX_EPOCH + Duration::from_secs(1_767_312_000); // 2026-01-02
    let at = "2026-01-01T23:00:00Z";
    let rows = lines(pinned);
    let store = |row: &[&str], digest: &str| {
        let album = if row[1] == "-" { LIBRARY_ROW } else { row[1] };
        let digests = [(album.to_string(), digest.to_string())];
        check_inputs::record(conn, row[0], LIBRARY, &digests, at).unwrap();
        album.to_string()
    };
    for row in &rows {
        store(row, row[2]);
    }
    let plan = || plan_stale(conn, env, LIBRARY, now).unwrap();
    assert_eq!(plan(), []);
    for row in &rows {
        let album = store(row, "0000");
        let plan = plan();
        assert_eq!(plan.len(), 1, "{row:?}");
        assert_eq!(
            (plan[0].check_id, &plan[0].outdated),
            (row[0], &vec![album])
        );
        store(row, row[2]);
    }
}

#[test]
fn what_installed_apps_recorded_still_matches() {
    let dir = tempfile::tempdir().unwrap();
    let (db, _) = musaic_db::Db::open_or_create(dir.path().join("library.db")).unwrap();
    let conn = db.connection();
    catalog(conn);
    let env = CheckEnv::new(Arc::new(Unused));

    let bases: String = album_digests(conn, LIBRARY, None)
        .unwrap()
        .iter()
        .map(|(album, digest)| format!("{album} {digest}\n"))
        .collect();
    let computed = recorded(conn, &env, &[]);
    musaic_db::settings::set_raw(conn, "dir_template_single_artist", "{album_artist}/{album}")
        .unwrap();
    let templated = recorded(conn, &env, &["multi-disc-layout", "filename-mismatch"]);
    assert_eq!(lines(&bases), lines(BASES));
    assert_eq!(lines(&computed), lines(RECORDED));
    assert_eq!(lines(&templated), lines(RECORDED_WITH_TEMPLATE));

    conn.execute("DELETE FROM settings", []).unwrap();
    assert_plan_accepts(conn, &env, RECORDED);
}
