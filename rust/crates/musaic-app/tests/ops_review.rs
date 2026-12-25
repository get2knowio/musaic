//! `review.snapshot` (spec 011): the guarantees of
//! `specs/011-one-review-decision/contracts/review-snapshot.md`, on a scratch
//! database seeded row by row, so each case holds exactly what it names.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{FakeClock, Scratch, app_with, hold_restore};
use musaic_app::App;
use musaic_app::ops::review::{
    AlbumDecision, Filter, FilterKind, GroupDecision, Item, Member, Next, NextKind, ReviewSnapshot,
    matching_albums,
};
use musaic_db::delegated_work::{self as work, NewWork};
use musaic_db::{agent, findings};
use rusqlite::{Connection, params};

const CHECKS: &[&str] = &[
    "unidentified-album",
    "tags-out-of-sync",
    "track-gaps",
    "inconsistent-artist-sort",
    "no-cover-art",
    "duplicate-tracks",
    "multi-disc-layout",
    "filename-mismatch",
];
const NOW: &str = "2026-01-01T00:00:00Z";

struct World {
    app: App,
    scratch: Scratch,
    lib: String,
}

impl World {
    fn new() -> World {
        let clock = FakeClock::new();
        let (app, scratch) = app_with(move |b| b.clock(clock.wall()));
        let lib = scratch.tmp.path().join("music");
        std::fs::create_dir_all(&lib).unwrap();
        app.ops()
            .library()
            .set_library_dir(lib.to_str().unwrap())
            .unwrap();
        let lib = app.library_dir().unwrap();
        let w = World { app, scratch, lib };
        // Every check has completed on this library, so `checks_failed` starts
        // empty.
        for c in CHECKS {
            w.run(c, "completed", &w.lib);
        }
        w
    }

    fn conn(&self) -> Connection {
        musaic_db::open_connection(self.app.db_path()).unwrap()
    }

    fn album(&self, id: &str, artist: &str, title: &str) {
        self.album_in(id, artist, title, &self.lib);
    }

    fn album_in(&self, id: &str, artist: &str, title: &str, lib: &str) {
        library(&self.conn(), lib);
        self.conn()
            .execute(
                "INSERT INTO albums (id, library_path, path, dir_name, artist, title) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?4)",
                params![id, lib, format!("{lib}/{id}"), title, artist],
            )
            .unwrap();
    }

    fn missing(&self, id: &str) {
        self.conn()
            .execute(
                "UPDATE albums SET missing_since = ?2 WHERE id = ?1",
                params![id, NOW],
            )
            .unwrap();
    }

    fn finding(&self, check: &str, album: Option<&str>, severity: &str, summary: &str) -> i64 {
        self.finding_with(check, album, severity, summary, None)
    }

    fn finding_with(
        &self,
        check: &str,
        album: Option<&str>,
        severity: &str,
        summary: &str,
        detail: Option<&str>,
    ) -> i64 {
        findings::upsert_finding(&self.conn(), check, album, severity, summary, detail, NOW)
            .unwrap()
    }

    fn run(&self, check: &str, status: &str, lib: &str) {
        let conn = self.conn();
        let id = findings::insert_run(&conn, check, NOW, lib, "all").unwrap();
        match status {
            "completed" => findings::complete_run(&conn, id, NOW, 0, 1).unwrap(),
            "failed" => findings::fail_run(&conn, id, NOW, "boom", 0, 1).unwrap(),
            _ => {}
        }
    }

