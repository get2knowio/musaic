//! The cover rule (spec 021): its consent, the lists prepared under it, the
//! approval of one, the run that writes what was approved, restoring and
//! discarding. The consent alone writes no library file: only an approval of a
//! shown list and a restore the collector asks for do.

use std::collections::{BTreeMap, BTreeSet};

use musaic_db::cover_runs::{self, AlbumRow, Answer, Outcome, Run, RunKind};
use musaic_db::release_confirmations::evaluated_facts;
use musaic_services::album_save_record::same_root;
use musaic_services::cover_consent::{self as consent, Consent, Status as Consented, Stored};
use musaic_services::cover_eligibility::{self, TrackFacts, stored_tracks};
use musaic_services::cover_images::ImageStore;
use musaic_services::cover_record::{
    AlbumRecord, AlbumState, FileState, LeftOutRecord, Progress, RunInfo, RunRecord,
};
use musaic_services::cover_rule::{self as rule, *};
use musaic_services::cover_write::AlbumToWrite;
use musaic_services::error::Subject;
use musaic_services::settings_patch::CleanupMode;
use sha2::{Digest, Sha256};

pub use musaic_db::cover_runs::{Reason, RunState};
pub use musaic_services::cover_eligibility::Assessment;
pub use musaic_services::cover_write::{FileRestore, Restored};

use crate::App;
use crate::covers::{self, effective, publish_change, report, resolved};
use crate::ops::apply::CoverPreview;
use crate::ops::{Details, OpError};

/// The rule this build carries out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub id: String,
    pub version: u32,
    pub name: &'static str,
    pub digest: String,
}

fn this_rule() -> Rule {
    let r = rule::rule_ref();
    Rule {
        id: r.id,
        version: r.version,
        name: rule::RULE_NAME,
        digest: r.digest,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleState {
    /// Never activated, or turned off.
    Off,
    Active,
    Paused,
    Lapsed,
    /// Manual is chosen.
    Unavailable,
    /// The consent file says nothing this build can read.
    Unreadable,
}

/// What is kept to restore from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeptRecovery {
    pub bytes: u64,
    pub runs: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub state: RuleState,
    /// `manual` when unavailable; why it lapsed.
    pub reason: Option<&'static str>,
    pub mode: CleanupMode,
    pub rule: Rule,
    /// When the consent in the file was given.
    pub activated_at: Option<String>,
    pub recovery: KeptRecovery,
    /// The lists that wait for an approval.
    pub lists: Vec<String>,
}

/// What activating would cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub rule: Rule,
    /// Of the rule, the library folder and the database.
    pub digest: String,
    pub eligibility: Vec<&'static str>,
    pub evidence: Vec<&'static str>,
    pub effects: Vec<&'static str>,
    pub recovery: Vec<&'static str>,
    pub timing: Vec<&'static str>,
    pub never: Vec<&'static str>,
    pub limits: Vec<&'static str>,
    pub stops: Vec<&'static str>,
    /// Every reason an album is left alone: its code and words.
    pub reasons: Vec<(&'static str, &'static str)>,
    /// The folder under the config dir that recovery information is kept in.
    pub recovery_location: String,
}

/// The folder of the config dir that runs are recorded in.
pub const RECOVERY_DIR: &str = "cover-runs";

pub(crate) fn refused(reason: &'static str, message: &str) -> OpError {
    OpError::Conflict {
        message: message.to_owned(),
        details: Some(Details::CoverRule { reason }),
    }
}

fn internal(e: std::io::Error) -> OpError {
    OpError::internal(e.to_string())
}

fn restoring() -> OpError {
    refused("restore_running", "A restore is running.")
}

fn manual() -> OpError {
    refused("mode_manual", "The rule is not available in Manual mode.")
}

fn inactive() -> OpError {
    refused("not_active", "The rule is not active.")
}

fn not_waiting() -> OpError {
    refused(
        "not_awaiting_approval",
        "That list is not waiting for approval.",
    )
}

pub(crate) fn unknown(run_id: &str) -> OpError {
    OpError::NotFound {
        what: Subject::CoverRun,
        id: run_id.to_owned(),
        message: "That run is no longer kept.".into(),
        details: Some(Details::CoverRule { reason: "run_gone" }),
    }
}

pub(crate) fn gone(code: &'static str, message: &str) -> OpError {
    OpError::Gone {
        message: message.to_owned(),
        code: Some(code),
    }
}

/// The cover list of one scan, as the scan's results show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanCovers {
    pub run_id: String,
    pub state: RunState,
    /// Ready and not yet written.
    pub eligible: usize,
    pub written: usize,
    pub left_out: usize,
}

pub(crate) fn of_scan(
    app: &App,
    conn: &rusqlite::Connection,
    scan_id: &str,
) -> Result<Option<ScanCovers>, OpError> {
    let Some(run) = cover_runs::for_scan(conn, scan_id)? else {
        return Ok(None);
    };
    let s = CoverRule { app }.summary_of(conn, &run, app.0.cover_store.get(&run.id).as_ref())?;
    Ok(Some(ScanCovers {
        run_id: run.id,
        state: s.state,
        eligible: s.counts.eligible,
        written: s.counts.written,
        left_out: s.counts.left_out,
    }))
}

