//! The record of an approved batch (spec 016, data-model.md). Under `<config
//! dir>/album-save-batches/`: `<id>.json` holds what was approved and is
//! written whole only at the start, the end and a dismissal;
//! `<id>.outcomes.jsonl` gains one flushed line per member reached, so the
//! cost of a member does not grow with the batch. No path is stored: a
//! member's save record says what happened to its files.

use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::album_save_names::sync_dir;
use crate::album_save_record::{SaveRecord, SaveState, SaveStore, write_atomic};
use crate::approval::Parts;
use crate::batch_plan::{BatchKind, LeftOut, Totals};

pub const DIR_NAME: &str = "album-save-batches";
pub const VERSION: u32 = 1;
const LOG: &str = "musaic.album_saves";
/// How long a resolved batch stays.
const KEPT_SECONDS: i64 = 90 * 86_400;

/// `<config dir>/album-save-batches`.
pub fn batch_dir(config_dir: &Path) -> PathBuf {
    config_dir.join(DIR_NAME)
}

/// The request key of a member's save.
pub fn member_key(batch_key: &str, album_id: &str) -> String {
    let mut parts = Parts::default();
    parts.add(batch_key).add(album_id);
    parts.hex()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchState {
    Running,
    Finished,
    FinishedWithProblems,
    Stopped,
    Interrupted,
}

impl BatchState {
    pub fn code(self) -> &'static str {
        match self {
            BatchState::Running => "running",
            BatchState::Finished => "finished",
            BatchState::FinishedWithProblems => "finished_with_problems",
            BatchState::Stopped => "stopped",
            BatchState::Interrupted => "interrupted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberOutcome {
    Saved,
    PartlySaved,
    Failed,
    Skipped,
    NotReached,
    /// Its save cannot be accounted for yet.
    Unfinished,
}

impl MemberOutcome {
    pub fn code(self) -> &'static str {
        match self {
            MemberOutcome::Saved => "saved",
            MemberOutcome::PartlySaved => "partly_saved",
            MemberOutcome::Failed => "failed",
            MemberOutcome::Skipped => "skipped",
            MemberOutcome::NotReached => "not_reached",
            MemberOutcome::Unfinished => "unfinished",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    pub kind: String,
    pub filter: Option<String>,
    pub label: String,
}

/// A member with something included, in the order it is saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordMember {
    pub album_id: String,
    pub artist: String,
    pub title: String,
    pub changes: Vec<BatchKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordLeft {
    pub album_id: String,
    pub artist: String,
    pub title: String,
    pub reason: LeftOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchHeader {
    pub version: u32,
    pub id: String,
    pub request_key: String,
    pub request_digest: String,
    /// The library's epoch when approved; no path is stored.
    pub library_epoch: String,
    pub mode: String,
    pub scope: Scope,
    pub totals: Totals,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub state: BatchState,
    pub dismissed_at: Option<String>,
    pub members: Vec<RecordMember>,
    /// Change ids the collector left out.
    pub excluded: Vec<String>,
    pub left_out: Vec<RecordLeft>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeLine {
    pub album_id: String,
    pub outcome: MemberOutcome,
    /// A skip reason, or the first reason code of the member's save.
    pub reason: Option<String>,
    pub save_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRecord {
    pub header: BatchHeader,
    pub outcomes: BTreeMap<String, OutcomeLine>,
}

/// What became of one member, as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberResult {
    pub member: RecordMember,
    /// `None` while the run has not reached it.
    pub outcome: Option<MemberOutcome>,
    pub reason: Option<String>,
    pub save_id: Option<String>,
}

/// The outcome a save stands for.
pub fn outcome_of(save: &SaveRecord) -> (MemberOutcome, Option<String>) {
    let outcome = match save.state {
        SaveState::Confirmed => MemberOutcome::Saved,
        SaveState::PartlySaved => MemberOutcome::PartlySaved,
        SaveState::Failed => MemberOutcome::Failed,
        SaveState::Running | SaveState::Unfinished => MemberOutcome::Unfinished,
    };
    let reason = save
        .steps
        .iter()
        .find_map(|s| s.reason)
        .map(|r| r.code().to_string());
    (outcome, reason)
}

impl BatchRecord {
    /// Each member's outcome, read from its save where it has one.
    pub fn results(&self, saves: &SaveStore) -> Vec<MemberResult> {
        self.header
            .members
            .iter()
            .map(|member| {
                let line = self.outcomes.get(&member.album_id);
                let key = member_key(&self.header.request_key, &member.album_id);
                let (outcome, reason, save_id) = match saves.by_key(&key) {
                    Some(save) => {
                        let (outcome, reason) = outcome_of(&save);
                        (Some(outcome), reason, Some(save.save_id))
                    }
                    None => match line {
                        Some(l) => (Some(l.outcome), l.reason.clone(), l.save_id.clone()),
                        None if self.header.state == BatchState::Running => (None, None, None),
                        None => (Some(MemberOutcome::NotReached), None, None),
                    },
                };
                MemberResult {
                    member: member.clone(),
                    outcome,
                    reason,
                    save_id,
                }
            })
            .collect()
    }

    /// Since when nothing is left to see: finished, or dismissed.
    pub fn resolved_at(&self) -> Option<&str> {
        let h = &self.header;
        match (&h.dismissed_at, h.state) {
            (_, BatchState::Running) => None,
            (Some(seen), _) => Some(seen),
            (None, BatchState::Finished) => h.ended_at.as_deref(),
            (None, _) => None,
        }
    }

    pub fn expired(&self, now: &str) -> bool {
        let at = |s: &str| crate::fingerprint::parse_iso_utc(s);
        match (self.resolved_at().and_then(at), at(now)) {
            (Some(then), Some(now)) => now - then > KEPT_SECONDS,
            _ => false,
        }
    }
}

/// The batch records of one config dir.
#[derive(Debug)]
pub struct BatchRecords {
    dir: PathBuf,
    index: Mutex<BTreeMap<String, BatchRecord>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl BatchRecords {
    /// Read the records under `dir`. One left `running` was interrupted: no
    /// process is running it now. A damaged one is kept, logged and passed
    /// over.
    pub fn open(dir: &Path, now: &str) -> Arc<BatchRecords> {
        let records = BatchRecords {
            dir: dir.to_path_buf(),
            index: Mutex::default(),
        };
        let mut found = BTreeMap::new();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !name.ends_with(".json") {
                continue;
            }
            match read_header(&path) {
                Ok(mut header) => {
                    let outcomes = read_outcomes(&records.outcomes_path(&header.id));
                    if header.state == BatchState::Running {
                        header.state = BatchState::Interrupted;
                        header.ended_at = Some(now.to_string());
                        if let Err(e) = records.write(&header) {
                            musaic_log::warning(
                                LOG,
                                &format!("Could not write the batch record {name}: {e}"),
                            );
                        }
                    }
                    found.insert(header.id.clone(), BatchRecord { header, outcomes });
                }
                Err(e) => musaic_log::warning(
                    LOG,
                    &format!("Could not read the batch record {name}: {e}"),
                ),
            }
        }
        *lock(&records.index) = found;
        Arc::new(records)
    }

    fn header_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    fn outcomes_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.outcomes.jsonl"))
    }

    fn write(&self, header: &BatchHeader) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(header).map_err(io::Error::other)?;
        write_atomic(&self.header_path(&header.id), &bytes)
    }

    /// Write a new batch's header, before its first member.
    pub fn create(&self, header: BatchHeader) -> io::Result<()> {
        self.write(&header)?;
        lock(&self.index).insert(
            header.id.clone(),
            BatchRecord {
                header,
                outcomes: BTreeMap::new(),
            },
        );
        Ok(())
    }

    /// Append one member's outcome and flush it.
    pub fn append(&self, id: &str, line: OutcomeLine) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(&line).map_err(io::Error::other)?;
        bytes.push(b'\n');
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(self.outcomes_path(id))?;
        // A line a stop cut short must not take this one with it.
        let first = file.metadata()?.len() == 0;
        if !first {
            file.seek(SeekFrom::End(-1))?;
            let mut last = [0];
            file.read_exact(&mut last)?;
            if last != *b"\n" {
                bytes.insert(0, b'\n');
            }
        }
        file.write_all(&bytes)?;
        file.sync_data()?;
        if first {
            // The file's own name must last as its lines do.
            sync_dir(&self.dir);
        }
        if let Some(r) = lock(&self.index).get_mut(id) {
            r.outcomes.insert(line.album_id.clone(), line);
        }
        Ok(())
    }

    /// Change a header, on disk first.
    fn change(&self, id: &str, edit: impl FnOnce(&mut BatchHeader)) -> io::Result<()> {
        let mut index = lock(&self.index);
        let record = index
            .get_mut(id)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let mut header = record.header.clone();
        edit(&mut header);
        self.write(&header)?;
        record.header = header;
        Ok(())
    }

    /// The run is over: so here even when it cannot be written, for a batch
    /// that stays "running" in a process no longer working on it would refuse
    /// every other. The next start reads such a header as interrupted.
    pub fn end(&self, id: &str, state: BatchState, at: &str) -> io::Result<()> {
        let ended = |h: &mut BatchHeader| {
            h.state = state;
            h.ended_at = Some(at.to_string());
        };
        let written = self.change(id, ended);
        if written.is_err()
            && let Some(record) = lock(&self.index).get_mut(id)
        {
            ended(&mut record.header);
        }
        written
    }

    pub fn dismiss(&self, id: &str, at: &str) -> io::Result<()> {
        self.change(id, |h| {
            h.dismissed_at.get_or_insert_with(|| at.to_string());
        })
    }

    pub fn get(&self, id: &str) -> Option<BatchRecord> {
        lock(&self.index).get(id).cloned()
    }

    pub fn by_key(&self, key: &str) -> Option<BatchRecord> {
        lock(&self.index)
            .values()
            .find(|r| r.header.request_key == key)
            .cloned()
    }

    /// Newest first.
    pub fn list(&self) -> Vec<BatchRecord> {
        let mut out: Vec<BatchRecord> = lock(&self.index).values().cloned().collect();
        out.sort_by(|a, b| {
            (&b.header.started_at, &b.header.id).cmp(&(&a.header.started_at, &a.header.id))
        });
        out
    }

    /// Forget what was resolved long enough ago.
    pub fn retain(&self, now: &str) {
        let mut index = lock(&self.index);
        let gone: Vec<String> = index
            .values()
            .filter(|r| r.expired(now))
            .map(|r| r.header.id.clone())
            .collect();
        for id in gone {
            // The header last: without it the outcomes are nothing.
            let _ = std::fs::remove_file(self.outcomes_path(&id));
            match std::fs::remove_file(self.header_path(&id)) {
                Ok(()) => {
                    index.remove(&id);
                }
                Err(e) => {
                    musaic_log::warning(LOG, &format!("Could not remove an old batch record: {e}"))
                }
            }
        }
    }
}

fn read_header(path: &Path) -> io::Result<BatchHeader> {
    let header: BatchHeader =
        serde_json::from_slice(&std::fs::read(path)?).map_err(io::Error::other)?;
    if header.version != VERSION {
        return Err(io::Error::other("an unknown version"));
    }
    Ok(header)
}

/// The whole lines; a cut or damaged one says nothing.
fn read_outcomes(path: &Path) -> BTreeMap<String, OutcomeLine> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<OutcomeLine>(l).ok())
        .map(|l| (l.album_id.clone(), l))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = "2030-01-01T00:00:00Z";

    fn header(id: &str, members: usize) -> BatchHeader {
        BatchHeader {
            version: VERSION,
            id: id.into(),
            request_key: format!("key-{id}-000000"),
            request_digest: "d".into(),
            library_epoch: "e".into(),
            mode: "assisted".into(),
            scope: Scope {
                kind: "all".into(),
                filter: None,
                label: "All matching".into(),
            },
            totals: Totals::default(),
            started_at: START.into(),
            ended_at: None,
            state: BatchState::Running,
            dismissed_at: None,
            members: (0..members)
                .map(|i| RecordMember {
                    album_id: format!("a{i}"),
                    artist: "Artist".into(),
                    title: format!("Title {i}"),
                    changes: vec![BatchKind::Match],
                })
                .collect(),
            excluded: vec!["a9:cover".into()],
            left_out: vec![RecordLeft {
                album_id: "z".into(),
                artist: "Artist".into(),
                title: "Left".into(),
                reason: LeftOut::Missing,
            }],
        }
    }

    fn line(album: &str) -> OutcomeLine {
        OutcomeLine {
            album_id: album.into(),
            outcome: MemberOutcome::Skipped,
            reason: Some("changed".into()),
            save_id: None,
        }
    }

    #[test]
    fn the_header_is_written_once_and_outcomes_are_appended() {
        let tmp = tempfile::tempdir().unwrap();
        let records = BatchRecords::open(tmp.path(), START);
        records.create(header("b1", 50)).unwrap();
        let path = tmp.path().join("b1.json");
        let first = std::fs::read(&path).expect("on disk before the first member");
        let mut length = 0;
        for i in 0..50 {
            records.append("b1", line(&format!("a{i}"))).unwrap();
            let now = std::fs::read(tmp.path().join("b1.outcomes.jsonl")).unwrap();
            assert!(now.len() > length && now.len() - length < 200, "appended");
            length = now.len();
        }
        assert_eq!(std::fs::read(&path).unwrap(), first, "not rewritten");
        assert_eq!(records.get("b1").unwrap().outcomes.len(), 50);
        let text = String::from_utf8(first).unwrap();
        assert!(!text.contains(&tmp.path().to_string_lossy().into_owned()));
        assert!(text.contains("a9:cover") && text.contains("missing"));
    }

    #[test]
    fn a_running_record_opens_as_interrupted_and_a_cut_line_is_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let records = BatchRecords::open(&tmp.path().join("records"), START);
        records.create(header("b1", 3)).unwrap();
        records.append("b1", line("a0")).unwrap();
        let outcomes = tmp.path().join("records/b1.outcomes.jsonl");
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&outcomes)
            .unwrap();
        f.write_all(b"{\"album_id\":\"a1\",\"outco").unwrap();
        drop(f);
        std::fs::write(tmp.path().join("records/bad.json"), b"{").unwrap();

        let again = BatchRecords::open(&tmp.path().join("records"), "2030-01-02T00:00:00Z");
        let r = again.get("b1").expect("read");
        assert_eq!(r.header.state, BatchState::Interrupted);
        assert_eq!(r.header.ended_at.as_deref(), Some("2030-01-02T00:00:00Z"));
        assert_eq!(r.outcomes.len(), 1);
        let saves = SaveStore::open(&tmp.path().join("saves"));
        let results: Vec<Option<MemberOutcome>> =
            r.results(&saves).into_iter().map(|m| m.outcome).collect();
        assert_eq!(
            results,
            [
                Some(MemberOutcome::Skipped),
                Some(MemberOutcome::NotReached),
                Some(MemberOutcome::NotReached)
            ]
        );
        assert!(tmp.path().join("records/bad.json").exists(), "kept");
        assert_eq!(again.list().len(), 1);
        // A line appended after a cut one is still read.
        again.append("b1", line("a2")).unwrap();
        let third = BatchRecords::open(&tmp.path().join("records"), START);
        assert_eq!(third.get("b1").unwrap().outcomes.len(), 2);
    }

    #[test]
    fn an_end_that_cannot_be_written_is_still_the_end() {
        let tmp = tempfile::tempdir().unwrap();
        let records = BatchRecords::open(tmp.path(), START);
        records.create(header("b1", 1)).unwrap();
        // A folder where the header goes: it cannot be replaced.
        let path = tmp.path().join("b1.json");
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("x"), "x").unwrap();
        assert!(records.end("b1", BatchState::Stopped, START).is_err());
        let r = records.get("b1").unwrap();
        assert_eq!(r.header.state, BatchState::Stopped);
        assert_eq!(r.header.ended_at.as_deref(), Some(START));
    }

    #[test]
    fn resolved_records_go_after_ninety_days_and_others_stay() {
        let tmp = tempfile::tempdir().unwrap();
        let records = BatchRecords::open(tmp.path(), START);
        for id in ["finished", "problems", "dismissed"] {
            records.create(header(id, 1)).unwrap();
        }
        records
            .end("finished", BatchState::Finished, START)
            .unwrap();
        records
            .end("problems", BatchState::FinishedWithProblems, START)
            .unwrap();
        records
            .end("dismissed", BatchState::Stopped, START)
            .unwrap();
        records.dismiss("dismissed", START).unwrap();
        records.retain("2030-02-01T00:00:00Z");
        assert_eq!(records.list().len(), 3);
        records.retain("2030-06-01T00:00:00Z");
        let left: Vec<String> = records.list().into_iter().map(|r| r.header.id).collect();
        assert_eq!(left, ["problems"]);
        assert!(!tmp.path().join("finished.json").exists());
        assert!(tmp.path().join("problems.json").exists());
        assert_eq!(BatchRecords::open(tmp.path(), START).list().len(), 1);
    }
}
