//! Whether one album qualifies for the cover rule, or the reason it does not
//! (spec 021): the one derivation, from the catalog, the files and a verified
//! image, used when a list is prepared and again at the album's turn. Nothing
//! is written to the library: a track is only opened for writing, without
//! truncating it. Whether the folder takes a new file is found out at the
//! approved turn, by the write itself.
//!
//! What cannot be read, fetched or measured leaves the album out. The first
//! reason wins: presence, the confirmed release, a hold, the checks, the
//! files, the image, the space.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use musaic_checks::inputs::{StaleWork, plan_stale};
use musaic_checks::{CheckEnv, CheckError, Granularity};
use musaic_db::cover_runs::Reason;
use musaic_db::release_confirmations::{EvaluatedFacts, evaluated_facts};
use musaic_tags::cover::front_picture_block;
use musaic_tags::lead::{LayoutError, MAX_LEAD_TO_ADD_TO, read_lead_from};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::album_save::FullCovers;
use crate::automation_rule::hex;
use crate::cover_images::{ImageError, ImageStore, KeptImage};
use crate::free_space::{SpaceProbe, same_volume};
use crate::scan::HeldAlbums;

/// The names a folder image goes by.
const COVER_STEMS: [&str; 3] = ["cover", "folder", "front"];
const COVER_EXTENSIONS: [&str; 3] = ["jpg", "jpeg", "png"];

/// Whether `name` is a cover, folder or front image, in any letter case.
pub fn is_cover_file(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| {
        COVER_STEMS.iter().any(|s| stem.eq_ignore_ascii_case(s))
            && COVER_EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e))
    })
}

/// One track as it is on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackFacts {
    /// The name the folder lists, without a path.
    pub file: String,
    pub len: u64,
    /// Of the whole file.
    pub sha256: String,
    /// The bytes before the audio.
    pub lead_len: u64,
    /// STREAMINFO's digest of the decoded audio.
    pub audio_md5: String,
}

/// The track facts a list kept of an album, as stored; `None` when they cannot
/// be read.
pub fn stored_tracks(stored: &str) -> Option<Vec<TrackFacts>> {
    serde_json::from_str(stored).ok()
}

/// An album's files, and the space writing its cover takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    pub tracks: Vec<TrackFacts>,
    /// Of the config volume: the leads kept to restore from.
    pub recovery_bytes: u64,
    /// Of the library's volume, at the most.
    pub library_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Qualified {
    pub release_id: String,
    pub image: KeptImage,
    pub facts: Facts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Assessment {
    Qualifies(Box<Qualified>),
    Left(Reason),
    /// The image could not be asked for (offline, a failed request): not an
    /// answer about the album.
    NoAnswer,
}

/// What an assessment reads besides the database and the files.
pub struct EligibilityEnv<'a> {
    pub held: &'a HeldAlbums,
    /// Whether the checks have finished for an album and could look at it.
    pub checks_finished: &'a dyn Fn(&str) -> bool,
    pub images: &'a ImageStore,
    pub covers: &'a dyn FullCovers,
    pub config_dir: &'a Path,
    pub space: SpaceProbe<'a>,
    /// Opens a file for writing and changes nothing ([`open_for_write`];
    /// tests answer for it).
    pub open_for_write: &'a dyn Fn(&Path) -> io::Result<()>,
}

/// Open for writing without truncating, and close.
pub fn open_for_write(path: &Path) -> io::Result<()> {
    OpenOptions::new().write(true).open(path).map(drop)
}

/// The reason a release id is no use: an MBID's shape and no other.
fn is_release_id(id: &str) -> bool {
    musaic_resolve::resolver::is_mbid(id)
}

pub fn assess(
    conn: &Connection,
    album_id: &str,
    env: &EligibilityEnv<'_>,
) -> Result<Assessment, musaic_db::Error> {
    Ok(assess_facts(
        evaluated_facts(conn, album_id)?,
        album_id,
        env,
    ))
}

/// [`assess`] from what the database holds of the album (`None`: no such
/// album), for a caller that keeps no connection open over the image's request.
pub fn assess_facts(
    album: Option<EvaluatedFacts>,
    album_id: &str,
    env: &EligibilityEnv<'_>,
) -> Assessment {
    let Some(album) = album else {
        return Assessment::Left(Reason::Missing);
    };
    if album.missing_since.is_some_and(|m| !m.is_empty()) {
        return Assessment::Left(Reason::Missing);
    }
    if !album.chosen {
        return Assessment::Left(Reason::NotConfirmed);
    }
    let Some(release_id) = album.release_mbid.filter(|id| is_release_id(id)) else {
        return Assessment::Left(Reason::NoReleaseId);
    };
    let Some(folder) = album.path.map(PathBuf::from) else {
        return Assessment::Left(Reason::Unreadable);
    };
    if env.held.ids.contains(album_id) || env.held.paths.contains(&*folder.to_string_lossy()) {
        return Assessment::Left(Reason::Held);
    }
    if !(env.checks_finished)(album_id) {
        return Assessment::Left(Reason::ChecksUnfinished);
    }
    let tracks = match read_tracks(&folder, env.open_for_write) {
        Ok(tracks) => tracks,
        Err(reason) => return Assessment::Left(reason),
    };
    let image = match env.images.fetch(env.covers, &release_id) {
        Ok(image) => image,
        Err(ImageError::Unavailable) => return Assessment::Left(Reason::ImageUnavailable),
        Err(ImageError::Invalid | ImageError::Changed) => {
            return Assessment::Left(Reason::ImageInvalid);
        }
        Err(ImageError::NoAnswer) => return Assessment::NoAnswer,
        Err(ImageError::Io(_)) => return Assessment::Left(Reason::Io),
    };
    let facts = facts(tracks, image.bytes);
    if let Some(reason) = short_of_space(&folder, &facts, env.config_dir, env.space) {
        return Assessment::Left(reason);
    }
    Assessment::Qualifies(Box::new(Qualified {
        release_id,
        image,
        facts,
    }))
}

