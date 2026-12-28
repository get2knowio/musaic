//! Production implementations of `musaic-resolve`'s source traits.
//!
//! * [`NetMusicBrainz`]: [`MusicBrainzSource`] over `musaic-net`'s
//!   MusicBrainz and Cover Art Archive clients, generic over the transport
//!   (the paced live one from `LiveClients`, or the replay one wrapped in
//!   `FollowRedirects`).
//! * [`DbAlbums`]: [`AlbumSource`] over the library database and the files
//!   on disk (`services.albums.cached_album_dict`, `list_album_filenames`,
//!   `read_tracks`).
//! * [`AcoustIdFingerprints`]: [`FingerprintSource`] for Tier 0c. As in the
//!   Python app's `_try_fingerprint_vote`, it first runs
//!   [`fingerprint_album`](crate::fingerprint::fingerprint_album) (cached
//!   rows when complete, with any lookup that is due made from the stored
//!   fingerprint; otherwise computed, looked up, stored and
//!   announced), then hands the resolver every AcoustID result of every
//!   track: the answers that call just received, and a fresh
//!   lookup of the stored fingerprint for the others (as the Python app's vote
//!   does; that answer is not stored).
//!
//! Threading: everything here borrows a `rusqlite::Connection`, which is
//! not `Sync`, so a host builds these inside the blocking task
//! (`spawn_blocking`) from owned, `Send + Sync + 'static` parts: a
//! transport (`LivePaced`, or `Arc<FollowRedirects<ReplayTransport>>`), an
//! AcoustID key `String`, an `Arc<dyn Fingerprinter>`, a `Bus` (clone) and
//! a clock. [`ResolveParts`] bundles them and is checked to be all three.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use musaic_db::local_attempts::{self, Attempt, FailReason, Outcome};
use musaic_db::mb_anchor::MbAnchorRow;
use musaic_events::{Bus, Event};
use musaic_net::{
    AcoustIdClient, ClientError, CoverArtClient, FrontCover, MusicBrainzClient, Transport,
};
use musaic_resolve::source::{
    AlbumRecord, AlbumSource, FingerprintLookups, FingerprintSource, FlacTrack, MusicBrainzSource,
    NetError, TrackLookup, TrackNumber,
};
use musaic_resolve::{AlbumResolution, Env, Resolved, Resolver, db_store::DbStore};
use musaic_scan::{flacmeta, list_flacs, py_resolve};
use rusqlite::{Connection, OptionalExtension};

use crate::attempt::attempt_digest;
use crate::clock::Clock;
use crate::fingerprint::{
    AcoustIdLookup, FingerprintEnv, Fingerprinter, NO_KEY_REASON, fingerprint_album, net_error,
};

/// [`MusicBrainzSource`] over the `musaic-net` clients.
#[derive(Debug, Clone)]
pub struct NetMusicBrainz<T> {
    pub musicbrainz: MusicBrainzClient<T>,
    pub cover_art: CoverArtClient<T>,
    /// Set when a MusicBrainz request failed for a reason other than an
    /// answer (network, server error, rate limit, unreadable body): what
    /// was resolved through this source may be incomplete.
    pub failed: Arc<AtomicBool>,
    /// Why, for the record of the attempt: the services could not be reached
    /// (offline), or the request was stopped by its caller.
    pub unreachable: Arc<AtomicBool>,
    pub cancelled: Arc<AtomicBool>,
}

impl<T: Transport + Clone> NetMusicBrainz<T> {
    /// Both clients on one transport, at the real origins.
    pub fn new(transport: T) -> Self {
        Self {
            musicbrainz: MusicBrainzClient::new(transport.clone()),
            cover_art: CoverArtClient::new(transport),
            failed: Arc::default(),
            unreachable: Arc::default(),
            cancelled: Arc::default(),
        }
    }
}

/// A failure that says nothing about MusicBrainz's data: anything but the
/// answer "not found" (404). A proxy's 403 or 407, a rate limit, a 5xx or any
/// other status is not MusicBrainz telling us about the release, so the
/// resolution it leaves behind is incomplete and is not trusted.
///
/// 400 is not an answer either: MusicBrainz sends it for a malformed MBID or
/// search query, which says our request was wrong, not that there is nothing
/// to find, and an album recorded as checked on that basis would never be
/// looked at again.
///
/// A cancelled request is not an outage but it is not an answer either: the
/// resolution it leaves behind is incomplete, so it is treated the same way
/// (not remembered, and a check leaves the album's findings as they are).
pub(crate) fn is_outage(e: &NetError) -> bool {
    match e {
        NetError::Http(s) => *s != 404,
        NetError::Network(_) | NetError::Parse(_) | NetError::Cancelled => true,
    }
}

