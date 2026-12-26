//! Who confirmed an album's release (spec 020): one `release_confirmations`
//! row beside `albums.mb_anchor_chosen`.
//!
//! Every writer of the mark writes or removes the row with it:
//! [`crate::mb_anchor::set_chosen_mb_anchor`] and
//! [`crate::mb_anchor::clear_album_mb_anchor`], a merge ([`crate::merge`]) and
//! the rule's one write, [`confirm_by_rule`]. A rename moves the row and a
//! removal drops it through its foreign key. A mark with no row is the
//! collector's.

use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;
use crate::automation_runs::{self, Decision, Outcome, RunState};

crate::scan_dispatches::stored!(ConfirmedBy {
    Collector = "collector",
    Rule = "rule",
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    pub album_id: String,
    /// `None` for a chosen mark with no release.
    pub release_mbid: Option<String>,
    pub release_group_mbid: Option<String>,
    pub confirmed_by: ConfirmedBy,
    pub rule_id: Option<String>,
    pub evidence_digest: Option<String>,
    pub decision_id: Option<String>,
    pub prior_question_digest: Option<String>,
    pub confirmed_at: Option<String>,
}

/// The album's confirmation; a chosen mark with no row reads as the
/// collector's.
pub fn get(conn: &Connection, album_id: &str) -> Result<Option<Confirmation>> {
    if let Some(row) = stored_row(conn, album_id)? {
        return Ok(Some(row));
    }
    Ok(conn
        .query_row(
            "SELECT mb_release_mbid, mb_release_group_mbid FROM albums
             WHERE id = ?1 AND mb_anchor_chosen = 1",
            [album_id],
            |r| {
                Ok(Confirmation {
                    album_id: album_id.to_string(),
                    release_mbid: r.get(0)?,
                    release_group_mbid: r.get(1)?,
                    confirmed_by: ConfirmedBy::Collector,
                    rule_id: None,
                    evidence_digest: None,
                    decision_id: None,
                    prior_question_digest: None,
                    confirmed_at: None,
                })
            },
        )
        .optional()?)
}

/// The row itself, without the reading of a bare mark.
pub(crate) fn stored_row(conn: &Connection, album_id: &str) -> Result<Option<Confirmation>> {
    Ok(conn
        .query_row(
            "SELECT release_mbid, release_group_mbid, confirmed_by, rule_id, evidence_digest,
                 decision_id, prior_question_digest, confirmed_at
             FROM release_confirmations WHERE album_id = ?1",
            [album_id],
            |r| {
                Ok(Confirmation {
                    album_id: album_id.to_string(),
                    release_mbid: r.get(0)?,
                    release_group_mbid: r.get(1)?,
                    confirmed_by: r.get(2)?,
                    rule_id: r.get(3)?,
                    evidence_digest: r.get(4)?,
                    decision_id: r.get(5)?,
                    prior_question_digest: r.get(6)?,
                    confirmed_at: r.get(7)?,
                })
            },
        )
        .optional()?)
}

/// Write `row`, replacing the album's.
pub(crate) fn put(conn: &Connection, row: &Confirmation) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO release_confirmations
             (album_id, release_mbid, release_group_mbid, confirmed_by, rule_id,
              evidence_digest, decision_id, prior_question_digest, confirmed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            row.album_id,
            row.release_mbid,
            row.release_group_mbid,
            row.confirmed_by,
            row.rule_id,
            row.evidence_digest,
            row.decision_id,
            row.prior_question_digest,
            row.confirmed_at,
        ],
    )?;
    Ok(())
}

/// The collector's confirmation, replacing whoever's was there.
pub fn put_collector(
    conn: &Connection,
    album_id: &str,
    release_group_mbid: Option<&str>,
    release_mbid: &str,
    now_iso: &str,
) -> Result<()> {
    put(
        conn,
        &Confirmation {
            album_id: album_id.to_string(),
            release_mbid: Some(release_mbid.to_string()),
            release_group_mbid: release_group_mbid.map(str::to_string),
            confirmed_by: ConfirmedBy::Collector,
            rule_id: None,
            evidence_digest: None,
            decision_id: None,
            prior_question_digest: None,
            confirmed_at: Some(now_iso.to_string()),
        },
    )
}

