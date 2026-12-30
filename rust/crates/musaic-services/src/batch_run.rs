//! Saving an approved batch, one album after another (spec 016, D7). Every
//! byte of a music or cover file is written by the single-album save
//! ([`crate::album_save::run`]); this only decides which member is next,
//! whether it is still what was previewed, and what became of it.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use musaic_events::Event;
use musaic_events::context::with_bulk_run;

use crate::album_save::{self, ApproveRequest, Begun, SaveEnv, begin};
use crate::batch_plan::{
    self, BatchKind, Member, anchor_of, file_stats, same_folder, shared_albums,
};
use crate::batch_record::{
    BatchRecords, BatchState, MemberOutcome, OutcomeLine, member_key, outcome_of,
};
use crate::change_plan::{Approval, Kind, Mark, change_id, derive};
use crate::error::{Details, OpError};
use crate::gate::WorkGate;

const LOG: &str = "musaic.album_saves";
/// How often a waiting run looks whether the scan has ended.
const SCAN_PAUSE: Duration = Duration::from_millis(50);
/// Between the start and the end, at most this often.
const ANNOUNCE_EVERY: Duration = Duration::from_millis(500);

/// A member with something included.
#[derive(Debug, Clone)]
pub struct JobMember {
    pub member: Member,
    pub included: Vec<BatchKind>,
}

/// What was approved.
#[derive(Debug, Clone)]
pub struct Job {
    pub batch_id: String,
    pub request_key: String,
    pub mode: String,
    pub members: Vec<JobMember>,
}

/// The members with something left in, in the order they are saved.
pub fn included(members: &[Member], excluded: &BTreeSet<String>) -> Vec<JobMember> {
    members
        .iter()
        .filter_map(|m| {
            let included: Vec<BatchKind> = m
                .changes
                .iter()
                .copied()
                .filter(|k| !excluded.contains(&batch_plan::change_id(&m.album_id, *k)))
                .collect();
            (!included.is_empty()).then(|| JobMember {
                member: m.clone(),
                included,
            })
        })
        .collect()
}

/// What a run is given beyond the save's own parts.
pub struct RunControl<'a> {
    pub gate: &'a Arc<WorkGate>,
    pub records: &'a BatchRecords,
    /// Set to start no further album.
    pub stop: &'a AtomicBool,
}

impl RunControl<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Wait while a scan reads the library. `false` when stop was pressed.
    fn after_scan(&self, env: &SaveEnv<'_>) -> bool {
        while (env.scan_running)() {
            if self.stopped() {
                return false;
            }
            std::thread::sleep(SCAN_PAUSE);
        }
        !self.stopped()
    }
}

/// What a member's turn came to.
enum Turn {
    Done(OutcomeLine),
    /// A scan began as the save was accepted: wait and look again.
    Again,
    /// The test's stop: leave everything as a process that died would.
    Died,
}

fn line(
    member: &Member,
    outcome: MemberOutcome,
    reason: Option<&str>,
    save_id: Option<String>,
) -> OutcomeLine {
    OutcomeLine {
        album_id: member.album_id.clone(),
        outcome,
        reason: reason.map(str::to_string),
        save_id,
    }
}

fn skip(member: &Member, reason: &str) -> Turn {
    Turn::Done(line(member, MemberOutcome::Skipped, Some(reason), None))
}

/// The request that saves `m`'s included changes through the single-album
/// save, without its approval: match alone as the stored match; a cover as
/// the edition of the stored release with only the included rows selected.
fn request_of(job: &Job, m: &JobMember, library_approval: Approval) -> Option<ApproveRequest> {
    let member = &m.member;
    let cover = m.included.contains(&BatchKind::Cover);
    let edition = member.cover.as_ref().filter(|_| cover);
    let only = edition.map(|_| {
        m.included
            .iter()
            .map(|kind| change_id(&member.album_id, &member.release_id, kind.code(), "", ""))
            .collect::<BTreeSet<_>>()
    });
    if cover && edition.is_none() {
        return None;
    }
    Some(ApproveRequest {
        album_id: member.album_id.clone(),
        request_key: member_key(&job.request_key, &member.album_id),
        release_id: edition
            .map(|_| member.release_id.clone())
            .unwrap_or_default(),
        editions: edition.map(|c| c.edition.clone()).into_iter().collect(),
        stored: None,
        supplied_cover: false,
        file_names: false,
        confirm_match: edition.is_none(),
        held_revision: edition.map_or(0, |c| c.revision),
        unticked: BTreeSet::new(),
        only,
        kinds: if edition.is_some() {
            vec![Kind::Match, Kind::Cover]
        } else {
            Kind::ALL.to_vec()
        },
        staged: None,
        asked: vec!["batch".into(), job.batch_id.clone()],
        approval: library_approval,
        mode: job.mode.clone(),
        save: None,
        batch_id: Some(job.batch_id.clone()),
    })
}

/// Whether the album is still what was previewed.
fn unchanged(env: &SaveEnv<'_>, member: &Member) -> Result<bool, OpError> {
    let anchor = anchor_of(env.conn, &member.album_id)?;
    let files = file_stats(&member.dir).ok();
    Ok(anchor == member.frozen.anchor
        && same_folder(member)
        && files.as_ref() == Some(&member.frozen.files))
}

