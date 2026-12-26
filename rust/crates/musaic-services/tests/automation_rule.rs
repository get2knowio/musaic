//! The rule's answer for one album (spec 020): which albums it may not look
//! at, what it would do with the others and why, and the digest of what it
//! read. Generated files and synthetic answers; nothing is written.

#[path = "common/editions.rs"]
mod catalog;
#[path = "common/flac.rs"]
mod flac;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use catalog::{Stub, TIDES_GROUP, TIDES_SECONDS, TIDES_TITLES, json_response, tides};
use musaic_db::automation_runs::Outcome;
use musaic_net::{MusicBrainzClient, ReplayTransport};
use musaic_services::automation_rule::{Evaluate, Evaluation, digests, evaluate};
use musaic_services::scan::HeldAlbums;
use rusqlite::{Connection, params};
use serde_json::{Value, json};

type Mb = MusicBrainzClient<ReplayTransport>;

const ARTIST: &str = "Harbour Lights Trio";
const NOW: &str = "2030-01-01T00:00:00Z";
const ALBUM: &str = "tides";

fn release_id(n: u32) -> String {
    format!("bbbbbbbb-0000-4000-8000-{n:012}")
}

/// A release of Tides with these track lengths; `None` is unknown.
fn release(n: u32, seconds: &[Option<u64>]) -> Value {
    let tracks: Vec<Value> = seconds
        .iter()
        .enumerate()
        .map(|(i, s)| {
            json!({
                "position": i + 1,
                "title": TIDES_TITLES[i],
                "length": s.map(|s| s * 1000),
            })
        })
        .collect();
    json!({
        "id": release_id(n),
        "title": "Tides",
        "date": "1987-03-02",
        "country": "NO",
        "label-info": [{"label": {"name": "Invented Records"}}],
        "artist-credit": [{"name": ARTIST}],
        "media": [{"format": "CD", "position": 1, "track-count": tracks.len(),
                   "tracks": tracks}],
    })
}

fn exact(n: u32) -> Value {
    release(n, &TIDES_SECONDS.map(Some))
}

/// A release with a track fewer: ruled out.
fn shorter(n: u32) -> Value {
    release(n, &TIDES_SECONDS.map(Some)[..4])
}

/// The catalog holding one group of Tides with `releases`.
fn answering(releases: &[Value]) -> Stub {
    let stub = Stub::default();
    let group = json!({
        "id": TIDES_GROUP,
        "title": "Tides",
        "score": 100,
        "artist-credit": [{"name": ARTIST}],
    });
    stub.answer(
        &Mb::listing_search_request(ARTIST, "Tides"),
        json_response(&json!({"count": 1, "release-groups": [group]})),
    );
    stub.answer(
        &Mb::editions_request(TIDES_GROUP, 0),
        json_response(&json!({"release-count": releases.len(), "releases": releases})),
    );
    stub
}

fn unique() -> Stub {
    answering(&[shorter(1), exact(2)])
}

struct World {
    _tmp: tempfile::TempDir,
    db: musaic_db::Db,
    lib: String,
    dir: PathBuf,
    config: PathBuf,
    held: HeldAlbums,
}

impl World {
    fn new() -> World {
        World::with(tides())
    }

    fn with(recipe: Value) -> World {
        let tmp = tempfile::tempdir().unwrap();
        let root = musaic_scan::py_resolve(tmp.path());
        let lib = root.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        flac::build_album(&lib, &recipe);
        let dir = lib.join(recipe["dir"].as_str().unwrap());
        let config = root.join("config");
        std::fs::create_dir_all(&config).unwrap();
        let db = musaic_db::Db::open_or_create(config.join("library.db"))
            .unwrap()
            .0;
        let w = World {
            lib: lib.to_string_lossy().into_owned(),
            dir,
            config,
            db,
            held: HeldAlbums::default(),
            _tmp: tmp,
        };
        w.conn()
            .execute("INSERT INTO libraries (path) VALUES (?1)", [&w.lib])
            .unwrap();
        w.row(ALBUM, &w.dir);
        w
    }

    fn row(&self, id: &str, dir: &Path) {
        self.conn()
            .execute(
                "INSERT INTO albums (id, library_path, path, dir_name, artist, title, \
                     track_count) VALUES (?1, ?2, ?3, ?1, ?4, 'Tides', 5)",
                params![id, self.lib, dir.to_str().unwrap(), ARTIST],
            )
            .unwrap();
    }

