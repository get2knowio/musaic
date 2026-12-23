//! Research requests: every change writes the request, its audit row, the
//! outbox row and, when the state differs, an event, in one transaction.

use redb::{ReadableTable, WriteTransaction};
use serde::{Deserialize, Serialize};

use crate::{
    Attempt, Audit, Db, Error, Event, Key, LibraryEpoch, Outbox, Record, Replay, Result, Work,
    WorkResult, one, put, table,
};

/// How long a claim holds, as `musaic-db` has it.
pub const LEASE_MS: i64 = 5 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NotFound,
    AlreadyClaimed,
    StaleContext,
    RateLimited,
    PolicyDenied,
    IdempotencyConflict,
    StaleRevision,
    LeaseExpired,
    Duplicate,
}

fn refused<T>(why: Refusal) -> Result<T> {
    Err(Error::Refused(why))
}

pub struct ClaimRequest<'a> {
    pub work_id: &'a str,
    pub principal_id: &'a str,
    pub idempotency_key: &'a str,
    pub request_digest: &'a str,
    pub lease_token_hash: &'a str,
    pub now: i64,
}

/// The fields in the order `musaic-db` saves them for a replay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimReply {
    pub work_id: String,
    pub claim_generation: i64,
    pub lease_expires_at: i64,
    pub input_digest: String,
}

pub struct NewRequest<'a> {
    pub id: &'a str,
    pub kind: &'a str,
    pub album_id: &'a str,
    pub input_digest: &'a str,
    pub max_attempts: i64,
}

fn epoch(txn: &WriteTransaction) -> Result<String> {
    let row: Option<LibraryEpoch> = one(txn, &Key::default().number(1).done())?;
    row.map(|r| r.epoch)
        .ok_or_else(|| Error::Corrupt("no library epoch".into()))
}

fn work(txn: &WriteTransaction, id: &str) -> Result<Work> {
    match one(txn, &Key::default().text(id).done())? {
        Some(row) => Ok(row),
        None => refused(Refusal::NotFound),
    }
}

/// Audit, outbox and, when the state is new, the event.
fn record(txn: &WriteTransaction, row: &Work, transition: &str, now: i64) -> Result<()> {
    let sequence = {
        let audit = txn.open_table(table(Audit::TABLE))?;
        match audit.last()? {
            Some((_, value)) => Audit::decode(value.value())?.sequence + 1,
            None => 1,
        }
    };
    put(
        txn,
        &Audit {
            sequence,
            library_epoch: row.library_epoch.clone(),
            work_id: Some(row.id.clone()),
            operation_id: None,
            transition: transition.to_owned(),
            recorded_at: now,
        },
    )?;
    put(
        txn,
        &Outbox {
            sequence,
            library_epoch: row.library_epoch.clone(),
            work_id: Some(row.id.clone()),
            operation_id: None,
        },
    )?;
    let previous = {
        let prefix = Key::default().text(&row.id);
        let to = prefix.end();
        let from = prefix.done();
        let index = txn.open_table(table("ix_events_by_work"))?;
        let key = match index.range(from.as_slice()..to.as_slice())?.next_back() {
            Some(entry) => Some(entry?.1.value().to_vec()),
            None => None,
        };
        match key {
            Some(key) => one::<Event>(txn, &key)?.map(|e| e.state),
            None => None,
        }
    };
    if previous.as_deref() == Some(row.state.as_str()) {
        return Ok(());
    }
    put(
        txn,
        &Event {
            sequence,
            library_epoch: row.library_epoch.clone(),
            work_id: row.id.clone(),
            event_type: if row.state == "queued" {
                "requested"
            } else {
                "updated"
            }
            .to_owned(),
            kind: row.kind.clone(),
            state: row.state.clone(),
            revision: row.revision,
            committed_at: now,
            batch_id: row.batch_id.clone(),
        },
    )
}

/// Store a changed request: next revision, no lease unless it is held.
fn change(txn: &WriteTransaction, mut row: Work, state: &str, now: i64) -> Result<Work> {
    row.state = state.to_owned();
    row.revision += 1;
    row.updated_at = now;
    if !matches!(state, "claimed" | "running") {
        row.lease_token_hash = None;
        row.lease_expires_at = None;
    }
    put(txn, &row)?;
    record(txn, &row, state, now)?;
    Ok(row)
}