    /// A request for `album` in `state`; `outcome` stores a result saying so.
    fn request(
        &self,
        n: u32,
        album: &str,
        kind: &str,
        state: &str,
        outcome: Option<&str>,
    ) -> String {
        let conn = self.conn();
        let id = format!("3ef3f326-6a82-406c-a473-6015620{n:05}");
        work::enqueue(
            &conn,
            &[NewWork {
                id: &id,
                group_id: &id,
                kind,
                album_id: album,
                base_revision: "r",
                input_json: "{}",
                input_digest: &format!("d{n}"),
                max_attempts: 3,
            }],
            i64::from(n),
        )
        .unwrap();
        let held = matches!(state, "claimed" | "running");
        conn.execute(
            "UPDATE delegated_work SET state = ?2, principal_id = ?3, lease_token_hash = ?3, \
             lease_expires_at = ?4 WHERE id = ?1",
            params![id, state, held.then_some("p"), held.then_some(i64::MAX)],
        )
        .unwrap();
        if let Some(outcome) = outcome {
            let rid = format!("r{n}");
            conn.execute(
                "INSERT INTO work_results (id, work_id, input_digest, digest, result_json, \
                 validation, created_at) VALUES (?1, ?2, 'd', 'd', ?3, 'verified', 0)",
                params![rid, id, format!("{{\"outcome\":\"{outcome}\"}}")],
            )
            .unwrap();
            conn.execute(
                "UPDATE delegated_work SET result_id = ?2 WHERE id = ?1",
                params![id, rid],
            )
            .unwrap();
        }
        id
    }

    fn approval(&self, id: &str, expires_at: &str) {
        let conn = self.conn();
        conn.execute(
            "INSERT OR IGNORE INTO agent_pairings (id, name, scopes, secret_fingerprint, created_at) \
             VALUES ('p1', 'Helper', '', 'x', ?1)",
            [NOW],
        )
        .unwrap();
        agent::insert_approval(
            &conn,
            &agent::ApprovalRow {
                id: id.into(),
                pairing_id: "p1".into(),
                action: "scan_start".into(),
                proposal_id: None,
                request: None,
                request_digest: id.into(),
                album_revision: None,
                kinds: "[]".into(),
                state: "pending".into(),
                reason: None,
                created_at: NOW.into(),
                expires_at: expires_at.into(),
                decided_at: None,
                operation_id: None,
            },
        )
        .unwrap();
    }

    fn snapshot(&self) -> ReviewSnapshot {
        self.app.ops().review().snapshot().unwrap()
    }
}

fn row<'a>(s: &'a ReviewSnapshot, id: &str) -> &'a musaic_app::ops::review::AlbumDecision {
    s.albums.iter().find(|a| a.album_id == id).unwrap()
}

fn library(conn: &Connection, path: &str) {
    conn.execute(
        "INSERT OR IGNORE INTO libraries (path, scanned_at) VALUES (?1, ?2)",
        params![path, NOW],
    )
    .unwrap();
}

/// Eight albums; eleven findings on five of them.
fn eight_albums() -> World {
    let w = World::new();
    for i in 1..=8 {
        w.album(
            &format!("a{i}"),
            &format!("Artist {i}"),
            &format!("Title {i}"),
        );
    }
    for i in 1..=3 {
        w.finding(
            "no-cover-art",
            Some(&format!("a{i}")),
            "info",
            "No cover art",
        );
        w.finding("tags-out-of-sync", Some(&format!("a{i}")), "warn", "Tag A");
    }
    for i in 4..=5 {
        w.finding("tags-out-of-sync", Some(&format!("a{i}")), "warn", "Tag A");
        w.finding("track-gaps", Some(&format!("a{i}")), "warn", "Gap");
    }
    w.finding("tags-out-of-sync", Some("a1"), "warn", "Tag B");
    w
}

#[test]
fn eleven_findings_on_five_albums_are_five_rows() {
    let w = eight_albums();
    let s = w.snapshot();
    assert_eq!(s.albums.len(), 5);
    assert_eq!(s.counts.albums, 5);
    assert_eq!(s.albums.iter().map(|a| a.items.len()).sum::<usize>(), 11);
    assert!(s.groups.is_empty());
    assert!(s.incomplete.is_empty() && s.checks_failed.is_empty());
    let by: BTreeMap<_, _> = s.counts.by_check.iter().cloned().collect();
    assert_eq!(by["no-cover-art"], 3);
    assert_eq!(by["tags-out-of-sync"], 6);
    assert_eq!(by["track-gaps"], 2);
    let a1 = row(&s, "a1");
    assert_eq!(
        (a1.title.as_str(), a1.artist.as_str()),
        ("Title 1", "Artist 1")
    );
    assert_eq!(a1.next.kind, NextKind::Finding);
    assert_eq!(s.counts.albums, (s.albums.len() + s.groups.len()) as u64);
}

