//! Writing one album's cover, reading back what was done and putting it back
//! byte for byte (spec 021). Each step is recorded before the next, so that
//! after any stop a file is the one before, the one written, or neither.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::Path;

use musaic_db::cover_runs::Reason;
use musaic_events::context::with_bulk_run;
use musaic_events::{Bus, Event};
use musaic_scan::TrackOrder;
use musaic_tags::add_picture::{self, AddError};
use musaic_tags::lead::read_lead;
use rusqlite::Connection;
use sha2::{Digest, Sha256};

use crate::album_save::refresh_album_row;
use crate::cover_eligibility::{TrackFacts, is_cover_file, read_track};
use crate::cover_record::{
    AlbumRecord, AlbumState, CoverStore, FileRecord, FileState, RecoveryError, RunRecord,
    SidecarRecord, bare, sha256,
};
use crate::cover_sidecar::{self, SidecarError};
use crate::error::OpError;

const LOG: &str = "musaic.cover_runs";

/// What was approved for one album.
#[derive(Debug, Clone, Copy)]
pub struct AlbumToWrite<'a> {
    pub album_id: &'a str,
    pub path: &'a str,
    pub title: &'a str,
    pub artist: &'a str,
    pub release_id: &'a str,
    pub tracks: &'a [TrackFacts],
    pub image: &'a [u8],
}

/// The recorded points a write or a restore passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Point {
    RecoveryKept,
    BeforeStage(usize),
    Staged(usize),
    /// The new file's digest is recorded.
    Recorded(usize),
    Renamed(usize),
    TracksDone,
    SidecarDone,
    Restored(usize),
}

/// A test's way to stop as a dead process would.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Stop,
}

pub type Hook<'a> = Option<&'a dyn Fn(Point) -> Flow>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutcome {
    Written,
    NotWritten(Reason),
    PartlyDone(Reason),
    /// The hook stopped it; the record is as a dead process would leave it.
    Stopped,
}

enum Halt {
    Refused(Reason),
    Stopped,
}

impl From<Reason> for Halt {
    fn from(reason: Reason) -> Self {
        Halt::Refused(reason)
    }
}

fn at(hook: Hook<'_>, point: Point) -> Result<(), Halt> {
    match hook.map(|h| h(point)) {
        Some(Flow::Stop) => Err(Halt::Stopped),
        _ => Ok(()),
    }
}

fn io_reason(e: &io::Error) -> Reason {
    match e.kind() {
        io::ErrorKind::PermissionDenied
        | io::ErrorKind::ReadOnlyFilesystem
        | io::ErrorKind::AlreadyExists => Reason::NotWritable,
        io::ErrorKind::StorageFull => Reason::InsufficientLibraryCapacity,
        io::ErrorKind::NotFound => Reason::ContentChanged,
        _ => Reason::Io,
    }
}

fn add_reason(e: &AddError) -> Reason {
    match e {
        AddError::HasArt => Reason::EmbeddedArt,
        AddError::Unsupported(_) => Reason::LayoutUnsupported,
        AddError::Changed => Reason::ContentChanged,
        AddError::Linked => Reason::SameFile,
        AddError::TooLarge => Reason::ImageInvalid,
        AddError::Io(e) => io_reason(e),
    }
}

fn save(store: &CoverStore, record: &RunRecord) -> Result<(), Halt> {
    store.save(record).map_err(|e| {
        musaic_log::error(LOG, &format!("Could not write a cover run record: {e}"));
        Halt::Refused(Reason::Io)
    })
}

