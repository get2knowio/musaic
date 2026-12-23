//! Findings, their list, and the Review inbox's one read.

use redb::{ReadTransaction, ReadableTable};

use crate::tables::finding_key;
use crate::{
    AlbumRow, Approval, CheckRun, Db, Error, Finding, Key, LibraryEpoch, Proposal, Record, Result,
    Work, WorkResult, get, one, pointers, put, read_one, table,
};

/// The rows behind the Review inbox, as `review::read` returns them.
pub struct Review {
    pub albums: Vec<AlbumRow>,
    pub findings: Vec<Finding>,
    pub requests: Vec<ReviewRequest>,
    /// The approval and the album of its proposal.
    pub approvals: Vec<(Approval, Option<String>)>,
    pub runs: Vec<CheckRun>,
}

pub struct ReviewRequest {
    pub work: Work,
    pub outcome: Option<String>,
}

/// The findings of an index range, in its order, at most `limit`.
fn listed(
    txn: &ReadTransaction,
    index: &'static str,
    prefix: Key,
    limit: usize,
) -> Result<Vec<Finding>> {
    let to = prefix.end();
    let from = prefix.done();
    let ranged = txn.open_table(table(index))?;
    let rows = txn.open_table(table(Finding::TABLE))?;
    let mut out = Vec::new();
    for entry in ranged.range(from.as_slice()..to.as_slice())?.take(limit) {
        let key = entry?.1;
        out.push(
            get(&rows, key.value())?
                .ok_or_else(|| Error::Corrupt("an open index names no finding".into()))?,
        );
    }
    Ok(out)
}

/// Every open finding, newest `last_seen_at` first, then by id.
fn open_findings(txn: &ReadTransaction, limit: usize) -> Result<Vec<Finding>> {
    listed(txn, "ix_open_by_seen", Key::default(), limit)
}

impl Db {
    /// Open findings as `findings::list_findings` orders them.
    pub fn list_findings(&self, check_id: Option<&str>, limit: usize) -> Result<Vec<Finding>> {
        let txn = self.read()?;
        match check_id {
            None => open_findings(&txn, limit),
            Some(check) => listed(&txn, "ix_open_by_check", Key::default().text(check), limit),
        }
    }

    /// Insert or refresh a finding, as `findings::upsert_finding` does.
    pub fn upsert_finding(
        &self,
        check_id: &str,
        album_id: Option<&str>,
        severity: &str,
        summary: &str,
        detail_json: Option<&str>,
        now: &str,
    ) -> Result<i64> {
        self.write(|txn| {
            let key = finding_key(check_id, album_id, summary).done();
            let held = txn
                .open_table(table("ix_finding_key"))?
                .get(key.as_slice())?
                .map(|v| v.value().to_vec());
            let mut row = match held {
                Some(key) => one::<Finding>(txn, &key)?
                    .ok_or_else(|| Error::Corrupt("the key index names no finding".into()))?,
                None => Finding {
                    id: {
                        let rows = txn.open_table(table(Finding::TABLE))?;
                        match rows.last()? {
                            Some((_, value)) => Finding::decode(value.value())?.id + 1,
                            None => 1,
                        }
                    },
                    check_id: check_id.to_owned(),
                    album_id: album_id.map(str::to_owned),
                    severity: severity.to_owned(),
                    summary: summary.to_owned(),
                    detail_json: None,
                    first_seen_at: now.to_owned(),
                    last_seen_at: now.to_owned(),
                    resolved_at: None,
                    ignored_at: None,
                    ignored_reason: None,
                },
            };
            row.last_seen_at = now.to_owned();
            row.severity = severity.to_owned();
            row.detail_json = detail_json.map(str::to_owned);
            row.resolved_at = None;
            put(txn, &row)?;
            Ok(row.id)
        })
    }

    fn change_finding(&self, id: i64, change: impl FnOnce(&mut Finding)) -> Result<bool> {
        self.write(|txn| {
            let Some(mut row) = one::<Finding>(txn, &Key::default().number(id).done())? else {
                return Ok(false);
            };
            change(&mut row);
            put(txn, &row)?;
            Ok(true)
        })
    }

    pub fn resolve_finding(&self, id: i64, now: &str) -> Result<bool> {
        self.change_finding(id, |f| f.resolved_at = Some(now.to_owned()))
    }