/// The request, when `principal` holds it with a lease that has not run out.
fn held(
    txn: &WriteTransaction,
    id: &str,
    principal: &str,
    generation: i64,
    now: i64,
) -> Result<Work> {
    let row = work(txn, id)?;
    if row.principal_id.as_deref() != Some(principal) || row.claim_generation != generation {
        return refused(Refusal::NotFound);
    }
    if row.lease_expires_at.is_none_or(|expires| expires <= now) {
        return refused(Refusal::LeaseExpired);
    }
    Ok(row)
}

fn at_revision(txn: &WriteTransaction, id: &str, revision: i64) -> Result<Work> {
    let row = work(txn, id)?;
    if row.revision != revision {
        return refused(Refusal::StaleRevision);
    }
    Ok(row)
}

fn finish_attempt(txn: &WriteTransaction, row: &Work, reason: &str, now: i64) -> Result<()> {
    let key = Key::default()
        .text(&row.id)
        .number(row.claim_generation)
        .done();
    if let Some(mut attempt) = one::<Attempt>(txn, &key)? {
        attempt.finished_at = Some(now);
        attempt.terminal_reason = Some(reason.to_owned());
        put(txn, &attempt)?;
    }
    Ok(())
}

impl Db {
    pub fn work(&self, id: &str) -> Result<Option<Work>> {
        crate::read_one(&self.read()?, &Key::default().text(id).done())
    }

    pub fn enqueue(&self, request: &NewRequest<'_>, now: i64) -> Result<()> {
        self.write(|txn| {
            let row = Work {
                id: request.id.to_owned(),
                schema_version: 1,
                group_id: request.id.to_owned(),
                kind: request.kind.to_owned(),
                album_id: request.album_id.to_owned(),
                library_epoch: epoch(txn)?,
                base_revision: "revision-1".to_owned(),
                state: "queued".to_owned(),
                revision: 1,
                input_json: "{}".to_owned(),
                input_digest: request.input_digest.to_owned(),
                created_at: now,
                updated_at: now,
                available_at: now,
                principal_id: None,
                lease_token_hash: None,
                lease_expires_at: None,
                claim_generation: 0,
                attempts: 0,
                max_attempts: request.max_attempts,
                last_error: None,
                result_id: None,
                legacy_job_id: None,
                review_reserved: 0,
                batch_id: None,
            };
            match put(txn, &row) {
                Err(Error::Conflict("ix_unresolved")) => return refused(Refusal::Duplicate),
                other => other?,
            }
            record(txn, &row, "queued", now)
        })
    }

