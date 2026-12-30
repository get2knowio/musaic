//! A reviewed batch (spec 016): prepared from what Review shows, read in
//! pages and narrowed by exclusions the app keeps. Preparing writes nothing,
//! asks nobody and publishes nothing; a batch is held in memory only.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use musaic_events::Event;
use musaic_resolve::compare::Art;
use musaic_services::album_save;
use musaic_services::album_save_record::{SaveState, same_root};
use musaic_services::approval::Parts;
use musaic_services::batch_plan::{self, Left, Member, PlanInput};
pub use musaic_services::batch_plan::{BatchKind, LeftOut, Totals};
use musaic_services::batch_record::{
    BatchHeader, BatchRecord, BatchRecords, RecordLeft, RecordMember, VERSION,
};
pub use musaic_services::batch_record::{BatchState, MemberOutcome, MemberResult, Scope};
use musaic_services::batch_run::{self, Job, RunControl};
use musaic_services::check_sweep::SweepStatus;
use musaic_services::error::Details;
use musaic_services::gate::{WorkGuard, WorkKind};
use musaic_services::settings_patch::CleanupMode;
use musaic_services::{library_ops, multi_disc_convert};

use super::album_saves::{unaccounted, with_env};
use super::error::{OpError, Subject};
use super::review::{Filter, FilterKind, ReviewSnapshot, matching_albums};
use crate::App;

