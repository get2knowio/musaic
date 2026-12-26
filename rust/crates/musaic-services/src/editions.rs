//! The editions lookup and what is held from it (spec 013).
//!
//! [`look_up`] is given a transport and the words to look up: no database
//! connection, anchor store or bus, so it can neither store a match nor publish
//! anything. What it saw is evidence, kept in [`HeldEditions`] for as long as
//! the app runs.

use std::collections::{BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use musaic_net::preview::{PreviewError, fetch_preview};
use musaic_net::{MusicBrainzClient, Transport, release_front_url};
use musaic_resolve::compare::{Art, DiskTrack, Edition, parse_editions_page};
use musaic_resolve::find_release::{
    GroupFields, parse_release_group, pick_with_hint, search_terms,
};
use musaic_resolve::resolver::{cached_anchor, is_mbid};
use musaic_resolve::source::{AlbumRecord, StoredAnchor};
use musaic_scan::flacmeta;
use rusqlite::Connection;
use serde_json::Value;

use crate::albums::AlbumRow;
use crate::error::OpError;

/// How many editions a lookup keeps.
pub const MAX_EDITIONS: usize = 100;
/// How many of them are asked for their art.
pub const MAX_ART: usize = 12;
/// How many groups a name search browses.
const SEARCHED_GROUPS: usize = 3;
/// How many albums keep a held set.
pub const MAX_HELD_ALBUMS: usize = 64;
/// How many bytes of staged art are held in all.
pub const MAX_STAGED_BYTES: usize = 100 * 1024 * 1024;

/// What a lookup is asked for, read from the database before it starts.
#[derive(Debug, Clone, Default)]
pub struct LookupRequest {
    pub artist: String,
    pub title: String,
    pub stored_group: Option<String>,
    pub blocked: BTreeSet<String>,
    pub hint: String,
}

impl LookupRequest {
    /// The search words and the stored group of an album. A blocked stored
    /// group counts as none.
    pub fn read(conn: &Connection, row: &AlbumRow, hint: &str) -> Result<Self, OpError> {
        let id = row.id().to_string();
        let anchor = musaic_db::mb_anchor::get_album_mb_anchor(conn, &id)?;
        let blocked = musaic_db::mb_anchor::get_blocked_mb_release_groups(conn, &id)?;
        let stored_group = cached_anchor(
            anchor.map(|a| StoredAnchor {
                release_group_mbid: a.release_group_mbid,
                release_mbid: a.release_mbid,
                score: a.score,
                last_checked_at: a.last_checked_at,
            }),
            &blocked,
        )
        .map(|a| a.release_group_mbid)
        .filter(|g| is_mbid(g));
        let (artist, title) = search_terms(&AlbumRecord::from_album(&row.album, None));
        Ok(LookupRequest {
            artist,
            title,
            stored_group,
            blocked,
            hint: hint.trim().to_string(),
        })
    }
}

/// The editions kept were fewer than the catalog has, or a page failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Truncated {
    pub shown: usize,
    pub total: Option<usize>,
    pub reason: Option<String>,
}

/// What a lookup saw.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub editions: Vec<Edition>,
    pub truncated: Option<Truncated>,
}

/// One album-level work to browse.
struct Group {
    id: String,
    /// The search hit, when the group came from the search.
    hit: Option<Value>,
}

fn unavailable(why: impl std::fmt::Display, offline: bool) -> OpError {
    OpError::Unavailable {
        message: if offline {
            "Musaic cannot look up editions now: it is offline.".into()
        } else {
            format!("Musaic could not look up editions: {why}")
        },
    }
}

/// A failed request, as a sentence and whether nothing was reachable.
pub(crate) struct Failed {
    pub(crate) why: String,
    pub(crate) offline: bool,
}

impl From<musaic_net::ClientError> for Failed {
    fn from(e: musaic_net::ClientError) -> Self {
        Failed {
            offline: matches!(&e, musaic_net::ClientError::Transport(t) if t.is_offline()),
            why: e.to_string(),
        }
    }
}

pub(crate) fn parse_failed(e: impl std::fmt::Display) -> Failed {
    Failed {
        why: e.to_string(),
        offline: false,
    }
}