/// What a list showed of one album.
#[derive(Debug, Clone, Copy)]
pub struct Listed<'a> {
    pub release_id: &'a str,
    pub image_sha256: &'a str,
    pub tracks: &'a [TrackFacts],
}

/// What [`check_again`] reads besides the database and the files. No request
/// is made: the image is the kept one.
pub struct TurnEnv<'a> {
    pub held: &'a HeldAlbums,
    pub images: &'a ImageStore,
    pub config_dir: &'a Path,
    pub space: SpaceProbe<'a>,
    pub open_for_write: &'a dyn Fn(&Path) -> io::Result<()>,
}

/// At an approved album's turn (FR-017): the image to write, if everything the
/// list showed still holds; else why not. The same reads as [`assess`], in the
/// same order.
pub fn check_again(
    conn: &Connection,
    album_id: &str,
    listed: &Listed<'_>,
    env: &TurnEnv<'_>,
) -> Result<Result<Vec<u8>, Reason>, musaic_db::Error> {
    let Some(album) = evaluated_facts(conn, album_id)? else {
        return Ok(Err(Reason::Missing));
    };
    if album.missing_since.is_some_and(|m| !m.is_empty()) {
        return Ok(Err(Reason::Missing));
    }
    if !album.chosen || album.release_mbid.as_deref() != Some(listed.release_id) {
        return Ok(Err(Reason::ReleaseChanged));
    }
    let Some(folder) = album.path.map(PathBuf::from) else {
        return Ok(Err(Reason::Unreadable));
    };
    if env.held.ids.contains(album_id) || env.held.paths.contains(&*folder.to_string_lossy()) {
        return Ok(Err(Reason::Held));
    }
    let tracks = match read_tracks(&folder, env.open_for_write) {
        Ok(tracks) => tracks,
        Err(reason) => return Ok(Err(reason)),
    };
    if tracks != listed.tracks {
        return Ok(Err(Reason::ContentChanged));
    }
    let Ok(jpeg) = env.images.read(listed.image_sha256) else {
        return Ok(Err(Reason::ImageChanged));
    };
    let facts = facts(tracks, jpeg.len() as u64);
    Ok(
        match short_of_space(&folder, &facts, env.config_dir, env.space) {
            Some(reason) => Err(reason),
            None => Ok(jpeg),
        },
    )
}

/// The space the write of a JPEG of `image` bytes into `tracks` takes.
pub fn facts(tracks: Vec<TrackFacts>, image: u64) -> Facts {
    // The block's header, its fields beside the picture, and the picture.
    let block = 4 + front_picture_block(Vec::new()).len() as u64 + image;
    let largest = tracks.iter().map(|t| t.len).max().unwrap_or(0);
    Facts {
        recovery_bytes: tracks.iter().map(|t| t.lead_len).sum(),
        // Each track grows by the block, cover.jpg is added, and one new copy
        // stands beside its original at a time.
        library_bytes: block * tracks.len() as u64 + image + largest + block,
        tracks,
    }
}

/// The reason there is not room, if there is not.
pub fn short_of_space(
    folder: &Path,
    facts: &Facts,
    config_dir: &Path,
    space: SpaceProbe<'_>,
) -> Option<Reason> {
    let (Ok(recovery), Ok(library)) = (space(config_dir), space(folder)) else {
        return Some(Reason::SpaceUnknown);
    };
    if recovery < facts.recovery_bytes {
        return Some(Reason::InsufficientRecoveryCapacity);
    }
    // On one volume, both come out of the same space.
    let shared = if same_volume(config_dir, folder) {
        facts.recovery_bytes
    } else {
        0
    };
    (library < facts.library_bytes.saturating_add(shared))
        .then_some(Reason::InsufficientLibraryCapacity)
}