/// The digest of the file at `path`; `None` when there is none.
fn digest(path: &Path) -> Option<String> {
    #[cfg(test)]
    tests::READ.with_borrow_mut(|read| read.push(path.to_path_buf()));
    let mut file = std::fs::File::open(path).ok()?;
    let mut sha = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        match io::Read::read(&mut file, &mut buffer).ok()? {
            0 => break,
            n => sha.update(&buffer[..n]),
        }
    }
    Some(sha.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether a file of this name is a track of its folder.
fn is_track(name: &str) -> bool {
    !name.starts_with("._") && name.to_ascii_lowercase().ends_with(".flac")
}

/// The names of the folder's tracks and whether it has a cover image.
fn folder(dir: &Path) -> Result<(Vec<String>, bool), Reason> {
    let mut tracks = Vec::new();
    let mut cover = false;
    for entry in std::fs::read_dir(dir).map_err(|_| Reason::Unreadable)? {
        let entry = entry.map_err(|_| Reason::Unreadable)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        cover |= is_cover_file(&name);
        if is_track(&name) && !entry.path().is_dir() {
            tracks.push(name);
        }
    }
    tracks.sort();
    Ok((tracks, cover))
}

/// Check every track against what was approved and keep its lead, before
/// anything is written.
fn keep_recovery(store: &CoverStore, record: &mut RunRecord, a: usize) -> Result<(), Halt> {
    let dir = Path::new(&record.albums[a].path).to_path_buf();
    let (names, cover) = folder(&dir)?;
    if cover {
        return Err(Reason::CoverFilePresent.into());
    }
    let mut listed: Vec<&str> = record.albums[a]
        .files
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    listed.sort_unstable();
    if names != listed {
        return Err(Reason::ContentChanged.into());
    }
    let run_id = record.run_id.clone();
    for (i, file) in record.albums[a].files.iter_mut().enumerate() {
        let path = dir.join(&file.name);
        if read_track(&path, file.name.clone())? != file.facts() {
            return Err(Reason::ContentChanged.into());
        }
        let lead = read_lead(&path).map_err(|_| Reason::ContentChanged)?;
        let kept = store.keep_lead(&run_id, a, i, &lead.bytes).map_err(|e| {
            musaic_log::error(LOG, &format!("Could not keep recovery information: {e}"));
            Reason::Io
        })?;
        file.lead_sha256 = Some(kept);
        file.state = FileState::RecoveryKept;
    }
    save(store, record)
}

fn carry_out(
    store: &CoverStore,
    record: &mut RunRecord,
    a: usize,
    image: &[u8],
    hook: Hook<'_>,
) -> Result<(), Halt> {
    if sha256(image) != record.albums[a].image_sha256 {
        return Err(Reason::ImageChanged.into());
    }
    keep_recovery(store, record, a)?;
    at(hook, Point::RecoveryKept)?;
    let dir = Path::new(&record.albums[a].path).to_path_buf();
    for i in 0..record.albums[a].files.len() {
        at(hook, Point::BeforeStage(i))?;
        let file = &record.albums[a].files[i];
        let path = dir.join(&file.name);
        let staged = add_picture::stage(&path, &file.sha256, image).map_err(|e| add_reason(&e))?;
        at(hook, Point::Staged(i))?;
        let after = staged.sha256().to_string();
        let album = &mut record.albums[a];
        album.warnings.extend_from_slice(staged.warnings());
        album.files[i].after_sha256 = Some(after.clone());
        album.files[i].state = FileState::Staged;
        save(store, record)?;
        at(hook, Point::Recorded(i))?;
        let committed = add_picture::commit(staged);
        if committed.is_ok() {
            at(hook, Point::Renamed(i))?;
        }
        let now = digest(&path);
        if now.as_deref() != Some(after.as_str()) {
            let file = &mut record.albums[a].files[i];
            return Err(match committed {
                // Refused before the rename.
                Err(e) if !matches!(e, AddError::Io(_)) => add_reason(&e),
                Err(e) => {
                    // A rename that failed may have been done all the same.
                    // Unless the old file is seen to be there, what was kept
                    // of it is still needed.
                    if now.as_deref() != Some(file.sha256.as_str()) {
                        file.state = FileState::Different;
                    }
                    add_reason(&e)
                }
                Ok(()) => {
                    file.state = FileState::Different;
                    Reason::Io
                }
            }
            .into());
        }
        record.albums[a].files[i].state = FileState::Written;
        save(store, record)?;
    }
    at(hook, Point::TracksDone)?;
    record.albums[a].sidecar = Some(SidecarRecord {
        name: "cover.jpg".into(),
        sha256: record.albums[a].image_sha256.clone(),
        state: FileState::Staged,
    });
    save(store, record)?;
    let created = cover_sidecar::create(&dir, image);
    let sidecar = &mut record.albums[a].sidecar;
    match created {
        Ok(name) => {
            if let Some(s) = sidecar {
                s.name = name;
                s.state = FileState::Written;
            }
        }
        Err(e) => {
            // Whatever is there is not this run's.
            *sidecar = None;
            return Err(match e {
                SidecarError::Present => Reason::CoverFilePresent,
                SidecarError::Io(e) => io_reason(&e),
            }
            .into());
        }
    }
    save(store, record)?;
    at(hook, Point::SidecarDone)
}

/// Write the cover of the record's album at `a`: every lead kept first, then
/// one file at a time, the sidecar last. It stops at the first refusal.
pub fn write_album(
    store: &CoverStore,
    record: &mut RunRecord,
    a: usize,
    image: &[u8],
    hook: Hook<'_>,
) -> WriteOutcome {
    record.albums[a].state = AlbumState::Writing;
    // Nothing is written that the record does not say may be.
    let result = save(store, record).and_then(|()| carry_out(store, record, a, image, hook));
    let outcome = match result {
        Ok(()) => WriteOutcome::Written,
        Err(Halt::Stopped) => return WriteOutcome::Stopped,
        Err(Halt::Refused(reason)) => {
            let wrote = record.albums[a]
                .files
                .iter()
                .any(|f| matches!(f.state, FileState::Written | FileState::Different));
            if wrote {
                WriteOutcome::PartlyDone(reason)
            } else {
                WriteOutcome::NotWritten(reason)
            }
        }
    };
    let album = &mut record.albums[a];
    (album.state, album.reason) = match outcome {
        WriteOutcome::NotWritten(r) => (AlbumState::NotWritten, Some(r.as_str().to_string())),
        WriteOutcome::PartlyDone(r) => (AlbumState::PartlyDone, Some(r.as_str().to_string())),
        _ => (AlbumState::Written, None),
    };
    // A failure here leaves the state at Writing on disk, which holds the
    // album until it is read back.
    let _ = save(store, record);
    outcome
}

/// What a file is now, against what was recorded for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Written,
    NotWritten,
    Different,
    /// Only of a stopped restore, which looks for its tracks by content: not
    /// in the folder.
    Missing,
    /// As [`Found::Missing`]: which file it is cannot be told.
    Copies,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub files: Vec<(String, Found)>,
    pub sidecar: Option<Found>,
}

