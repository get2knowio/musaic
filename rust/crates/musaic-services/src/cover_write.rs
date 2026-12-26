//! Writing one album's cover, reading back what was done and putting it back
//! byte for byte (spec 021). Each step is recorded before the next, so that
//! after any stop a file is the one before, the one written, or neither.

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
    let sidecar = album
        .sidecar
        .as_ref()
        .map(|s| match digest(&dir.join(&s.name)) {
            // Of a merged album, the folder's cover can be another's.
            Some(now) if now == s.sha256 && !album.merged => Found::Written,
            None => Found::NotWritten,
            Some(_) => Found::Different,
        });
    Seen { files, sidecar }
}

/// What a restore did with one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileRestore {
    /// As it was before the write.
    Restored,
    LeftEdited,
    LeftMissing,
    /// Its name is gone and more than one file of the folder has its content.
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

/// The plain files directly in `dir` and their digests: no link is followed.
fn plain_files(dir: &Path) -> Vec<(OsString, String)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((e.file_name(), digest(&e.path())?)))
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

enum Elsewhere {
    No,
    /// The name it has now and its digest.
    At(String, String),
    Copies,
}

/// Look among the files of the folder for the one `file` was, by its whole
/// content. `others` are the tracks the record lists in the folder beside it:
/// what is under one's name and is that one is not a candidate, nor is a name
/// in `taken`.
fn elsewhere(
    dir: &Path,
    listing: &[(OsString, String)],
    file: &FileRecord,
    others: &[&FileRecord],
    taken: &[String],
) -> Elsewhere {
    let having = |want: &str| -> Vec<&(OsString, String)> {
        listing
            .iter()
            .filter(|(name, digest)| {
                digest == want
                    && !taken.iter().any(|t| name.to_str() == Some(t))
                    && !others.iter().any(|o| {
                        o.is(digest)
                            && same_file::is_same_file(dir.join(name), dir.join(&o.name))
                                .unwrap_or(false)
                    })
            })
            .collect()
    };
    let mut found = file.after_sha256.as_deref().map(having).unwrap_or_default();
    if found.is_empty() {
        found = having(&file.sha256);
    }
    match found[..] {
        [] => Elsewhere::No,
        [(name, digest)] => match name.to_str() {
            Some(name) if is_track(name) && bare(name) => {
                Elsewhere::At(name.to_owned(), digest.clone())
            }
            // Not a track any more, or a name that cannot be recorded.
            _ => Elsewhere::No,
        },
        _ => Elsewhere::Copies,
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
    /// Read the files of the record's albums at `places`, all in one folder,
    /// and every lead needed. Nothing is written. Only when a recorded name is
    /// gone is the rest of the folder read: a track renamed since is the one
    /// file with exactly its content.
    pub fn of(
        store: &CoverStore,
        record: &RunRecord,
        places: &[usize],
    ) -> io::Result<Vec<RestorePlan>> {
        let Some(first) = places.first() else {
            return Ok(Vec::new());
        };
        let folder = &record.albums[*first].path;
        let dir = Path::new(folder);
        let here = |a: usize| record.albums[a].files.iter();
        let listing = places
            .iter()
            .flat_map(|a| here(*a))
            .any(|f| is_gone(&dir.join(&f.name)))
            .then(|| plain_files(dir));
        let mut taken = Vec::new();
        let mut plans = Vec::new();
        for &a in places {
            let mut plan = RestorePlan {
                out: Restored::default(),
                wanted: Vec::new(),
                names: Vec::new(),
            };
            for (i, file) in here(a).enumerate() {
                let mut name = file.name.clone();
                let path = dir.join(&name);
                let mut now = digest(&path);
                if let Some(listing) = &listing {
                    let others: Vec<&FileRecord> = record
                        .albums
                        .iter()
                        .enumerate()
                        .filter(|(_, album)| album.path == *folder)
                        .flat_map(|(b, album)| album.files.iter().enumerate().map(move |f| (b, f)))
                        .filter(|(b, (j, _))| (*b, *j) != (a, i))
                        .map(|(_, (_, f))| f)
                        .collect();
                    // Its name is gone, or is another track's since.
                    let moved = match &now {
                        Some(now) => !file.is(now) && others.iter().any(|o| o.is(now)),
                        None => is_gone(&path),
                    };
                    if moved {
                        match elsewhere(dir, listing, file, &others, &taken) {
                            Elsewhere::No => {}
                            Elsewhere::Copies => {
                                plan.out.files.push((name, FileRestore::LeftCopies));
                                continue;
                            }
                            Elsewhere::At(at, digest) => {
                                taken.push(at.clone());
                                plan.names.push((i, at.clone()));
                                (name, now) = (at, Some(digest));
                            }
                        }
                    }
                }
                let found = match &now {
                    None => FileRestore::LeftMissing,
                    Some(now) if *now == file.sha256 => FileRestore::Restored,
                    Some(now) if Some(now) == file.after_sha256.as_ref() => {
                        let expected = file.lead_sha256.as_deref().unwrap_or_default();
                        match store.lead(&record.run_id, a, i, expected) {
                            Ok(lead) => {
                                plan.wanted.push((i, now.clone(), lead));
                                FileRestore::Restored
                            }
                            Err(RecoveryError::Damaged) => {
                                plan.out.damaged = true;
                                FileRestore::RecoveryDamaged
                            }
                            Err(RecoveryError::Io(e)) => return Err(e),
                        }
                    }
                    Some(_) => FileRestore::LeftEdited,
                };
                plan.out.files.push((name, found));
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
                e.metadata()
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