#[test]
fn a_failure_outranks_a_suggestion_and_findings() {
    let w = World::new();
    w.album("a1", "A", "T");
    w.finding("no-cover-art", Some("a1"), "info", "No cover art");
    w.finding("tags-out-of-sync", Some("a1"), "warn", "Tag");
    let ok = w.request(
        1,
        "a1",
        "metadata.identify",
        "awaiting_review",
        Some("proposal"),
    );
    let bad = w.request(2, "a1", "cover.research", "failed", None);
    let s = w.snapshot();
    let a = row(&s, "a1");
    assert_eq!(a.next.kind, NextKind::FailedRequest);
    assert_eq!(a.next.target, bad);
    assert_eq!(a.items.len(), 4);
    let ids: Vec<String> = a
        .items
        .iter()
        .map(|i| match i {
            Item::Request { id, .. } => id.clone(),
            Item::Finding { check_id, .. } => check_id.clone(),
        })
        .collect();
    assert_eq!(
        ids,
        [bad, ok, "tags-out-of-sync".into(), "no-cover-art".into()]
    );
    assert_eq!((s.counts.failures, s.counts.suggestions), (1, 1));
}

#[test]
fn a_question_outranks_a_suggestion_and_no_match_is_a_suggestion() {
    let w = World::new();
    w.album("a1", "A", "T");
    w.request(
        1,
        "a1",
        "metadata.identify",
        "awaiting_review",
        Some("no_match"),
    );
    let q = w.request(
        2,
        "a1",
        "cover.research",
        "awaiting_review",
        Some("needs_input"),
    );
    w.album("a2", "B", "T");
    w.request(3, "a2", "metadata.identify", "awaiting_review", None);
    let s = w.snapshot();
    assert_eq!(row(&s, "a1").next.kind, NextKind::Question);
    assert_eq!(row(&s, "a1").next.target, q);
    assert_eq!(row(&s, "a2").next.kind, NextKind::Suggestion);
}

#[test]
fn waiting_research_alone_is_not_a_row() {
    let w = World::new();
    w.album("a1", "A", "T");
    w.request(1, "a1", "metadata.identify", "queued", None);
    let s = w.snapshot();
    assert!(s.albums.is_empty());
    assert_eq!((s.counts.albums, s.counts.waiting), (0, 1));
    assert!(s.working);

    w.finding("tags-out-of-sync", Some("a1"), "warn", "Tag");
    let s = w.snapshot();
    let a = row(&s, "a1");
    assert_eq!(a.in_progress, 1);
    assert_eq!(a.next.kind, NextKind::Finding);
    assert_eq!(s.counts.waiting, 0);
    // The waiting request is reachable from the row, after what needs a decision.
    assert_eq!(a.items.len(), 2);
    assert!(matches!(&a.items[1], Item::Request { state, .. } if state == "queued"));
}

#[test]
fn a_claimed_and_a_running_request_count_as_in_progress_beside_a_result() {
    let w = World::new();
    w.album("a1", "A", "T");
    w.request(1, "a1", "metadata.identify", "claimed", None);
    w.request(2, "a1", "metadata.correct", "running", None);
    w.request(
        3,
        "a1",
        "cover.research",
        "awaiting_review",
        Some("proposal"),
    );
    let s = w.snapshot();
    assert_eq!(row(&s, "a1").in_progress, 2);
    assert_eq!(row(&s, "a1").next.kind, NextKind::Suggestion);
}