/// Read back what was done to an album. Nothing is written.
pub fn inspect(album: &AlbumRecord) -> Seen {
    let dir = Path::new(&album.path);
    let files = album
        .files
        .iter()
        .map(|f| {
            let now = digest(&dir.join(&f.name));
            let found = if now.is_some() && now == f.after_sha256 {
                Found::Written
            } else if now.as_deref() == Some(f.sha256.as_str()) {
                Found::NotWritten
            } else {
                Found::Different
            };
            (f.name.clone(), found)
        })
        .collect();
    Seen {
        files,
        sidecar: inspect_sidecar(album),
    }
}

fn inspect_sidecar(album: &AlbumRecord) -> Option<Found> {
    let sidecar = album.sidecar.as_ref()?;
    let now = digest(&Path::new(&album.path).join(&sidecar.name));
    Some(match now {
        // Of a merged album, the folder's cover can be another's.
        Some(now) if now == sidecar.sha256 && !album.merged => Found::Written,
        None => Found::NotWritten,
        Some(_) => Found::Different,
    })
}

/// Read back what a stopped restore did to the album at `a`, each file under
/// the name it has now: the restore can have stopped before it recorded the
/// names it found. Nothing is written.
pub fn inspect_restore(record: &RunRecord, a: usize) -> Seen {
    let album = &record.albums[a];
    // The discs restored with it: a file is one track of one of them.
    let places: Vec<usize> = (0..record.albums.len())
        .filter(|b| {
            let other = &record.albums[*b];
            *b == a || (other.path == album.path && other.state == AlbumState::Restoring)
        })
        .collect();
    let tracks = locate(record, &places)
        .into_iter()
        .zip(&places)
        .find_map(|(tracks, b)| (*b == a).then_some(tracks))
        .unwrap_or_default();
    let files = album
        .files
        .iter()
        .zip(tracks)
        .map(|(file, track)| match track {
            Track::At(name, now) if now == file.sha256 => (name, Found::NotWritten),
            Track::At(name, _) => (name, Found::Written),
            Track::Edited => (file.name.clone(), Found::Different),
            Track::Missing => (file.name.clone(), Found::Missing),
            Track::Copies => (file.name.clone(), Found::Copies),
        })
        .collect();
    Seen {
        files,
        sidecar: inspect_sidecar(album),
    }
}