fn turn(
    env: &mut SaveEnv<'_>,
    control: &RunControl<'_>,
    job: &Job,
    m: &JobMember,
    shared: &BTreeSet<String>,
) -> Result<Turn, OpError> {
    let member = &m.member;
    let id = member.album_id.as_str();
    let missing = musaic_db::albums::missing_since(env.conn, id)?.is_some_and(|s| !s.is_empty());
    if missing || !member.dir.is_dir() {
        return Ok(skip(member, "missing"));
    }
    if env.store.open_save(id).is_some() {
        return Ok(skip(member, "unfinished_save"));
    }
    let mut slot = control.gate.album_slot(&[id]);
    if slot.is_none() {
        return Ok(skip(member, "busy"));
    }
    if shared.contains(id) {
        return Ok(skip(member, "shared_folder"));
    }
    if !unchanged(env, member)? {
        return Ok(skip(member, "changed"));
    }
    let Some(lib) = env.library_dir.map(str::to_string) else {
        return Ok(skip(member, "changed"));
    };
    let Some(mut request) = request_of(job, m, Approval::default()) else {
        return Ok(skip(member, "changed"));
    };
    let Ok(mut plans) = derive(env.conn, &lib, &[request.plan_request()]) else {
        return Ok(skip(member, "changed"));
    };
    let plan = plans.remove(0);
    // Exactly the approved rows, and no cover over one that is there now.
    let ticked: Vec<_> = plan.changes.iter().filter(|c| c.ticked).collect();
    let replaces = ticked.iter().any(|c| c.marks.contains(&Mark::Replacement));
    let Some(approval) = plan.approval.clone() else {
        return Ok(skip(member, "changed"));
    };
    if ticked.len() != m.included.len() || replaces {
        return Ok(skip(member, "changed"));
    }
    request.approval = approval;
    let _approving = env.store.approving();
    let prepared = match begin(env, &request) {
        Ok(Begun::New(prepared)) => prepared,
        Ok(Begun::Existing(save)) => {
            let (outcome, reason) = outcome_of(&save);
            return Ok(Turn::Done(line(
                member,
                outcome,
                reason.as_deref(),
                Some(save.save_id),
            )));
        }
        Err(e) => {
            if (env.scan_running)() {
                return Ok(Turn::Again);
            }
            return Ok(match e.details() {
                Some(Details::Stale { .. }) => skip(member, "changed"),
                Some(Details::AlbumMissing) => skip(member, "missing"),
                Some(Details::AlbumBusy {
                    unfinished: Some(_),
                }) => skip(member, "unfinished_save"),
                // The slot is held here, so only a scan answers this. It may
                // have ended since: the album is not to be passed over for it.
                Some(Details::AlbumBusy { unfinished: None }) => Turn::Again,
                _ => {
                    musaic_log::error(LOG, &format!("A batch member was not saved: {e}"));
                    Turn::Done(line(
                        member,
                        MemberOutcome::Failed,
                        Some("not_started"),
                        None,
                    ))
                }
            });
        }
    };
    drop(_approving);
    let save = album_save::run(env, prepared, &mut slot);
    if env.stop_at.is_some() && save.state.open() {
        return Ok(Turn::Died);
    }
    let (outcome, reason) = outcome_of(&save);
    Ok(Turn::Done(line(
        member,
        outcome,
        reason.as_deref(),
        Some(save.save_id),
    )))
}

fn shared_now(env: &SaveEnv<'_>) -> BTreeSet<String> {
    env.library_dir
        .map(|lib| shared_albums(env.conn, lib))
        .and_then(Result::ok)
        .unwrap_or_default()
}

fn announce(env: &SaveEnv<'_>, batch_id: &str) {
    env.bus.publish(&Event::AlbumBatchChanged {
        batch_id: batch_id.to_string(),
    });
}

/// Save the members of `job`, whose record exists. Answers the state the
/// batch ended in (`Running` only when a test's stop ended it). The caller
/// holds the work guard.
pub fn run(env: &mut SaveEnv<'_>, control: &RunControl<'_>, job: &Job) -> BatchState {
    let mut saved_any = false;
    let mut all_saved = true;
    let mut reached = 0;
    let mut record_failed = false;
    let mut announced = Instant::now();
    announce(env, &job.batch_id);
    let died = with_bulk_run(|| {
        let mut shared = shared_now(env);
        'members: for m in &job.members {
            let done = loop {
                let scanned = (env.scan_running)();
                if !control.after_scan(env) {
                    break 'members;
                }
                // A scan may have found albums that share a folder.
                if scanned {
                    shared = shared_now(env);
                }
                match turn(env, control, job, m, &shared) {
                    Ok(Turn::Done(line)) => break line,
                    Ok(Turn::Again) => {}
                    Ok(Turn::Died) => return true,
                    Err(e) => {
                        musaic_log::error(LOG, &format!("A batch member was not saved: {e}"));
                        break line(&m.member, MemberOutcome::Failed, Some("not_started"), None);
                    }
                }
            };
            reached += 1;
            saved_any |= matches!(
                done.outcome,
                MemberOutcome::Saved | MemberOutcome::PartlySaved
            );
            all_saved &= done.outcome == MemberOutcome::Saved;
            // What cannot be accounted for stops here.
            if let Err(e) = control.records.append(&job.batch_id, done) {
                musaic_log::error(LOG, &format!("Could not record a batch outcome: {e}"));
                record_failed = true;
                break;
            }
            if announced.elapsed() >= ANNOUNCE_EVERY {
                announced = Instant::now();
                announce(env, &job.batch_id);
            }
        }
        false
    });
    if died {
        return BatchState::Running;
    }
    let state = if record_failed {
        BatchState::Interrupted
    } else if reached < job.members.len() {
        BatchState::Stopped
    } else if all_saved {
        BatchState::Finished
    } else {
        BatchState::FinishedWithProblems
    };
    if let Err(e) = control.records.end(&job.batch_id, state, &(env.now)()) {
        musaic_log::error(LOG, &format!("Could not record the end of a batch: {e}"));
    }
    announce(env, &job.batch_id);
    if saved_any {
        env.bus.publish(&Event::BulkBatchCompleted);
    }
    state
}