    /// What `delegated_work::claim` does: replay, expiry, refusals, then the
    /// request, its attempt, the audit, outbox, event and saved answer.
    pub fn claim(&self, claim: &ClaimRequest<'_>) -> Result<ClaimReply> {
        self.write(|txn| {
            let current = epoch(txn)?;
            let replay_key = Key::default()
                .text(&current)
                .text(claim.principal_id)
                .text("claim")
                .text(claim.idempotency_key)
                .done();
            if let Some(saved) = one::<Replay>(txn, &replay_key)? {
                if saved.request_digest != claim.request_digest {
                    return refused(Refusal::IdempotencyConflict);
                }
                return serde_json::from_str(&saved.response_json)
                    .map_err(|e| Error::Corrupt(e.to_string()));
            }
            let mut row = work(txn, claim.work_id)?;
            if row.lease_expires_at.is_some_and(|at| at <= claim.now) {
                finish_attempt(txn, &row, "expired", claim.now)?;
                let state = if row.attempts < row.max_attempts {
                    "queued"
                } else {
                    "failed"
                };
                row.last_error = Some("lease_expired".to_owned());
                row = change(txn, row, state, claim.now)?;
            }
            match row.state.as_str() {
                "claimed" | "running" => return refused(Refusal::AlreadyClaimed),
                "queued" if row.library_epoch != current || row.base_revision.is_empty() => {
                    return refused(Refusal::StaleContext);
                }
                "queued" if row.available_at > claim.now => return refused(Refusal::RateLimited),
                "queued" => {}
                _ if row.principal_id.as_deref() == Some(claim.principal_id) => {
                    return refused(Refusal::PolicyDenied);
                }
                _ => return refused(Refusal::NotFound),
            }
            let expires = claim.now.saturating_add(LEASE_MS);
            row.claim_generation += 1;
            row.attempts += 1;
            row.principal_id = Some(claim.principal_id.to_owned());
            row.lease_token_hash = Some(claim.lease_token_hash.to_owned());
            row.lease_expires_at = Some(expires);
            row.last_error = None;
            put(
                txn,
                &Attempt {
                    work_id: row.id.clone(),
                    generation: row.claim_generation,
                    principal_id: claim.principal_id.to_owned(),
                    lease_token_hash: claim.lease_token_hash.to_owned(),
                    started_at: claim.now,
                    expires_at: expires,
                    progress_sequence: -1,
                    stage: None,
                    completed: None,
                    total: None,
                    message: None,
                    finished_at: None,
                    terminal_reason: None,
                    last_heartbeat_at: Some(claim.now),
                },
            )?;
            let row = change(txn, row, "claimed", claim.now)?;
            let reply = ClaimReply {
                work_id: row.id,
                claim_generation: row.claim_generation,
                lease_expires_at: expires,
                input_digest: row.input_digest,
            };
            put(
                txn,
                &Replay {
                    library_epoch: current,
                    principal_id: claim.principal_id.to_owned(),
                    operation: "claim".to_owned(),
                    replay_key: claim.idempotency_key.to_owned(),
                    request_digest: claim.request_digest.to_owned(),
                    response_json: serde_json::to_string(&reply)
                        .map_err(|e| Error::Corrupt(e.to_string()))?,
                },
            )?;
            Ok(reply)
        })
    }

    /// A progress report moves `claimed` to `running`.
    pub fn progress(&self, id: &str, principal: &str, generation: i64, now: i64) -> Result<()> {
        self.write(|txn| {
            let row = held(txn, id, principal, generation, now)?;
            if row.state == "claimed" {
                change(txn, row, "running", now)?;
            }
            Ok(())
        })
    }

    pub fn complete(
        &self,
        id: &str,
        principal: &str,
        generation: i64,
        result_json: &str,
        now: i64,
    ) -> Result<i64> {
        self.write(|txn| {
            let mut row = held(txn, id, principal, generation, now)?;
            finish_attempt(txn, &row, "completed", now)?;
            let result = WorkResult {
                id: format!("result-{id}-{generation}"),
                work_id: id.to_owned(),
                input_digest: row.input_digest.clone(),
                digest: format!("digest-{id}"),
                result_json: result_json.to_owned(),
                validation: "verified".to_owned(),
                created_at: now,
            };
            put(txn, &result)?;
            row.result_id = Some(result.id);
            Ok(change(txn, row, "awaiting_review", now)?.revision)
        })
    }

    pub fn fail(&self, id: &str, principal: &str, generation: i64, now: i64) -> Result<()> {
        self.write(|txn| {
            let mut row = held(txn, id, principal, generation, now)?;
            finish_attempt(txn, &row, "failed", now)?;
            row.last_error = Some("failed".to_owned());
            change(txn, row, "failed", now).map(drop)
        })
    }

    /// The user's decision on a result: `applied` or `discarded`.
    pub fn review(&self, id: &str, revision: i64, decision: &str, now: i64) -> Result<()> {
        self.write(|txn| {
            let row = at_revision(txn, id, revision)?;
            if row.state != "awaiting_review" {
                return refused(Refusal::PolicyDenied);
            }
            change(txn, row, decision, now).map(drop)
        })
    }

    pub fn cancel(&self, id: &str, revision: i64, now: i64) -> Result<()> {
        self.write(|txn| {
            let row = at_revision(txn, id, revision)?;
            change(txn, row, "cancelled", now).map(drop)
        })
    }

    /// The catalog is another one from now on, as after a restore.
    pub fn set_epoch(&self, value: &str) -> Result<()> {
        self.write(|txn| {
            put(
                txn,
                &LibraryEpoch {
                    singleton: 1,
                    epoch: value.to_owned(),
                    root_bound: 0,
                    root: None,
                },
            )
        })
    }
}