/// What a restore did with one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileRestore {
    /// As it was before the write.
    Restored,
    LeftEdited,
    LeftMissing,
    /// It is not under its name, and which file of the folder it is cannot be
    /// told: more have its content than tracks had it, or another track was
    /// written with the same content and was not the same before.
    LeftCopies,
    /// The cover file, which has another name now.
    LeftRenamed,
    RecoveryDamaged,
    /// Left as it is because of another file.
    Untouched,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Restored {
    pub files: Vec<(String, FileRestore)>,
    pub sidecar: Option<FileRestore>,
    /// Recovery information is damaged, so nothing was restored.
    pub damaged: bool,
}

/// Whether a file of this name can be one a run wrote and the collector renamed
/// since: what a crash left of a write can hold the same bytes and is neither.
fn can_be_renamed(name: &std::ffi::OsStr) -> bool {
    !name.to_str().is_some_and(musaic_scan::is_save_temp)
}

/// The plain files directly in `dir`, by name, and their digests: no link is
/// followed. Those `read` has are not read again.
fn plain_files(dir: &Path, read: &BTreeMap<&str, Option<String>>) -> Vec<(OsString, String)> {
    let mut names: Vec<OsString> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name())
        .filter(|n| can_be_renamed(n))
        .collect();
    names.sort();
    // Read under a name the folder spells another way.
    let respelled: Vec<(&str, &String)> = read
        .iter()
        .filter(|(name, _)| !names.iter().any(|n| n == *name))
        .filter_map(|(name, digest)| Some((*name, digest.as_ref()?)))
        .collect();
    names
        .into_iter()
        .filter_map(|name| {
            let path = dir.join(&name);
            let known = match name.to_str().and_then(|n| read.get(n)) {
                Some(known) => known.clone(),
                None => respelled
                    .iter()
                    .find(|(n, _)| same_file::is_same_file(&path, dir.join(n)).unwrap_or(false))
                    .map(|(_, digest)| (*digest).clone())
                    .or_else(|| digest(&path)),
            };
            Some((name, known?))
        })
        .collect()
}

/// Whether nothing is there under the name, which is not the same as a file
/// that cannot be read.
fn is_gone(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

impl FileRecord {
    /// Whether a file with this digest is this track, as written or as before.
    fn is(&self, digest: &str) -> bool {
        self.sha256 == digest || self.after_sha256.as_deref() == Some(digest)
    }
}

/// Where a recorded track is now.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Track {
    /// The name it has and the digest there: as written or as before.
    At(String, String),
    /// What is under its name is no track the run recorded.
    Edited,
    Missing,
    Copies,
}