impl<T: Transport> NetMusicBrainz<T> {
    /// Records why a request made no answer.
    fn note(&self, e: &ClientError) {
        if let ClientError::Transport(t) = e {
            if t.is_offline() {
                self.unreachable.store(true, Ordering::SeqCst);
            }
            if t.is_cancelled() {
                self.cancelled.store(true, Ordering::SeqCst);
            }
        }
    }

    fn body(&self, req: musaic_net::Request) -> Result<Vec<u8>, NetError> {
        let r = self.musicbrainz.body(req).map_err(|e| {
            self.note(&e);
            net_error(e)
        });
        if let Err(e) = &r
            && is_outage(e)
        {
            self.failed.store(true, Ordering::SeqCst);
        }
        r
    }
}

type Mbc = MusicBrainzClient<musaic_net::ReplayTransport>;

impl<T: Transport> MusicBrainzSource for NetMusicBrainz<T> {
    fn unanswered(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }

    fn search_release_groups(&self, artist: &str, title: &str) -> Result<Vec<u8>, NetError> {
        self.body(Mbc::search_request(artist, title))
    }

    fn browse_releases(&self, release_group: &str) -> Result<Vec<u8>, NetError> {
        self.body(Mbc::browse_request(release_group))
    }

    fn browse_release_dates(&self, release_group: &str) -> Result<Vec<u8>, NetError> {
        self.body(Mbc::release_dates_request(release_group))
    }

    fn lookup_release_group(&self, release_group: &str) -> Result<Vec<u8>, NetError> {
        self.body(Mbc::release_group_request(release_group))
    }

    /// Cover Art Archive: 404 means "no front cover", an answer (it is what
    /// the archive says for a release group without one). Any other status,
    /// and a request that did not complete, is an outage like a
    /// MusicBrainz one: the cover might exist.
    fn cover_front_status(&self, release_group: &str) -> Result<u16, NetError> {
        let r = match self.cover_art.check_front(release_group) {
            FrontCover::Verified { .. } => Ok(200),
            FrontCover::Missing => Ok(404),
            FrontCover::Status(s) => Ok(s),
            FrontCover::Failed(e) => {
                if e.is_offline() {
                    self.unreachable.store(true, Ordering::SeqCst);
                }
                if e.is_cancelled() {
                    self.cancelled.store(true, Ordering::SeqCst);
                    Err(NetError::Cancelled)
                } else {
                    Err(NetError::Network(e.to_string()))
                }
            }
        };
        let outage = match &r {
            Ok(s) => *s != 200 && *s != 404,
            Err(e) => is_outage(e),
        };
        if outage {
            self.failed.store(true, Ordering::SeqCst);
        }
        r
    }
}

/// The check fixes' MusicBrainz name search
/// (`mb_lookup.find_release(album, fetch_cover=..., fetch_tracklist=...)`).
/// Runs [`musaic_resolve::find_release::find_release_for_fix`]; when that
/// says so (a confident hit that passed the track-count and duration
/// check) the anchor is saved with `mb_last_checked_at = now_iso` and
/// `AlbumMbAnchorSet(album_id, "musicbrainz")` is published, as the Python
/// app did for every confident hit. A failed write is not raised and
/// publishes nothing (the Python app logged it). Returns the match, which the fix path
/// uses exactly as before.
pub fn find_release_for_fix(
    conn: &Connection,
    bus: &Bus,
    album: &AlbumRecord,
    opts: musaic_resolve::find_release::FindOptions<'_>,
    mb: &dyn MusicBrainzSource,
    now_iso: &str,
) -> musaic_resolve::find_release::MbMatch {
    use musaic_resolve::find_release::FixAnchor;
    let found = musaic_resolve::find_release::find_release_for_fix(album, opts, mb);
    if let FixAnchor::Save {
        album_id,
        release_group,
        release,
        score,
    } = &found.anchor
    {
        let written = musaic_db::mb_anchor::set_album_mb_anchor(
            conn,
            album_id,
            release_group,
            release.as_deref(),
            *score,
            now_iso,
        );
        if matches!(written, Ok(true)) {
            bus.publish(&Event::AlbumMbAnchorSet {
                album_id: album_id.clone(),
                source: "musicbrainz".into(),
            });
        }
    }
    found.matched
}

