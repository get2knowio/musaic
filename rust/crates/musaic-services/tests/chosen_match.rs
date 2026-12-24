//! A match the collector chose (spec 014, FR-008), through the production
//! sources: the track list the track-gaps fix reads, and an album lookup.
//! Neither may replace it, nor say it did.

mod common;
#[path = "common/editions.rs"]
mod fixture;

use std::sync::Arc;

use common::{build_album, connect, fresh_db, recording_bus};
use fixture::*;
use musaic_events::Event;
use musaic_net::{
    MusicBrainzClient, ReplayTransport, Request, Response, Transport, TransportError,
};
use musaic_resolve::Resolver;
use musaic_scan::TrackOrder;
use musaic_services::check_fixes::FixSources;
use musaic_services::production::{AppFixSources, Fingerprinting, SharedTransport};
use musaic_services::sources::ResolveParts;
use rusqlite::Connection;
use serde_json::{Value, json};

const NOW: &str = "2030-01-01T00:00:00Z";
const NOW_EPOCH: i64 = 1_893_456_000;

struct Shared(Arc<Stub>);

impl Transport for Shared {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        self.0.send(request)
    }
}

struct World {
    _tmp: tempfile::TempDir,
    conn: Connection,
    lib: String,
    album: String,
    parts: ResolveParts<SharedTransport>,
    events: Arc<std::sync::Mutex<Vec<Event>>>,
}

/// Night Drive with `releases` as the listing of its work.
fn world(releases: &[Value]) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let lib = musaic_scan::py_resolve(tmp.path()).join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    build_album(&lib, &night_drive());
    let album = musaic_scan::scan_album(&lib.join(NIGHT_DIR), TrackOrder::DiscTrack).unwrap();
    let lib = lib.to_string_lossy().into_owned();
    let mut conn = connect(&fresh_db(tmp.path()));
    musaic_db::albums::upsert_album(&mut conn, &lib, NOW, &album).unwrap();
    let stub = Arc::new(Stub::new());
    stub.answer(
        &MusicBrainzClient::<ReplayTransport>::browse_request(NIGHT_GROUP),
        json_response(&json!({"releases": releases})),
    );
    let (bus, events) = recording_bus();
    let fingerprinting = Fingerprinting::Unavailable("off".into());
    World {
        conn,
        lib,
        album: album.id,
        parts: ResolveParts {
            resolver: Arc::new(Resolver::new()),
            transport: Arc::new(Shared(stub)),
            acoustid_key: None,
            fingerprinter: fingerprinting.fingerprinter(),
            bus: (*bus).clone(),
            now_iso: Arc::new(|| NOW.to_string()),
            now_epoch: Arc::new(|| NOW_EPOCH),
        },
        events,
        _tmp: tmp,
    }
}

impl World {
    fn store(&self, release: &str, chosen: bool) {
        let done = if chosen {
            musaic_db::mb_anchor::set_chosen_mb_anchor(
                &self.conn,
                &self.album,
                NIGHT_GROUP,
                release,
                NOW,
            )
        } else {
            musaic_db::mb_anchor::set_album_mb_anchor(
                &self.conn,
                &self.album,
                NIGHT_GROUP,
                Some(release),
                100,
                NOW,
            )
        };
        assert!(done.unwrap());
    }

    fn stored(&self) -> (Option<String>, bool) {
        let a = musaic_db::mb_anchor::get_album_mb_anchor(&self.conn, &self.album)
            .unwrap()
            .unwrap();
        (a.release_mbid, a.chosen)
    }

    fn said(&self) -> usize {
        let events = self.events.lock().unwrap();
        events
            .iter()
            .filter(|e| matches!(e, Event::AlbumMbAnchorSet { .. }))
            .count()
    }

    /// The titles the track-gaps fix would compare the album with.
    fn tracklist(&mut self) -> usize {
        let fingerprinting = Fingerprinting::Unavailable("off".into());
        let sources = AppFixSources {
            parts: &self.parts,
            library_dir: Some(&self.lib),
            fingerprinting: &fingerprinting,
        };
        sources
            .find_tracklist(&mut self.conn, &self.album)
            .tracklist
            .len()
    }
}

#[test]
fn the_track_list_is_the_chosen_releases_own() {
    for (release, tracks) in [(NIGHT_ORIGINAL, 8), (NIGHT_REISSUE, 10)] {
        let mut w = world(&night_releases());
        w.store(release, true);
        assert_eq!(w.tracklist(), tracks);
        assert_eq!(w.stored(), (Some(release.to_string()), true));
        assert_eq!(w.said(), 0);
    }
}

#[test]
fn a_chosen_release_that_is_not_listed_gives_no_other_releases_tracks() {
    let mut w = world(&night_releases()[1..]);
    w.store(NIGHT_ORIGINAL, true);
    assert_eq!(w.tracklist(), 0, "not the reissue's ten");
    assert_eq!(w.stored(), (Some(NIGHT_ORIGINAL.to_string()), true));
    assert_eq!(w.said(), 0);

    // One a lookup stored follows the listing, and says so.
    let mut w = world(&night_releases()[1..]);
    w.store(NIGHT_ORIGINAL, false);
    assert_eq!(w.tracklist(), 10);
    assert_eq!(w.stored(), (Some(NIGHT_REISSUE.to_string()), false));
    assert_eq!(w.said(), 1);
}

#[test]
fn an_album_lookup_leaves_the_chosen_match_and_says_nothing() {
    for releases in [night_releases(), night_releases()[1..].to_vec()] {
        for force in [false, true] {
            let w = world(&releases);
            w.store(NIGHT_ORIGINAL, true);
            w.parts
                .resolve(&w.conn, Some(&w.lib), &w.album, "", force)
                .unwrap();
            assert_eq!(w.stored(), (Some(NIGHT_ORIGINAL.to_string()), true));
            assert_eq!(w.said(), 0);
        }
    }
}