/// What a list holds, by what has become of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub eligible: usize,
    pub left_out: usize,
    pub written: usize,
    pub partly_done: usize,
    pub restored: usize,
    pub partly_restored: usize,
    pub gone: usize,
    pub pending: usize,
}

/// One list or run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    pub id: String,
    /// `scan` or `asked`.
    pub kind: String,
    pub scan_id: Option<String>,
    /// For a list asked for: `library`, `scan:<id>` or `albums`.
    pub scope: Option<String>,
    pub state: RunState,
    /// Why it ended early.
    pub reason: Option<String>,
    pub counts: Counts,
    /// Of the library that is open.
    pub here: bool,
    /// Something of it can be restored.
    pub restorable: bool,
    pub recovery_bytes: u64,
    pub recovery_discarded: bool,
    pub created_at: String,
    pub ended_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAlbum {
    /// `None` once the album is removed before it was approved.
    pub album_id: Option<String>,
    pub title: String,
    pub artist: String,
    /// `None` while the album is still to be looked at.
    pub outcome: Option<&'static str>,
    /// A stored reason's code.
    pub reason: Option<String>,
    pub release_mbid: Option<String>,
    /// The image of the release can be shown.
    pub image: bool,
    pub tracks: usize,
    /// The space keeping what it was takes.
    pub recovery_bytes: u64,
    /// The space the write takes on the library's volume.
    pub library_bytes: u64,
    /// By file name, once approved.
    pub files: Vec<(String, &'static str)>,
    pub sidecar: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunDetail {
    pub run: RunSummary,
    /// Of the list as shown, while it waits to be approved.
    pub digest: Option<String>,
    /// What is free now, while the list waits to be approved.
    pub free: Option<FreeNow>,
    pub albums: Vec<RunAlbum>,
}

/// The free space a waiting list is read against. `None` where it cannot be
/// read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreeNow {
    /// Where recovery information is kept.
    pub recovery: Option<u64>,
    /// Where the library is.
    pub library: Option<u64>,
}

/// The albums a list asked for is prepared of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Library,
    /// The new albums of one scan.
    Scan(String),
    Albums(Vec<String>),
}

fn file_state(state: FileState) -> &'static str {
    match state {
        FileState::Pending => "pending",
        FileState::RecoveryKept => "recovery_kept",
        FileState::Staged => "staged",
        FileState::Written => "written",
        FileState::Different => "different",
        FileState::Restoring => "restoring",
        FileState::Restored => "restored",
        FileState::LeftEdited => "left_edited",
        FileState::LeftMissing => "left_missing",
        FileState::LeftCopies => "left_copies",
        FileState::LeftRenamed => "left_renamed",
    }
}

fn album_outcome(state: AlbumState) -> &'static str {
    match state {
        AlbumState::Pending => "eligible",
        AlbumState::Writing => "writing",
        AlbumState::Written => "written",
        AlbumState::NotWritten => "left_out",
        AlbumState::PartlyDone => "partly_done",
        AlbumState::Restoring => "restoring",
        AlbumState::Restored => "restored",
        AlbumState::PartlyRestored => "partly_restored",
        AlbumState::Kept => "kept",
        AlbumState::Gone => "gone",
    }
}

fn record_counts(record: &RunRecord) -> Counts {
    let mut n = Counts::default();
    for a in &record.albums {
        *match a.state {
            AlbumState::Pending => &mut n.eligible,
            AlbumState::Writing => &mut n.pending,
            AlbumState::Written => &mut n.written,
            AlbumState::NotWritten => &mut n.left_out,
            AlbumState::PartlyDone | AlbumState::Restoring | AlbumState::Kept => &mut n.partly_done,
            AlbumState::Restored => &mut n.restored,
            AlbumState::PartlyRestored => &mut n.partly_restored,
            AlbumState::Gone => &mut n.gone,
        } += 1;
    }
    for a in &record.left_out {
        *match a.reason {
            Some(_) => &mut n.left_out,
            None => &mut n.gone,
        } += 1;
    }
    n
}

/// Whether something of an album in this state can be put back.
pub(crate) fn restorable(state: AlbumState) -> bool {
    matches!(
        state,
        AlbumState::Written
            | AlbumState::PartlyDone
            | AlbumState::PartlyRestored
            | AlbumState::Kept
    )
}

fn record_summary(record: &RunRecord, library: Option<&str>) -> RunSummary {
    let info = &record.info;
    let here = same_root(&record.library.root, library);
    RunSummary {
        id: record.run_id.clone(),
        kind: info.kind.clone(),
        scan_id: info.scan_id.clone(),
        scope: info.scope.clone(),
        state: match info.state {
            Progress::Running => RunState::Running,
            Progress::Done => RunState::Done,
            Progress::Interrupted => RunState::Interrupted,
        },
        reason: info.reason.clone(),
        counts: record_counts(record),
        here,
        restorable: here && !info.discarded && record.albums.iter().any(|a| restorable(a.state)),
        recovery_bytes: record.recovery_bytes(),
        recovery_discarded: info.discarded,
        created_at: info.created_at.clone(),
        ended_at: info.ended_at.clone(),
    }
}