/// A name search's hits, and how many the catalog says there are.
pub(crate) fn search<T: Transport + ?Sized>(
    mb: &MusicBrainzClient<&T>,
    request: musaic_net::Request,
) -> Result<(Vec<Value>, Option<usize>), Failed> {
    let body = mb.body(request)?;
    let doc: Value = serde_json::from_slice(&body).map_err(parse_failed)?;
    let hits = doc["release-groups"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    Ok((hits, doc["count"].as_u64().map(|n| n as usize)))
}

/// Which groups to browse: the stored one, else the best three of a name
/// search; with a hint the search runs beside the stored group and the hint
/// chooses its first hit.
fn groups<T: Transport + ?Sized>(
    mb: &MusicBrainzClient<&T>,
    request: &LookupRequest,
    problem: &mut Option<Failed>,
) -> Result<Vec<Group>, Failed> {
    let mut out: Vec<Group> = Vec::new();
    if let Some(id) = &request.stored_group {
        out.push(Group {
            id: id.clone(),
            hit: None,
        });
    }
    let searching = request.stored_group.is_none() || !request.hint.is_empty();
    if searching && !request.artist.is_empty() && !request.title.is_empty() {
        let asked = MusicBrainzClient::<&T>::search_request(&request.artist, &request.title);
        match search(mb, asked) {
            Ok((mut hits, _)) => {
                hits.retain(|g| {
                    g["id"]
                        .as_str()
                        .is_some_and(|id| is_mbid(id) && !request.blocked.contains(id))
                });
                if !hits.is_empty() {
                    let first = pick_with_hint(&hits, &request.hint);
                    let chosen = hits.remove(first);
                    hits.insert(0, chosen);
                }
                let take = if request.stored_group.is_some() {
                    1
                } else {
                    SEARCHED_GROUPS
                };
                for hit in hits.into_iter().take(take) {
                    let id = hit["id"].as_str().unwrap_or_default().to_string();
                    match out.iter_mut().find(|g| g.id == id) {
                        Some(g) => g.hit = Some(hit),
                        None => out.push(Group { id, hit: Some(hit) }),
                    }
                }
            }
            Err(e) if out.is_empty() => return Err(e),
            Err(e) => *problem = Some(e),
        }
    }
    Ok(out)
}

/// The group's own title, artist and first release year.
fn group_fields<T: Transport + ?Sized>(
    mb: &MusicBrainzClient<&T>,
    group: &Group,
) -> Result<GroupFields, Failed> {
    let body = match &group.hit {
        Some(hit) => serde_json::to_vec(hit).map_err(parse_failed)?,
        None => mb.body(MusicBrainzClient::<&T>::release_group_request(&group.id))?,
    };
    parse_release_group(&body).map_err(parse_failed)
}

fn year_of(date: &str) -> Option<String> {
    let head: String = date.chars().take(4).collect();
    (head.len() == 4 && head.bytes().all(|b| b.is_ascii_digit())).then_some(head)
}

/// Every page of one group's releases, up to `room` editions.
struct Browsed {
    editions: Vec<Edition>,
    total: Option<usize>,
    failed: Option<Failed>,
}

fn browse<T: Transport + ?Sized>(mb: &MusicBrainzClient<&T>, group: &str, room: usize) -> Browsed {
    let mut out = Browsed {
        editions: Vec::new(),
        total: None,
        failed: None,
    };
    let mut offset = 0;
    while out.editions.len() < room {
        let page = mb
            .body(MusicBrainzClient::<&T>::editions_request(group, offset))
            .map_err(Failed::from)
            .and_then(|body| parse_editions_page(&body).map_err(parse_failed));
        let page = match page {
            Ok(p) => p,
            Err(e) => {
                out.failed = Some(e);
                break;
            }
        };
        out.total = page.release_count.or(out.total);
        offset += page.listed;
        out.editions
            .extend(page.editions.into_iter().filter(|e| is_mbid(&e.release_id)));
        if page.listed == 0 || out.total.is_none_or(|t| offset >= t) {
            break;
        }
    }
    out.editions.truncate(room);
    out
}

/// Whether the hint occurs in the edition's label, catalog number, barcode,
/// country, format, date or title.
fn matches_hint(e: &Edition, hint: &str) -> bool {
    let hint = hint.to_lowercase();
    if hint.is_empty() {
        return false;
    }
    e.labels
        .iter()
        .chain(&e.catalog_numbers)
        .map(String::as_str)
        .chain(
            [&e.barcode, &e.country, &e.format, &e.date, &e.title]
                .into_iter()
                .filter_map(|v| v.as_deref()),
        )
        .any(|v| v.to_lowercase().contains(&hint))
}

fn art_of<T: Transport + ?Sized>(transport: &T, release: &str) -> Art {
    match fetch_preview(&transport, &release_front_url(release)) {
        Ok(p) => Art::Held {
            bytes: p.bytes.into(),
            mime: p.mime,
        },
        Err(PreviewError::Status(404)) => Art::None,
        Err(e) => Art::Unknown {
            reason: Some(e.to_string()),
        },
    }
}

/// Ask the catalog for the editions of an album. `Unavailable` when nothing
/// was obtained; a page that fails after others succeeded keeps what was seen
/// and says why in `truncated`.
pub fn look_up<T: Transport + ?Sized>(
    transport: &T,
    request: &LookupRequest,
) -> Result<Found, OpError> {
    let mut request = request.clone();
    request.hint = request.hint.trim().to_string();
    // A blocked stored group is none, whoever filled the request.
    if request
        .stored_group
        .as_ref()
        .is_some_and(|g| request.blocked.contains(g))
    {
        request.stored_group = None;
    }
    let request = &request;
    let mb: MusicBrainzClient<&T> = MusicBrainzClient::new(transport);
    let mut problem = None;
    let groups = groups(&mb, request, &mut problem).map_err(|e| unavailable(&e.why, e.offline))?;
    let mut editions: Vec<Edition> = Vec::new();
    let mut total = 0;
    let mut total_known = true;
    let mut answered = groups.is_empty();
    for group in &groups {
        let fields = match group_fields(&mb, group) {
            Ok(f) => f,
            Err(e) => {
                problem = Some(e);
                continue;
            }
        };
        let browsed = browse(&mb, &group.id, MAX_EDITIONS - editions.len());
        answered |= browsed.failed.is_none() || !browsed.editions.is_empty();
        total_known &= browsed.total.is_some() || browsed.failed.is_none();
        total += browsed.total.unwrap_or(browsed.editions.len());
        if browsed.failed.is_some() {
            problem = browsed.failed;
        }
        let first_year = browsed
            .editions
            .iter()
            .filter_map(|e| e.date.as_deref().and_then(year_of))
            .min();
        for mut e in browsed.editions {
            if editions.iter().any(|x| x.release_id == e.release_id) {
                continue;
            }
            e.group_id = group.id.clone();
            e.group_title = fields.title.clone();
            e.group_artist = fields.artist.clone();
            e.group_artist_sort = fields.artist_sort.clone();
            e.group_year = fields.year.clone().or_else(|| first_year.clone());
            e.matches_hint = matches_hint(&e, &request.hint);
            editions.push(e);
        }
    }
    if !answered && let Some(p) = &problem {
        return Err(unavailable(&p.why, p.offline));
    }
    // Stable: the catalog's order, the hinted ones first.
    editions.sort_by_key(|e| !e.matches_hint);
    for e in editions.iter_mut().take(MAX_ART) {
        e.art = art_of(transport, &e.release_id);
    }
    let shown = editions.len();
    let truncated = (problem.is_some() || total > shown).then(|| Truncated {
        shown,
        total: total_known.then_some(total.max(shown)),
        reason: problem.map(|p| p.why),
    });
    Ok(Found {
        editions,
        truncated,
    })
}

/// The disc and track number a TRACKNUMBER and DISCNUMBER name.
fn numbers(m: &flacmeta::FlacMeta) -> (Option<i64>, Option<i64>) {
    let disc = flacmeta::file_disc(m.values("discnumber"), m.values("tracknumber"));
    let raw = m
        .values("tracknumber")
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    let track = match flacmeta::split_disc_track(&raw) {
        Some((_, t)) => t.to_string(),
        None => raw.split('/').next().unwrap_or("").to_string(),
    };
    (disc, musaic_core::pycompat::int(&track))
}

/// The album folder's FLACs as the comparison reads them, by the names the
/// folder lists. Empty when the folder cannot be read.
pub fn disk_tracks(album_dir: &str) -> Vec<DiskTrack> {
    let dir = Path::new(album_dir);
    if !dir.is_dir() {
        return Vec::new();
    }
    musaic_scan::list_flacs(dir)
        .into_iter()
        .map(|p| {
            let file = crate::sources::file_name(&p);
            match flacmeta::read(&p) {
                Ok(m) => disk_track(file, &m),
                Err(_) => DiskTrack {
                    file,
                    ..DiskTrack::default()
                },
            }
        })
        .collect()
}

/// One readable file as the comparison reads it.
pub(crate) fn disk_track(file: String, m: &flacmeta::FlacMeta) -> DiskTrack {
    let (disc, number) = numbers(m);
    DiskTrack {
        file,
        disc,
        number,
        title: m
            .values("title")
            .next()
            .filter(|t| !t.trim().is_empty())
            .map(str::to_string),
        duration_s: Some(m.info.length()).filter(|d| *d > 0.0),
    }
}

/// An image the collector supplied, held for the open comparison.
#[derive(Debug, Clone)]
pub struct StagedArt {
    pub token: String,
    pub bytes: Arc<[u8]>,
    pub mime: String,
    pub width: u32,
    pub height: u32,
}

/// What is held for one album.
#[derive(Debug, Clone, Default)]
pub struct Held {
    pub editions: Vec<Edition>,
    /// Rises with every lookup that changes the set; never repeats. `0` when
    /// no lookup has been held.
    pub revision: u64,
    pub looked_up_at: Option<String>,
    pub truncated: Option<Truncated>,
}

#[derive(Debug, Default)]
struct Set {
    held: Held,
    staged: Option<StagedArt>,
    used: u64,
}

#[derive(Default)]
struct State {
    sets: HashMap<String, Set>,
    /// One counter for the app: revisions, use order and staged tokens.
    counter: u64,
    /// Raised by [`HeldEditions::clear`], so a lookup started before it
    /// stores nothing.
    generation: u64,
}

impl State {
    fn tick(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }

    fn touch(&mut self, album: &str) -> &mut Set {
        let now = self.tick();
        if !self.sets.contains_key(album) && self.sets.len() >= MAX_HELD_ALBUMS {
            let oldest = self
                .sets
                .iter()
                .min_by_key(|(_, s)| s.used)
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                self.sets.remove(&k);
            }
        }
        let set = self.sets.entry(album.to_string()).or_default();
        set.used = now;
        set
    }
}

