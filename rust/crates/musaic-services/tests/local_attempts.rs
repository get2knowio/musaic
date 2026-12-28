//! Every lookup through `ResolveParts::resolve_checked` leaves a record of
//! what it was made against and how it ended (spec 015). Invented albums and
//! MusicBrainz answers, a stub transport, no network.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use musaic_db::Db;
use musaic_db::local_attempts::{self, Attempt, FailReason, Outcome};
use musaic_events::{Bus, Event, Subscriber, Topic};
use musaic_net::{Request, Response, Transport, TransportError};
use musaic_resolve::db_store::DbStore;
use musaic_resolve::{Env, Resolver};
use musaic_services::attempt::attempt_digest;
use musaic_services::fingerprint::Fingerprinter;
use musaic_services::sources::{
    AcoustIdFingerprints, CheckedResolution, DbAlbums, NetMusicBrainz, ResolveParts,
};
use rusqlite::Connection;
use serde_json::json;

const RG: &str = "11111111-1111-4111-8111-111111111111";

/// How the pretend services behave.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// One release of the group.
    One,
    /// The search finds nothing.
    Nothing,
    /// Two releases that fit equally, with different tracklists.
    TwoTracklists,
    /// Two pressings of one tracklist.
    TwoPressings,
    Offline,
    Down,
    Cancelled,
    /// MusicBrainz finds nothing and AcoustID is unavailable.
    AudioDown,
}

#[derive(Clone)]
struct Stub {
    mode: Arc<Mutex<Mode>>,
    sent: Arc<AtomicUsize>,
}

fn release(n: u32, titles: [&str; 2]) -> serde_json::Value {
    json!({
        "id": format!("22222222-2222-4222-8222-22222222222{n}"),
        "date": format!("200{n}-01-01"),
        "title": "Night Drive",
        "media": [{"track-count": 2, "tracks": [
            {"title": titles[0], "length": 200000},
            {"title": titles[1], "length": 200000},
        ]}],
    })
}

impl Transport for Stub {
    fn send(&self, req: &Request) -> Result<Response, TransportError> {
        self.sent.fetch_add(1, Ordering::SeqCst);
        let mode = *self.mode.lock().unwrap();
        let answer = |status: u16, body: serde_json::Value| {
            Ok(Response {
                status,
                headers: Vec::new(),
                body: body.to_string().into_bytes(),
            })
        };
        match mode {
            Mode::Offline => {
                return Err(TransportError::Dns {
                    host: req.host().to_string(),
                });
            }
            Mode::Cancelled => return Err(TransportError::Stopped),
            Mode::Down => return answer(503, json!({})),
            _ => {}
        }
        let url = req.url();
        if req.host().contains("acoustid") {
            return answer(503, json!({}));
        }
        if req.host().contains("coverartarchive") {
            return answer(404, json!({}));
        }
        if url.contains("/release-group?") || url.contains("/release-group/?") {
            if matches!(mode, Mode::Nothing | Mode::AudioDown) {
                return answer(200, json!({"release-groups": []}));
            }
            return answer(
                200,
                json!({"release-groups": [{
                    "id": RG, "score": 100, "title": "Night Drive",
                    "first-release-date": "2001-01-01",
                    "artist-credit": [{"name": "Synthetic Artist"}],
                }]}),
            );
        }
        if url.contains("/release-group/") {
            return answer(200, json!({"id": RG, "title": "Night Drive"}));
        }
        let first = release(1, ["Dusk", "Dawn"]);
        let releases = match mode {
            Mode::TwoTracklists => vec![first, release(2, ["Dusk", "Daybreak"])],
            Mode::TwoPressings => vec![first, release(2, ["Dusk", "Dawn"])],
            _ => vec![first],
        };
        answer(200, json!({ "releases": releases }))
    }
}

struct Prints;

impl Fingerprinter for Prints {
    fn fingerprint(&self, _path: &Path) -> Result<(String, u64), String> {
        Ok(("AQAA".into(), 200))
    }

    fn implementation(&self) -> &str {
        "stub"
    }
}

struct World {
    _dir: tempfile::TempDir,
    lib: String,
    db: PathBuf,
    stub: Stub,
    parts: ResolveParts<Stub>,
}