/// Find the tracks of the record's albums at `places`, all in one folder, by
/// their whole content: under their own name first. Only when a name is gone,
/// or holds another recorded track, is the rest of the folder read. A file is
/// at most one track and a track at most one file. Tracks that are the same
/// bytes, before and as written, stand for each other; those alike only as
/// written are told apart by nothing but their names, so none of them is
/// settled once one has lost its name.
fn locate(record: &RunRecord, places: &[usize]) -> Vec<Vec<Track>> {
    let Some(first) = places.first() else {
        return Vec::new();
    };
    let folder = &record.albums[*first].path;
    let dir = Path::new(folder);
    let recorded: Vec<&FileRecord> = record
        .albums
        .iter()
        .filter(|album| album.path == *folder)
        .flat_map(|album| &album.files)
        .collect();
    let wanted: Vec<&FileRecord> = places
        .iter()
        .flat_map(|a| &record.albums[*a].files)
        .collect();
    let mut read: BTreeMap<&str, Option<String>> = BTreeMap::new();
    // `None`: not under its own name, to be looked for.
    let mut found: Vec<Option<Track>> = Vec::new();
    for file in &wanted {
        let path = dir.join(&file.name);
        let now = read.entry(&file.name).or_insert_with(|| digest(&path));
        found.push(match now {
            Some(now) if file.is(now) => Some(Track::At(file.name.clone(), now.clone())),
            Some(now) if recorded.iter().any(|o| o.is(now)) => None,
            Some(_) => Some(Track::Edited),
            None if is_gone(&path) => None,
            None => Some(Track::Missing),
        });
    }
    if found.iter().any(Option::is_none) {
        look_elsewhere(
            dir,
            &plain_files(dir, &read),
            &recorded,
            &wanted,
            &mut found,
        );
    }
    let mut found = found.into_iter().map(|t| t.unwrap_or(Track::Missing));
    places
        .iter()
        .map(|a| found.by_ref().take(record.albums[*a].files.len()).collect())
        .collect()
}

/// Settle those of `wanted` that are not `found` yet among the files of the
/// folder.
fn look_elsewhere(
    dir: &Path,
    listing: &[(OsString, String)],
    recorded: &[&FileRecord],
    wanted: &[&FileRecord],
    found: &mut [Option<Track>],
) {
    for i in 0..wanted.len() {
        let Some(after) = wanted[i].after_sha256.as_ref() else {
            continue;
        };
        let alike = |f: &FileRecord| f.after_sha256.as_ref() == Some(after);
        if found[i].is_none()
            && recorded
                .iter()
                .any(|o| alike(o) && o.sha256 != wanted[i].sha256)
        {
            for (file, track) in wanted.iter().zip(&mut *found) {
                let unsure = match track {
                    None => true,
                    Some(Track::At(_, now)) => now == after,
                    Some(_) => false,
                };
                if alike(file) && unsure {
                    *track = Some(Track::Copies);
                }
            }
        }
    }
    // What is under a recorded name and is that track is not a candidate.
    let mut free: Vec<&(OsString, String)> = listing
        .iter()
        .filter(|(name, digest)| {
            !recorded.iter().any(|o| {
                o.is(digest)
                    && same_file::is_same_file(dir.join(name), dir.join(&o.name)).unwrap_or(false)
            })
        })
        .collect();
    for as_written in [true, false] {
        let content = |f: &FileRecord| match as_written {
            true => f.after_sha256.clone(),
            false => Some(f.sha256.clone()),
        };
        for i in 0..wanted.len() {
            let Some(want) = content(wanted[i]).filter(|_| found[i].is_none()) else {
                continue;
            };
            let (having, rest): (Vec<_>, Vec<_>) =
                free.iter().copied().partition(|(_, d)| *d == want);
            if having.is_empty() {
                continue;
            }
            free = rest;
            let lost: Vec<usize> = (i..wanted.len())
                .filter(|j| found[*j].is_none() && content(wanted[*j]).as_ref() == Some(&want))
                .collect();
            if having.len() > lost.len() {
                for j in lost {
                    found[j] = Some(Track::Copies);
                }
                continue;
            }
            for ((name, digest), j) in having.into_iter().zip(lost) {
                found[j] = Some(match name.to_str() {
                    Some(name) if is_track(name) && bare(name) => {
                        Track::At(name.to_owned(), digest.clone())
                    }
                    // Not a track any more, or a name that cannot be recorded.
                    _ => Track::Missing,
                });
            }
        }
    }
}