#[test]
fn a_cancelled_request_alone_is_not_a_row() {
    let w = World::new();
    w.album("a1", "A", "T");
    w.request(1, "a1", "metadata.identify", "cancelled", None);
    let s = w.snapshot();
    assert!(s.albums.is_empty());
    assert_eq!(s.counts.waiting, 0);
    assert!(!s.working);
}

fn cluster(members: &[&str]) -> String {
    let m: Vec<String> = members
        .iter()
        .map(|a| format!("{{\"album_id\":\"{a}\"}}"))
        .collect();
    format!("{{\"headline\":\"X\",\"members\":[{}]}}", m.join(","))
}

#[test]
fn a_cluster_finding_is_one_group_in_no_albums_items() {
    let w = World::new();
    w.album("a1", "A", "T1");
    w.album("a2", "A", "T2");
    let id = w.finding_with(
        "inconsistent-artist-sort",
        Some("a1"),
        "warn",
        "Two spellings",
        Some(&cluster(&["a1", "a2"])),
    );
    w.finding("no-cover-art", Some("a2"), "info", "No cover art");
    let s = w.snapshot();
    assert_eq!(s.groups.len(), 1);
    let g = &s.groups[0];
    assert_eq!(g.finding_id, id);
    assert_eq!(g.anchor_album_id.as_deref(), Some("a1"));
    let members: Vec<_> = g.members.iter().map(|m| m.album_id.as_str()).collect();
    assert_eq!(members, ["a1", "a2"]);
    assert_eq!(g.members[0].label, "A - T1");
    assert_eq!(s.albums.len(), 1);
    assert_eq!(s.albums[0].album_id, "a2");
    assert_eq!(s.albums[0].items.len(), 1);
    assert_eq!(s.counts.albums, 2);
}

#[test]
fn a_group_stays_while_any_member_has_a_row() {
    let w = World::new();
    w.album("a2", "A", "T2");
    // The anchor was removed from the library; a set that lost both is gone.
    w.finding_with(
        "inconsistent-artist-sort",
        Some("gone"),
        "warn",
        "Two spellings",
        Some(&cluster(&["gone", "a2"])),
    );
    w.finding_with(
        "inconsistent-artist-sort",
        Some("gone2"),
        "warn",
        "Other",
        Some(&cluster(&["gone2", "gone3"])),
    );
    w.finding("tags-out-of-sync", None, "warn", "Library wide");
    let s = w.snapshot();
    assert_eq!(s.groups.len(), 2);
    let two = s
        .groups
        .iter()
        .find(|g| g.summary == "Two spellings")
        .unwrap();
    assert_eq!(two.members.len(), 1);
    assert_eq!(two.anchor_album_id, None);
}

#[test]
fn a_multi_disc_finding_is_a_group_only_across_albums() {
    let w = World::new();
    w.album("a1", "A", "Set");
    w.album("a2", "A", "Disc 1");
    w.album("a3", "A", "Disc 2");
    w.finding_with(
        "multi-disc-layout",
        Some("a1"),
        "info",
        "One folder",
        Some(&cluster(&["a1"])),
    );
    w.finding_with(
        "multi-disc-layout",
        Some("a2"),
        "info",
        "Two folders",
        Some(&cluster(&["a2", "a3"])),
    );
    let s = w.snapshot();
    assert_eq!(s.groups.len(), 1);
    assert_eq!(s.groups[0].summary, "Two folders");
    assert_eq!(s.albums.len(), 1);
    assert_eq!(s.albums[0].album_id, "a1");
}

#[test]
fn a_missing_album_only_offers_to_open_it() {
    let w = World::new();
    w.album("a1", "A", "T");
    w.finding("no-cover-art", Some("a1"), "info", "No cover art");
    w.request(1, "a1", "cover.research", "failed", None);
    w.missing("a1");
    let s = w.snapshot();
    let a = row(&s, "a1");
    assert!(a.missing);
    assert_eq!(a.next.kind, NextKind::OpenAlbum);
    assert_eq!(a.next.target, "a1");
    assert_eq!(a.items.len(), 2);
}