/// What to prepare. `scope`: `category` (with `filter`), `page` or
/// `selection` (with `album_ids`), `all`.
#[derive(Debug, Clone, Default)]
pub struct PrepareBatch {
    pub scope: String,
    pub filter: Option<String>,
    pub album_ids: Vec<String>,
    /// Rows the collector set aside for now.
    pub skipped: Vec<String>,
    /// Limit a category, page or selection to the new albums of this scan.
    pub scan: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchScope {
    pub kind: &'static str,
    pub filter: Option<String>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchLeft {
    pub album_id: String,
    pub artist: String,
    pub title: String,
    pub reason: LeftOut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchChange {
    pub id: String,
    pub kind: BatchKind,
    pub included: bool,
    /// The release a match or cover is of, when it is known.
    pub release_title: Option<String>,
    pub music_files: usize,
    pub cover_files: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchMember {
    pub album_id: String,
    pub artist: String,
    pub title: String,
    pub tracks: usize,
    pub editions_compared: bool,
    pub listed_in_review: bool,
    pub changes: Vec<BatchChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchPage {
    pub id: String,
    pub scope: BatchScope,
    pub member_count: usize,
    /// Review has a row it did not have when the batch was prepared.
    pub new_items_in_review: bool,
    /// Members Review did not list when the batch was prepared.
    pub not_listed: usize,
    pub totals: Totals,
    pub left_out: Vec<BatchLeft>,
    pub left_out_more: usize,
    pub offset: usize,
    pub limit: usize,
    pub members: Vec<BatchMember>,
}

/// `sort`: `artist` (default), `album`, `kind`. `limit`: at most 200.
#[derive(Debug, Clone, Default)]
pub struct PageQuery {
    pub offset: usize,
    pub limit: Option<usize>,
    pub sort: Option<String>,
}

/// Change ids to leave out and to take back.
#[derive(Debug, Clone, Default)]
pub struct BatchSelect {
    pub exclude: Vec<String>,
    pub include: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct BatchCover {
    pub bytes: Arc<[u8]>,
    pub mime: String,
}

/// An approval: the included set the collector saw.
#[derive(Debug, Clone)]
pub struct ApproveBatch {
    /// Made when Approve is activated; a repeat of it is the same run.
    pub request_key: String,
    pub totals_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovedBatch {
    pub batch_id: String,
    /// The request key was already used: nothing was started.
    pub repeated: bool,
}

/// A run as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRun {
    pub id: String,
    pub scope: Scope,
    pub state: BatchState,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub dismissed: bool,
    /// It was approved in another library than the one set now.
    pub other_library: bool,
    /// Nothing is left to see: finished, or dismissed.
    pub resolved: bool,
    pub totals: Totals,
    pub members: usize,
    pub left_out: usize,
    /// Members by outcome; those not reached yet have none.
    pub counts: BTreeMap<MemberOutcome, usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRunDetail {
    pub run: BatchRun,
    pub members: Vec<MemberResult>,
    /// Change ids the collector left out.
    pub excluded: Vec<String>,
    pub left_out: Vec<BatchLeft>,
}

/// The `batches` operations.
pub struct Batches<'a> {
    pub(super) app: &'a App,
}

/// How many batches are held; preparing one more drops the oldest.
const KEPT: usize = 4;
const LEFT_OUT_SHOWN: usize = 200;
const PAGE_DEFAULT: usize = 50;
const PAGE_MAX: usize = 200;

/// A batch as prepared. Its members never change.
pub(crate) struct Prepared {
    id: String,
    /// The library's epoch at preparation.
    epoch: String,
    scope: BatchScope,
    members: Vec<Member>,
    left_out: Vec<Left>,
    excluded: Mutex<BTreeSet<String>>,
    /// Review's rows at preparation, to tell which are new since.
    review: BTreeSet<String>,
    /// The albums Review listed at preparation.
    listed: BTreeSet<String>,
}

impl Prepared {
    fn excluded(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.excluded.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn totals(&self) -> Totals {
        batch_plan::totals(&self.id, &self.members, &self.excluded())
    }
}

/// The prepared batches, oldest first, and the run that is going.
#[derive(Default)]
pub(crate) struct BatchStore {
    held: Mutex<VecDeque<Arc<Prepared>>>,
    approving: Mutex<()>,
    /// The run started last and its stop flag.
    run: Mutex<Option<(String, Arc<AtomicBool>)>>,
}

impl BatchStore {
    fn held(&self) -> std::sync::MutexGuard<'_, VecDeque<Arc<Prepared>>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(&self) -> std::sync::MutexGuard<'_, Option<(String, Arc<AtomicBool>)>> {
        self.run.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn put(&self, batch: Arc<Prepared>) {
        let mut held = self.held();
        while held.len() >= KEPT {
            held.pop_front();
        }
        held.push_back(batch);
    }

    fn get(&self, id: &str) -> Option<Arc<Prepared>> {
        self.held().iter().find(|b| b.id == id).cloned()
    }

    pub(crate) fn remove(&self, id: &str) {
        self.held().retain(|b| b.id != id);
    }

    /// Another library, a restore or Manual: nothing prepared stands.
    pub(crate) fn clear(&self) {
        self.held().clear();
    }

    fn run_started(&self, id: &str) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        *self.run() = Some((id.to_string(), stop.clone()));
        stop
    }

    /// The run whose record still says it runs.
    fn going(&self, records: &BatchRecords) -> Option<String> {
        let id = self.run().as_ref().map(|(id, _)| id.clone())?;
        records
            .get(&id)
            .is_some_and(|r| r.header.state == BatchState::Running)
            .then_some(id)
    }

    /// Start no further album of the run `id`, or of whatever runs.
    pub(crate) fn stop(&self, id: Option<&str>) {
        if let Some((run, stop)) = &*self.run()
            && id.is_none_or(|id| id == run)
        {
            stop.store(true, Ordering::SeqCst);
        }
    }
}

fn invalid(field: &str, message: impl Into<String>) -> OpError {
    OpError::InvalidInput {
        field: field.into(),
        message: message.into(),
    }
}

fn gone() -> OpError {
    OpError::Gone {
        message: "This batch is no longer prepared. Prepare it again.".into(),
        code: Some("batch_gone"),
    }
}

/// The rows of a snapshot, named apart by kind.
fn review_ids(s: &ReviewSnapshot) -> BTreeSet<String> {
    let albums = s.albums.iter().map(|a| a.album_id.clone());
    let groups = s.groups.iter().map(|g| format!("group:{}", g.finding_id));
    let requests = s.requests.iter().map(|r| format!("request:{}", r.id));
    albums.chain(groups).chain(requests).collect()
}

fn listed(s: &ReviewSnapshot) -> BTreeSet<String> {
    s.albums
        .iter()
        .map(|a| a.album_id.clone())
        .chain(
            s.groups
                .iter()
                .flat_map(|g| g.members.iter().map(|m| m.album_id.clone())),
        )
        .collect()
}

/// What a scope asks for, checked before anything is read.
enum Asked {
    Category(Filter),
    Albums,
    All,
}

impl Batches<'_> {
    fn asked(&self, request: &PrepareBatch) -> Result<(Asked, BatchScope), OpError> {
        let scope = |kind, filter: Option<String>, label: &str| BatchScope {
            kind,
            filter,
            label: label.into(),
        };
        if request.scan.is_some() && request.scope == "all" {
            return Err(invalid(
                "scope",
                "All matching cannot be limited to a scan. Name a category.",
            ));
        }
        let (asked, mut chosen) = match request.scope.as_str() {
            "all" => Ok((Asked::All, scope("all", None, "All matching"))),
            kind @ ("page" | "selection") => {
                if request.album_ids.is_empty() {
                    return Err(invalid("album_ids", "Name at least one album."));
                }
                let (kind, label) = if kind == "page" {
                    ("page", "On screen")
                } else {
                    ("selection", "Selected")
                };
                Ok((Asked::Albums, scope(kind, None, label)))
            }
            "category" => {
                let text = request.filter.as_deref().unwrap_or("");
                let registry = &self.app.0.checks_env.registry;
                let (kind, check, label) = match text {
                    "all_open" => (FilterKind::All, None, "All open"),
                    "proposed" => (FilterKind::Suggestions, None, "Proposed changes"),
                    "failed" => (FilterKind::Failed, None, "Failed research"),
                    _ => {
                        let meta = text
                            .strip_prefix("check:")
                            .and_then(|id| registry.iter().find(|c| c.meta().id == id))
                            .map(|c| c.meta())
                            .ok_or_else(|| invalid("filter", "That is not a category."))?;
                        (FilterKind::Check, Some(meta.id.to_string()), meta.label)
                    }
                };
                let filter = Filter {
                    kind,
                    check,
                    album: None,
                };
                Ok((
                    Asked::Category(filter),
                    scope("category", Some(text.into()), label),
                ))
            }
            _ => Err(invalid(
                "scope",
                "scope must be category, page, selection or all",
            )),
        }?;
        if request.scan.is_some() {
            chosen.label = format!("{} (new albums of one scan)", chosen.label);
        }
        Ok((asked, chosen))
    }

    /// Why "all matching" cannot name every album now.
    fn incomplete(&self, review: &ReviewSnapshot) -> Vec<String> {
        let (running, _) = self.app.gate().running();
        let works = |kind| running.iter().any(|(k, _)| *k == kind);
        [
            (
                self.app.scan().is_running() || works(WorkKind::Scan),
                "scan_running",
            ),
            (works(WorkKind::CheckRun), "check_running"),
            // Woken and not yet done counts: it may not show a state yet.
            (
                self.app.0.sweeper.state().status != SweepStatus::Idle
                    || self.app.0.sweeper.is_busy(),
                "sweep_working",
            ),
            (
                !review.checks_failed.is_empty() || !review.needs_network.is_empty(),
                "checks_not_run",
            ),
            (!review.incomplete.is_empty(), "unreadable"),
        ]
        .into_iter()
        .filter(|(yes, _)| *yes)
        .map(|(_, why)| why.to_string())
        .collect()
    }

    /// Prepare a batch for `request`'s scope and answer its first page.
    /// With `scan`, only the new albums of that scan can be members.
    /// `Refused` (`manual_mode`), `InvalidInput`, `NoLibrary`, `Gone`
    /// (`scan_gone`), `Conflict` (`all` while the results are incomplete).
    /// Writes nothing.
    pub fn prepare(&self, request: &PrepareBatch) -> Result<BatchPage, OpError> {
        {
            let conn = musaic_db::open_connection(self.app.db_path())?;
            CleanupMode::allow_several_albums(&conn)?;
        }
        let (asked, scope) = self.asked(request)?;
        // Read before the library's folder: were another set in between, the
        // batch would name the epoch that has gone and not stand.
        let epoch = {
            let _db = self.app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
            musaic_db::delegated_work::epoch(&musaic_db::open_connection(self.app.db_path())?)?
        };
        let library = library_ops::configured_library(self.app.library_dir())?;
        let new = match &request.scan {
            Some(id) => {
                let _db = self.app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
                let conn = musaic_db::open_connection(self.app.db_path())?;
                Some(self.app.ops().scan().new_album_set(&conn, id)?)
            }
            None => None,
        };
        let review = self.app.ops().review().snapshot()?;
        let ids: Option<Vec<String>> = match &asked {
            Asked::All => {
                let why = self.incomplete(&review);
                if !why.is_empty() {
                    return Err(OpError::conflict(Details::Incomplete { why }));
                }
                None
            }
            Asked::Category(filter) => Some(matching_albums(&review, filter, new.as_ref())),
            Asked::Albums => {
                if let Some(new) = &new
                    && request.album_ids.iter().any(|id| !new.contains(id))
                {
                    return Err(invalid(
                        "album_ids",
                        "Those albums are not all new in that scan.",
                    ));
                }
                Some(request.album_ids.clone())
            }
        };

        let (saves, _) = self.app.0.saves.list(None);
        let open_saves: BTreeSet<String> = saves
            .into_iter()
            .filter(|r| r.state.open() && same_root(&r.library.root, Some(&library)))
            .map(|r| r.album.id)
            .collect();
        let logs = multi_disc_convert::log_dir(self.app.config_dir());
        let conversions: BTreeSet<String> = multi_disc_convert::held_albums(&logs)
            .ids
            .into_iter()
            .collect();
        let skipped: BTreeSet<String> = request.skipped.iter().cloned().collect();
        let db = self.app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
        let conn = musaic_db::open_connection(self.app.db_path())?;
        let plan = batch_plan::plan(&PlanInput {
            conn: &conn,
            library_dir: &library,
            ids: ids.as_deref(),
            skipped: &skipped,
            held: &self.app.0.editions,
            open_saves: &open_saves,
            conversions: &conversions,
        })?;
        drop(conn);
        drop(db);

        let batch = Arc::new(Prepared {
            id: crate::ai::random_job_id(),
            epoch,
            scope,
            members: plan.members,
            left_out: plan.left_out,
            excluded: Mutex::default(),
            review: review_ids(&review),
            listed: listed(&review),
        });
        self.app.0.batches.put(batch.clone());
        self.render(&batch, &PageQuery::default(), Some(&review))
    }

    /// The batch `id`, while it still stands.
    fn held(&self, id: &str) -> Result<Arc<Prepared>, OpError> {
        let batch = self.app.0.batches.get(id).ok_or_else(gone)?;
        let conn = musaic_db::open_connection(self.app.db_path())?;
        if musaic_db::delegated_work::epoch(&conn)? != batch.epoch {
            self.app.0.batches.remove(id);
            return Err(gone());
        }
        Ok(batch)
    }

    /// One page of a batch. `Gone` (`batch_gone`), `InvalidInput`.
    pub fn page(&self, id: &str, query: &PageQuery) -> Result<BatchPage, OpError> {
        let batch = self.held(id)?;
        self.render(&batch, query, None)
    }

    fn render(
        &self,
        batch: &Prepared,
        query: &PageQuery,
        review: Option<&ReviewSnapshot>,
    ) -> Result<BatchPage, OpError> {
        let limit = query.limit.unwrap_or(PAGE_DEFAULT);
        if !(1..=PAGE_MAX).contains(&limit) {
            return Err(invalid("limit", "limit must be 1 to 200"));
        }
        // Members are held by artist and title, so a stable sort keeps that
        // order among equals.
        let mut order: Vec<&Member> = batch.members.iter().collect();
        match query.sort.as_deref().unwrap_or("artist") {
            "artist" => {}
            "album" => order.sort_by_cached_key(|m| m.title.to_lowercase()),
            "kind" => order.sort_by_key(|m| match m.changes.as_slice() {
                [BatchKind::Match] => 0,
                [_, _] => 1,
                _ => 2,
            }),
            _ => return Err(invalid("sort", "sort must be artist, album or kind")),
        }
        let new_items_in_review = match review {
            Some(_) => false,
            None => !review_ids(&self.app.ops().review().snapshot()?).is_subset(&batch.review),
        };
        let shown: Vec<&Member> = order.into_iter().skip(query.offset).take(limit).collect();
        let mut members = Vec::with_capacity(shown.len());
        for m in shown {
            // Held editions name the release; else what the match itself
            // remembers, if anything.
            let release_title = match &m.release_title {
                Some(t) => Some(t.clone()),
                None => self
                    .app
                    .ops()
                    .library()
                    .stored_resolution(&m.album_id)
                    .ok()
                    .flatten()
                    .and_then(|r| r.canonical_title.map(|f| f.value)),
            };
            let excluded = batch.excluded();
            let changes = m
                .changes
                .iter()
                .map(|kind| {
                    let id = batch_plan::change_id(&m.album_id, *kind);
                    let cover = *kind == BatchKind::Cover;
                    BatchChange {
                        included: !excluded.contains(&id),
                        id,
                        kind: *kind,
                        release_title: release_title.clone(),
                        music_files: if cover { m.tracks } else { 0 },
                        cover_files: usize::from(cover),
                    }
                })
                .collect();
            members.push(BatchMember {
                album_id: m.album_id.clone(),
                artist: m.artist.clone(),
                title: m.title.clone(),
                tracks: m.tracks,
                editions_compared: m.editions_compared,
                listed_in_review: batch.listed.contains(&m.album_id),
                changes,
            });
        }
        let left_out = batch
            .left_out
            .iter()
            .take(LEFT_OUT_SHOWN)
            .map(|l| BatchLeft {
                album_id: l.album_id.clone(),
                artist: l.artist.clone(),
                title: l.title.clone(),
                reason: l.reason,
            })
            .collect();
        Ok(BatchPage {
            id: batch.id.clone(),
            scope: batch.scope.clone(),
            member_count: batch.members.len(),
            new_items_in_review,
            not_listed: batch
                .members
                .iter()
                .filter(|m| !batch.listed.contains(&m.album_id))
                .count(),
            totals: batch.totals(),
            left_out,
            left_out_more: batch.left_out.len().saturating_sub(LEFT_OUT_SHOWN),
            offset: query.offset,
            limit,
            members,
        })
    }

    /// Leave changes out or take them back; answers the totals. An id outside
    /// the batch is refused and changes nothing.
    pub fn select(&self, id: &str, request: &BatchSelect) -> Result<Totals, OpError> {
        let batch = self.held(id)?;
        let known: BTreeSet<String> = batch
            .members
            .iter()
            .flat_map(|m| {
                m.changes
                    .iter()
                    .map(|k| batch_plan::change_id(&m.album_id, *k))
            })
            .collect();
        if let Some(unknown) = request
            .exclude
            .iter()
            .chain(&request.include)
            .find(|c| !known.contains(*c))
        {
            return Err(invalid(
                "exclude",
                format!("{unknown} is not a change of this batch"),
            ));
        }
        {
            let mut excluded = batch.excluded();
            excluded.extend(request.exclude.iter().cloned());
            for c in &request.include {
                excluded.remove(c);
            }
        }
        Ok(batch.totals())
    }

    /// Drop a batch; one that is not there is no error.
    pub fn discard(&self, id: &str) -> Result<(), OpError> {
        self.app.0.batches.remove(id);
        Ok(())
    }

    /// The image a member's cover change would write, from the batch's own
    /// copy. `Gone`, `NotFound` (no cover change).
    pub fn cover(&self, id: &str, album_id: &str) -> Result<BatchCover, OpError> {
        let batch = self.held(id)?;
        batch
            .members
            .iter()
            .find(|m| m.album_id == album_id)
            .and_then(|m| m.cover.as_ref())
            .and_then(|c| match &c.edition.art {
                Art::Held { bytes, mime } => Some(BatchCover {
                    bytes: bytes.clone(),
                    mime: mime.clone(),
                }),
                _ => None,
            })
            .ok_or_else(|| OpError::NotFound {
                details: None,
                what: Subject::Album,
                id: album_id.to_string(),
                message: "No cover change for that album in this batch.".into(),
            })
    }

    /// Approve what was previewed and start saving it. Refusals, none of
    /// which writes anything, in this order: `InvalidInput` (the key);
    /// a recorded run with the key is answered (or `Conflict`, `key_reused`);
    /// `Refused` (Manual); `Gone`; `Conflict` (another library, totals that
    /// changed); `InvalidInput` (nothing included); `Conflict` (a shared
    /// folder, a scan, a run going); `Busy` (a restore).
    pub fn approve(&self, id: &str, request: &ApproveBatch) -> Result<ApprovedBatch, OpError> {
        if !album_save::valid_key(&request.request_key) {
            return Err(invalid(
                "request_key",
                "A request key of 8 to 128 characters is needed.",
            ));
        }
        let store = &self.app.0.batches;
        let records = &self.app.0.batch_records;
        // Held until the record exists, so two requests at once make one run.
        let _approving = store.approving.lock().unwrap_or_else(|e| e.into_inner());
        let digest = {
            let mut parts = Parts::default();
            parts.add(id).add(&request.totals_digest);
            parts.hex()
        };
        if let Some(record) = records.by_key(&request.request_key) {
            if record.header.request_digest != digest {
                return Err(OpError::conflict(Details::KeyReused));
            }
            return Ok(ApprovedBatch {
                batch_id: record.header.id,
                repeated: true,
            });
        }
        let db = self.app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
        let conn = musaic_db::open_connection(self.app.db_path())?;
        CleanupMode::allow_several_albums(&conn)?;
        let batch = store.get(id).ok_or_else(gone)?;
        let library = library_ops::configured_library(self.app.library_dir())?;
        if musaic_db::delegated_work::epoch(&conn)? != batch.epoch {
            return Err(OpError::conflict(Details::LibraryChanged));
        }
        // One reading of what is left out, for the digest and for the run: a
        // tick that arrives meanwhile is not in what was approved.
        let excluded = batch.excluded().clone();
        let totals = batch_plan::totals(&batch.id, &batch.members, &excluded);
        if totals.digest != request.totals_digest {
            return Err(OpError::conflict(Details::TotalsChanged));
        }
        let members = batch_run::included(&batch.members, &excluded);
        if members.is_empty() {
            return Err(invalid("exclude", "Nothing is included."));
        }
        let shared = batch_plan::shared_albums(&conn, &library)?;
        if members.iter().any(|m| shared.contains(&m.member.album_id)) {
            return Err(OpError::conflict(Details::SharedFolder));
        }
        if self.app.scan().is_running() {
            return Err(OpError::conflict(Details::ScanRunning));
        }
        if store.going(records).is_some() {
            return Err(OpError::conflict(Details::BatchBusy));
        }
        let guard = self.app.gate().begin(WorkKind::AlbumSave)?;
        // No other library can be set from here on; one set just before was
        // not the one looked at above.
        if self.app.library_dir().as_deref() != Some(library.as_str())
            || musaic_db::delegated_work::epoch(&conn)? != batch.epoch
        {
            return Err(OpError::conflict(Details::LibraryChanged));
        }
        drop(conn);
        drop(db);

        let job = Job {
            batch_id: batch.id.clone(),
            request_key: request.request_key.clone(),
            mode: "assisted".into(),
            members,
        };
        let header = BatchHeader {
            version: VERSION,
            id: job.batch_id.clone(),
            request_key: job.request_key.clone(),
            request_digest: digest,
            library_epoch: batch.epoch.clone(),
            mode: job.mode.clone(),
            scope: Scope {
                kind: batch.scope.kind.into(),
                filter: batch.scope.filter.clone(),
                label: batch.scope.label.clone(),
            },
            totals,
            started_at: self.app.now_iso(),
            ended_at: None,
            state: BatchState::Running,
            dismissed_at: None,
            members: job
                .members
                .iter()
                .map(|m| RecordMember {
                    album_id: m.member.album_id.clone(),
                    artist: m.member.artist.clone(),
                    title: m.member.title.clone(),
                    changes: m.included.clone(),
                })
                .collect(),
            excluded: excluded.into_iter().collect(),
            left_out: batch
                .left_out
                .iter()
                .map(|l| RecordLeft {
                    album_id: l.album_id.clone(),
                    artist: l.artist.clone(),
                    title: l.title.clone(),
                    reason: l.reason,
                })
                .collect(),
        };
        records.create(header).map_err(OpError::internal)?;
        store.remove(id);
        start(self.app.clone(), job, library, guard)?;
        Ok(ApprovedBatch {
            batch_id: id.to_string(),
            repeated: false,
        })
    }

    fn record(&self, batch_id: &str) -> Result<BatchRecord, OpError> {
        self.app
            .0
            .batch_records
            .get(batch_id)
            .ok_or_else(|| OpError::NotFound {
                what: Subject::Batch,
                id: batch_id.to_string(),
                message: "Batch not found".into(),
                details: None,
            })
    }

    /// Whether `record` was approved in another library than the one set now,
    /// as its saves say; with none saved, whether this catalog has none of its
    /// albums (an album's id is its folder's).
    fn of_another_library(&self, members: &[MemberResult], catalog: &BTreeSet<String>) -> bool {
        let current = library_ops::configured_library(self.app.library_dir()).ok();
        let mut saved = members
            .iter()
            .filter_map(|m| self.app.0.saves.get(m.save_id.as_deref()?));
        match saved.next() {
            Some(save) => !same_root(&save.library.root, current.as_deref()),
            None => !members.iter().any(|m| catalog.contains(&m.member.album_id)),
        }
    }

    fn catalog_ids(&self) -> Result<BTreeSet<String>, OpError> {
        let _db = self.app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
        let conn = musaic_db::open_connection(self.app.db_path())?;
        Ok(musaic_db::albums::all_ids(&conn)?)
    }

    fn summary(
        &self,
        record: &BatchRecord,
        catalog: &BTreeSet<String>,
    ) -> (BatchRun, Vec<MemberResult>) {
        let members = record.results(&self.app.0.saves);
        let mut counts = BTreeMap::new();
        for outcome in members.iter().filter_map(|m| m.outcome) {
            *counts.entry(outcome).or_insert(0) += 1;
        }
        let h = &record.header;
        let run = BatchRun {
            id: h.id.clone(),
            scope: h.scope.clone(),
            state: h.state,
            started_at: h.started_at.clone(),
            ended_at: h.ended_at.clone(),
            dismissed: h.dismissed_at.is_some(),
            other_library: self.of_another_library(&members, catalog),
            resolved: record.resolved_at().is_some(),
            totals: h.totals.clone(),
            members: h.members.len(),
            left_out: h.left_out.len(),
            counts,
        };
        (run, members)
    }

    fn detail(&self, record: &BatchRecord) -> Result<BatchRunDetail, OpError> {
        let (run, members) = self.summary(record, &self.catalog_ids()?);
        Ok(BatchRunDetail {
            run,
            members,
            excluded: record.header.excluded.clone(),
            left_out: record
                .header
                .left_out
                .iter()
                .map(|l| BatchLeft {
                    album_id: l.album_id.clone(),
                    artist: l.artist.clone(),
                    title: l.title.clone(),
                    reason: l.reason,
                })
                .collect(),
        })
    }

    /// Start no further album. A run that has ended is left as it is.
    pub fn stop(&self, batch_id: &str) -> Result<(), OpError> {
        self.record(batch_id)?;
        self.app.0.batches.stop(Some(batch_id));
        Ok(())
    }

    /// The runs kept, newest first.
    pub fn list(&self) -> Result<Vec<BatchRun>, OpError> {
        let now = self.app.now_iso();
        let catalog = self.catalog_ids()?;
        Ok(self
            .app
            .0
            .batch_records
            .list()
            .iter()
            .filter(|r| !r.expired(&now))
            .map(|r| self.summary(r, &catalog).0)
            .collect())
    }

    pub fn get(&self, batch_id: &str) -> Result<BatchRunDetail, OpError> {
        self.detail(&self.record(batch_id)?)
    }

    /// Mark a run and its ended saves as seen. `NotFound`; `Conflict` while
    /// it runs or one of its saves is open.
    pub fn dismiss(&self, batch_id: &str) -> Result<BatchRunDetail, OpError> {
        let record = self.record(batch_id)?;
        let refused = |message: &str| {
            Err(OpError::Conflict {
                message: message.into(),
                details: None,
            })
        };
        if record.header.state == BatchState::Running {
            return refused("This batch has not ended yet, so it cannot be dismissed.");
        }
        let saves: Vec<_> = record
            .results(&self.app.0.saves)
            .into_iter()
            .filter_map(|m| self.app.0.saves.get(&m.save_id?))
            .collect();
        if saves.iter().any(|s| s.state.open()) {
            return refused("A save of this batch has not ended yet.");
        }
        let now = self.app.now_iso();
        for save in saves {
            self.app.ops().album_saves().dismiss(&save.save_id)?;
        }
        self.app
            .0
            .batch_records
            .dismiss(batch_id, &now)
            .map_err(OpError::internal)?;
        self.app.bus().publish(&Event::AlbumBatchChanged {
            batch_id: batch_id.to_string(),
        });
        self.detail(&self.record(batch_id)?)
    }
}

/// Run a recorded batch on its own thread, under the work guard.
fn start(app: App, job: Job, library: String, guard: WorkGuard) -> Result<(), OpError> {
    let batch_id = job.batch_id.clone();
    let stop = app.0.batches.run_started(&batch_id);
    // Approved while the app closes: nothing is started.
    if app.is_shutting_down() {
        stop.store(true, Ordering::SeqCst);
    }
    let host = app.clone();
    let failed = batch_id.clone();
    let spawned = std::thread::Builder::new()
        .name("album-batch".into())
        .spawn(move || {
            let _held = guard;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _db = app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
                let mut conn = match musaic_db::open_connection(app.db_path()) {
                    Ok(conn) => conn,
                    Err(e) => return Err(e.to_string()),
                };
                let control = RunControl {
                    gate: app.gate(),
                    records: &app.0.batch_records,
                    stop: &stop,
                };
                with_env(&app, &mut conn, Some(&library), app.0.save_stop_at, |env| {
                    batch_run::run(env, &control, &job)
                });
                Ok(())
            }));
            let why = match result {
                Ok(Ok(())) => return,
                Ok(Err(e)) => e,
                Err(_) => "the batch stopped unexpectedly".to_string(),
            };
            app.0.log.warn("musaic.album_saves", &why);
            interrupted(&app, &failed);
        });
    spawned.map(|_| ()).map_err(|e| {
        interrupted(&host, &batch_id);
        OpError::internal(e)
    })
}

/// The run has stopped without an account of where it got to.
fn interrupted(app: &App, batch_id: &str) {
    let saves = app.0.saves.list(None).0;
    let mut saves = saves
        .iter()
        .filter(|s| s.batch_id.as_deref() == Some(batch_id))
        .peekable();
    let saved_any = saves.peek().is_some();
    // Not running any more: to be accounted for from its files.
    for save in saves.filter(|s| s.state == SaveState::Running) {
        unaccounted(app, &save.save_id, &mut None);
    }
    if let Err(e) = app
        .0
        .batch_records
        .end(batch_id, BatchState::Interrupted, &app.now_iso())
    {
        app.0.log.warn(
            "musaic.album_saves",
            &format!("Could not record the end of a batch: {e}"),
        );
    }
    app.bus().publish(&Event::AlbumBatchChanged {
        batch_id: batch_id.to_string(),
    });
    // The albums' own events started no rerun.
    if saved_any {
        app.bus().publish(&Event::BulkBatchCompleted);
    }
}