/// The `cover_rule` operations.
pub struct CoverRule<'a> {
    pub(super) app: &'a App,
}

impl CoverRule<'_> {
    fn conn(&self) -> Result<rusqlite::Connection, OpError> {
        Ok(musaic_db::open_connection(self.app.db_path())?)
    }

    fn library(&self) -> Result<String, OpError> {
        musaic_services::library_ops::configured_library(self.app.library_dir())
            .map_err(|_| refused("no_library", "No library folder is available."))
    }

    /// Where the rule stands. Writes nothing. While a restore replaces the
    /// database file it waits for it.
    pub fn status(&self) -> Result<Status, OpError> {
        let app = self.app;
        let _db = app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
        let conn = self.conn()?;
        let mode = CleanupMode::read(&conn)?;
        let library = app.library_dir();
        let (stored, consented) = effective(app, library.as_deref())?;
        let (state, reason) = if !consent::mode_allows(mode) {
            (RuleState::Unavailable, Some("manual"))
        } else {
            match consented {
                Consented::NotActivated => (RuleState::Off, None),
                Consented::Active => (RuleState::Active, None),
                Consented::Paused => (RuleState::Paused, None),
                Consented::Lapsed(why) => (RuleState::Lapsed, Some(lapsed_code(why))),
                Consented::Unreadable => (RuleState::Unreadable, None),
            }
        };
        let activated_at = match stored {
            Stored::Consent(c) if state != RuleState::Unavailable => Some(c.activated_at),
            _ => None,
        };
        let lists = match library.as_deref() {
            Some(library) => cover_runs::waiting(&conn, &resolved(library))?
                .into_iter()
                .map(|r| r.id)
                .collect(),
            None => Vec::new(),
        };
        let mut recovery = KeptRecovery::default();
        for record in app.0.cover_store.runs() {
            let bytes = record.recovery_bytes();
            recovery.bytes += bytes;
            recovery.runs += usize::from(bytes > 0);
        }
        Ok(Status {
            state,
            reason,
            mode,
            rule: this_rule(),
            activated_at,
            recovery,
            lists,
        })
    }

    fn digest(&self, library: &str) -> Result<String, OpError> {
        let text = format!(
            "{}\n{library}\n{}",
            rule::rule_ref().digest,
            musaic_db::delegated_work::epoch(&self.conn()?)?,
        );
        Ok(Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }

    /// What activating would cover. Nothing is written and nothing looked up.
    pub fn preview(&self) -> Result<Preview, OpError> {
        let library = self.library()?;
        Ok(Preview {
            rule: this_rule(),
            digest: self.digest(&library)?,
            eligibility: Eligibility::CODES.to_vec(),
            evidence: Evidence::CODES.to_vec(),
            effects: Effect::CODES.to_vec(),
            recovery: Recovery::CODES.to_vec(),
            timing: Timing::CODES.to_vec(),
            never: Never::CODES.to_vec(),
            limits: Limit::CODES.to_vec(),
            stops: Stop::CODES.to_vec(),
            reasons: rule::reasons(),
            recovery_location: self
                .app
                .config_dir()
                .join(RECOVERY_DIR)
                .to_string_lossy()
                .into_owned(),
        })
    }

    /// Whether `album_id` qualifies now, or why not. Reads the files and may
    /// ask the Cover Art Archive for the release's front image, which it
    /// keeps; writes nothing to the library or the catalog.
    pub fn assess(&self, album_id: &str) -> Result<Assessment, OpError> {
        let app = self.app;
        let library = resolved(&self.library()?);
        let held = covers::held_with_batches(app);
        // No connection is held over the request, or the wait for one of the
        // dispatcher's: a restore waits for it.
        let (checks, album) = {
            let conn = self.conn()?;
            let checks = covers::prepare::unfinished(app, &conn, &library)?;
            let album = musaic_db::release_confirmations::evaluated_facts(&conn, album_id)?;
            (checks, album)
        };
        let _images = app.0.cover_preparer.fetching();
        let transport = &app.0.transport;
        let (found, _) = covers::prepare::assess(app, album, album_id, transport, &held, &checks);
        Ok(found)
    }

    /// Agree to the rule as the preview with `digest` showed it. Refused
    /// while a restore runs, in Manual, without a library folder, and when the
    /// rule or the library is not the one previewed. Changes no album, writes
    /// no library file and looks nothing up.
    pub fn activate(&self, digest: &str) -> Result<Status, OpError> {
        let app = self.app;
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
        {
            let _lock = app.0.covers.lock();
            let conn = self.conn()?;
            if !consent::mode_allows(CleanupMode::read(&conn)?) {
                return Err(manual());
            }
            let library = self.library()?;
            if self.digest(&library)? != digest {
                return Err(refused(
                    "rule_changed",
                    "What would be activated has changed. Look at it again.",
                ));
            }
            let agreed = Consent::new(
                crate::agent::delegation::uuid(),
                app.now_iso(),
                library,
                musaic_db::delegated_work::epoch(&conn)?,
                rule::rule_ref(),
            );
            consent::save(app.config_dir(), &agreed).map_err(internal)?;
        }
        covers::end_lists(app);
        publish_change(app);
        self.status()
    }

    /// Change the consent under its lock, if it counts as `from` now. While a
    /// restore replaces the database file, what the consent counts as cannot
    /// be read (nor when it cannot be read for another reason), and the
    /// change does not wait for it: the file alone decides,
    /// and whoever acts on the consent compares it with the database again.
    fn change(
        &self,
        from: Consented,
        refusal: (&'static str, &str),
        change: fn(&std::path::Path) -> std::io::Result<bool>,
    ) -> Result<Status, OpError> {
        let app = self.app;
        {
            // Taken before the consent lock, and never waited for.
            let db = app.database_now();
            let _lock = app.0.covers.lock();
            let holds = match db {
                Some(_) => effective(app, app.library_dir().as_deref())
                    .map_or(true, |(_, status)| status == from),
                None => true,
            };
            if !holds || !change(app.config_dir()).map_err(internal)? {
                return Err(refused(refusal.0, refusal.1));
            }
        }
        publish_change(app);
        self.status()
    }

    pub fn pause(&self) -> Result<Status, OpError> {
        self.change(
            Consented::Active,
            ("not_active", "The rule is not active."),
            consent::pause,
        )
    }

    /// A paused consent only: a lapsed one needs activating again.
    pub fn resume(&self) -> Result<Status, OpError> {
        self.change(
            Consented::Paused,
            ("not_paused", "The rule is not paused."),
            consent::resume,
        )
    }

    /// Withdraw the consent, whatever state it is in. It is gone at once, so
    /// that nothing more is written; the waiting lists are ended once no
    /// restore is replacing the database file, and if the process ends before
    /// that, at the next start.
    pub fn deactivate(&self) -> Result<Status, OpError> {
        let app = self.app;
        let removed = {
            let _lock = app.0.covers.lock();
            consent::delete(app.config_dir()).map_err(internal)?
        };
        app.0.cover_runner.wake();
        let ended = {
            let _db = app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
            covers::end_waiting(app)
        };
        ended.iter().for_each(|id| report(app, id));
        if removed {
            publish_change(app);
        }
        self.status()
    }

    /// The run moved: tell the UI, and both threads that there may be work.
    fn moved(&self, run_id: &str) {
        report(self.app, run_id);
        self.app.0.dispatcher.wake();
        self.app.0.cover_runner.wake();
    }

    fn summary_of(
        &self,
        conn: &rusqlite::Connection,
        run: &Run,
        record: Option<&RunRecord>,
    ) -> Result<RunSummary, OpError> {
        let library = self.app.library_dir();
        if let Some(record) = record {
            return Ok(record_summary(record, library.as_deref()));
        }
        let c = cover_runs::counts(conn, &run.id)?;
        let here = library
            .as_deref()
            .is_some_and(|l| resolved(l) == run.library_path)
            && musaic_db::delegated_work::epoch(conn)? == run.library_epoch;
        Ok(RunSummary {
            id: run.id.clone(),
            kind: run.kind.as_str().to_owned(),
            scan_id: run.scan_id.clone(),
            scope: run.scope.clone(),
            state: run.state,
            reason: run.reason.map(|r| r.as_str().to_owned()),
            counts: Counts {
                eligible: c.eligible,
                left_out: c.left_out,
                written: c.written,
                partly_done: c.partly_done,
                restored: c.restored,
                partly_restored: c.partly_restored,
                gone: c.gone,
                pending: c.pending,
            },
            here,
            restorable: false,
            recovery_bytes: 0,
            recovery_discarded: false,
            created_at: run.created_at.clone(),
            ended_at: run.ended_at.clone(),
        })
    }

    /// One run's summary, from its record when it was approved.
    fn summary(&self, id: &str) -> Result<RunSummary, OpError> {
        if let Some(record) = self.app.0.cover_store.get(id) {
            return Ok(record_summary(&record, self.app.library_dir().as_deref()));
        }
        let conn = self.conn()?;
        let run = cover_runs::get(&conn, id)?.ok_or_else(|| unknown(id))?;
        self.summary_of(&conn, &run, None)
    }

    /// Every kept list and run, newest first: the approved ones from their
    /// records, which a database restore does not touch. Writes nothing.
    pub fn runs(&self) -> Result<Vec<RunSummary>, OpError> {
        let conn = self.conn()?;
        let mut records: BTreeMap<String, RunRecord> = self
            .app
            .0
            .cover_store
            .runs()
            .into_iter()
            .map(|r| (r.run_id.clone(), r))
            .collect();
        let mut runs = Vec::new();
        for run in cover_runs::list(&conn)? {
            let record = records.remove(&run.id);
            runs.push(self.summary_of(&conn, &run, record.as_ref())?);
        }
        let library = self.app.library_dir();
        runs.extend(
            records
                .values()
                .map(|r| record_summary(r, library.as_deref())),
        );
        runs.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(runs)
    }

    fn listed_album(&self, row: &AlbumRow) -> RunAlbum {
        let tracks: Vec<TrackFacts> = row
            .facts
            .as_deref()
            .and_then(stored_tracks)
            .unwrap_or_default();
        // The size only: a list can have thousands.
        let size = row
            .image_sha256
            .as_deref()
            .and_then(|sha| ImageStore::new(self.app.config_dir()).size(sha));
        let image = size.is_some();
        let count = tracks.len();
        let facts = cover_eligibility::facts(tracks, size.unwrap_or(0));
        RunAlbum {
            album_id: row.album_id.clone(),
            title: row.title.clone(),
            artist: row.artist.clone(),
            outcome: row.outcome.map(Outcome::as_str),
            reason: row.reason.map(|r| r.as_str().to_owned()),
            release_mbid: row.release_mbid.clone(),
            image,
            tracks: count,
            recovery_bytes: if count > 0 { facts.recovery_bytes } else { 0 },
            library_bytes: if count > 0 { facts.library_bytes } else { 0 },
            files: Vec::new(),
            sidecar: None,
        }
    }

    /// One list or run and its albums. Writes nothing.
    pub fn run(&self, id: &str) -> Result<RunDetail, OpError> {
        let conn = self.conn()?;
        if let Some(record) = self.app.0.cover_store.get(id) {
            let images = ImageStore::new(self.app.config_dir());
            let approved = record.albums.iter().map(|a| {
                let recovery: u64 = a.files.iter().map(|f| f.lead_len).sum();
                RunAlbum {
                    album_id: Some(a.album_id.clone()),
                    title: a.title.clone(),
                    artist: a.artist.clone(),
                    outcome: Some(album_outcome(a.state)),
                    reason: a.reason.clone(),
                    release_mbid: Some(a.release_id.clone()),
                    image: images.size(&a.image_sha256).is_some(),
                    tracks: a.files.len(),
                    recovery_bytes: recovery,
                    library_bytes: 0,
                    files: a
                        .files
                        .iter()
                        .map(|f| (f.name.clone(), file_state(f.state)))
                        .collect(),
                    sidecar: a.sidecar.as_ref().map(|s| file_state(s.state)),
                }
            });
            let left = record.left_out.iter().map(|a| RunAlbum {
                album_id: a.album_id.clone(),
                title: a.title.clone(),
                artist: a.artist.clone(),
                outcome: Some(if a.reason.is_some() {
                    "left_out"
                } else {
                    "gone"
                }),
                reason: a.reason.clone(),
                release_mbid: a.release_id.clone(),
                image: false,
                tracks: 0,
                recovery_bytes: 0,
                library_bytes: 0,
                files: Vec::new(),
                sidecar: None,
            });
            return Ok(RunDetail {
                albums: approved.chain(left).collect(),
                digest: None,
                free: None,
                run: record_summary(&record, self.app.library_dir().as_deref()),
            });
        }
        let run = cover_runs::get(&conn, id)?.ok_or_else(|| unknown(id))?;
        let rows = cover_runs::albums(&conn, id)?;
        let digest = (run.state == RunState::AwaitingApproval).then(|| list_digest(&run, &rows));
        let free = digest.is_some().then(|| FreeNow {
            recovery: (self.app.0.free_space)(self.app.config_dir()).ok(),
            library: self
                .app
                .library_dir()
                .and_then(|l| (self.app.0.free_space)(std::path::Path::new(&l)).ok()),
        });
        Ok(RunDetail {
            albums: rows.iter().map(|r| self.listed_album(r)).collect(),
            digest,
            free,
            run: self.summary_of(&conn, &run, None)?,
        })
    }

    /// The kept image of a listed album: what would be, or was, embedded.
    pub fn image(&self, run_id: &str, album_id: &str) -> Result<CoverPreview, OpError> {
        let sha = match self.app.0.cover_store.get(run_id) {
            Some(record) => record
                .albums
                .into_iter()
                .find(|a| a.album_id == album_id)
                .map(|a| a.image_sha256),
            None => {
                let conn = self.conn()?;
                cover_runs::get(&conn, run_id)?.ok_or_else(|| unknown(run_id))?;
                cover_runs::albums(&conn, run_id)?
                    .into_iter()
                    .find(|a| a.album_id.as_deref() == Some(album_id))
                    .and_then(|a| a.image_sha256)
            }
        };
        let bytes = sha.and_then(|sha| ImageStore::new(self.app.config_dir()).read(&sha).ok());
        Ok(CoverPreview {
            bytes: bytes.ok_or_else(|| unknown(run_id))?,
            mime: "image/jpeg".into(),
        })
    }

    /// The consent, when the rule is active: its id and the library folder as
    /// runs hold it. The caller holds the consent lock.
    fn active(&self) -> Result<(String, String), OpError> {
        let library = self.app.library_dir();
        let (stored, status) = effective(self.app, library.as_deref())?;
        let (Stored::Consent(c), Consented::Active) = (stored, status) else {
            return Err(inactive());
        };
        let library = library.ok_or_else(inactive)?;
        Ok((c.consent_id, resolved(&library)))
    }

    /// Have a list prepared of the albums of `scope`; returns its id. Nothing
    /// in the library or the catalog changes: the list ends waiting for
    /// [`Self::approve`]. Refused unless the rule is active, and while another
    /// list asked for is not finished.
    pub fn prepare(&self, scope: &Scope) -> Result<String, OpError> {
        let app = self.app;
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
        let conn = self.conn()?;
        // Read before the lock, which is never held over another operation.
        let of_scan = match scope {
            Scope::Scan(id) => Some(app.ops().scan().new_album_set(&conn, id)?),
            Scope::Albums(ids) if ids.is_empty() => {
                return Err(OpError::InvalidInput {
                    field: "scope".into(),
                    message: "Choose at least one album.".into(),
                });
            }
            _ => None,
        };
        let id = {
            let _lock = app.0.covers.lock();
            let (consent_id, library) = self.active()?;
            let tx = musaic_db::immediate(&conn)?;
            let present: Vec<String> =
                musaic_db::automation_runs::album_facts(&tx, &library, None, &app.now_iso())?
                    .into_iter()
                    .filter(|a| !a.missing)
                    .map(|a| a.id)
                    .collect();
            let here: BTreeSet<&str> = present.iter().map(String::as_str).collect();
            let (label, asked): (String, Vec<&String>) = match scope {
                Scope::Library => ("library".into(), present.iter().collect()),
                Scope::Scan(id) => (format!("scan:{id}"), of_scan.iter().flatten().collect()),
                Scope::Albums(ids) => ("albums".into(), ids.iter().collect()),
            };
            let mut named = BTreeSet::new();
            let albums: Vec<&str> = asked
                .into_iter()
                // An album named twice is listed once.
                .filter(|a| here.contains(a.as_str()) && named.insert(*a))
                .map(String::as_str)
                .collect();
            let Some(id) =
                cover_runs::insert_asked(&tx, &label, &consent_id, &library, &app.now_iso())?
            else {
                return Err(refused("list_open", "A list is already being worked on."));
            };
            cover_runs::add_albums(&tx, &id, &albums)?;
            tx.commit().map_err(musaic_db::Error::from)?;
            id
        };
        self.moved(&id);
        Ok(id)
    }

    /// Write what the list with `digest` showed, or the `albums` of it. Each
    /// album is read again at its turn and written only if nothing the list
    /// showed has changed.
    pub fn approve(
        &self,
        run_id: &str,
        digest: &str,
        albums: Option<&[String]>,
    ) -> Result<RunSummary, OpError> {
        let app = self.app;
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
        let conn = self.conn()?;
        {
            let _lock = app.0.covers.lock();
            if !consent::mode_allows(CleanupMode::read(&conn)?) {
                return Err(manual());
            }
            // A record is an approval already given.
            if app.0.cover_store.get(run_id).is_some() {
                return Err(not_waiting());
            }
            let run = cover_runs::get(&conn, run_id)?.ok_or_else(|| unknown(run_id))?;
            if run.state != RunState::AwaitingApproval {
                return Err(not_waiting());
            }
            let (consent_id, library) = self.active()?;
            if run.consent_id != consent_id
                || run.library_path != library
                || run.library_epoch != musaic_db::delegated_work::epoch(&conn)?
            {
                return Err(inactive());
            }
            cover_runs::close_removed(&conn, run_id, &app.now_iso())?;
            let rows = cover_runs::albums(&conn, run_id)?;
            if list_digest(&run, &rows) != digest {
                return Err(refused(
                    "list_changed",
                    "The list has changed. Look at it again.",
                ));
            }
            let eligible: BTreeSet<&str> = rows
                .iter()
                .filter(|a| a.outcome == Some(Outcome::Eligible))
                .filter_map(|a| a.album_id.as_deref())
                .collect();
            let chosen: BTreeSet<&str> = match albums {
                None => eligible.clone(),
                Some(ids) => ids.iter().map(String::as_str).collect(),
            };
            if chosen.is_empty() || !chosen.is_subset(&eligible) {
                return Err(OpError::InvalidInput {
                    field: "albums".into(),
                    message: "Choose albums that are on the list and ready.".into(),
                });
            }
            let mut record = self.approved(&conn, &run, &rows, &chosen)?;
            // The record first: without it nothing is ever written.
            app.0.cover_store.save(&record).map_err(internal)?;
            let now = app.now_iso();
            let running = cover_runs::set_state(&conn, run_id, RunState::Running, None, &now);
            if !matches!(running, Ok(true)) {
                // Refused, so it must not be carried out.
                self.withdraw(&mut record, &now);
                running?;
                return Err(not_waiting());
            }
            for row in &rows {
                if let Some(id) = row.album_id.as_deref()
                    && row.outcome == Some(Outcome::Eligible)
                    && !chosen.contains(id)
                {
                    let left = cover_runs::answer(
                        &conn,
                        run_id,
                        id,
                        &Answer {
                            outcome: Outcome::LeftOut,
                            reason: Some(Reason::NotApproved),
                            release_mbid: None,
                            image_sha256: None,
                            facts: None,
                        },
                        &now,
                    );
                    // The approval stands: the record says the same.
                    if let Err(e) = left {
                        app.log().error(
                            "musaic.covers",
                            &format!("an album not approved could not be noted: {e}"),
                        );
                    }
                }
            }
        }
        self.moved(run_id);
        self.summary(run_id)
    }

    /// Take back an approval that could not be completed. The caller holds the
    /// consent lock, so nothing of it has been written.
    fn withdraw(&self, record: &mut RunRecord, now: &str) {
        let reason = Some(Reason::Interrupted.as_str().to_owned());
        record.info.state = Progress::Interrupted;
        record.info.reason = reason.clone();
        record.info.ended_at = Some(now.to_owned());
        for album in &mut record.albums {
            album.state = AlbumState::NotWritten;
            album.reason = reason.clone();
        }
        if let Err(e) = self.app.0.cover_store.save(record) {
            self.app.log().error(
                "musaic.covers",
                &format!("an approval could not be taken back: {e}"),
            );
        }
    }

    /// The record of an approval: what each chosen album was listed with.
    fn approved(
        &self,
        conn: &rusqlite::Connection,
        run: &Run,
        rows: &[AlbumRow],
        chosen: &BTreeSet<&str>,
    ) -> Result<RunRecord, OpError> {
        let mut record = RunRecord::new(&run.id, &run.library_path, &run.library_epoch);
        record.info = RunInfo {
            kind: run.kind.as_str().to_owned(),
            scan_id: run.scan_id.clone(),
            scope: run.scope.clone(),
            consent_id: run.consent_id.clone(),
            created_at: run.created_at.clone(),
            approved_at: self.app.now_iso(),
            ..RunInfo::default()
        };
        for row in rows {
            let id = row.album_id.as_deref();
            let Some(id) = id.filter(|id| chosen.contains(id)) else {
                record.left_out.push(LeftOutRecord {
                    album_id: row.album_id.clone(),
                    title: row.title.clone(),
                    artist: row.artist.clone(),
                    release_id: row.release_mbid.clone(),
                    reason: match row.outcome {
                        Some(Outcome::Eligible) => Some(Reason::NotApproved),
                        _ => row.reason,
                    }
                    .map(|r| r.as_str().to_owned()),
                });
                continue;
            };
            let unreadable = || OpError::internal("a listed album could not be read");
            let tracks: Vec<TrackFacts> = row
                .facts
                .as_deref()
                .and_then(stored_tracks)
                .ok_or_else(unreadable)?;
            let path = evaluated_facts(conn, id)?
                .and_then(|a| a.path)
                .unwrap_or_default();
            let sha = row.image_sha256.clone().ok_or_else(unreadable)?;
            let image_bytes = ImageStore::new(self.app.config_dir())
                .size(&sha)
                .unwrap_or(0);
            record.add(&AlbumToWrite {
                album_id: id,
                path: &path,
                title: &row.title,
                artist: &row.artist,
                release_id: row.release_mbid.as_deref().ok_or_else(unreadable)?,
                tracks: &tracks,
                image: &[],
            });
            if let Some(added) = record.albums.last_mut() {
                added.image_sha256 = sha;
                added.image_bytes = image_bytes;
                added.position = Some(row.position);
            }
        }
        Ok(record)
    }

    /// End a list that was not approved. Nothing in the library changes. A
    /// finished run is answered as it is.
    pub fn cancel(&self, run_id: &str) -> Result<RunSummary, OpError> {
        let app = self.app;
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
        let conn = self.conn()?;
        let cancelled = {
            let _lock = app.0.covers.lock();
            match cover_runs::get(&conn, run_id)? {
                Some(run) if run.state == RunState::Running => return Err(not_waiting()),
                Some(_) => {
                    cover_runs::set_state(&conn, run_id, RunState::Cancelled, None, &app.now_iso())?
                }
                None => false,
            }
        };
        if cancelled {
            covers::clean_images(app, &conn);
            self.moved(run_id);
        }
        self.summary(run_id)
    }

    /// Stop a running run before its next album. Once this returns, only the
    /// album already being written is, and that one has been.
    pub fn stop(&self, run_id: &str) -> Result<RunSummary, OpError> {
        let app = self.app;
        let Some(record) = app.0.cover_store.get(run_id) else {
            self.summary(run_id)?;
            return Err(refused("not_running", "That list is not being written."));
        };
        if record.info.state != Progress::Running {
            return Err(refused("not_running", "That list is not being written."));
        }
        {
            let _lock = app.0.covers.lock();
            app.0.cover_runner.stop_run(run_id);
        }
        self.summary(run_id)
    }

    /// Keep a partly done album as it is: it is no longer held, no file is
    /// written and nothing is discarded.
    pub fn keep(&self, run_id: &str, album_id: &str) -> Result<RunSummary, OpError> {
        let app = self.app;
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
        {
            let _slot = app
                .gate()
                .cover_album_slot(&[album_id])
                .ok_or_else(|| refused("album_held", "The album is being changed."))?;
            let store = &app.0.cover_store;
            let _edit = store.edit();
            let mut record = store.get(run_id).ok_or_else(|| unknown(run_id))?;
            // More than one of them when discs were merged since.
            let mut listed = record
                .albums
                .iter_mut()
                .filter(|a| a.album_id == album_id)
                .peekable();
            if listed.peek().is_none() {
                return Err(unknown(run_id));
            }
            let mut kept = false;
            for album in listed.filter(|a| a.state == AlbumState::PartlyDone) {
                album.state = AlbumState::Kept;
                kept = true;
            }
            if !kept {
                return Err(refused("not_partly_done", "The album is not partly done."));
            }
            store.save(&record).map_err(internal)?;
        }
        report(app, run_id);
        self.summary(run_id)
    }

    /// Put the album back as it was, where the run's work is unchanged.
    pub fn restore(&self, run_id: &str, album_id: &str) -> Result<Restored, OpError> {
        covers::restore::restore(self.app, run_id, album_id)
    }

    /// Remove all recovery information of a run. What it wrote stays, and can
    /// no longer be restored.
    pub fn discard_recovery(&self, run_id: &str, confirm: bool) -> Result<RunSummary, OpError> {
        let app = self.app;
        if !confirm {
            return Err(OpError::InvalidInput {
                field: "confirm".into(),
                message: "Confirm that the recovery information is to be removed.".into(),
            });
        }
        let _guard = app.gate().begin_work().map_err(|_| restoring())?;
        {
            let store = &app.0.cover_store;
            let _edit = store.edit();
            let Some(mut record) = store.get(run_id) else {
                self.summary(run_id)?;
                return Err(refused(
                    "nothing_to_discard",
                    "Nothing is kept for that list.",
                ));
            };
            if record.info.state == Progress::Running {
                return Err(refused("run_active", "The run is still working."));
            }
            if record.albums.iter().any(|a: &AlbumRecord| a.state.holds()) {
                return Err(refused(
                    "partly_done",
                    "An album of this run is partly done. Restore it or keep it first.",
                ));
            }
            store.discard(&mut record).map_err(internal)?;
        }
        report(app, run_id);
        self.summary(run_id)
    }
}

/// The digest of a list as shown: an approval names it. Two processes never
/// agree on one, so an approval of a list shown before a restart is refused.
fn list_digest(run: &Run, rows: &[AlbumRow]) -> String {
    digest_of(musaic_services::approval::process_id(), run, rows)
}

fn digest_of(process: &str, run: &Run, rows: &[AlbumRow]) -> String {
    let mut hash = Sha256::new();
    let mut add = |text: &str| {
        hash.update((text.len() as u64).to_be_bytes());
        hash.update(text.as_bytes());
    };
    add(&rule::rule_ref().digest);
    add(process);
    add(&run.id);
    add(&run.consent_id);
    add(if run.kind == RunKind::Scan {
        "scan"
    } else {
        "asked"
    });
    for row in rows.iter().filter(|r| r.outcome == Some(Outcome::Eligible)) {
        for part in [
            &row.album_id,
            &row.release_mbid,
            &row.image_sha256,
            &row.facts,
        ] {
            add(part.as_deref().unwrap_or_default());
        }
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn lapsed_code(reason: consent::LapsedReason) -> &'static str {
    use consent::LapsedReason as R;
    match reason {
        R::Restored => "restored",
        R::LibraryChanged => "library_changed",
        R::ModeChanged => "mode_changed",
        R::RuleChanged => "rule_changed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musaic_db::cover_runs::RunState;

    fn run() -> Run {
        Run {
            id: "run".into(),
            kind: RunKind::Scan,
            scan_id: None,
            scope: None,
            consent_id: "consent".into(),
            library_path: "/music".into(),
            library_epoch: "epoch".into(),
            state: RunState::AwaitingApproval,
            reason: None,
            created_at: String::new(),
            updated_at: String::new(),
            ended_at: None,
            refreshed: false,
        }
    }

    #[test]
    fn a_digest_from_before_a_restart_is_refused() {
        let listed = |process: &str| digest_of(process, &run(), &[]);
        assert_eq!(listed("one"), listed("one"));
        assert_ne!(listed("one"), listed("two"));
    }
}