/// Album rows of the configured library plus the files on disk.
pub struct DbAlbums<'a> {
    pub conn: &'a Connection,
    /// The configured library directory; an album of another library (or
    /// none configured) is "not in the cache".
    pub library_dir: Option<&'a str>,
}

/// `services.albums.cached_album_dict(album_id)`: the row, when it belongs
/// to the configured library (Missing or not). Never walks the disk. A
/// database error is returned, not read as "not cached": a locked database
/// must not look like an album that is gone.
pub fn cached_album(
    conn: &Connection,
    library_dir: Option<&str>,
    album_id: &str,
) -> rusqlite::Result<Option<crate::albums::AlbumRow>> {
    let Some(lib) = library_dir.filter(|l| !l.is_empty()) else {
        return Ok(None);
    };
    let lib = py_resolve(Path::new(lib)).to_string_lossy().into_owned();
    let owner: Option<String> = conn
        .query_row(
            "SELECT library_path FROM albums WHERE id = ?1",
            [album_id],
            |r| r.get(0),
        )
        .optional()?;
    if owner.as_deref() != Some(lib.as_str()) {
        return Ok(None);
    }
    crate::albums::get_album_by_id(conn, album_id)
}

/// [`cached_album`] for callers whose interface can only say "not cached"
/// (the resolver's and the research synthesis' album sources): a database error is
/// logged, so it is not mistaken for a missing album without a trace.
pub fn cached_album_logged(
    conn: &Connection,
    library_dir: Option<&str>,
    album_id: &str,
) -> Option<crate::albums::AlbumRow> {
    cached_album(conn, library_dir, album_id).unwrap_or_else(|e| {
        musaic_log::error(
            "musaic.services.albums",
            &format!("Couldn't read album {album_id} from the database: {e}"),
        );
        None
    })
}

fn album_dir(conn: &Connection, album_id: &str) -> Option<String> {
    musaic_db::renames::album_path(conn, album_id)
        .ok()
        .flatten()
}

/// `Path.name` of a listed file.
pub fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl AlbumSource for DbAlbums<'_> {
    fn album(&self, album_id: &str) -> Option<AlbumRecord> {
        let row = cached_album_logged(self.conn, self.library_dir, album_id)?;
        let mbid = row
            .json
            .get("mb_release_group_mbid")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        Some(AlbumRecord::from_album(&row.album, mbid))
    }

    fn filenames(&self, album: &AlbumRecord) -> Vec<String> {
        album_dir(self.conn, &album.id)
            .map(|d| {
                list_flacs(Path::new(&d))
                    .iter()
                    .map(|p| file_name(p))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn tracks(&self, album: &AlbumRecord) -> Vec<FlacTrack> {
        let Some(dir) = album_dir(self.conn, &album.id) else {
            return Vec::new();
        };
        list_flacs(Path::new(&dir))
            .into_iter()
            .map(|p| match flacmeta::read(&p) {
                Ok(m) => FlacTrack {
                    filename: file_name(&p),
                    tracknumber: m
                        .values("tracknumber")
                        .next()
                        .map_or(TrackNumber::Missing, |t| TrackNumber::Text(t.to_string())),
                    duration: Some(musaic_core::pycompat::round1(m.info.length())),
                },
                Err(_) => FlacTrack {
                    filename: file_name(&p),
                    tracknumber: TrackNumber::Missing,
                    duration: None,
                },
            })
            .collect()
    }
}

/// Tier 0c's fingerprint lookups (see the module documentation).
pub struct AcoustIdFingerprints<'a> {
    pub conn: &'a Connection,
    pub fingerprinter: &'a dyn Fingerprinter,
    /// `None` without an AcoustID key: Tier 0c is unavailable.
    pub acoustid: Option<&'a dyn AcoustIdLookup>,
    pub bus: &'a Bus,
    pub now_iso: &'a str,
    /// Set when the album was tried and matching did not finish: a failed
    /// AcoustID request, or an album that could not be fingerprinted.
    pub incomplete: &'a AtomicBool,
}

impl FingerprintSource for AcoustIdFingerprints<'_> {
    fn lookups(&self, album: &AlbumRecord) -> FingerprintLookups {
        let Some(acoustid) = self.acoustid else {
            return FingerprintLookups::Unavailable(NO_KEY_REASON.to_owned());
        };
        let Some(dir) = album_dir(self.conn, &album.id) else {
            return FingerprintLookups::Unavailable(format!("no album row for {}", album.id));
        };
        let env = FingerprintEnv {
            conn: self.conn,
            fingerprinter: self.fingerprinter,
            acoustid: Some(acoustid),
            bus: self.bus,
            now_iso: self.now_iso,
            cancel: None,
        };
        // The Python app logs a FingerprintError here and skips the vote.
        let mut done = match fingerprint_album(&env, &album.id, &dir, false) {
            Ok(d) => d,
            Err(e) => {
                self.incomplete.store(true, Ordering::SeqCst);
                return FingerprintLookups::Unavailable(e.to_string());
            }
        };
        let tracks: Vec<TrackLookup> = done
            .tracks
            .iter()
            .map(|t| TrackLookup {
                filename: t.filename.clone(),
                results: done
                    .lookups
                    .remove(&t.filename)
                    .unwrap_or_else(|| acoustid.lookup(&t.fingerprint, t.duration_s as u64)),
            })
            .collect();
        if tracks.iter().any(|t| t.results.is_err()) {
            self.incomplete.store(true, Ordering::SeqCst);
        }
        FingerprintLookups::Tracks(tracks)
    }
}