/// What a restore of one album would do, decided before its first write.
#[derive(Debug)]
pub struct RestorePlan {
    out: Restored,
    /// By position: the digest the file has now and the lead to put back.
    wanted: Vec<(usize, String, Vec<u8>)>,
    /// By position: the name a file was found under that has another now.
    names: Vec<(usize, String)>,
}

impl RestorePlan {
    /// Find the tracks of the record's albums at `places`, all in one folder,
    /// and read every lead needed. Nothing is written.
    pub fn of(
        store: &CoverStore,
        record: &RunRecord,
        places: &[usize],
    ) -> io::Result<Vec<RestorePlan>> {
        let mut plans = Vec::new();
        for (&a, tracks) in places.iter().zip(locate(record, places)) {
            let mut plan = RestorePlan {
                out: Restored::default(),
                wanted: Vec::new(),
                names: Vec::new(),
            };
            for (i, (file, track)) in record.albums[a].files.iter().zip(tracks).enumerate() {
                let (name, now) = match track {
                    Track::At(name, now) => (name, now),
                    left => {
                        let left = match left {
                            Track::Copies => FileRestore::LeftCopies,
                            Track::Missing => FileRestore::LeftMissing,
                            _ => FileRestore::LeftEdited,
                        };
                        plan.out.files.push((file.name.clone(), left));
                        continue;
                    }
                };
                if name != file.name {
                    plan.names.push((i, name.clone()));
                }
                let mut result = FileRestore::Restored;
                if now != file.sha256 {
                    let expected = file.lead_sha256.as_deref().unwrap_or_default();
                    match store.lead(&record.run_id, a, i, expected) {
                        Ok(lead) => plan.wanted.push((i, now, lead)),
                        Err(RecoveryError::Damaged) => {
                            plan.out.damaged = true;
                            result = FileRestore::RecoveryDamaged;
                        }
                        Err(RecoveryError::Io(e)) => return Err(e),
                    }
                }
                plan.out.files.push((name, result));
            }
            plans.push(plan);
        }
        Ok(plans)
    }

    /// Have the record name each file as it is named now. Before any file is
    /// replaced, so that what a stopped restore did can be read back.
    pub fn follow_names(&self, album: &mut AlbumRecord) {
        for (i, name) in &self.names {
            album.files[*i].name = name.clone();
        }
    }

    pub fn damaged(&self) -> bool {
        self.out.damaged
    }

    /// The answer when the plan is not carried out because recovery
    /// information, of this album or of one restored with it, is damaged.
    pub fn given_up(mut self) -> Restored {
        for (i, _, _) in self.wanted {
            self.out.files[i].1 = FileRestore::Untouched;
        }
        self.out.damaged = true;
        self.out
    }
}

/// Whether the cover file the run made is in the folder under another name. It
/// is the collector's then. Of a merged album that cannot be said.
fn renamed_cover(dir: &Path, album: &AlbumRecord, sidecar: &SidecarRecord) -> bool {
    !album.merged
        && std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                // The size first, so that no track is read.
                can_be_renamed(&e.file_name())
                    && e.metadata()
                        .is_ok_and(|m| m.is_file() && m.len() == album.image_bytes)
                    && digest(&e.path()).as_deref() == Some(sidecar.sha256.as_str())
            })
}

/// Put the album at `a` back to what it was. A file changed since the write is
/// left as it is; with any needed recovery information damaged, nothing is
/// written at all.
pub fn restore_album(
    store: &CoverStore,
    record: &mut RunRecord,
    a: usize,
    hook: Hook<'_>,
) -> io::Result<Restored> {
    match RestorePlan::of(store, record, &[a])?.pop() {
        Some(plan) if plan.damaged() => Ok(plan.given_up()),
        Some(plan) => restore_planned(store, record, a, plan, hook),
        None => Ok(Restored::default()),
    }
}