impl World {
    fn new(mode: Mode) -> World {
        let dir = tempfile::tempdir().unwrap();
        let lib = musaic_scan::py_resolve(dir.path())
            .to_string_lossy()
            .into_owned();
        let db = dir.path().join("library.db");
        let conn = Db::open_or_create(&db).unwrap().0;
        conn.connection()
            .execute("INSERT INTO libraries(path) VALUES (?1)", [&lib])
            .unwrap();
        let stub = Stub {
            mode: Arc::new(Mutex::new(mode)),
            sent: Arc::default(),
        };
        let parts = ResolveParts {
            resolver: Arc::new(Resolver::new()),
            transport: stub.clone(),
            acoustid_key: None,
            fingerprinter: Arc::new(Prints),
            bus: Bus::new(),
            now_iso: Arc::new(|| "2026-12-01T00:00:00Z".to_owned()),
            now_epoch: Arc::new(|| 1_796_083_200),
        };
        let world = World {
            _dir: dir,
            lib,
            db,
            stub,
            parts,
        };
        world.album("a");
        world
    }

    /// An album of two tracks with no files on disk yet.
    fn album(&self, id: &str) {
        let folder = format!("{}/Synthetic Artist - Night Drive {id}", self.lib);
        std::fs::create_dir_all(&folder).unwrap();
        self.conn()
            .execute(
                "INSERT INTO albums(id, library_path, path, dir_name, title, artist, dir_artist,
                     dir_album, track_count, total_seconds, track_numbers_json)
                 VALUES (?1, ?2, ?3, 'd', 'Night Drive', 'Synthetic Artist', 'Synthetic Artist',
                     'Night Drive', 2, 400.0, '[1, 2]')",
                [id, &self.lib, &folder],
            )
            .unwrap();
    }

    fn files(&self, id: &str) {
        let folder = format!("{}/Synthetic Artist - Night Drive {id}", self.lib);
        for name in ["01.flac", "02.flac"] {
            std::fs::write(format!("{folder}/{name}"), b"not audio").unwrap();
        }
    }

    fn conn(&self) -> Connection {
        musaic_db::open_connection(&self.db).unwrap()
    }

    fn lookup(&self, id: &str) -> CheckedResolution {
        self.parts
            .resolve_checked(&self.conn(), Some(&self.lib), id, "", false)
            .unwrap()
    }

    fn attempts(&self, id: &str) -> Vec<Attempt> {
        local_attempts::of_albums(&self.conn(), Some(&format!("[\"{id}\"]"))).unwrap()
    }

    fn only(&self, id: &str) -> Attempt {
        let mut all = self.attempts(id);
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }

    fn digest(&self, id: &str) -> String {
        attempt_digest(&self.conn(), id).unwrap().unwrap()
    }

    /// The completed attempt for the album as it is now.
    fn current(&self, id: &str) -> Option<Attempt> {
        local_attempts::completed(&self.conn(), id, &self.digest(id)).unwrap()
    }

    fn sql(&self, sql: &str) {
        self.conn().execute_batch(sql).unwrap();
    }
}

#[test]
fn a_match_no_match_and_two_plausible_releases_are_told_apart() {
    for (mode, outcome) in [
        (Mode::One, Outcome::Matched),
        (Mode::TwoPressings, Outcome::Matched),
        (Mode::Nothing, Outcome::NoMatch),
        (Mode::TwoTracklists, Outcome::Ambiguous),
    ] {
        let w = World::new(mode);
        w.lookup("a");
        let got = w.only("a");
        assert_eq!((got.outcome, got.reason), (outcome, None));
        assert_eq!(got.inputs_digest, w.digest("a"));
    }
}

#[test]
fn a_passing_failure_is_recorded_with_its_reason() {
    for (mode, reason) in [
        (Mode::Offline, FailReason::Offline),
        (Mode::Down, FailReason::Service),
    ] {
        let w = World::new(mode);
        w.lookup("a");
        let got = w.only("a");
        assert_eq!((got.outcome, got.reason), (Outcome::Failed, Some(reason)));
        assert_eq!(w.current("a"), None);
    }
    let mut w = World::new(Mode::AudioDown);
    w.parts.acoustid_key = Some("synthetic".into());
    w.files("a");
    assert!(w.lookup("a").audio_incomplete);
    let got = w.only("a");
    assert_eq!(
        (got.outcome, got.reason),
        (Outcome::Failed, Some(FailReason::AudioIncomplete))
    );
}

