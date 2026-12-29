//! The record a save keeps of what it will do and what became of it (spec
//! 014, data-model.md), and the index over them.
//!
//! One JSON file per save under `<config dir>/album-saves/`, not a database
//! table: a restore must not take away, or bring back, the account of what
//! was written to music files. Written and flushed before the first write and
//! after every step, to a temporary file renamed over the record, so a stop
//! leaves one whole version or the other. The record says what was meant and
//! what happened; it is never a plan to carry out again.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use musaic_tags::replace::{RealDisk, create_dir_synced};
use serde::{Deserialize, Serialize};

pub use crate::album_write::StepGroup;
use crate::gate::AlbumSlot;

/// The folder under the config dir that holds the records.
pub const DIR_NAME: &str = "album-saves";
pub const VERSION: u32 = 1;

/// `<config dir>/album-saves`.
pub fn save_dir(config_dir: &Path) -> PathBuf {
    config_dir.join(DIR_NAME)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveState {
    Running,
    Confirmed,
    PartlySaved,
    Failed,
    Unfinished,
}

impl SaveState {
    pub fn code(self) -> &'static str {
        match self {
            SaveState::Running => "running",
            SaveState::Confirmed => "confirmed",
            SaveState::PartlySaved => "partly_saved",
            SaveState::Failed => "failed",
            SaveState::Unfinished => "unfinished",
        }
    }

    /// Whether the save may still change files or has not been accounted for.
    pub fn open(self) -> bool {
        matches!(self, SaveState::Running | SaveState::Unfinished)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Confirmed,
    Skipped,
    Failed,
    Unverified,
}

impl Outcome {
    pub fn code(self) -> &'static str {
        match self {
            Outcome::Confirmed => "confirmed",
            Outcome::Skipped => "skipped",
            Outcome::Failed => "failed",
            Outcome::Unverified => "unverified",
        }
    }
}

/// Why a change was not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    FileChanged,
    NotWritable,
    NameTaken,
    CoverFetchFailed,
    CoverNotPublic,
    CoverTooLarge,
    Offline,
    FileGone,
    Interrupted,
    Io,
}

impl Reason {
    pub fn code(self) -> &'static str {
        match self {
            Reason::FileChanged => "file_changed",
            Reason::NotWritable => "not_writable",
            Reason::NameTaken => "name_taken",
            Reason::CoverFetchFailed => "cover_fetch_failed",
            Reason::CoverNotPublic => "cover_not_public",
            Reason::CoverTooLarge => "cover_too_large",
            Reason::Offline => "offline",
            Reason::FileGone => "file_gone",
            Reason::Interrupted => "interrupted",
            Reason::Io => "io",
        }
    }
}

/// What a step found, or is to leave, in one place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    /// Not known yet (a picture not yet fetched).
    #[default]
    Unknown,
    /// Every value of a tag, in order; none when the tag is absent.
    Values(Vec<String>),
    /// A fingerprint of a file or of a file's pictures; `None` for none.
    Digest(Option<String>),
    /// A file's name in the album folder.
    Name(String),
    /// The stored match: release group, release, and whether it was chosen.
    Match(Option<(String, Option<String>, bool)>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
    pub epoch: String,
    pub root: String,
}

/// Labels only; never the source of what to write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumLabel {
    pub id: String,
    pub path: String,
    pub title: String,
    pub artist: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceRef {
    Edition { release_id: String },
    Save { save_id: String },
    StoredMatch,
    SuppliedCover,
    FileNames,
}