/// The record of one lookup. An answer served from the memo is written only
/// when the album has no record for its present digest, as it came out then.
fn record_attempt(
    conn: &Connection,
    album_id: &str,
    digest: String,
    resolved: &Resolved,
    failure: Option<FailReason>,
    at: i64,
) -> musaic_db::Result<()> {
    if resolved.from_memo && local_attempts::for_digest(conn, album_id, &digest)?.is_some() {
        return Ok(());
    }
    let r = &resolved.resolution;
    let reason = failure.or_else(|| {
        (r.anchor.is_none() && r.facts.audio_request_failed).then_some(FailReason::AudioIncomplete)
    });
    let outcome = if reason.is_some() {
        Outcome::Failed
    } else if r.is_ambiguous() {
        Outcome::Ambiguous
    } else if r.anchor.is_some() {
        Outcome::Matched
    } else {
        Outcome::NoMatch
    };
    let known = reason.is_none() && r.anchor.is_some();
    local_attempts::record(
        conn,
        &Attempt {
            album_id: album_id.to_owned(),
            inputs_digest: digest,
            outcome,
            reason,
            cover_found: r.facts.cover_found.filter(|_| known),
            unmatched_tracks: known
                .then(|| i64::try_from(r.unresolved_track_count).unwrap_or(i64::MAX)),
            at,
        },
    )?;
    Ok(())
}

fn log_attempt_failure(album_id: &str, e: &musaic_db::Error) {
    musaic_log::error(
        "musaic.services.resolver",
        &format!("Couldn't record the lookup attempt for {album_id}: {e}"),
    );
}

/// An [`AcoustIdLookup`] that marks the resolution incomplete when a request
/// was cancelled, so it is not remembered as an answer.
struct FlagCancelled<'a, L> {
    inner: &'a L,
    incomplete: &'a AtomicBool,
    cancelled: &'a AtomicBool,
}

impl<L: AcoustIdLookup> AcoustIdLookup for FlagCancelled<'_, L> {
    fn lookup(
        &self,
        fingerprint: &str,
        duration_s: u64,
    ) -> Result<Vec<musaic_resolve::acoustid::LookupResult>, NetError> {
        let r = self.inner.lookup(fingerprint, duration_s);
        if matches!(r, Err(NetError::Cancelled)) {
            self.incomplete.store(true, Ordering::SeqCst);
            self.cancelled.store(true, Ordering::SeqCst);
        }
        r
    }
}

/// A resolution, and what the resolve could not find out.
#[derive(Debug, Clone)]
pub struct CheckedResolution {
    pub resolution: Arc<AlbumResolution>,
    /// A MusicBrainz request failed on the way.
    pub incomplete: bool,
    /// Matching by audio was tried and did not finish. Kept
    /// apart from `incomplete`: a wrong AcoustID key must not stop the checks
    /// from judging what MusicBrainz said.
    pub audio_incomplete: bool,
}