/// Carry out a plan that is not damaged. Each file is compared again with
/// what the plan found before it is replaced.
pub fn restore_planned(
    store: &CoverStore,
    record: &mut RunRecord,
    a: usize,
    plan: RestorePlan,
    hook: Hook<'_>,
) -> io::Result<Restored> {
    let dir = Path::new(&record.albums[a].path).to_path_buf();
    plan.follow_names(&mut record.albums[a]);
    let RestorePlan {
        mut out, wanted, ..
    } = plan;
    record.albums[a].state = AlbumState::Restoring;
    store.save(record)?;
    for (i, now, lead) in wanted {
        let path = dir.join(&record.albums[a].files[i].name);
        record.albums[a].files[i].state = FileState::Restoring;
        store.save(record)?;
        match add_picture::stage_lead(&path, &now, &lead) {
            Ok(staged) if staged.sha256() == record.albums[a].files[i].sha256 => {
                match add_picture::commit(staged) {
                    Ok(()) => {}
                    Err(AddError::Changed) => out.files[i].1 = FileRestore::LeftEdited,
                    Err(AddError::Io(e)) => return Err(e),
                    Err(e) => return Err(io::Error::other(e)),
                }
            }
            // The audio is not what the lead was kept for, or a link stands
            // where the file was: not what the run left.
            Ok(_) | Err(AddError::Changed | AddError::Linked) => {
                out.files[i].1 = FileRestore::LeftEdited
            }
            Err(AddError::Io(e)) => return Err(e),
            Err(e) => return Err(io::Error::other(e)),
        }
        if hook.is_some_and(|h| h(Point::Restored(i)) == Flow::Stop) {
            return Ok(out);
        }
    }
    if let Some(sidecar) = &record.albums[a].sidecar
        // Removed by an earlier restore: one that is there since is not ours.
        && sidecar.state == FileState::Restored
    {
        out.sidecar = Some(FileRestore::Restored);
    } else if let Some(sidecar) = &record.albums[a].sidecar {
        let path = dir.join(&sidecar.name);
        out.sidecar = Some(match digest(&path) {
            Some(now) if now == sidecar.sha256 && !record.albums[a].merged => {
                std::fs::remove_file(&path)?;
                FileRestore::Restored
            }
            Some(_) => FileRestore::LeftEdited,
            // Gone is what a restore makes it, unless it cannot be read.
            None if path.exists() => FileRestore::LeftEdited,
            None if renamed_cover(&dir, &record.albums[a], sidecar) => FileRestore::LeftRenamed,
            None => FileRestore::Restored,
        });
    }
    let album = &mut record.albums[a];
    for (file, (_, result)) in album.files.iter_mut().zip(&out.files) {
        file.state = match result {
            FileRestore::Restored => FileState::Restored,
            FileRestore::LeftMissing => FileState::LeftMissing,
            FileRestore::LeftCopies => FileState::LeftCopies,
            _ => FileState::LeftEdited,
        };
    }
    if let (Some(s), Some(result)) = (&mut album.sidecar, out.sidecar) {
        s.state = match result {
            FileRestore::Restored => FileState::Restored,
            FileRestore::LeftRenamed => FileState::LeftRenamed,
            _ => FileState::LeftEdited,
        };
    }
    let whole = out
        .files
        .iter()
        .map(|(_, r)| *r)
        .chain(out.sidecar)
        .all(|r| r == FileRestore::Restored);
    album.state = if whole {
        AlbumState::Restored
    } else {
        AlbumState::PartlyRestored
    };
    store.save(record)?;
    Ok(out)
}