#[test]
fn a_cancelled_lookup_records_nothing() {
    let w = World::new(Mode::Cancelled);
    w.lookup("a");
    assert_eq!(w.attempts("a"), []);
}

#[test]
fn the_match_the_lookup_stores_does_not_date_its_own_record() {
    let w = World::new(Mode::One);
    let before = w.digest("a");
    w.lookup("a");
    let stored: Option<String> = w
        .conn()
        .query_row("SELECT mb_release_group_mbid FROM albums", [], |r| r.get(0))
        .unwrap();
    assert_eq!(stored.as_deref(), Some(RG));
    assert_eq!(w.digest("a"), before);
    assert!(w.current("a").is_some());
}

#[test]
fn a_memoized_answer_adds_no_row_and_keeps_its_outcome() {
    let w = World::new(Mode::One);
    w.lookup("a");
    let first = w.only("a");
    let sent = w.stub.sent.load(Ordering::SeqCst);
    w.lookup("a");
    assert_eq!(w.stub.sent.load(Ordering::SeqCst), sent, "from the memo");
    assert_eq!(w.only("a"), first);

    // An answer whose audio matching did not finish stays a failure when it
    // is served again.
    let mut w = World::new(Mode::AudioDown);
    w.parts.acoustid_key = Some("synthetic".into());
    w.files("a");
    w.lookup("a");
    w.sql("DELETE FROM local_attempts");
    w.lookup("a");
    let again = w.only("a");
    assert_eq!(again.reason, Some(FailReason::AudioIncomplete));
}

/// Two lookups of one album at once: the second waits for the first and is
/// answered from the memo. Were an answer the services did not finish put
/// there, even for a moment, the second would record it as "found nothing"
/// and an offline album would be asked about. So the resolver itself, before
/// any caller can drop the answer, must not keep it.
#[test]
fn an_unfinished_answer_is_never_there_for_another_lookup_to_record() {
    for mode in [Mode::Offline, Mode::Down, Mode::Cancelled] {
        let w = World::new(mode);
        let conn = w.conn();
        let albums = DbAlbums {
            conn: &conn,
            library_dir: Some(&w.lib),
        };
        let store = DbStore::new(&conn, "2026-12-01T00:00:00Z".into());
        let mb = NetMusicBrainz::new(w.stub.clone());
        let incomplete = AtomicBool::new(false);
        let env = Env {
            albums: &albums,
            store: &store,
            mb: &mb,
            fingerprints: &AcoustIdFingerprints {
                conn: &conn,
                fingerprinter: &Prints,
                acoustid: None,
                bus: &w.parts.bus,
                now_iso: "2026-12-01T00:00:00Z",
                incomplete: &incomplete,
            },
            now_epoch_s: 1_796_083_200,
        };
        w.parts.resolver.resolve(&env, "a", "", false).unwrap();
        // The other lookup, at the moment the first has just let go.
        w.lookup("a");
        assert_eq!(w.current("a"), None);
        assert!(
            w.attempts("a").iter().all(|a| a.outcome == Outcome::Failed),
            "{:?}",
            w.attempts("a")
        );
    }
}

#[test]
fn what_a_lookup_reads_dates_the_record_and_nothing_else_does() {
    let changes = [
        ("UPDATE albums SET title = 'Other'", true),
        ("UPDATE albums SET track_count = 3", true),
        ("UPDATE albums SET total_seconds = 500.0", true),
        ("UPDATE albums SET track_numbers_json = '[1, 3]'", true),
        (
            "INSERT INTO album_blocked_mb_release_groups VALUES ('a', 'g', 't')",
            true,
        ),
        (
            "UPDATE albums SET cover_file = 'cover.jpg', has_embedded_cover = 1",
            false,
        ),
        ("UPDATE albums SET genre = 'Ambient'", false),
        (
            "UPDATE albums SET mb_last_checked_at = '2030-01-01T00:00:00Z'",
            false,
        ),
    ];
    for (change, dated) in changes {
        let w = World::new(Mode::One);
        w.lookup("a");
        w.sql(change);
        assert_eq!(w.current("a").is_none(), dated, "{change}");
    }
}