/// The owned parts of one resolve, all `Send + Sync + 'static`, so a host
/// can move (or share) them into `spawn_blocking` and build the borrowing
/// sources there.
#[derive(Clone)]
pub struct ResolveParts<T> {
    pub resolver: Arc<Resolver>,
    /// MusicBrainz, CAA and AcoustID requests.
    pub transport: T,
    /// The AcoustID key, when set (read from the secrets store by the host).
    pub acoustid_key: Option<String>,
    pub fingerprinter: Arc<dyn Fingerprinter>,
    pub bus: Bus,
    /// `_now_iso()` for anchor and fingerprint rows.
    pub now_iso: Clock,
    /// Seconds since the Unix epoch (anchor staleness).
    pub now_epoch: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl<T: Transport + Clone> ResolveParts<T> {
    /// `resolver_service.resolve_album(album_id, user_hint=hint,
    /// force=force)` against `conn`; anchors written on the way are
    /// published as `AlbumMbAnchorSet`, fingerprints as `TrackFingerprinted`.
    pub fn resolve(
        &self,
        conn: &Connection,
        library_dir: Option<&str>,
        album_id: &str,
        hint: &str,
        force: bool,
    ) -> Result<Arc<AlbumResolution>, String> {
        self.resolve_checked(conn, library_dir, album_id, hint, force)
            .map(|r| r.resolution)
    }

    /// [`Self::resolve`], also saying whether a MusicBrainz request failed
    /// on the way (the resolution may then be incomplete). Such a
    /// resolution is not kept in the resolver's memo, so the next call asks
    /// again rather than serving it as an answer.
    ///
    /// An `AlbumMbAnchorSet` is published only when the album's anchor
    /// changed (another release group or release), not for a refresh that
    /// only re-stamps the time and score of the same match: nothing a
    /// subscriber caches depends on those, and a background sweep
    /// refreshing many anchors would otherwise make the UI reload the
    /// album list over and over. Such a refresh is an `AlbumMatchRefreshed`:
    /// the checks' recorded inputs cover those columns, so the check sweep
    /// has to look again.
    pub fn resolve_checked(
        &self,
        conn: &Connection,
        library_dir: Option<&str>,
        album_id: &str,
        hint: &str,
        force: bool,
    ) -> Result<CheckedResolution, String> {
        let stored = || {
            musaic_db::mb_anchor::get_album_mb_anchor(conn, album_id)
                .ok()
                .flatten()
        };
        let before = stored();
        let now_iso = (self.now_iso)();
        let mb = NetMusicBrainz::new(self.transport.clone());
        let albums = DbAlbums { conn, library_dir };
        let store = DbStore {
            conn,
            now_iso: now_iso.clone(),
            read: Default::default(),
        };
        let client = self
            .acoustid_key
            .as_deref()
            .filter(|k| !k.is_empty())
            .map(|k| AcoustIdClient::new(self.transport.clone(), k));
        let flagged = client.as_ref().map(|inner| FlagCancelled {
            inner,
            incomplete: &mb.failed,
            cancelled: &mb.cancelled,
        });
        let audio_incomplete = AtomicBool::new(false);
        let fingerprints = AcoustIdFingerprints {
            incomplete: &audio_incomplete,
            conn,
            fingerprinter: self.fingerprinter.as_ref(),
            acoustid: flagged.as_ref().map(|c| c as &dyn AcoustIdLookup),
            bus: &self.bus,
            now_iso: &now_iso,
        };
        // Taken before the lookup, so the attempt is recorded against what
        // the lookup read.
        let digest = match cached_album(conn, library_dir, album_id) {
            Ok(Some(_)) => attempt_digest(conn, album_id).unwrap_or_else(|e| {
                log_attempt_failure(album_id, &e);
                None
            }),
            _ => None,
        };
        let env = Env {
            albums: &albums,
            store: &store,
            mb: &mb,
            fingerprints: &fingerprints,
            now_epoch_s: (self.now_epoch)(),
        };
        let resolved = self
            .resolver
            .resolve(&env, album_id, hint, force)
            .map_err(|e| e.to_string())?;
        let failed = mb.failed.load(Ordering::SeqCst);
        if failed {
            self.resolver.invalidate(Some(album_id));
        }
        for ev in &resolved.events {
            let after = stored();
            let release =
                |a: &Option<MbAnchorRow>| a.clone().map(|a| (a.release_group_mbid, a.release_mbid));
            if release(&after) == release(&before) {
                if after != before {
                    self.bus.publish(&Event::AlbumMatchRefreshed {
                        album_id: ev.album_id.clone(),
                    });
                }
                continue;
            }
            self.bus.publish(&Event::AlbumMbAnchorSet {
                album_id: ev.album_id.clone(),
                source: ev.source.clone(),
            });
        }
        if let Some(digest) = digest
            && !mb.cancelled.load(Ordering::SeqCst)
        {
            let reason = if mb.unreachable.load(Ordering::SeqCst) {
                Some(FailReason::Offline)
            } else if failed {
                Some(FailReason::Service)
            } else {
                None
            };
            let at = (self.now_epoch)() * 1000;
            if let Err(e) = record_attempt(conn, album_id, digest, &resolved, reason, at) {
                log_attempt_failure(album_id, &e);
            }
        }
        Ok(CheckedResolution {
            resolution: resolved.resolution,
            incomplete: failed,
            audio_incomplete: audio_incomplete.into_inner(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musaic_net::{Request, Response, TransportError};

    /// Answers every request with one status (or fails it).
    #[derive(Clone)]
    struct Fixed(Result<u16, ()>);

    impl Transport for Fixed {
        fn send(&self, req: &Request) -> Result<Response, TransportError> {
            match self.0 {
                Ok(status) => Ok(Response {
                    status,
                    headers: Vec::new(),
                    body: b"{}".to_vec(),
                }),
                Err(()) => Err(TransportError::Dns {
                    host: req.host().to_string(),
                }),
            }
        }
    }

    fn mb_failed(status: u16) -> bool {
        let mb = NetMusicBrainz::new(Fixed(Ok(status)));
        let _ = mb.lookup_release_group("rg");
        mb.failed.load(Ordering::SeqCst)
    }

    fn caa_failed(t: Fixed) -> (Result<u16, NetError>, bool) {
        let mb = NetMusicBrainz::new(t);
        let r = mb.cover_front_status("rg");
        (r, mb.failed.load(Ordering::SeqCst))
    }

    // Only "not found" is MusicBrainz's answer; whatever else comes back
    // (a proxy's 403 or 407, a 400, a rate limit, a server error) leaves the
    // resolution incomplete.
    #[test]
    fn only_a_404_from_musicbrainz_is_an_answer() {
        assert!(!mb_failed(200));
        assert!(!mb_failed(404));
        for s in [400, 401, 403, 407, 410, 418, 429, 500, 503] {
            assert!(mb_failed(s), "{s} must count as an outage");
        }
        assert!(is_outage(&NetError::Network("x".into())));
        assert!(is_outage(&NetError::Parse("x".into())));
        assert!(!is_outage(&NetError::Http(404)));
        assert!(is_outage(&NetError::Http(403)));
    }

    // The Cover Art Archive answers 404 for "no cover": an answer. Any other
    // status or no answer at all might be hiding a cover.
    #[test]
    fn cover_art_archive_404_is_no_cover_and_anything_else_is_an_outage() {
        let (r, failed) = caa_failed(Fixed(Ok(404)));
        assert_eq!(r.unwrap(), 404);
        assert!(!failed, "no cover is an answer");
        let (r, failed) = caa_failed(Fixed(Ok(200)));
        assert_eq!(r.unwrap(), 200);
        assert!(!failed);
        for s in [403, 407, 429, 500, 503] {
            let (r, failed) = caa_failed(Fixed(Ok(s)));
            assert_eq!(r.unwrap(), s);
            assert!(failed, "{s} from the archive must count as an outage");
        }
        let (r, failed) = caa_failed(Fixed(Err(())));
        assert!(r.is_err());
        assert!(failed, "no answer from the archive is an outage");
    }

    // A cancelled AcoustID lookup leaves the resolution incomplete, whichever
    // path made the request.
    #[test]
    fn a_cancelled_acoustid_lookup_marks_the_resolution_incomplete() {
        type Answer = Result<Vec<musaic_resolve::acoustid::LookupResult>, NetError>;
        struct Answers(Answer);
        impl AcoustIdLookup for Answers {
            fn lookup(&self, _fingerprint: &str, _duration_s: u64) -> Answer {
                self.0.clone()
            }
        }
        let flag_for = |a: Answer| {
            let incomplete = AtomicBool::new(false);
            let inner = Answers(a);
            let cancelled = AtomicBool::new(false);
            let flagged = FlagCancelled {
                inner: &inner,
                incomplete: &incomplete,
                cancelled: &cancelled,
            };
            let got = flagged.lookup("fp", 1);
            (got, incomplete.load(Ordering::SeqCst))
        };
        assert!(!flag_for(Ok(Vec::new())).1, "an answer is complete");
        assert!(
            !flag_for(Err(NetError::Network("down".into()))).1,
            "outages are flagged elsewhere"
        );
        let (got, flagged) = flag_for(Err(NetError::Cancelled));
        assert!(matches!(got, Err(NetError::Cancelled)));
        assert!(flagged);
    }
}