    fn conn(&self) -> &Connection {
        self.db.connection()
    }

    fn sql(&self, sql: &str) {
        self.conn().execute_batch(sql).unwrap();
    }

    fn evaluate(&self, stub: &Stub) -> Evaluation {
        evaluate(
            self.conn(),
            stub,
            &Evaluate {
                library_path: &self.lib,
                album_id: ALBUM,
                held: &self.held,
                now_iso: NOW,
            },
        )
        .unwrap()
    }

    /// The outcome and reason, sending requests as needed.
    fn answer(&self, stub: &Stub) -> (Outcome, Option<String>) {
        let e = self.evaluate(stub);
        (e.outcome, e.reason.map(str::to_owned))
    }

    /// The album is excluded as `reason` before anything is asked.
    fn excluded(&self, reason: &str) {
        let stub = unique();
        assert_eq!(
            self.answer(&stub),
            (Outcome::Excluded, Some(reason.to_owned()))
        );
        assert!(stub.sent().is_empty(), "{:?}", stub.sent());
    }

    fn inputs(&self) -> String {
        digests(self.conn(), ALBUM).unwrap().unwrap().inputs
    }

    fn file(&self, number: usize) -> PathBuf {
        self.dir
            .join(format!("{number:02} - {}.flac", TIDES_TITLES[number - 1]))
    }