/// A change that was offered and declined (N3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unticked {
    pub kind: String,
    pub file: Option<String>,
    pub field: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub id: String,
    pub change_ids: Vec<String>,
    pub group: StepGroup,
    /// The file as it was named before the save.
    pub file: Option<String>,
    pub field: Option<String>,
    /// The Vorbis key a tag step writes.
    #[serde(default)]
    pub key: Option<String>,
    /// A value of the album, written to each of its files.
    #[serde(default)]
    pub album_wide: bool,
    /// The values as shown, for the summary.
    pub old: Option<String>,
    pub new: Option<String>,
    pub before: Held,
    pub intended: Held,
    pub write: Option<String>,
    pub requires: Vec<String>,
    pub outcome: Option<Outcome>,
    pub reason: Option<Reason>,
    pub at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenamePass {
    ToTemp,
    ToFinal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenamePair {
    pub from: String,
    pub temp: String,
    pub to: String,
    /// What the file held when it was moved, to tell it from another one that
    /// has either name now.
    #[serde(default)]
    pub content: Option<String>,
    /// The visible name it was given because neither of its own was free.
    #[serde(default)]
    pub spare: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Renames {
    pub pass: RenamePass,
    pub pairs: Vec<RenamePair>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveRecord {
    pub version: u32,
    pub save_id: String,
    pub request_key: String,
    pub request_digest: String,
    pub library: Library,
    pub album: AlbumLabel,
    pub mode: String,
    pub approved_at: String,
    pub sources: Vec<SourceRef>,
    pub unticked: Vec<Unticked>,
    pub steps: Vec<Step>,
    pub rename: Option<Renames>,
    pub state: SaveState,
    pub dismissed_at: Option<String>,
    pub finished_at: Option<String>,
    /// What rewritten files could not keep (an extended attribute, the owner,
    /// a hard link), one line each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// The batch this save was part of (spec 016).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_id: Option<String>,
}

impl SaveRecord {
    /// The state its outcomes add up to, once every step has one.
    pub fn summed(&self) -> SaveState {
        if self.steps.iter().any(|s| s.outcome.is_none()) {
            return SaveState::Unfinished;
        }
        let confirmed = |s: &Step| s.outcome == Some(Outcome::Confirmed);
        if self.steps.iter().all(confirmed) {
            return SaveState::Confirmed;
        }
        let nothing = self
            .steps
            .iter()
            .all(|s| matches!(s.outcome, Some(Outcome::Failed | Outcome::Skipped)));
        if nothing {
            SaveState::Failed
        } else {
            SaveState::PartlySaved
        }
    }
}

#[derive(Debug, Default)]
struct Index {
    saves: BTreeMap<String, SaveRecord>,
    /// Request key -> save id.
    keys: HashMap<String, String>,
    /// Grows with every change, so a list can tell an older answer.
    revision: u64,
}

impl Index {
    fn put(&mut self, record: &SaveRecord) {
        self.keys
            .insert(record.request_key.clone(), record.save_id.clone());
        self.saves.insert(record.save_id.clone(), record.clone());
        self.revision += 1;
    }
}

/// How long a resolved save stays.
const KEPT_SECONDS: i64 = 90 * 86_400;

/// Why a save cannot be marked as seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dismissal {
    Unknown,
    /// It is running, or what became of it is not known yet.
    Open,
    /// The mark could not be written.
    NotWritten,
}

impl SaveRecord {
    /// Whether nothing is left for the collector to see or do, and since
    /// when: all confirmed, or ended and dismissed.
    pub fn resolved_at(&self) -> Option<&str> {
        match (&self.dismissed_at, self.state) {
            (_, s) if s.open() => None,
            (Some(seen), _) => Some(seen),
            (None, SaveState::Confirmed) => self.finished_at.as_deref(),
            (None, _) => None,
        }
    }

    /// Whether it was resolved long enough ago to be forgotten.
    pub fn expired(&self, now: &str) -> bool {
        let at = |s: &str| crate::fingerprint::parse_iso_utc(s);
        match (self.resolved_at().and_then(at), at(now)) {
            (Some(then), Some(now)) => now - then > KEPT_SECONDS,
            _ => false,
        }
    }
}

/// The records of one config dir. The files are the authority; the index is
/// what they held when last read or written.
#[derive(Debug)]
pub struct SaveStore {
    dir: PathBuf,
    index: Mutex<Index>,
    /// Held from a request's key lookup until its record exists, so two
    /// requests at once make one save.
    approving: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// A temporary file, flushed, then renamed over `path`. The folders made for it
/// last as it does.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    create_dir_synced(&mut RealDisk, dir)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.tmp"));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    // Replacing our own record is the point here; `tmp` is ours too.
    std::fs::rename(&tmp, path)?;
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

impl SaveStore {
    /// Read the records under `dir`. One that cannot be read is kept where it
    /// is and logged; it does not stop the start.
    pub fn open(dir: &Path) -> Arc<SaveStore> {
        let mut index = Index::default();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !name.ends_with(".json") {
                continue;
            }
            match read(&path) {
                Ok(mut record) => {
                    // No process is running it now: it did not end, so it is
                    // to be reconciled.
                    if record.state == SaveState::Running {
                        record.state = SaveState::Unfinished;
                    }
                    index.put(&record);
                }
                Err(e) => musaic_log::warning(
                    "musaic.album_saves",
                    &format!("Could not read the save record {name}: {e}"),
                ),
            }
        }
        Arc::new(SaveStore {
            dir: dir.to_path_buf(),
            index: Mutex::new(index),
            approving: Mutex::new(()),
        })
    }

    /// The one approval being accepted at a time.
    pub fn approving(&self) -> MutexGuard<'_, ()> {
        lock(&self.approving)
    }

    fn path(&self, save_id: &str) -> PathBuf {
        self.dir.join(format!("{save_id}.json"))
    }

    /// The folder of the bytes a save replaced and wrote (N5).
    pub fn files_dir(&self, save_id: &str) -> PathBuf {
        self.dir.join(format!("{save_id}.files"))
    }

    /// Keep `bytes` beside the record, under a name from their content.
    pub fn keep(&self, save_id: &str, name: &str, bytes: &[u8]) -> io::Result<()> {
        write_atomic(&self.files_dir(save_id).join(name), bytes)
    }

    /// Write the record, then index it. Nothing is indexed that is not on
    /// disk.
    pub fn save(&self, record: &SaveRecord) -> io::Result<()> {
        self.write(record)?;
        lock(&self.index).put(record);
        Ok(())
    }

    /// Write the record's file; it is not indexed.
    pub(crate) fn write(&self, record: &SaveRecord) -> io::Result<()> {
        let text = serde_json::to_string_pretty(record).map_err(io::Error::other)?;
        write_atomic(&self.path(&record.save_id), text.as_bytes())
    }

    /// Index what a record says although it could not be written: the save
    /// must not stay "running" in a process that has stopped working on it.
    pub fn note(&self, record: &SaveRecord) {
        lock(&self.index).put(record);
    }

    /// [`note`](Self::note) for a save that is over, giving its album's place
    /// back in the same step. Whoever reads that the save has ended may write
    /// the album at once (the UI accounts for an unfinished save by itself), and
    /// whoever gets the place does not read it as running.
    pub fn end(&self, record: &SaveRecord, slot: &mut Option<AlbumSlot>) {
        let mut index = lock(&self.index);
        index.put(record);
        drop(slot.take());
    }

    /// Forget a save and delete what it kept.
    pub fn remove(&self, save_id: &str) {
        let mut index = lock(&self.index);
        if let Some(record) = index.saves.remove(save_id) {
            index.keys.remove(&record.request_key);
            index.revision += 1;
        }
        for result in [
            std::fs::remove_file(self.path(save_id)),
            std::fs::remove_dir_all(self.files_dir(save_id)),
        ] {
            if let Err(e) = result
                && e.kind() != io::ErrorKind::NotFound
            {
                musaic_log::warning(
                    "musaic.album_saves",
                    &format!("Could not delete a save record: {e}"),
                );
            }
        }
    }

    /// Delete the saves resolved more than 90 days before `now`.
    pub fn retain(&self, now: &str) {
        let expired: Vec<String> = lock(&self.index)
            .saves
            .values()
            .filter(|r| r.expired(now))
            .map(|r| r.save_id.clone())
            .collect();
        for save_id in expired {
            self.remove(&save_id);
        }
    }

    /// Mark an ended save as seen.
    pub fn dismiss(&self, save_id: &str, now: &str) -> Result<SaveRecord, Dismissal> {
        let mut record = self.get(save_id).ok_or(Dismissal::Unknown)?;
        if record.state.open() {
            return Err(Dismissal::Open);
        }
        if record.dismissed_at.is_none() {
            record.dismissed_at = Some(now.to_string());
            self.save(&record).map_err(|_| Dismissal::NotWritten)?;
        }
        Ok(record)
    }

    /// End a save that can no longer be accounted for, because the collector
    /// removed its album: what has no outcome is unverified, and there is
    /// nothing left to see.
    pub fn give_up(&self, save_id: &str, now: &str) -> io::Result<()> {
        let Some(mut record) = self.get(save_id).filter(|r| r.state.open()) else {
            return Ok(());
        };
        for s in record.steps.iter_mut().filter(|s| s.outcome.is_none()) {
            s.outcome = Some(Outcome::Unverified);
            s.reason = Some(Reason::FileGone);
            s.at = Some(now.to_string());
        }
        record.state = record.summed();
        record.finished_at = Some(now.to_string());
        record.dismissed_at = Some(now.to_string());
        self.save(&record)
    }

    pub fn get(&self, save_id: &str) -> Option<SaveRecord> {
        lock(&self.index).saves.get(save_id).cloned()
    }

    /// The save a request key made.
    pub fn by_key(&self, key: &str) -> Option<SaveRecord> {
        let index = lock(&self.index);
        let id = index.keys.get(key)?;
        index.saves.get(id).cloned()
    }

    /// The running or unfinished save of this album in this library.
    pub fn open_save(&self, album_id: &str) -> Option<SaveRecord> {
        lock(&self.index)
            .saves
            .values()
            .find(|r| r.album.id == album_id && r.state.open())
            .cloned()
    }

    /// Every record, newest first, with the list's revision.
    pub fn list(&self, album_id: Option<&str>) -> (Vec<SaveRecord>, u64) {
        let index = lock(&self.index);
        let mut out: Vec<SaveRecord> = index
            .saves
            .values()
            .filter(|r| album_id.is_none_or(|a| r.album.id == a))
            .cloned()
            .collect();
        out.sort_by(|a, b| (&b.approved_at, &b.save_id).cmp(&(&a.approved_at, &a.save_id)));
        (out, index.revision)
    }

    /// The albums a scan must leave alone: those of this library's running and
    /// unfinished saves (N22). Not one whose folder is not there: it has no
    /// files to protect, and only a scan can say that it is Missing.
    pub fn held(&self, root: Option<&str>) -> crate::scan::HeldAlbums {
        let mut held = crate::scan::HeldAlbums::default();
        for r in lock(&self.index).saves.values() {
            // The disk is asked last: a batch leaves a record for every album.
            let gone = || {
                std::fs::metadata(&r.album.path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
            };
            if r.state.open() && same_root(&r.library.root, root) && !gone() {
                held.ids.insert(r.album.id.clone());
                held.paths.insert(r.album.path.clone());
            }
        }
        held
    }

    /// The album has another id and folder now: its records follow (N7).
    pub fn album_renamed(&self, old_id: &str, new_id: &str, new_path: &str) {
        let records: Vec<SaveRecord> = lock(&self.index)
            .saves
            .values()
            .filter(|r| r.album.id == old_id)
            .cloned()
            .collect();
        for mut record in records {
            record.album.id = new_id.to_string();
            record.album.path = new_path.to_string();
            if let Err(e) = self.save(&record) {
                musaic_log::warning(
                    "musaic.album_saves",
                    &format!("Could not move a save record with its album: {e}"),
                );
                self.note(&record);
            }
        }
    }
}

/// Whether a record's library is the one at `root`, by the filesystem.
pub fn same_root(recorded: &str, root: Option<&str>) -> bool {
    root.is_some_and(|root| {
        same_file::is_same_file(recorded, root).unwrap_or_else(|_| recorded == root)
    })
}

fn read(path: &Path) -> io::Result<SaveRecord> {
    let record: SaveRecord =
        serde_json::from_slice(&std::fs::read(path)?).map_err(io::Error::other)?;
    if record.version != VERSION {
        return Err(io::Error::other(format!(
            "record version {}",
            record.version
        )));
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2030-06-01T00:00:00Z";
    /// 91 and 89 days before [`NOW`].
    const OLD: &str = "2030-03-02T00:00:00Z";
    const RECENT: &str = "2030-03-04T00:00:00Z";

    fn record(id: &str, state: SaveState, finished: &str) -> SaveRecord {
        SaveRecord {
            version: VERSION,
            save_id: id.into(),
            request_key: format!("request-{id}"),
            request_digest: "d".into(),
            library: Library {
                epoch: "e".into(),
                root: "/nowhere".into(),
            },
            album: AlbumLabel {
                id: "a".into(),
                path: "/nowhere/a".into(),
                title: "T".into(),
                artist: "A".into(),
            },
            mode: "assisted".into(),
            approved_at: finished.into(),
            sources: Vec::new(),
            unticked: Vec::new(),
            steps: Vec::new(),
            rename: None,
            state,
            dismissed_at: None,
            warnings: Vec::new(),
            batch_id: None,
            finished_at: (state != SaveState::Unfinished).then(|| finished.into()),
        }
    }

    fn kept(store: &SaveStore) -> Vec<String> {
        let mut ids: Vec<String> = store.list(None).0.into_iter().map(|r| r.save_id).collect();
        ids.sort();
        ids
    }

    #[test]
    fn resolved_saves_go_after_ninety_days_and_the_others_stay() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SaveStore::open(tmp.path());
        let mut seen = record("seen-long-ago", SaveState::PartlySaved, OLD);
        seen.dismissed_at = Some(OLD.into());
        let mut seen_lately = record("seen-lately", SaveState::Failed, OLD);
        seen_lately.dismissed_at = Some(RECENT.into());
        for r in [
            record("old", SaveState::Confirmed, OLD),
            record("recent", SaveState::Confirmed, RECENT),
            record("unseen", SaveState::PartlySaved, OLD),
            record("unfinished", SaveState::Unfinished, OLD),
            seen,
            seen_lately,
        ] {
            store.save(&r).unwrap();
            store.keep(&r.save_id, "cover.jpg", b"bytes").unwrap();
        }
        store.retain(NOW);
        let left = ["recent", "seen-lately", "unfinished", "unseen"];
        assert_eq!(kept(&store), left);
        assert_eq!(kept(&SaveStore::open(tmp.path())), left);
        assert!(!store.files_dir("old").exists());
        assert!(store.files_dir("recent").exists());
    }

    #[test]
    fn only_an_ended_save_can_be_dismissed() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SaveStore::open(tmp.path());
        for (id, state) in [("run", SaveState::Running), ("cut", SaveState::Unfinished)] {
            store.save(&record(id, state, OLD)).unwrap();
            assert!(
                matches!(store.dismiss(id, NOW), Err(Dismissal::Open)),
                "{id}"
            );
        }
        assert!(matches!(
            store.dismiss("none", NOW),
            Err(Dismissal::Unknown)
        ));
        store
            .save(&record("part", SaveState::PartlySaved, OLD))
            .unwrap();
        let done = store.dismiss("part", NOW).unwrap();
        assert_eq!(done.dismissed_at.as_deref(), Some(NOW));
        // The first time it was seen stays.
        let again = store.dismiss("part", "2031-01-01T00:00:00Z").unwrap();
        assert_eq!(again.dismissed_at.as_deref(), Some(NOW));
    }

    #[test]
    fn a_damaged_record_is_kept_and_does_not_stop_the_others() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SaveStore::open(tmp.path());
        store
            .save(&record("good", SaveState::Confirmed, OLD))
            .unwrap();
        std::fs::write(tmp.path().join("s_bad.json"), "{ not json").unwrap();
        let store = SaveStore::open(tmp.path());
        store.retain(NOW);
        assert!(kept(&store).is_empty());
        assert!(tmp.path().join("s_bad.json").exists());
    }
}