pub fn delete(conn: &Connection, album_id: &str) -> Result<bool> {
    Ok(conn.execute(
        "DELETE FROM release_confirmations WHERE album_id = ?1",
        [album_id],
    )? > 0)
}

/// Whether confirmed and observed identity can be told apart: no rule's row
/// disagrees with its album's mark or release. An error means the tables
/// cannot be read.
pub fn consistent(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM release_confirmations r
             JOIN albums a ON a.id = r.album_id
             WHERE r.confirmed_by = 'rule'
               AND (a.mb_anchor_chosen = 0 OR a.mb_release_mbid IS NOT r.release_mbid))",
        [],
        |r| r.get(0),
    )?)
}

/// What the database holds that the rule's answer about an album rests on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluatedFacts {
    pub path: Option<String>,
    pub missing_since: Option<String>,
    pub release_group_mbid: Option<String>,
    pub release_mbid: Option<String>,
    pub chosen: bool,
    /// The rejected release groups, in order.
    pub blocked: Vec<String>,
}

/// `None` when there is no such album.
pub fn evaluated_facts(conn: &Connection, album_id: &str) -> Result<Option<EvaluatedFacts>> {
    let row = conn
        .query_row(
            "SELECT path, missing_since, mb_release_group_mbid, mb_release_mbid,
                 mb_anchor_chosen <> 0
             FROM albums WHERE id = ?1",
            [album_id],
            |r| {
                Ok(EvaluatedFacts {
                    path: r.get(0)?,
                    missing_since: r.get(1)?,
                    release_group_mbid: r.get(2)?,
                    release_mbid: r.get(3)?,
                    chosen: r.get(4)?,
                    blocked: Vec::new(),
                })
            },
        )
        .optional()?;
    let Some(mut facts) = row else {
        return Ok(None);
    };
    facts.blocked = crate::mb_anchor::get_blocked_mb_release_groups(conn, album_id)?
        .into_iter()
        .collect();
    Ok(Some(facts))
}

/// What the rule wants to write.
#[derive(Debug, Clone)]
pub struct RuleConfirmation<'a> {
    pub run_id: &'a str,
    pub album_id: &'a str,
    pub release_mbid: &'a str,
    pub release_group_mbid: &'a str,
    pub rule_id: &'a str,
    /// Plain facts, as JSON.
    pub evidence: &'a str,
    /// The digest of everything that was evaluated; kept.
    pub inputs_digest: &'a str,
    /// The part of it the database holds; compared in the transaction.
    pub database_digest: &'a str,
}