    /// Write `file` again with these tags changed; an empty value removes one.
    fn retag(&self, number: usize, changes: &[(&str, &str)]) {
        let recipe = tides();
        let mut tags: Vec<(String, String)> = recipe["files"][number - 1]["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|kv| {
                (
                    kv[0].as_str().unwrap().to_owned(),
                    kv[1].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        for (key, value) in changes {
            tags.retain(|(k, _)| k != key);
            if !value.is_empty() {
                tags.push(((*key).to_owned(), (*value).to_owned()));
            }
        }
        std::fs::write(
            self.file(number),
            flac::flac_bytes(&tags, TIDES_SECONDS[number - 1], 1024),
        )
        .unwrap();
    }

    fn retag_all(&self, changes: &[(&str, &str)]) {
        for n in 1..=5 {
            self.retag(n, changes);
        }
    }
}

fn would_confirm() -> (Outcome, Option<String>) {
    (Outcome::WouldConfirm, None)
}

fn answer(outcome: Outcome, reason: &str) -> (Outcome, Option<String>) {
    (outcome, Some(reason.to_owned()))
}

// ---------- the six cases, and what never counts ----------

#[test]
fn the_unique_release_would_be_confirmed() {
    let w = World::new();
    let got = w.evaluate(&unique());
    assert_eq!(got.outcome, Outcome::WouldConfirm);
    assert_eq!(got.release_mbid.as_deref(), Some(release_id(2).as_str()));
    assert_eq!(got.release_group_mbid.as_deref(), Some(TIDES_GROUP));
    assert_eq!(got.inputs.as_ref().unwrap().inputs, w.inputs());
    let evidence: Value = serde_json::from_str(got.evidence.as_deref().unwrap()).unwrap();
    assert_eq!(evidence["release"]["title"], "Tides");
    assert_eq!(evidence["release"]["date"], "1987-03-02");
    assert_eq!(evidence["release"]["country"], "NO");
    assert_eq!(evidence["release"]["labels"], json!(["Invented Records"]));
    assert_eq!(evidence["compared"]["releases"], 2);
    assert_eq!(evidence["compared"]["tracks"], 5);
    assert!(!got.evidence.unwrap().contains(&w.lib));
}

#[test]
fn two_plausible_editions_are_not_unique() {
    let w = World::new();
    let got = w.evaluate(&answering(&[exact(1), exact(2)]));
    assert_eq!(got.outcome, Outcome::NotUnique);
    assert_eq!(got.release_mbid, None);
}

#[test]
fn missing_durations_are_incomplete() {
    let w = World::new();
    let unknown = release(3, &[None; 5]);
    assert_eq!(
        w.answer(&answering(std::slice::from_ref(&unknown))),
        answer(Outcome::Incomplete, "release_unclear")
    );
    // Beside one that fits, too.
    assert_eq!(
        w.answer(&answering(&[exact(2), unknown])),
        answer(Outcome::Incomplete, "release_unclear")
    );
    assert_eq!(w.answer(&answering(&[shorter(1)])), (Outcome::NoFit, None));
    let failing = unique();
    failing.fail("release-group=");
    assert_eq!(
        w.answer(&failing),
        answer(Outcome::CouldNotEvaluate, "lookup_failed")
    );
    let offline = unique();
    offline.set_offline(true);
    assert_eq!(
        w.answer(&offline),
        answer(Outcome::CouldNotEvaluate, "offline")
    );
}

#[test]
fn a_rejected_release_is_excluded() {
    let w = World::new();
    w.sql("INSERT INTO album_blocked_mb_release_groups VALUES ('tides', 'g', 't')");
    w.excluded("rejected");
}

#[test]
fn a_group_anchor_alone_is_not_confirmation() {
    let w = World::new();
    w.sql(&format!(
        "UPDATE albums SET mb_release_group_mbid = '{TIDES_GROUP}'"
    ));
    assert_eq!(w.answer(&unique()), would_confirm());
    assert_eq!(
        w.answer(&answering(&[exact(1), exact(2)])),
        (Outcome::NotUnique, None)
    );
}

#[test]
fn a_missing_folder_is_excluded() {
    let w = World::new();
    std::fs::remove_dir_all(&w.dir).unwrap();
    // Gone and not yet observed by a scan: nothing is decided about it.
    assert_eq!(
        w.answer(&unique()),
        answer(Outcome::CouldNotEvaluate, "folder_unreadable")
    );
    w.sql("UPDATE albums SET missing_since = 't'");
    w.excluded("missing");
}

#[test]
fn a_high_score_and_a_stored_release_count_for_nothing() {
    let w = World::new();
    w.sql(&format!(
        "UPDATE albums SET mb_release_group_mbid = '{TIDES_GROUP}', \
             mb_release_mbid = '{}', mb_match_score = 100",
        release_id(1)
    ));
    assert_eq!(
        w.answer(&answering(&[exact(1), exact(2)])),
        (Outcome::NotUnique, None)
    );
    let got = w.evaluate(&unique());
    assert_eq!(got.release_mbid.as_deref(), Some(release_id(2).as_str()));
}

#[test]
fn files_that_disagree_on_the_album_are_incomplete() {
    for (key, value) in [("album", "Tides II"), ("albumartist", "Someone")] {
        let w = World::new();
        w.retag(3, &[(key, value)]);
        let stub = unique();
        assert_eq!(
            w.answer(&stub),
            answer(Outcome::Incomplete, "tags_disagree"),
            "{key}"
        );
        assert!(stub.sent().is_empty());
    }
}

#[test]
fn the_folder_name_does_not_stand_in_for_a_tag() {
    let w = World::new();
    w.retag_all(&[("album", "")]);
    let stub = unique();
    assert_eq!(w.answer(&stub), answer(Outcome::Incomplete, "tags_missing"));
    assert!(stub.sent().is_empty());
    // The artist tag stands in for a missing album artist.
    let w = World::new();
    w.retag_all(&[("albumartist", "")]);
    assert_eq!(w.answer(&unique()), would_confirm());
    // The row's names are not the files' names.
    let w = World::new();
    w.sql("UPDATE albums SET title = 'Another', artist = 'Another'");
    assert_eq!(w.answer(&unique()), would_confirm());
}

#[test]
fn one_disc_folder_of_a_set_does_not_fit() {
    let w = World::new();
    w.retag_all(&[("discnumber", "1")]);
    let mut set = exact(2);
    let second = set["media"][0].clone();
    set["media"].as_array_mut().unwrap().push(second);
    assert_eq!(w.answer(&answering(&[set])), (Outcome::NoFit, None));
}

/// A set kept in a folder a disc, of which another release holds just the first
/// disc: the files say there is more, so that release is not theirs.
#[test]
fn a_disc_of_a_set_is_not_the_release_with_that_disc_alone() {
    for tags in [
        &[("discnumber", "1"), ("disctotal", "2")][..],
        &[("discnumber", "1"), ("totaldiscs", "2")],
        &[("discnumber", "1/2")],
    ] {
        let w = World::new();
        w.retag_all(tags);
        assert_eq!(
            w.answer(&unique()),
            answer(Outcome::Incomplete, "disc_of_a_set"),
            "{tags:?}"
        );
    }
    let w = World::new();
    w.retag_all(&[("discnumber", "1/1")]);
    assert_eq!(w.answer(&unique()), would_confirm());
}

type Files = BTreeMap<PathBuf, (Vec<u8>, SystemTime)>;

/// Every row of every table, and every file of the album.
fn snapshot(w: &World) -> (Vec<String>, Files) {
    let names: Vec<String> = w
        .conn()
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut rows = Vec::new();
    for name in names {
        let mut stmt = w
            .conn()
            .prepare(&format!("SELECT * FROM \"{name}\""))
            .unwrap();
        let n = stmt.column_count();
        let found = stmt
            .query_map([], |r| {
                (0..n)
                    .map(|i| r.get::<_, rusqlite::types::Value>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map(|v| format!("{name}: {v:?}"))
            })
            .unwrap()
            .map(Result::unwrap);
        rows.extend(found);
    }
    let files = std::fs::read_dir(&w.dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (
                e.path(),
                (
                    std::fs::read(e.path()).unwrap(),
                    e.metadata().unwrap().modified().unwrap(),
                ),
            )
        })
        .collect();
    (rows, files)
}

#[test]
fn evaluating_writes_nothing() {
    let w = World::new();
    let before = snapshot(&w);
    assert_eq!(w.answer(&unique()), would_confirm());
    assert_eq!(snapshot(&w), before);
    assert!(!w.config.join("automation.json").exists());
}

// ---------- the exclusions, each before any request ----------

#[test]
fn collector_choice() {
    let w = World::new();
    w.sql("UPDATE albums SET mb_anchor_chosen = 1");
    w.excluded("collector_choice");
}

#[test]
fn rejected() {
    let w = World::new();
    musaic_db::mb_anchor::add_blocked_mb_release_group(w.conn(), ALBUM, TIDES_GROUP, NOW).unwrap();
    w.excluded("rejected");
}

fn delegated(w: &World, kind: &str, state: &str) {
    w.sql(&format!(
        "INSERT INTO delegated_work (id, group_id, kind, album_id, library_epoch, \
             base_revision, state, input_json, input_digest, created_at, updated_at, \
             available_at, attempts, max_attempts) \
         SELECT 'w', 'g', '{kind}', 'tides', epoch, 'r', '{state}', '{{}}', 'd', \
             1, 1, 1, 0, 3 FROM library_epoch"
    ));
}

#[test]
fn discarded_identity_suggestion() {
    let w = World::new();
    delegated(&w, "metadata.correct", "discarded");
    w.excluded("prior_decision");
}

fn proposal(w: &World, state: &str) {
    w.sql(&format!(
        "INSERT INTO agent_pairings (id, name, scopes, secret_fingerprint, created_at) \
             VALUES ('p', 'helper', '[]', 'f', 't');
         INSERT INTO agent_proposals (id, pairing_id, album_id, base_revision, patch, digest, \
             kinds, diff, created_at, expires_at) \
             VALUES ('pr', 'p', 'tides', 'r', '{{}}', 'd', '[]', '{{}}', 't', 't');
         INSERT INTO agent_approvals (id, pairing_id, action, proposal_id, request_digest, \
             kinds, state, created_at, expires_at) \
             VALUES ('c', 'p', 'fix_apply', 'pr', 'd', '[]', '{state}', 't', \
             '2031-01-01T00:00:00Z')"
    ));
}

#[test]
fn declined_proposal() {
    let w = World::new();
    proposal(&w, "denied");
    w.excluded("prior_decision");
}

#[test]
fn ignored_match_finding() {
    for check in ["unidentified-album", "tags-out-of-sync"] {
        let w = World::new();
        w.sql(&format!(
            "INSERT INTO check_findings (check_id, album_id, summary, detail_json, \
                 first_seen_at, last_seen_at, ignored_at) \
             VALUES ('{check}', 'tides', 's', '{{}}', 't', 't', 't')"
        ));
        w.excluded("prior_decision");
    }
    // Another ignored finding says nothing of the match.
    let w = World::new();
    w.sql(
        "INSERT INTO check_findings (check_id, album_id, summary, detail_json, \
             first_seen_at, last_seen_at, ignored_at) \
         VALUES ('no-cover-art', 'tides', 's', '{}', 't', 't', 't')",
    );
    assert_eq!(w.answer(&unique()), would_confirm());
}

#[test]
fn unresolved_request() {
    for state in ["queued", "awaiting_review"] {
        let w = World::new();
        delegated(&w, "cover.research", state);
        w.excluded("open_request");
    }
}

#[test]
fn suggestion_awaiting_approval() {
    let w = World::new();
    proposal(&w, "pending");
    w.excluded("awaiting_approval");
}

#[test]
fn missing() {
    let w = World::new();
    w.sql("UPDATE albums SET missing_since = 't'");
    w.excluded("missing");
}

#[test]
fn held_by_a_save() {
    let mut w = World::new();
    w.held = HeldAlbums {
        ids: Default::default(),
        paths: [w.dir.to_string_lossy().into_owned()].into_iter().collect(),
    };
    w.excluded("held");
}

#[test]
fn held_by_a_conversion() {
    let mut w = World::new();
    w.held.ids.insert(ALBUM.to_owned());
    w.excluded("held");
}

#[test]
fn an_earlier_rule_confirmation() {
    let w = World::new();
    w.sql(&format!(
        "UPDATE albums SET mb_anchor_chosen = 1, mb_release_mbid = 'r';
         INSERT INTO release_confirmations (album_id, release_mbid, confirmed_by, rule_id) \
             VALUES ('{ALBUM}', 'r', 'rule', 'confirm-unique-release@1')"
    ));
    w.excluded("earlier_confirmation");
}

#[test]
fn an_album_that_is_gone() {
    let w = World::new();
    w.sql("DELETE FROM albums");
    let stub = unique();
    assert_eq!(w.answer(&stub), (Outcome::Gone, None));
    assert!(stub.sent().is_empty());
}

// ---------- the digest ----------

#[test]
fn a_tag_edited_on_disk_changes_the_digest() {
    let w = World::new();
    let before = digests(w.conn(), ALBUM).unwrap().unwrap();
    assert_eq!(w.inputs(), before.inputs);
    w.retag(2, &[("date", "1999")]);
    let after = digests(w.conn(), ALBUM).unwrap().unwrap();
    assert_ne!(after.inputs, before.inputs);
    assert_eq!(after.database, before.database);
}

#[test]
fn a_replaced_file_changes_it() {
    let w = World::new();
    let before = w.inputs();
    let other = w.dir.join("other.tmp");
    std::fs::copy(w.file(1), &other).unwrap();
    std::fs::rename(&other, w.file(1)).unwrap();
    assert_ne!(w.inputs(), before);
    let before = w.inputs();
    std::fs::remove_file(w.file(5)).unwrap();
    assert_ne!(w.inputs(), before);
}

#[test]
fn a_new_block_changes_it() {
    let w = World::new();
    let before = digests(w.conn(), ALBUM).unwrap().unwrap();
    w.sql("INSERT INTO album_blocked_mb_release_groups VALUES ('tides', 'g', 't')");
    let after = digests(w.conn(), ALBUM).unwrap().unwrap();
    assert_ne!(after.database, before.database);
    assert_ne!(after.inputs, before.inputs);
}

#[test]
fn a_changed_match_changes_it() {
    let w = World::new();
    let mut seen = vec![w.inputs()];
    for change in [
        "UPDATE albums SET mb_release_group_mbid = 'g'",
        "UPDATE albums SET mb_release_mbid = 'r'",
        "UPDATE albums SET mb_anchor_chosen = 1",
        "UPDATE albums SET missing_since = 't'",
    ] {
        w.sql(change);
        let now = w.inputs();
        assert!(!seen.contains(&now), "{change}");
        seen.push(now);
    }
}

#[test]
fn an_unrelated_album_does_not() {
    let w = World::new();
    let before = w.inputs();
    w.row("other", &w.dir.with_file_name("elsewhere"));
    w.sql("UPDATE albums SET mb_anchor_chosen = 1, missing_since = 't' WHERE id = 'other'");
    w.sql("INSERT INTO album_blocked_mb_release_groups VALUES ('other', 'g', 't')");
    // What the collector's scores and check times say is no input either.
    w.sql("UPDATE albums SET mb_match_score = 1 WHERE id = 'tides'");
    assert_eq!(w.inputs(), before);
}