#[test]
fn a_renamed_album_keeps_its_completed_attempt() {
    let w = World::new(Mode::One);
    w.lookup("a");
    let mut conn = w.conn();
    let path = format!("{}/renamed", w.lib);
    musaic_db::renames::rename_album_directory(&mut conn, "a", "b", &path, "renamed").unwrap();
    assert!(w.current("b").is_some());
}

#[test]
fn the_cover_and_the_unplaced_tracks_are_recorded() {
    let w = World::new(Mode::One);
    w.lookup("a");
    let got = w.only("a");
    assert_eq!(
        (got.cover_found, got.unmatched_tracks),
        (Some(false), Some(0))
    );
    let w = World::new(Mode::One);
    w.files("a");
    w.lookup("a");
    assert_eq!(w.only("a").unmatched_tracks, Some(2));
    let w = World::new(Mode::Nothing);
    w.lookup("a");
    let got = w.only("a");
    assert_eq!((got.cover_found, got.unmatched_tracks), (None, None));
}

#[test]
fn a_write_that_fails_is_logged_and_the_lookup_still_answers() {
    let w = World::new(Mode::One);
    w.sql(
        "CREATE TRIGGER refuse BEFORE INSERT ON local_attempts
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    );
    let (answer, lines) = musaic_log::capture(|| w.lookup("a"));
    assert!(answer.resolution.anchor.is_some());
    assert_eq!(w.attempts("a"), []);
    assert!(
        lines.iter().any(|l| l.message.contains("lookup attempt")),
        "{lines:?}"
    );
}

#[test]
fn an_album_not_in_the_cache_records_nothing() {
    let w = World::new(Mode::One);
    w.lookup("unknown");
    // Another library's album is not this library's either.
    w.sql(
        "INSERT INTO libraries(path) VALUES ('/elsewhere');
         UPDATE albums SET library_path = '/elsewhere'",
    );
    w.lookup("a");
    assert_eq!(
        local_attempts::of_albums(&w.conn(), None).unwrap(),
        Vec::<Attempt>::new()
    );
}

/// Every event the lookup of `a` publishes.
fn published(w: &World) -> Vec<Event> {
    let seen: Arc<Mutex<Vec<Event>>> = Arc::default();
    let held = seen.clone();
    w.parts.bus.register(
        Topic::Event,
        Subscriber::from_fn(move |ev| {
            held.lock().unwrap().push(ev.clone());
            Ok(())
        })
        .name("test"),
    );
    w.lookup("a");
    std::mem::take(&mut *seen.lock().unwrap())
}

/// The match row as a check's recorded inputs cover it.
fn match_row(w: &World) -> Option<musaic_db::mb_anchor::MbAnchorRow> {
    musaic_db::mb_anchor::get_album_mb_anchor(&w.conn(), "a").unwrap()
}

fn matched(w: &World, release: u32, checked: &str) {
    w.sql(&format!(
        "UPDATE albums SET mb_release_group_mbid = '{RG}', mb_match_score = 95,
             mb_release_mbid = '22222222-2222-4222-8222-22222222222{release}',
             mb_last_checked_at = '{checked}'"
    ));
}

#[test]
fn a_lookup_that_writes_the_match_says_what_it_wrote() {
    let anchored = Event::AlbumMbAnchorSet {
        album_id: "a".into(),
        source: "musicbrainz".into(),
    };
    let refreshed = Event::AlbumMatchRefreshed {
        album_id: "a".into(),
    };
    let (old, new) = ("2001-01-01T00:00:00Z", "2026-11-30T00:00:00Z");

    let w = World::new(Mode::One);
    assert_eq!(published(&w), std::slice::from_ref(&anchored), "none held");

    // The same release, its time renewed.
    let w = World::new(Mode::One);
    matched(&w, 1, old);
    let before = match_row(&w);
    assert_eq!(published(&w), [refreshed]);
    assert_ne!(match_row(&w), before);

    let w = World::new(Mode::One);
    matched(&w, 2, old);
    assert_eq!(published(&w), [anchored], "another release");

    // Nothing written: a match read lately, no answer, nothing found.
    for (mode, checked) in [(Mode::One, new), (Mode::Offline, old), (Mode::Down, old)] {
        let w = World::new(mode);
        matched(&w, 1, checked);
        let before = match_row(&w);
        assert_eq!(published(&w), []);
        assert_eq!(match_row(&w), before);
    }
    assert_eq!(published(&World::new(Mode::Nothing)), []);
}