    pub fn ignore_finding(&self, id: i64, reason: Option<&str>, now: &str) -> Result<bool> {
        self.change_finding(id, |f| {
            f.ignored_at = Some(now.to_owned());
            f.ignored_reason = reason.map(str::to_owned);
        })
    }

    pub fn unignore_finding(&self, id: i64) -> Result<bool> {
        self.change_finding(id, |f| {
            f.ignored_at = None;
            f.ignored_reason = None;
        })
    }

    /// Every part of the inbox from one snapshot.
    pub fn review_read(&self, library: &str, now: &str) -> Result<Review> {
        let txn = self.read()?;
        Ok(Review {
            albums: Self::albums_of(&txn, library)?,
            findings: open_findings(&txn, usize::MAX)?,
            requests: requests(&txn, library)?,
            approvals: approvals(&txn, now)?,
            runs: last_finished_runs(&txn)?,
        })
    }
}

/// The unsettled requests of the library's albums: by state, then a lookup of
/// the album and of the result for each (the joins SQLite does).
fn requests(txn: &ReadTransaction, library: &str) -> Result<Vec<ReviewRequest>> {
    let epoch: LibraryEpoch = read_one(txn, &Key::default().number(1).done())?
        .ok_or_else(|| Error::Corrupt("no library epoch".into()))?;
    let work_rows = txn.open_table(table(Work::TABLE))?;
    let album_rows = txn.open_table(table(AlbumRow::TABLE))?;
    let result_rows = txn.open_table(table(WorkResult::TABLE))?;
    let mut out = Vec::new();
    for state in ["queued", "claimed", "running", "awaiting_review", "failed"] {
        let prefix = Key::default().text(state);
        let to = prefix.end();
        for key in pointers(txn, "ix_work_by_state", &prefix.done(), &to)? {
            let work: Work = get(&work_rows, &key)?
                .ok_or_else(|| Error::Corrupt("the state index names no request".into()))?;
            if work.library_epoch != epoch.epoch {
                continue;
            }
            let album: Option<AlbumRow> =
                get(&album_rows, &Key::default().text(&work.album_id).done())?;
            if album.is_none_or(|a| a.library_path != library) {
                continue;
            }
            let outcome = match &work.result_id {
                Some(id) => get::<WorkResult>(&result_rows, &Key::default().text(id).done())?
                    .and_then(|r| {
                        let value: serde_json::Value = serde_json::from_str(&r.result_json).ok()?;
                        value["outcome"].as_str().map(str::to_owned)
                    }),
                None => None,
            };
            out.push(ReviewRequest { work, outcome });
        }
    }
    Ok(out)
}

fn approvals(txn: &ReadTransaction, now: &str) -> Result<Vec<(Approval, Option<String>)>> {
    let rows = txn.open_table(table(Approval::TABLE))?;
    let proposals = txn.open_table(table(Proposal::TABLE))?;
    let mut out = Vec::new();
    for key in pointers(txn, "ix_pending_approvals", &[], &[0xff])? {
        let approval: Approval = get(&rows, &key)?
            .ok_or_else(|| Error::Corrupt("the pending index names no approval".into()))?;
        if approval.expires_at.as_str() <= now {
            continue;
        }
        let album = match &approval.proposal_id {
            Some(id) => {
                get::<Proposal>(&proposals, &Key::default().text(id).done())?.map(|p| p.album_id)
            }
            None => None,
        };
        out.push((approval, album));
    }
    Ok(out)
}

/// The latest run of each check that ended: the last index entry per check.
fn last_finished_runs(txn: &ReadTransaction) -> Result<Vec<CheckRun>> {
    let index = txn.open_table(table("ix_runs_by_check"))?;
    let rows = txn.open_table(table(CheckRun::TABLE))?;
    let mut out = Vec::new();
    let mut upper = vec![0xff_u8];
    while let Some(entry) = index.range(..upper.as_slice())?.next_back() {
        let (key, pointer) = entry?;
        out.push(
            get::<CheckRun>(&rows, pointer.value())?
                .ok_or_else(|| Error::Corrupt("the run index names no run".into()))?,
        );
        // Below every key of this check: its name and the NUL.
        let name = key.value().iter().position(|&b| b == 0).unwrap_or(0);
        upper = key.value()[..=name].to_vec();
    }
    Ok(out)
}