#[test]
fn an_ignored_finding_leaves_with_the_last_item() {
    let w = World::new();
    w.album("a1", "A", "T");
    let one = w.finding("no-cover-art", Some("a1"), "info", "No cover art");
    let two = w.finding("tags-out-of-sync", Some("a1"), "warn", "Tag");
    let conn = w.conn();
    findings::ignore_finding(&conn, one, None, NOW).unwrap();
    assert_eq!(row(&w.snapshot(), "a1").items.len(), 1);
    findings::ignore_finding(&conn, two, None, NOW).unwrap();
    assert!(w.snapshot().albums.is_empty());
}

#[test]
fn what_belongs_to_no_current_album_is_left_out() {
    let w = World::new();
    w.album("a1", "A", "T");
    w.album_in("old", "A", "T", "/somewhere/else");
    w.finding("no-cover-art", Some("nobody"), "info", "No cover art");
    w.finding("no-cover-art", Some("old"), "info", "No cover art");
    w.request(1, "old", "cover.research", "failed", None);
    w.request(2, "a1", "cover.research", "failed", None);
    w.conn()
        .execute("UPDATE library_epoch SET epoch = 'another'", [])
        .unwrap();
    let s = w.snapshot();
    assert!(s.albums.is_empty(), "{s:?}");
    assert!(s.groups.is_empty());
}

#[test]
fn a_permission_request_is_counted_apart_from_albums() {
    let w = World::new();
    w.approval("ap1", "2999-01-01T00:00:00Z");
    w.approval("ap2", "2000-01-01T00:00:00Z");
    let s = w.snapshot();
    assert_eq!((s.counts.albums, s.counts.requests), (0, 1));
    assert_eq!(s.requests.len(), 1);
    assert_eq!(s.requests[0].id, "ap1");
    assert_eq!(s.requests[0].expires_at, "2999-01-01T00:00:00Z");
}

#[test]
fn a_check_that_has_not_completed_here_is_named() {
    let w = World::new();
    assert!(w.snapshot().checks_failed.is_empty());
    w.run("no-cover-art", "failed", &w.lib);
    w.run("duplicate-tracks", "completed", "/somewhere/else");
    w.conn()
        .execute(
            "DELETE FROM check_runs WHERE check_id = 'filename-mismatch'",
            [],
        )
        .unwrap();
    assert_eq!(
        w.snapshot().checks_failed,
        ["no-cover-art", "duplicate-tracks", "filename-mismatch"]
    );
}

#[test]
fn a_run_in_progress_leaves_the_last_finished_one_standing() {
    let w = World::new();
    w.run("tags-out-of-sync", "running", &w.lib);
    assert!(w.snapshot().checks_failed.is_empty());
    // One that failed, or never finished here, is still named while it runs.
    w.run("no-cover-art", "failed", &w.lib);
    w.run("no-cover-art", "running", &w.lib);
    w.conn()
        .execute("DELETE FROM check_runs WHERE check_id = 'track-gaps'", [])
        .unwrap();
    w.run("track-gaps", "running", &w.lib);
    assert_eq!(w.snapshot().checks_failed, ["track-gaps", "no-cover-art"]);
}

#[test]
fn a_compilation_is_by_various_artists() {
    let w = World::new();
    w.album("a1", "One Contributor", "Hits");
    w.album("a2", "One Contributor", "More Hits");
    w.conn()
        .execute("UPDATE albums SET is_compilation = 1", [])
        .unwrap();
    w.finding("no-cover-art", Some("a1"), "info", "No cover art");
    w.finding_with(
        "inconsistent-artist-sort",
        Some("a2"),
        "warn",
        "Two spellings",
        Some(&cluster(&["a2"])),
    );
    let s = w.snapshot();
    assert_eq!(row(&s, "a1").artist, "Various Artists");
    assert_eq!(s.groups[0].members[0].label, "Various Artists - More Hits");
}