type Outcome = Arc<Mutex<Option<Result<(), OpError>>>>;

/// The held sets of every album, and the lookups running for them.
#[derive(Default)]
pub struct HeldEditions {
    state: Mutex<State>,
    running: Mutex<HashMap<String, (String, Outcome)>>,
    done: Condvar,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl HeldEditions {
    pub fn new() -> Self {
        Self::default()
    }

    /// Run `lookup` for `album` with `hint`, or wait for the run already
    /// going with the same hint and take its result. Another hint waits for
    /// that run and then runs. The slot is freed when a run fails or panics.
    /// No held-set lock is held while `lookup` runs.
    pub fn run(
        &self,
        album: &str,
        hint: &str,
        lookup: impl FnOnce() -> Result<(), OpError>,
    ) -> Result<(), OpError> {
        let outcome: Outcome = Arc::default();
        let mut running = lock(&self.running);
        while let Some((other_hint, other)) = running.get(album) {
            if other_hint == hint {
                let other = other.clone();
                loop {
                    if let Some(result) = lock(&other).clone() {
                        return result;
                    }
                    running = self
                        .done
                        .wait(running)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
            running = self
                .done
                .wait(running)
                .unwrap_or_else(PoisonError::into_inner);
        }
        running.insert(album.to_string(), (hint.to_string(), outcome.clone()));
        drop(running);
        let result = catch_unwind(AssertUnwindSafe(lookup));
        let shared = match &result {
            Ok(r) => r.clone(),
            Err(_) => Err(OpError::internal("the lookup stopped unexpectedly")),
        };
        let mut running = lock(&self.running);
        *lock(&outcome) = Some(shared);
        running.remove(album);
        drop(running);
        self.done.notify_all();
        result.unwrap_or_else(|panic| resume_unwind(panic))
    }

    /// To be read before a lookup starts and handed to [`Self::store`].
    pub fn generation(&self) -> u64 {
        lock(&self.state).generation
    }

    /// Join what a lookup saw to what is held: a release seen again is
    /// replaced, one not seen stays (after the new ones).
    pub fn store(&self, album: &str, found: Found, now: &str, generation: u64) {
        let mut state = lock(&self.state);
        if state.generation != generation {
            return;
        }
        let next = state.tick();
        let set = state.touch(album);
        let before = set.held.clone();
        let mut editions = found.editions;
        for mut old in std::mem::take(&mut set.held.editions) {
            match editions.iter_mut().find(|e| e.release_id == old.release_id) {
                // Art already held is not lost to a failed second fetch.
                Some(new) => {
                    if new.art.is_unknown() && !old.art.is_unknown() {
                        new.art = old.art;
                    }
                }
                None => {
                    old.matches_hint = false;
                    editions.push(old);
                }
            }
        }
        editions.truncate(MAX_EDITIONS);
        let mut truncated = found.truncated;
        if let Some(t) = &mut truncated {
            t.shown = editions.len();
            t.total = t.total.map(|n| n.max(t.shown));
        }
        // The same answer again makes nothing worked out from it out of date.
        let same =
            before.revision > 0 && before.editions == editions && before.truncated == truncated;
        let revision = if same { before.revision } else { next };
        set.held = Held {
            editions,
            revision,
            looked_up_at: Some(now.to_string()),
            truncated,
        };
    }

    /// What a lookup holds for `album`; `None` when none is held.
    pub fn snapshot(&self, album: &str) -> Option<Held> {
        let mut state = lock(&self.state);
        if !state.sets.contains_key(album) {
            return None;
        }
        let held = state.touch(album).held.clone();
        (held.revision > 0).then_some(held)
    }

    /// Hold an image for `album`, replacing the one before. The oldest staged
    /// images of other albums go when the bytes held pass the bound.
    pub fn stage(
        &self,
        album: &str,
        bytes: Vec<u8>,
        mime: &str,
        (width, height): (u32, u32),
    ) -> String {
        let mut state = lock(&self.state);
        let token = format!("staged-{:x}-{:016x}", state.tick(), random());
        state.touch(album).staged = Some(StagedArt {
            token: token.clone(),
            bytes: bytes.into(),
            mime: mime.to_string(),
            width,
            height,
        });
        loop {
            let held: usize = state
                .sets
                .values()
                .filter_map(|s| s.staged.as_ref().map(|a| a.bytes.len()))
                .sum();
            let oldest = state
                .sets
                .iter()
                .filter(|(k, s)| s.staged.is_some() && k.as_str() != album)
                .min_by_key(|(_, s)| s.used)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) if held > MAX_STAGED_BYTES => {
                    if let Some(s) = state.sets.get_mut(&k) {
                        s.staged = None;
                    }
                }
                _ => break,
            }
        }
        token
    }

    pub fn staged(&self, album: &str, token: &str) -> Option<StagedArt> {
        lock(&self.state)
            .sets
            .get(album)?
            .staged
            .clone()
            .filter(|s| s.token == token)
    }

    /// The album has a new id: what was held goes with it. When discs are
    /// merged into one album that holds editions of its own, those stay.
    pub fn rekey(&self, old: &str, new: &str) {
        let mut state = lock(&self.state);
        if old != new
            && let Some(set) = state.sets.remove(old)
        {
            match state.sets.get_mut(new) {
                Some(own) => {
                    if own.held.revision == 0 {
                        own.held = set.held;
                    }
                    own.staged = own.staged.take().or(set.staged);
                }
                None => {
                    state.sets.insert(new.to_string(), set);
                }
            }
        }
    }

    pub fn remove(&self, album: &str) {
        lock(&self.state).sets.remove(album);
    }

    /// Everything goes (a database restore, another library folder).
    pub fn clear(&self) {
        let mut state = lock(&self.state);
        state.sets.clear();
        state.generation += 1;
    }
}

/// Unguessable enough that a token from another run is not mistaken for a
/// current one: the standard library's per-process random hasher keys.
fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}
