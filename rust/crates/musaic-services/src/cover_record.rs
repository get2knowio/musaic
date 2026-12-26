//! What the cover rule writes, and what it keeps to put it back (spec 021):
//! one record per run under `<config dir>/cover-runs/`, outside the database
//! so that a restore of the database does not lose it, and each track's bytes
//! before its audio beside it. Files and albums in the records are bare names
//! and positions; nothing read from one names a path inside an album.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::album_save_record::{Library, same_root, write_atomic};
use crate::cover_eligibility::TrackFacts;
use crate::cover_write::AlbumToWrite;
use crate::scan::HeldAlbums;

const LOG: &str = "musaic.cover_runs";
const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlbumState {
    Pending,
    /// Its files are being written, or were when the process stopped.
    Writing,
    Written,
    NotWritten,
    PartlyDone,
    Restoring,
    Restored,
    PartlyRestored,
    /// Kept as it is by the collector.
    Kept,
}

impl AlbumState {
    /// Whether the album is in between, so that nothing else may write it.
    pub fn holds(self) -> bool {
        matches!(self, Self::Writing | Self::PartlyDone | Self::Restoring)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileState {
    Pending,
    RecoveryKept,
    /// The new file's digest is recorded; whether it took the name is read
    /// from the disk.
    Staged,
    Written,
    Different,
    Restoring,
    Restored,
    LeftEdited,
    LeftMissing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    /// A bare file name.
    pub name: String,
    pub len: u64,
    /// Of the whole file before the write.
    pub sha256: String,
    pub lead_len: u64,
    pub audio_md5: String,
    /// Of the kept lead.
    pub lead_sha256: Option<String>,
    /// Of the whole file as written.
    pub after_sha256: Option<String>,
    pub state: FileState,
}

impl FileRecord {
    pub fn facts(&self) -> TrackFacts {
        TrackFacts {
            file: self.name.clone(),
            len: self.len,
            sha256: self.sha256.clone(),
            lead_len: self.lead_len,
            audio_md5: self.audio_md5.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarRecord {
    pub name: String,
    pub sha256: String,
    pub state: FileState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumRecord {
    pub album_id: String,
    /// The album's folder.
    pub path: String,
    /// Labels only.
    pub title: String,
    pub artist: String,
    pub release_id: String,
    pub image_sha256: String,
    pub state: AlbumState,
    /// Why it was not, or not wholly, written (a stored reason's text).
    pub reason: Option<String>,
    pub files: Vec<FileRecord>,
    pub sidecar: Option<SidecarRecord>,
    /// What rewritten files could not keep, one line each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRecord {
    pub version: u32,
    pub run_id: String,
    pub library: Library,
    pub albums: Vec<AlbumRecord>,
}

impl RunRecord {
    pub fn new(run_id: &str, root: &str, epoch: &str) -> RunRecord {
        RunRecord {
            version: VERSION,
            run_id: run_id.to_string(),
            library: Library {
                epoch: epoch.to_string(),
                root: root.to_string(),
            },
            albums: Vec::new(),
        }
    }

    /// List an album with what was approved for it.
    pub fn add(&mut self, album: &AlbumToWrite<'_>) {
        self.albums.push(AlbumRecord {
            album_id: album.album_id.to_string(),
            path: album.path.to_string(),
            title: album.title.to_string(),
            artist: album.artist.to_string(),
            release_id: album.release_id.to_string(),
            image_sha256: sha256(album.image),
            state: AlbumState::Pending,
            reason: None,
            files: album
                .tracks
                .iter()
                .map(|t| FileRecord {
                    name: t.file.clone(),
                    len: t.len,
                    sha256: t.sha256.clone(),
                    lead_len: t.lead_len,
                    audio_md5: t.audio_md5.clone(),
                    lead_sha256: None,
                    after_sha256: None,
                    state: FileState::Pending,
                })
                .collect(),
            sidecar: None,
            warnings: Vec::new(),
        });
    }

    /// Whether every name in it stays inside its folder.
    fn check(&self) -> io::Result<()> {
        let names = self.albums.iter().flat_map(|a| {
            a.files
                .iter()
                .map(|f| &f.name)
                .chain(a.sidecar.iter().map(|s| &s.name))
        });
        for name in names.chain([&self.run_id]) {
            if !bare(name) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "a name in the record is not a bare file name",
                ));
            }
        }
        Ok(())
    }
}

fn bare(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\'])
}

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub enum RecoveryError {
    /// Gone, or not the bytes that were kept.
    #[error("the kept recovery information is damaged")]
    Damaged,
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug, Default)]
struct Index {
    runs: BTreeMap<String, RunRecord>,
    /// Records that are there and cannot be read, by file name.
    unreadable: Vec<String>,
}

/// The records of one config dir. The files are the authority; the index is
/// what they held when last read or written.
#[derive(Debug)]
pub struct CoverStore {
    dir: PathBuf,
    index: Mutex<Index>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn read(path: &Path) -> io::Result<RunRecord> {
    let record: RunRecord =
        serde_json::from_slice(&std::fs::read(path)?).map_err(io::Error::other)?;
    if record.version != VERSION {
        return Err(io::Error::other(format!(
            "record version {}",
            record.version
        )));
    }
    record.check()?;
    Ok(record)
}

impl CoverStore {
    /// Read the records under `dir`. One that cannot be read is kept where it
    /// is, logged and reported.
    pub fn open(dir: &Path) -> Arc<CoverStore> {
        let mut index = Index::default();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !name.ends_with(".json") {
                continue;
            }
            match read(&entry.path()) {
                Ok(record) => {
                    index.runs.insert(record.run_id.clone(), record);
                }
                Err(e) => {
                    musaic_log::warning(
                        LOG,
                        &format!("Could not read the cover run record {name}: {e}"),
                    );
                    index.unreadable.push(name);
                }
            }
        }
        index.unreadable.sort();
        Arc::new(CoverStore {
            dir: dir.to_path_buf(),
            index: Mutex::new(index),
        })
    }

    pub fn unreadable(&self) -> Vec<String> {
        lock(&self.index).unreadable.clone()
    }

    pub fn get(&self, run_id: &str) -> Option<RunRecord> {
        lock(&self.index).runs.get(run_id).cloned()
    }

    pub fn runs(&self) -> Vec<RunRecord> {
        lock(&self.index).runs.values().cloned().collect()
    }

    /// Write the record, then index it.
    pub fn save(&self, record: &RunRecord) -> io::Result<()> {
        record.check()?;
        let text = serde_json::to_string_pretty(record).map_err(io::Error::other)?;
        let path = self.dir.join(format!("{}.json", record.run_id));
        write_atomic(&path, text.as_bytes())?;
        lock(&self.index)
            .runs
            .insert(record.run_id.clone(), record.clone());
        Ok(())
    }

    /// Recovery information is named by position: a rename changes an
    /// album's id.
    fn lead_path(&self, run_id: &str, album: usize, track: usize) -> PathBuf {
        self.dir
            .join(run_id)
            .join(album.to_string())
            .join(format!("{track}.lead"))
    }

    /// Keep a track's lead, synced, and read it back.
    pub fn keep_lead(
        &self,
        run_id: &str,
        album: usize,
        track: usize,
        bytes: &[u8],
    ) -> io::Result<String> {
        let path = self.lead_path(run_id, album, track);
        write_atomic(&path, bytes)?;
        // The folders made for it must survive a crash as the file does.
        #[cfg(unix)]
        for dir in path.ancestors().skip(2).take(3) {
            std::fs::File::open(dir)?.sync_all()?;
        }
        if std::fs::read(&path)? != bytes {
            return Err(io::Error::other("the kept bytes do not read back"));
        }
        Ok(sha256(bytes))
    }

    /// The kept lead whose digest is `expected`.
    pub fn lead(
        &self,
        run_id: &str,
        album: usize,
        track: usize,
        expected: &str,
    ) -> Result<Vec<u8>, RecoveryError> {
        let bytes =
            std::fs::read(self.lead_path(run_id, album, track)).map_err(|e| match e.kind() {
                io::ErrorKind::NotFound => RecoveryError::Damaged,
                _ => e.into(),
            })?;
        if sha256(&bytes) != expected {
            return Err(RecoveryError::Damaged);
        }
        Ok(bytes)
    }

    /// The albums a scan and every other writer must leave alone: those of
    /// this library that are in between. Not one whose folder is not there.
    pub fn held(&self, root: Option<&str>) -> HeldAlbums {
        let mut held = HeldAlbums::default();
        for run in lock(&self.index).runs.values() {
            for album in run.albums.iter().filter(|a| a.state.holds()) {
                let gone = || {
                    std::fs::metadata(&album.path)
                        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
                };
                if same_root(&run.library.root, root) && !gone() {
                    held.ids.insert(album.album_id.clone());
                    held.paths.insert(album.path.clone());
                }
            }
        }
        held
    }

    /// Change the records that list `album_id`, and write those changed.
    fn each_of(&self, album_id: &str, change: impl Fn(&mut AlbumRecord)) -> io::Result<()> {
        let mut result = Ok(());
        for mut run in self.runs() {
            let mut found = false;
            for album in run.albums.iter_mut().filter(|a| a.album_id == album_id) {
                change(album);
                found = true;
            }
            if found && let Err(e) = self.save(&run) {
                // The process goes on with what is so.
                lock(&self.index).runs.insert(run.run_id.clone(), run);
                result = Err(e);
            }
        }
        result
    }

    /// The album has another id and folder now: its records follow.
    pub fn album_renamed(&self, old_id: &str, new_id: &str, new_path: &str) {
        let moved = self.each_of(old_id, |album| {
            album.album_id = new_id.to_string();
            album.path = new_path.to_string();
        });
        if let Err(e) = moved {
            musaic_log::warning(
                LOG,
                &format!("Could not move a cover record with its album: {e}"),
            );
        }
    }

    /// Stop treating the album as in between. No file is touched and nothing
    /// kept is discarded.
    pub fn give_up(&self, album_id: &str) -> io::Result<()> {
        self.each_of(album_id, |album| {
            if album.state.holds() {
                album.state = AlbumState::Kept;
            }
        })
    }
}
