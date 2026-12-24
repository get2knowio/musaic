//! The `fixes` group: act on a check's findings. Fix one, fix every open
//! finding of a check in one run, apply the plan of a filename-mismatch finding,
//! delete a duplicate file, write one artist-sort value across a cluster, and
//! convert (or abandon the conversion of) a multi-disc set.
//!
//! Every operation writes, so each takes the restore gate's work guard first,
//! before it looks at its input (a restore running answers `Busy` even for an
//! unknown finding), and holds it until its work ends.
//!
//! [`Fixes::fix`] sends its own follow-up: a fix the resolver cannot settle
//! makes a research request for paired assistants, which wakes every jobs
//! feed once the request is written.
//!
//! [`Fixes::quick_fix_all`] and [`Fixes::convert_multi_disc`] are runs with a
//! sink, the shape of [`analyze`](super::analyze): every refusal is returned
//! before the sink is called. A sink that answers [`Listening::Gone`] (or panics)
//! is not called again. Quick-fix-all then stops at the next finding, as it
//! always has when its client went away, and still publishes
//! `BulkBatchCompleted`; a conversion runs to its end.

use std::cell::RefCell;
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind};

use musaic_services::check_fixes::{self, AiJobRequest, Delegated, FixOutcome};
use musaic_services::gate::WorkKind;
use musaic_services::multi_disc_convert;
use musaic_services::multi_disc_gather;
use musaic_services::settings_patch::CleanupMode;

pub use musaic_services::check_fixes::{
    DuplicateDeleted, FixResult, PlanEntry, QuickFixEvent, QuickFixOutcome, QuickFixSummary,
    RenameOutcome, SortResult,
};
pub use musaic_services::multi_disc_convert::ConvertProgress;

use super::error::OpError;
pub use super::events::Listening;
use super::record::{AbandonRecord, ConversionRecord};
use crate::App;

/// Marks a batch as held by the quick-fix-all run in progress, for as long
/// as the run lasts (a panic included), so the batch is not "unfinished"
/// while it is still being made.
struct HeldBatch<'a> {
    app: &'a App,
    id: String,
}

impl<'a> HeldBatch<'a> {
    fn new(app: &'a App, id: &str) -> Self {
        app.0
            .running_batches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id.to_string());
        HeldBatch {
            app,
            id: id.to_string(),
        }
    }
}

impl Drop for HeldBatch<'_> {
    fn drop(&mut self) {
        self.app
            .0
            .running_batches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.id);
    }
}

/// How a quick-fix-all run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickFixEnd {
    /// Every finding was dealt with; the same summary was the last event.
    Finished(QuickFixSummary),
    /// No summary followed: the sink went away, or the loop itself failed (its
    /// `Error` event says how).
    Stopped,
}

/// Checks whose values the collector previews and approves (spec 014): the
/// one-finding fix no longer writes them. A bulk run still does.
const PREVIEWED_CHECKS: [&str; 3] = ["tags-out-of-sync", "track-gaps", "no-cover-art"];
const PREVIEW_INSTEAD: &str =
    "Open the album and use Preview changes; nothing is written before you approve.";
/// Said of a file rename sent to the filename apply.
const FOLDER_ONLY: &str = "Only the folder is renamed here. File names are previewed and \
    approved with the album's other changes.";

/// What a quick-fix-all run was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BulkRun {
    /// Send what the resolver cannot settle to the assistant.
    pub research: bool,
    /// The number of open findings the user confirmed.
    pub confirmed: usize,
}

/// What a running multi-disc conversion reports. The conversion's answer is the
/// operation's return value, not an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertEvent {
    /// The work guard is held: a restore is not running. Always the first
    /// event. A refusal that follows is the operation's return value, for a
    /// face that has already begun its answer.
    Started,
    /// A long step is under way (`rename_files`, `write_tags`, `move_files`).
    /// Droppable: a face that cannot keep up may skip one.
    Progress(ConvertProgress),
}

/// The `fixes` operations.
pub struct Fixes<'a> {
    pub(super) app: &'a App,
}

