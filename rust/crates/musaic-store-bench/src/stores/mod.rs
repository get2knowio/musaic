//! The workloads, and what a store must do to be measured on them.

pub mod redb;
pub mod sqlite;

use std::path::{Path, PathBuf};
use std::time::Instant;

use musaic_core::Album;
use serde_json::Value;

use crate::Result;

/// The measured things the app does with its store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Workload {
    Open,
    SnapshotSave,
    ReviewRead,
    FindingsList,
    WorkChange,
    EventsRead,
    EventsTrim,
    StartupCopy,
}

/// When a sample needs its own copy of the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fresh {
    /// It changes nothing.
    No,
    /// Once per series: every sample makes another change.
    Series,
    /// Before every sample: the change must find the same state.
    Sample,
}

impl Workload {
    pub const ALL: [Workload; 8] = [
        Workload::Open,
        Workload::SnapshotSave,
        Workload::ReviewRead,
        Workload::FindingsList,
        Workload::WorkChange,
        Workload::EventsRead,
        Workload::EventsTrim,
        Workload::StartupCopy,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Workload::Open => "open",
            Workload::SnapshotSave => "snapshot_save",
            Workload::ReviewRead => "review_read",
            Workload::FindingsList => "findings_list",
            Workload::WorkChange => "work_change",
            Workload::EventsRead => "events_read",
            Workload::EventsTrim => "events_trim",
            Workload::StartupCopy => "startup_copy",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.id() == id)
    }

    pub fn fresh(self) -> Fresh {
        match self {
            Workload::WorkChange => Fresh::Series,
            Workload::SnapshotSave | Workload::EventsTrim | Workload::StartupCopy => Fresh::Sample,
            _ => Fresh::No,
        }
    }
}

/// Whether a sample opens its own connection (timed) or finds one open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    PerOp,
    Open,
}

impl Connection {
    pub fn id(self) -> &'static str {
        match self {
            Connection::PerOp => "per_op",
            Connection::Open => "open",
        }
    }
}

/// What the workloads are run with.
pub struct Input {
    pub library: String,
    /// What the scan's save is given: the present albums, less some.
    pub albums: Vec<Album>,
    pub check_id: String,
    /// Queued requests, one claimed by each sample of a series.
    pub queued: Vec<String>,
    pub principal: String,
    pub epoch: String,
    pub now_ms: i64,
    pub now_iso: String,
}

type Answer = Box<dyn FnOnce() -> Result<Value>>;

/// One sample: the time of the calls measured, and the answer, turned into its
/// comparable form only when asked (never inside the time).
pub struct Measured {
    pub millis: f64,
    pub answer: Answer,
}

/// Time `call` alone.
pub fn timed<T>(call: impl FnOnce() -> Result<T>) -> Result<(f64, T)> {
    let start = Instant::now();
    let out = call()?;
    Ok((start.elapsed().as_secs_f64() * 1000.0, out))
}

pub trait Store {
    fn name(&self) -> &'static str;
    /// The catalog's file name.
    fn file(&self) -> &'static str;
    /// The connection states `workload` is measured in.
    fn connections(&self, workload: Workload) -> &'static [Connection];
    /// A change to a fresh copy that the sample expects, before the cache is
    /// dropped.
    fn before_sample(&mut self, _workload: Workload, _dir: &Path) -> Result<()> {
        Ok(())
    }
    /// Open what the app would already hold open.
    fn start(&mut self, workload: Workload, dir: &Path, connection: Connection) -> Result<()>;
    fn stop(&mut self);

    fn open(&mut self, input: &Input, dir: &Path) -> Result<Measured>;
    fn snapshot_save(&mut self, input: &Input, dir: &Path) -> Result<Measured>;
    fn review_read(&mut self, input: &Input, dir: &Path) -> Result<Measured>;
    fn findings_list(&mut self, input: &Input, dir: &Path) -> Result<Measured>;
    /// Claim the `nth` queued request.
    fn work_change(&mut self, input: &Input, dir: &Path, nth: usize) -> Result<Measured>;
    fn events_read(&mut self, input: &Input, dir: &Path) -> Result<Measured>;
    fn events_trim(&mut self, input: &Input, dir: &Path) -> Result<Measured>;
    fn startup_copy(&mut self, input: &Input, dir: &Path) -> Result<Measured>;

    /// Make the file at `path` as small as the store can.
    fn compact(&mut self, path: &Path) -> Result<()>;

    fn sample(
        &mut self,
        workload: Workload,
        input: &Input,
        dir: &Path,
        nth: usize,
    ) -> Result<Measured> {
        match workload {
            Workload::Open => self.open(input, dir),
            Workload::SnapshotSave => self.snapshot_save(input, dir),
            Workload::ReviewRead => self.review_read(input, dir),
            Workload::FindingsList => self.findings_list(input, dir),
            Workload::WorkChange => self.work_change(input, dir, nth),
            Workload::EventsRead => self.events_read(input, dir),
            Workload::EventsTrim => self.events_trim(input, dir),
            Workload::StartupCopy => self.startup_copy(input, dir),
        }
    }
}

/// The catalog's path in `dir`.
pub fn catalog(store: &dyn Store, dir: &Path) -> PathBuf {
    dir.join(store.file())
}