/// The album folder's tracks, or why the album is left alone: a cover file,
/// a folder or track that cannot be read or written, a link, art, a layout
/// that cannot be rebuilt.
pub fn read_tracks(
    folder: &Path,
    open: &dyn Fn(&Path) -> io::Result<()>,
) -> Result<Vec<TrackFacts>, Reason> {
    let unreadable = |_| Reason::Unreadable;
    let meta = std::fs::metadata(folder).map_err(unreadable)?;
    let mut names = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(unreadable)? {
        match entry.map_err(unreadable)?.file_name().into_string() {
            Ok(name) => names.push(name),
            // A track that cannot be named cannot be recorded.
            Err(name) => {
                if name
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .ends_with(".flac")
                {
                    return Err(Reason::Unreadable);
                }
            }
        }
    }
    names.sort();
    if names.iter().any(|n| is_cover_file(n)) {
        return Err(Reason::CoverFilePresent);
    }
    // Windows uses a folder's read-only attribute for other things.
    if cfg!(unix) && meta.permissions().readonly() {
        return Err(Reason::NotWritable);
    }
    let mut seen: Vec<same_file::Handle> = Vec::new();
    let mut tracks = Vec::new();
    for name in names {
        if name.starts_with("._") || !name.to_ascii_lowercase().ends_with(".flac") {
            continue;
        }
        let path = folder.join(&name);
        let meta = std::fs::symlink_metadata(&path).map_err(unreadable)?;
        if meta.file_type().is_symlink() {
            return Err(Reason::SameFile);
        }
        if meta.is_dir() {
            continue;
        }
        if !meta.is_file() {
            return Err(Reason::Unreadable);
        }
        let handle = same_file::Handle::from_path(&path).map_err(unreadable)?;
        if seen.contains(&handle) || linked_elsewhere(&meta) {
            return Err(Reason::SameFile);
        }
        seen.push(handle);
        let facts = read_track(&path, name)?;
        open(&path).map_err(|_| Reason::NotWritable)?;
        tracks.push(facts);
    }
    if tracks.is_empty() {
        return Err(Reason::Unreadable);
    }
    Ok(tracks)
}

#[cfg(unix)]
fn linked_elsewhere(meta: &std::fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::nlink(meta) > 1
}

/// Stable `std` gives no link count here.
#[cfg(not(unix))]
fn linked_elsewhere(_meta: &std::fs::Metadata) -> bool {
    false
}

/// A reader that digests what passes.
struct Digesting<R> {
    inner: R,
    sha: Sha256,
    len: u64,
}

impl<R: Read> Read for Digesting<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.sha.update(&buf[..n]);
        self.len += n as u64;
        Ok(n)
    }
}

/// One track, read once: its layout, then the digest of the whole of it.
pub fn read_track(path: &Path, file: String) -> Result<TrackFacts, Reason> {
    let unreadable = |_| Reason::Unreadable;
    let mut r = Digesting {
        inner: BufReader::new(File::open(path).map_err(unreadable)?),
        sha: Sha256::new(),
        len: 0,
    };
    let lead = read_lead_from(&mut r).map_err(|e| match e {
        LayoutError::Unreadable(_) => Reason::Unreadable,
        LayoutError::Unsupported(_) => Reason::LayoutUnsupported,
    })?;
    if lead.has_art() {
        return Err(Reason::EmbeddedArt);
    }
    if lead.bytes.len() as u64 > MAX_LEAD_TO_ADD_TO {
        return Err(Reason::LayoutUnsupported);
    }
    io::copy(&mut r, &mut io::sink()).map_err(unreadable)?;
    Ok(TrackFacts {
        file,
        len: r.len,
        sha256: hex(&r.sha.finalize()),
        lead_len: lead.bytes.len() as u64,
        audio_md5: hex(&lead.md5),
    })
}

/// The albums the health checks have not finished with: what a check has
/// still to run over, or ran over and could not look at, as the background
/// sweep decides it from the inputs each completed run recorded. Offline, a
/// check that needs the network never finishes for an album it needs it for.
#[derive(Debug, Default)]
pub struct Unfinished {
    /// A check of the whole library is behind, so no album is finished.
    all: bool,
    albums: HashSet<String>,
}

impl Unfinished {
    /// Unfinished with these albums alone.
    pub fn of(albums: impl IntoIterator<Item = String>) -> Unfinished {
        Unfinished {
            all: false,
            albums: albums.into_iter().collect(),
        }
    }

    /// What `plan` has a check still to run over.
    pub fn planned(plan: Vec<StaleWork>) -> Unfinished {
        let mut out = Unfinished::default();
        for stale in plan {
            match stale.granularity {
                Granularity::Library => out.all = true,
                Granularity::Album => out.albums.extend(stale.albums),
            }
        }
        out
    }

    pub fn finished(&self, album_id: &str) -> bool {
        !self.all && !self.albums.contains(album_id)
    }
}

/// [`Unfinished`] for `library`, as the check runs record it (resolved).
pub fn unfinished_checks(
    conn: &Connection,
    checks: &CheckEnv,
    library: &str,
    now: SystemTime,
) -> Result<Unfinished, CheckError> {
    Ok(Unfinished::planned(plan_stale(conn, checks, library, now)?))
}