impl Fixes<'_> {
    /// Fix one finding of `check_id`, with the user's `hint` ("" for none).
    ///
    /// Refusals, with nothing changed: a restore running (`Busy`, before the
    /// finding is looked up), a finding that does not exist or belongs to
    /// another check (`NotFound`), a check that is not registered or has no fix
    /// path (`Rejected`). A finding of a Missing album is not attempted: the
    /// result says so (`ok` false). The checks feed is told after every attempt.
    /// The checks of [`PREVIEWED_CHECKS`] are refused (`Rejected`).
    pub fn fix(&self, check_id: &str, finding_id: i64, hint: &str) -> Result<FixResult, OpError> {
        let _guard = self.app.gate().begin_work()?;
        let conn = musaic_db::open_connection(self.app.db_path())?;
        // After the lookup, so a finding that is not this check's is still 404.
        if PREVIEWED_CHECKS.contains(&check_id) {
            check_fixes::finding_for(&conn, finding_id, check_id)?;
            return Err(OpError::Rejected {
                message: PREVIEW_INSTEAD.into(),
                details: None,
            });
        }
        // Every build delegates: research the resolver cannot settle becomes
        // a research request, never a job a built-in worker runs.
        let outcome = self.app.with_fix_env(conn, |env| {
            check_fixes::fix_finding(env, check_id, finding_id, hint)
        })?;
        let result = match outcome {
            FixOutcome::Done(result) => result,
            FixOutcome::NeedsAiJob(request) => {
                let job = self.app.ops().jobs().enqueue(
                    &request.album_id,
                    request.job_type,
                    &request.hint,
                    false,
                )?;
                let note = "Research requested. You can follow it in Review.";
                let message = request
                    .applied_summary
                    .map_or_else(|| note.to_owned(), |s| format!("{s}. {note}"));
                FixResult {
                    ok: true,
                    message,
                    job_id: Some(job.id),
                }
            }
        };
        Ok(result)
    }

    /// Run the quick fix over every open finding of `check_id`, reporting each
    /// step to `sink`: `Start`, one `Progress` per finding, `Done`.
    ///
    /// Refusals come in this order, all before the sink is called and with
    /// nothing written, requested or published: a restore running (`Busy`, the
    /// work guard `QuickFixAll`, then held until after the last event); an
    /// unknown check (`NotFound`); open findings that are not
    /// [`BulkRun::confirmed`] in number (`Conflict`, with
    /// `Details::OpenFindings`). The loop runs under `in_bulk_run` and publishes one
    /// `BulkBatchCompleted` at the end, also when the sink went away or a fix
    /// panicked. A fix that panics is an `Error` progress and the loop goes on.
    ///
    /// With `research`, an album the resolver cannot settle (four checks) is
    /// sent for research, as is a tags-out-of-sync album it settles only in
    /// part, once the settled fields are written: one request each, all in one new batch whose row the
    /// first request's transaction creates (a run that makes none makes no
    /// batch). Each request commits with its audit, outbox and event rows;
    /// their `AgentStateChanged(work)` events are published every
    /// [`PUBLISH_PAGE`](crate::agent::delegation::PUBLISH_PAGE) requests and
    /// at the end. An album that already has an unresolved request of that
    /// kind is counted as already requested and keeps its own batch. The
    /// batch's `finished_at` is written only when the run reaches `Done`; a
    /// run stopped part-way keeps what it made, as "from an unfinished run".
    pub fn quick_fix_all(
        &self,
        check_id: &str,
        request: BulkRun,
        sink: &mut dyn FnMut(QuickFixEvent) -> Listening,
    ) -> Result<QuickFixEnd, OpError> {
        let BulkRun {
            research,
            confirmed,
        } = request;
        let _guard = self.app.gate().begin(WorkKind::QuickFixAll)?;
        let conn = musaic_db::open_connection(self.app.db_path())?;
        // Read once, before anything of the run: a run already going finishes
        // when the mode changes.
        CleanupMode::allow_several_albums(&conn)?;
        let pause = self.app.0.quick_fix_pause.clone();
        let mut listening = true;
        let mut summary = None;
        let batch = research.then(|| crate::desktop_research::BatchRef {
            id: crate::agent::delegation::uuid(),
            check_id: check_id.to_string(),
            started_at: crate::agent::delegation::now_ms(self.app),
        });
        let _held = batch.as_ref().map(|b| HeldBatch::new(self.app, &b.id));
        let mut made = 0usize;
        let app = self.app;
        let mut delegate_fn = |conn: &mut rusqlite::Connection, request: &AiJobRequest| {
            let Some(batch) = batch.as_ref() else {
                return Delegated::Refused("Research was not asked for.".into());
            };
            let job = musaic_services::research_request::NewJob {
                album_id: &request.album_id,
                album_path: &request.album_path,
                album_title: &request.album_title,
                job_type: request.job_type,
                hint: &request.hint,
                attach_cover: false,
            };
            let answer = crate::desktop_research::enqueue(
                app,
                conn,
                &job,
                Some(batch),
                crate::desktop_research::Publish::Deferred,
            );
            match answer {
                Ok(made_now) if made_now.created => {
                    made += 1;
                    if made.is_multiple_of(crate::agent::delegation::PUBLISH_PAGE as usize) {
                        crate::agent::delegation::publish_pending(app, conn);
                    }
                    Delegated::Requested {
                        batch_id: batch.id.clone(),
                    }
                }
                Ok(_) => Delegated::AlreadyRequested,
                Err(e) => Delegated::Refused(e.message().to_string()),
            }
        };
        let delegate: Option<&mut check_fixes::Delegate<'_>> = if research {
            Some(&mut delegate_fn)
        } else {
            None
        };
        let run = self.app.with_fix_env(conn, |env| {
            let run = musaic_services::check_fixes::quick_fix_all(
                env,
                check_id,
                confirmed,
                &mut || pause(),
                delegate,
                &mut |event| {
                    if let QuickFixEvent::Done(s) = &event {
                        summary = Some(s.clone());
                    }
                    if listening {
                        // A sink that panics is treated as gone.
                        listening = matches!(
                            catch_unwind(AssertUnwindSafe(|| sink(event))),
                            Ok(Listening::Yes)
                        );
                    }
                    if listening {
                        ControlFlow::Continue(())
                    } else {
                        ControlFlow::Break(())
                    }
                },
            );
            // A refused run made nothing, and must publish nothing either.
            if research && run.is_ok() {
                // What the run made is committed; tell the listeners now,
                // also when the run stopped part-way.
                crate::agent::delegation::publish_pending(app, env.conn);
            }
            run
        });
        run?;
        if let (Some(batch), Some(_)) = (&batch, &summary) {
            let conn = musaic_db::open_connection(self.app.db_path())?;
            musaic_db::delegated_work::finish_batch(
                &conn,
                &batch.id,
                crate::agent::delegation::now_ms(self.app),
            )?;
        }
        Ok(summary.map_or(QuickFixEnd::Stopped, QuickFixEnd::Finished))
    }

    /// Rename the folder of a filename-mismatch finding. `plan` (file
    /// renames) must be empty: files are renamed by an approved save.
    ///
    /// Refusals, nothing changed: `Busy`; a finding that does not exist
    /// (`NotFound`); one with no album, or with neither a plan nor a folder
    /// rename (`Rejected`); a Missing album, or a rename that did nothing
    /// (`Conflict`, the latter with the rename code's `Refusal` as details).
    /// Publishes the `AlbumRenamed` the rename produced.
    pub fn apply_filename_rename(
        &self,
        finding_id: i64,
        plan: &[PlanEntry],
        dir_rename: Option<&PlanEntry>,
    ) -> Result<RenameOutcome, OpError> {
        let _guard = self.app.gate().begin_work()?;
        let conn = musaic_db::open_connection(self.app.db_path())?;
        // After the lookup, so an unknown finding is still 404.
        if !plan.is_empty() {
            check_fixes::finding_for(&conn, finding_id, "filename-mismatch")?;
            return Err(OpError::Rejected {
                message: FOLDER_ONLY.into(),
                details: None,
            });
        }
        self.app.with_fix_env(conn, |env| {
            musaic_services::check_fixes::apply_filename_rename(env, finding_id, plan, dir_rename)
        })
    }

    /// Move one file of a duplicate-tracks finding to the trash and rescan the
    /// album. `Busy`; `NotFound` for the finding or its album; `Rejected` for a
    /// name that is not one of the finding's duplicates or that lies outside
    /// the album folder; `Conflict` when the album folder cannot be reached
    /// (nothing is deleted).
    pub fn delete_duplicate_file(
        &self,
        finding_id: i64,
        filename: &str,
    ) -> Result<DuplicateDeleted, OpError> {
        let _guard = self.app.gate().begin_work()?;
        let conn = musaic_db::open_connection(self.app.db_path())?;
        self.app.with_fix_env(conn, |env| {
            musaic_services::check_fixes::delete_duplicate_file(env, finding_id, filename)
        })
    }

    /// Write one artist-sort value to every album of an
    /// inconsistent-artist-sort cluster. `Busy`; `NotFound` for the finding;
    /// `Rejected` for an empty or over-long value or a finding with no cluster.
    /// Publishes one `BulkBatchCompleted`.
    pub fn apply_cluster_sort(
        &self,
        finding_id: i64,
        sort_value: &str,
    ) -> Result<SortResult, OpError> {
        let _guard = self.app.gate().begin_work()?;
        let conn = musaic_db::open_connection(self.app.db_path())?;
        CleanupMode::allow_several_albums(&conn)?;
        self.app.with_fix_env(conn, |env| {
            musaic_services::check_fixes::apply_cluster_sort(env, finding_id, sort_value)
        })
    }

    /// Convert the multi-disc set of a multi-disc-layout finding to the layout
    /// Musaic aims for, if the plan re-derived now still has `digest` (the
    /// preview's) and nothing stops it. A set kept in one folder per disc is
    /// gathered into one.
    ///
    /// `sink`, when given, hears `Started` once the guard is held, then
    /// `Progress` while a long step runs. The answer is the return value: `Ok`
    /// when the conversion ran (also when a step failed: `ok` is then false,
    /// with a reason per file), else the refusal, nothing changed: `Busy`
    /// before the sink is called (the guard is `Apply`), then, after `Started`,
    /// `Rejected` (no album), `NotFound`, `Conflict` (no library, the album is
    /// Missing, a scan is running, the set cannot be converted, a blocker, the
    /// plan changed; the refusal's reason code, sentence, blockers and fresh
    /// digest are its details) or `Failed` (a record that could not be
    /// written). The scan service, fingerprint pool and check sweep stay out of
    /// the way for the whole conversion.
    pub fn convert_multi_disc(
        &self,
        finding_id: i64,
        digest: &str,
        sink: Option<&mut dyn FnMut(ConvertEvent) -> Listening>,
    ) -> Result<ConversionRecord, OpError> {
        let _guard = self.app.gate().begin(WorkKind::Apply)?;
        let sink = sink.map(|s| RefCell::new((s, true)));
        let emit = |event: ConvertEvent| {
            let Some(cell) = &sink else { return };
            let mut cell = cell.borrow_mut();
            let (sink, listening) = &mut *cell;
            if *listening {
                // A sink that panics is treated as gone.
                *listening = matches!(
                    catch_unwind(AssertUnwindSafe(|| sink(event))),
                    Ok(Listening::Yes)
                );
            }
        };
        emit(ConvertEvent::Started);
        let mut conn = musaic_db::open_connection(self.app.db_path())?;
        let report = |p: ConvertProgress| emit(ConvertEvent::Progress(p));
        let r = self
            .app
            .with_convert_env_reporting(&mut conn, &report, |env| {
                multi_disc_convert::convert(env, finding_id, digest)
            });
        r.map(ConversionRecord::new)
            .map_err(|e| e.into_op_error(finding_id))
    }

    /// Stop treating the album's unfinished conversion as one: its record is
    /// closed as abandoned and nothing on disk moves. Same refusals as the
    /// conversion's, plus `Conflict` when there is no unfinished conversion.
    pub fn abandon_multi_disc(&self, finding_id: i64) -> Result<AbandonRecord, OpError> {
        let _guard = self.app.gate().begin(WorkKind::Apply)?;
        let mut conn = musaic_db::open_connection(self.app.db_path())?;
        let r = self
            .app
            .with_convert_env(&mut conn, |env| multi_disc_gather::abandon(env, finding_id));
        r.map(AbandonRecord::new)
            .map_err(|e| e.into_op_error(finding_id))
    }
}