/// The album as the caller reads it inside the write's transaction.
#[derive(Debug, Clone)]
pub struct CurrentInputs {
    pub database_digest: String,
    /// The question digest before the write.
    pub question_digest: Option<String>,
    /// Why the rule may no longer look at the album.
    pub excluded: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmResult {
    Written {
        decision_id: String,
    },
    /// Nothing but the album's decision was written.
    Refused {
        outcome: Outcome,
        reason: String,
    },
    /// Nothing at all: the run is not running, or the album has its decision.
    NotWritten(&'static str),
}

/// The rule's only write: compare and set, in one immediate transaction.
/// The mark, the release, the confirmation row and the decision are written
/// together, or a decision saying why not. The match score and the
/// last-checked time are left as they are.
pub fn confirm_by_rule(
    conn: &Connection,
    c: &RuleConfirmation<'_>,
    now_iso: &str,
    current: impl FnOnce(&Connection) -> Result<CurrentInputs>,
) -> Result<ConfirmResult> {
    let tx = crate::immediate(conn)?;
    let Some(run) = automation_runs::get(&tx, c.run_id)? else {
        return Ok(ConfirmResult::NotWritten("run_not_running"));
    };
    if run.state != RunState::Running {
        return Ok(ConfirmResult::NotWritten("run_not_running"));
    }
    if !automation_runs::undecided(&tx, c.run_id, c.album_id)? {
        return Ok(ConfirmResult::NotWritten("decided"));
    }
    let album: Option<bool> = tx
        .query_row(
            "SELECT missing_since IS NOT NULL FROM albums WHERE id = ?1",
            [c.album_id],
            |r| r.get(0),
        )
        .optional()?;
    let mut question = None;
    let refusal = match album {
        None => Some((Outcome::Gone, "gone".to_string())),
        Some(missing) => {
            let refusal = if run.library_epoch != crate::delegated_work::epoch(&tx)? {
                Some((Outcome::Changed, "database_changed".to_string()))
            } else if let Some(row) = get(&tx, c.album_id)? {
                let why = match row.confirmed_by {
                    ConfirmedBy::Collector => "collector_choice",
                    ConfirmedBy::Rule => "earlier_confirmation",
                };
                Some((Outcome::Excluded, why.to_string()))
            } else if !crate::mb_anchor::get_blocked_mb_release_groups(&tx, c.album_id)?.is_empty()
            {
                Some((Outcome::Excluded, "rejected".to_string()))
            } else if !crate::delegated_work::unresolved_for_albums(&tx, &[c.album_id])?.is_empty()
            {
                Some((Outcome::Excluded, "open_request".to_string()))
            } else if missing {
                Some((Outcome::Excluded, "missing".to_string()))
            } else {
                None
            };
            match refusal {
                Some(r) => Some(r),
                None => {
                    let now = current(&tx)?;
                    question = now.question_digest;
                    if let Some(why) = now.excluded {
                        Some((Outcome::Excluded, why))
                    } else if now.database_digest != c.database_digest {
                        Some((Outcome::Changed, "inputs_changed".to_string()))
                    } else {
                        None
                    }
                }
            }
        }
    };
    if let Some((outcome, reason)) = refusal {
        automation_runs::write(
            &tx,
            c.run_id,
            c.album_id,
            &Decision {
                outcome,
                reason: Some(&reason),
                release_mbid: None,
                release_group_mbid: None,
                evidence: None,
                inputs_digest: Some(c.inputs_digest),
            },
            now_iso,
        )?;
        tx.commit()?;
        return Ok(ConfirmResult::Refused { outcome, reason });
    }
    tx.execute(
        "UPDATE albums SET mb_release_group_mbid = ?1, mb_release_mbid = ?2, mb_anchor_chosen = 1
         WHERE id = ?3",
        [c.release_group_mbid, c.release_mbid, c.album_id],
    )?;
    let decision_id = automation_runs::write(
        &tx,
        c.run_id,
        c.album_id,
        &Decision {
            outcome: Outcome::Confirmed,
            reason: None,
            release_mbid: Some(c.release_mbid),
            release_group_mbid: Some(c.release_group_mbid),
            evidence: Some(c.evidence),
            inputs_digest: Some(c.inputs_digest),
        },
        now_iso,
    )?;
    put(
        &tx,
        &Confirmation {
            album_id: c.album_id.to_string(),
            release_mbid: Some(c.release_mbid.to_string()),
            release_group_mbid: Some(c.release_group_mbid.to_string()),
            confirmed_by: ConfirmedBy::Rule,
            rule_id: Some(c.rule_id.to_string()),
            evidence_digest: Some(c.inputs_digest.to_string()),
            decision_id: Some(decision_id.clone()),
            prior_question_digest: question,
            confirmed_at: Some(now_iso.to_string()),
        },
    )?;
    tx.commit()?;
    Ok(ConfirmResult::Written { decision_id })
}