/// After a write or a restore: store what the folder holds now, and say that
/// the tags and the cover may have changed.
pub fn refresh_album(
    conn: &mut Connection,
    bus: &Bus,
    library_dir: Option<&str>,
    track_order: TrackOrder,
    now: &str,
    album_id: &str,
    dir: &Path,
) -> Result<(), OpError> {
    let refreshed = refresh_album_row(conn, library_dir, track_order, now, album_id, dir);
    // The files changed whether or not the row could be written.
    with_bulk_run(|| {
        bus.publish(&Event::AlbumTagsChanged {
            album_id: album_id.to_string(),
            fields: Vec::new(),
        });
        bus.publish(&Event::AlbumCoverChanged {
            album_id: album_id.to_string(),
        });
    });
    refreshed
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use super::*;

    thread_local! {
        /// The files read whole on this thread.
        pub(super) static READ: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    }

    /// An album of three written tracks, `1.flac` to `3.flac`, whose bytes are
    /// their number.
    fn album(dir: &Path) -> RunRecord {
        let mut record = RunRecord::new("run", &dir.to_string_lossy(), "epoch");
        record.add(&AlbumToWrite {
            album_id: "album",
            path: &dir.to_string_lossy(),
            title: "",
            artist: "",
            release_id: "",
            tracks: &[],
            image: b"",
        });
        for n in ["1", "2", "3"] {
            std::fs::write(dir.join(format!("{n}.flac")), n).unwrap();
            record.albums[0].files.push(FileRecord {
                name: format!("{n}.flac"),
                len: 0,
                sha256: sha256(format!("before {n}").as_bytes()),
                lead_len: 0,
                audio_md5: String::new(),
                lead_sha256: None,
                after_sha256: Some(sha256(n.as_bytes())),
                state: FileState::Written,
            });
        }
        std::fs::write(dir.join("notes.txt"), b"theirs").unwrap();
        record
    }

    /// The names the files were found under and which files were read.
    fn located(record: &RunRecord) -> (Vec<Option<String>>, Vec<String>) {
        READ.take();
        let names = locate(record, &[0])
            .remove(0)
            .into_iter()
            .map(|t| match t {
                Track::At(name, _) => Some(name),
                _ => None,
            })
            .collect();
        let mut read: Vec<String> = READ
            .take()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        read.sort();
        (names, read)
    }

    #[test]
    fn the_folder_is_read_only_when_a_name_is_lost_and_each_file_once() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let record = album(dir);
        let at = |n: &str| Some(format!("{n}.flac"));
        let tracks = ["1.flac", "2.flac", "3.flac"];
        let (names, read) = located(&record);
        assert_eq!(names, [at("1"), at("2"), at("3")]);
        assert_eq!(read, tracks);
        // An edit is no reason to look further.
        std::fs::write(dir.join("3.flac"), b"edited").unwrap();
        let (names, read) = located(&record);
        assert_eq!(names, [at("1"), at("2"), None]);
        assert_eq!(read, tracks);
        // Exchanged names are.
        std::fs::write(dir.join("1.flac"), b"2").unwrap();
        std::fs::write(dir.join("2.flac"), b"1").unwrap();
        let (names, read) = located(&record);
        assert_eq!(names, [at("2"), at("1"), None]);
        assert_eq!(read, ["1.flac", "2.flac", "3.flac", "notes.txt"]);
    }

    #[test]
    fn what_a_crash_left_of_a_write_is_no_copy_of_a_renamed_track() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut record = album(dir);
        std::fs::rename(dir.join("1.flac"), dir.join("one.flac")).unwrap();
        for left in [".1.flac.musaic-cover.tmp", ".1.flac.musaic-move.tmp"] {
            std::fs::write(dir.join(left), b"1").unwrap();
        }
        assert_eq!(located(&record).0[0], Some("one.flac".into()));

        let album = &mut record.albums[0];
        album.image_bytes = 5;
        let sidecar = SidecarRecord {
            name: "cover.jpg".into(),
            sha256: sha256(b"image"),
            state: FileState::Written,
        };
        std::fs::write(dir.join(".cover.jpg.tmp"), b"image").unwrap();
        assert!(!renamed_cover(dir, album, &sidecar));
        std::fs::write(dir.join("my cover.jpg"), b"image").unwrap();
        assert!(renamed_cover(dir, album, &sidecar));
    }
}