#[test]
fn the_same_data_reads_the_same_way_twice() {
    let w = eight_albums();
    w.request(
        1,
        "a7",
        "cover.research",
        "awaiting_review",
        Some("proposal"),
    );
    let a = w.snapshot();
    let b = w.snapshot();
    assert!(b.revision > a.revision);
    assert_eq!(a.albums, b.albums);
    assert_eq!(a.groups, b.groups);
    assert_eq!(a.counts, b.counts);
    // The suggestion outranks every finding, then severity, then artist.
    let order: Vec<_> = a.albums.iter().map(|r| r.album_id.as_str()).collect();
    assert_eq!(order, ["a7", "a1", "a2", "a3", "a4", "a5"]);
}

#[test]
fn every_finding_is_counted_past_the_list_limit() {
    let w = World::new();
    let conn = w.conn();
    library(&conn, &w.lib);
    conn.execute_batch("BEGIN").unwrap();
    for i in 0..10_050 {
        let id = format!("a{i:05}");
        conn.execute(
            "INSERT INTO albums (id, library_path, path, title) VALUES (?1, ?2, ?3, ?1)",
            params![id, w.lib, format!("{}/{id}", w.lib)],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO check_findings (check_id, album_id, severity, summary, first_seen_at, \
             last_seen_at) VALUES ('no-cover-art', ?1, 'info', 'No cover', ?2, ?2)",
            params![id, NOW],
        )
        .unwrap();
    }
    conn.execute_batch("COMMIT").unwrap();
    let s = w.snapshot();
    assert_eq!(s.counts.albums, 10_050);
    assert_eq!(s.counts.by_check, [("no-cover-art".to_string(), 10_050)]);
}

#[test]
fn reading_takes_no_guard_publishes_nothing_and_writes_nothing() {
    let w = eight_albums();
    w.app.relay().register_on(w.app.bus());
    let events = w.app.relay().connect();
    let _restore = hold_restore(&w.app);
    let watch = w.conn();
    let version = |c: &Connection| -> i64 {
        c.query_row("PRAGMA data_version", [], |r| r.get(0))
            .unwrap()
    };
    let before = version(&watch);
    assert_eq!(w.snapshot().counts.albums, 5);
    assert_eq!(version(&watch), before, "another connection saw a write");
    assert!(events.try_recv().is_none(), "an event was published");
    let _ = &w.scratch;
}

#[test]
fn a_part_that_cannot_be_read_is_named_and_the_rest_is_given() {
    for (table, part) in [
        ("check_findings", "findings"),
        ("delegated_work", "requests"),
        ("agent_approvals", "approvals"),
        ("check_runs", "runs"),
    ] {
        let w = eight_albums();
        w.approval("ap1", "2999-01-01T00:00:00Z");
        w.request(1, "a7", "cover.research", "failed", None);
        let raw = Connection::open(w.app.db_path()).unwrap();
        raw.pragma_update(None, "foreign_keys", "OFF").unwrap();
        raw.execute_batch(&format!("DROP TABLE {table}")).unwrap();
        let s = w.snapshot();
        assert_eq!(s.incomplete, [part], "{table}");
        assert_eq!(s.counts.requests, u64::from(part != "approvals"), "{table}");
        assert!(s.counts.albums > 0, "{table}");
    }
}

#[test]
fn revision_orders_the_data_it_was_read_with() {
    let w = Arc::new(World::new());
    library(&w.conn(), &w.lib);
    let stop = Arc::new(AtomicBool::new(false));
    let writer = {
        let (w, stop) = (w.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut i = 0;
            while !stop.load(Ordering::SeqCst) && i < 300 {
                let id = format!("a{i}");
                let conn = w.conn();
                conn.execute(
                    "INSERT INTO albums (id, library_path, path) VALUES (?1, ?2, ?3)",
                    params![id, w.lib, format!("{}/{id}", w.lib)],
                )
                .unwrap();
                findings::upsert_finding(&conn, "no-cover-art", Some(&id), "info", "x", None, NOW)
                    .unwrap();
                i += 1;
            }
        })
    };
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let w = w.clone();
            std::thread::spawn(move || {
                (0..30)
                    .map(|_| {
                        let s = w.snapshot();
                        (s.revision, s.counts.albums)
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let mut seen: Vec<(u64, u64)> = readers
        .into_iter()
        .flat_map(|r| r.join().unwrap())
        .collect();
    stop.store(true, Ordering::SeqCst);
    writer.join().unwrap();
    seen.sort_unstable();
    assert!(seen.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 <= w[1].1));
}

/// The cases the Review page runs too (`review-filter-cases.json`).
#[test]
fn the_filters_match_the_albums_the_page_lists() {
    let file = std::fs::read(musaic_testdata::public("review-filter-cases.json")).unwrap();
    let file: serde_json::Value = serde_json::from_slice(&file).unwrap();
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
    let list = |v: &serde_json::Value| v.as_array().unwrap().clone();
    let rank = |v: &serde_json::Value| u8::try_from(v.as_u64().unwrap()).unwrap();
    let item = |v: &serde_json::Value| match v["type"].as_str().unwrap() {
        "finding" => Item::Finding {
            id: v["id"].as_i64().unwrap(),
            check_id: text(&v["checkId"]),
            severity: "warn".into(),
            summary: String::new(),
        },
        _ => Item::Request {
            id: text(&v["id"]),
            group_id: text(&v["id"]),
            kind: "metadata.identify".into(),
            state: text(&v["state"]),
            asks_question: false,
        },
    };
    let snapshot = ReviewSnapshot {
        revision: 1,
        albums: list(&file["snapshot"]["albums"])
            .iter()
            .map(|a| AlbumDecision {
                album_id: text(&a["albumId"]),
                title: String::new(),
                artist: String::new(),
                missing: false,
                rank: rank(&a["rank"]),
                next: Next {
                    kind: NextKind::OpenAlbum,
                    target: text(&a["albumId"]),
                },
                items: list(&a["items"]).iter().map(item).collect(),
                in_progress: 0,
            })
            .collect(),
        groups: list(&file["snapshot"]["groups"])
            .iter()
            .map(|g| GroupDecision {
                finding_id: g["findingId"].as_i64().unwrap(),
                check_id: text(&g["checkId"]),
                severity: "warn".into(),
                summary: String::new(),
                rank: rank(&g["rank"]),
                members: list(&g["members"])
                    .iter()
                    .map(|m| Member {
                        album_id: text(&m["albumId"]),
                        label: String::new(),
                    })
                    .collect(),
                anchor_album_id: g["anchorAlbumId"].as_str().map(str::to_string),
            })
            .collect(),
        requests: Vec::new(),
        counts: Default::default(),
        incomplete: Vec::new(),
        checks_failed: Vec::new(),
        needs_network: Vec::new(),
        working: false,
    };
    let cases = list(&file["cases"]);
    assert!(!cases.is_empty());
    for case in cases {
        let filter = &case["filter"];
        let filter = Filter {
            kind: match filter["kind"].as_str().unwrap() {
                "all" => FilterKind::All,
                "check" => FilterKind::Check,
                "suggestions" => FilterKind::Suggestions,
                "failed" => FilterKind::Failed,
                other => panic!("{other}"),
            },
            check: filter["check"].as_str().map(str::to_string),
            album: filter["album"].as_str().map(str::to_string),
        };
        let want: Vec<String> = list(&case["albums"]).iter().map(text).collect();
        let new: Option<std::collections::BTreeSet<String>> = case
            .get("newAlbums")
            .map(|v| list(v).iter().map(text).collect());
        assert_eq!(
            matching_albums(&snapshot, &filter, new.as_ref()),
            want,
            "{}",
            case["name"]
        );
    }
}
