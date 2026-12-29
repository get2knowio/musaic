//! The delegated work queue. Decisions, audit, replay and notification references
//! commit together. The app owns clock policy, authentication and work context.

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::research_history::JobRow;
use crate::{Result, immediate};

const LEASE_MS: i64 = 5 * 60 * 1000;
const UNRESOLVED: &str = "('queued','claimed','running','awaiting_review')";
pub const DEFAULT_MAX_ATTEMPTS: i64 = 3;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct WorkRow {
    pub id: String,
    pub group_id: String,
    pub kind: String,
    pub album_id: String,
    pub library_epoch: String,
    pub base_revision: String,
    pub state: String,
    pub revision: i64,
    pub input_json: String,
    pub input_digest: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub available_at: i64,
    pub principal_id: Option<String>,
    #[serde(skip)]
    pub lease_token_hash: Option<String>,
    pub lease_expires_at: Option<i64>,
    pub claim_generation: i64,
    pub attempts: i64,
    pub max_attempts: i64,
    pub last_error: Option<String>,
    pub result_id: Option<String>,
    pub legacy_job_id: Option<String>,
    pub review_reserved: bool,
    /// The bulk run that made the request (`work_batches.id`); set at insert,
    /// never changed. Absent from answers saved before v24.
    #[serde(default)]
    pub batch_id: Option<String>,
}

pub(crate) fn work(row: &Row<'_>) -> rusqlite::Result<WorkRow> {
    Ok(WorkRow {
        id: row.get("id")?,
        group_id: row.get("group_id")?,
        kind: row.get("kind")?,
        album_id: row.get("album_id")?,
        library_epoch: row.get("library_epoch")?,
        base_revision: row.get("base_revision")?,
        state: row.get("state")?,
        revision: row.get("revision")?,
        input_json: row.get("input_json")?,
        input_digest: row.get("input_digest")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        available_at: row.get("available_at")?,
        principal_id: row.get("principal_id")?,
        lease_token_hash: row.get("lease_token_hash")?,
        lease_expires_at: row.get("lease_expires_at")?,
        claim_generation: row.get("claim_generation")?,
        attempts: row.get("attempts")?,
        max_attempts: row.get("max_attempts")?,
        last_error: row.get("last_error")?,
        result_id: row.get("result_id")?,
        legacy_job_id: row.get("legacy_job_id")?,
        review_reserved: row.get("review_reserved")?,
        batch_id: row.get("batch_id")?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultRow {
    pub id: String,
    pub work_id: String,
    pub input_digest: String,
    pub digest: String,
    pub result_json: String,
    pub validation: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotFound,
    AlreadyClaimed,
    LeaseExpired,
    StaleGeneration,
    StaleContext,
    InvalidResult,
    PolicyDenied,
    RateLimited,
    IdempotencyConflict,
}

pub type QueueResult<T> = Result<std::result::Result<T, Refusal>>;

pub struct NewWork<'a> {
    pub id: &'a str,
    pub group_id: &'a str,
    pub kind: &'a str,
    pub album_id: &'a str,
    pub base_revision: &'a str,
    pub input_json: &'a str,
    pub input_digest: &'a str,
    pub max_attempts: i64,
}

pub struct List<'a> {
    pub principal_id: &'a str,
    pub state: Option<&'a str>,
    pub kind: Option<&'a str>,
    /// Only the items of this batch (an unknown batch lists nothing).
    pub batch_id: Option<&'a str>,
    pub after: Option<&'a str>,
    pub limit: i64,
}

pub fn epoch(conn: &Connection) -> Result<String> {
    Ok(conn.query_row(
        "SELECT epoch FROM library_epoch WHERE singleton=1",
        [],
        |r| r.get(0),
    )?)
}

pub(crate) fn uuid(conn: &Connection) -> Result<String> {
    Ok(conn.query_row(
        "SELECT lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) ||          '-4' || substr(hex(randomblob(2)),2) || '-' ||          substr('89ab', (random() & 3) + 1, 1) || substr(hex(randomblob(2)),2) || '-' ||          hex(randomblob(6)))",
        [],
        |r| r.get(0),
    )?)
}

pub(crate) fn migrate_legacy(tx: &Transaction<'_>) -> Result<()> {
    let epoch = uuid(tx)?;
    tx.execute(
        "INSERT INTO library_epoch(singleton, epoch) VALUES (1, ?1)",
        [&epoch],
    )?;
    let jobs: Vec<JobRow> = {
        let mut stmt = tx.prepare("SELECT * FROM ai_jobs ORDER BY created_at, id")?;
        stmt.query_map([], JobRow::from_row)?
            .collect::<rusqlite::Result<_>>()?
    };
    for job in &jobs {
        link_job(tx, &epoch, job)?;
    }
    Ok(())
}

/// The requests one old job maps to, in `epoch`: one per kind its type
/// names (`metadata+cover` makes two in one group), each carrying the old
/// job's id in `legacy_job_id`, its state mapped from the old status and its
/// times from the old ISO text. A row of a type no kind matches makes none
/// (it stays a history-only record). The v21 -> v22 step calls it for every
/// old row in a new epoch; v23 -> v24 for each old row that has no request yet,
/// in the epoch already there.
pub(crate) fn link_job(tx: &Connection, epoch: &str, job: &JobRow) -> Result<()> {
    let legacy = job.id.as_str();
    let kinds: &[&str] = match job.job_type.as_str() {
        "metadata" => &["metadata.identify"],
        "metadata+cover" => &["metadata.identify", "cover.research"],
        "cover" => &["cover.research"],
        _ => return Ok(()),
    };
    let (state, error) = match (job.status.as_str(), job.acted_on_action.as_deref()) {
        ("queued" | "running", _) => ("queued", None),
        ("completed", _) => ("awaiting_review", Some("legacy_result_unconverted")),
        ("failed", _) => ("failed", job.error.as_deref()),
        ("acted_on", Some("applied")) => ("applied", None),
        ("acted_on", _) => ("discarded", None),
        _ => ("failed", Some("legacy_state_unsupported")),
    };
    // The same expressions the v22 step read the old row with, so a time
    // SQLite cannot parse still becomes 0.
    let (created, updated): (i64, i64) = tx.query_row(
        "SELECT COALESCE(CAST(unixepoch(?1, 'subsec') * 1000 AS INTEGER),0),
                COALESCE(CAST(unixepoch(COALESCE(?2,?3,?4,?1), 'subsec') * 1000 AS INTEGER),0)",
        params![
            job.created_at,
            job.acted_on_at,
            job.completed_at,
            job.started_at
        ],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let group = uuid(tx)?;
    for kind in kinds {
        let id = uuid(tx)?;
        // Hydrated by the app from current album data before delegation.
        // Raw legacy context stays in the old job's history record.
        let digest = format!("legacy:{legacy}:{kind}");
        tx.execute(
            "INSERT INTO delegated_work
                 (id,group_id,kind,album_id,library_epoch,base_revision,state,input_json,
                  input_digest,created_at,updated_at,available_at,max_attempts,last_error,legacy_job_id)
             VALUES (?1,?2,?3,?4,?5,'',?6,'{}',?7,?8,?9,?9,?10,?11,?12)",
            params![id,group,kind,job.album_id,epoch,state,digest,created,updated,DEFAULT_MAX_ATTEMPTS,error,legacy],
        )?;
        record_audit(tx, epoch, Some(&id), None, "migrated", updated)?;
    }
    Ok(())
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<WorkRow>> {
    Ok(conn
        .query_row("SELECT * FROM delegated_work WHERE id=?1", [id], work)
        .optional()?)
}

pub fn visible(row: &WorkRow, principal: &str) -> bool {
    (!row.base_revision.is_empty() && row.state == "queued")
        || row.principal_id.as_deref() == Some(principal)
}

pub fn list(conn: &Connection, filter: List<'_>) -> Result<Vec<WorkRow>> {
    let mut stmt = conn.prepare(
        "SELECT * FROM delegated_work
         WHERE library_epoch = (SELECT epoch FROM library_epoch WHERE singleton=1)
           AND ((state='queued' AND base_revision <> '') OR principal_id=?1)
           AND (?2 IS NULL OR state=?2) AND (?3 IS NULL OR kind=?3) AND (?4 IS NULL OR id>?4)
           AND (?6 IS NULL OR batch_id=?6)
         ORDER BY id LIMIT ?5",
    )?;
    let rows = stmt.query_map(
        params![
            filter.principal_id,
            filter.state,
            filter.kind,
            filter.after,
            filter.limit.clamp(1, 101),
            filter.batch_id
        ],
        work,
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The latest claim a principal made: when it started and which work.
pub fn last_claim_of(conn: &Connection, principal: &str) -> Result<Option<(i64, String)>> {
    Ok(conn
        .query_row(
            "SELECT started_at, work_id FROM work_attempts WHERE principal_id=?1
             ORDER BY started_at DESC, generation DESC LIMIT 1",
            [principal],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// One row of the desktop's delegated-work list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopItem {
    pub row: WorkRow,
    /// The holder's pairing name while the work is claimed or running.
    pub holder: Option<String>,
    pub last_heartbeat_at: Option<i64>,
    /// When the current claim was made; only while held.
    pub claimed_at: Option<i64>,
    /// The stored result's `outcome`, only while it awaits review.
    pub outcome: Option<String>,
    /// How the latest attempt ended, when one did.
    pub last_ended: Option<String>,
    /// The origin of the item's batch.
    pub batch_origin: Option<BatchOrigin>,
    /// The scan of an after-scan batch.
    pub scan_id: Option<String>,
}

/// What both desktop lists read of an item, in one statement.
const DESKTOP_SELECT: &str = "SELECT w.*, p.name AS holder_name, a.last_heartbeat_at AS heartbeat,
            a.started_at AS claimed_at, json_extract(r.result_json, '$.outcome') AS outcome,
            (SELECT e.terminal_reason FROM work_attempts e WHERE e.work_id=w.id
              ORDER BY e.generation DESC LIMIT 1) AS last_ended,
            b.origin AS batch_origin, b.scan_id AS batch_scan
     FROM delegated_work w
     LEFT JOIN agent_pairings p ON p.id=w.principal_id AND w.state IN ('claimed','running')
     LEFT JOIN work_attempts a ON a.work_id=w.id AND a.generation=w.claim_generation
          AND w.state IN ('claimed','running')
     LEFT JOIN work_results r ON r.id=w.result_id AND w.state='awaiting_review'
     LEFT JOIN work_batches b ON b.id=w.batch_id";

fn desktop_item(r: &Row<'_>) -> rusqlite::Result<DesktopItem> {
    let scan_id: Option<String> = r.get("batch_scan")?;
    let batch_origin = r
        .get::<_, Option<String>>("batch_origin")?
        .map(|o| read_origin(0, &o, scan_id.as_deref()))
        .transpose()?;
    Ok(DesktopItem {
        row: work(r)?,
        holder: r.get("holder_name")?,
        last_heartbeat_at: r.get("heartbeat")?,
        claimed_at: r.get("claimed_at")?,
        outcome: r.get("outcome")?,
        last_ended: r.get("last_ended")?,
        batch_origin,
        scan_id,
    })
}

/// The six states the desktop lists for the current library epoch, held work
/// first, newest first within a state. Missing albums are listed too: the
/// list reads rows and touches no file.
pub fn desktop_items(conn: &Connection) -> Result<Vec<DesktopItem>> {
    let mut stmt = conn.prepare(&format!(
        "{DESKTOP_SELECT}
         WHERE w.library_epoch=(SELECT epoch FROM library_epoch WHERE singleton=1)
           AND w.state IN ('queued','claimed','running','awaiting_review','failed','cancelled')
         ORDER BY CASE w.state WHEN 'running' THEN 0 WHEN 'claimed' THEN 1 WHEN 'queued' THEN 2
                  WHEN 'awaiting_review' THEN 3 WHEN 'failed' THEN 4 ELSE 5 END,
                  w.created_at DESC, w.id",
    ))?;
    let rows = stmt.query_map([], desktop_item)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn desktop_list(conn: &Connection) -> Result<Vec<WorkRow>> {
    let mut stmt = conn.prepare("SELECT * FROM delegated_work ORDER BY created_at DESC, id")?;
    let rows = stmt.query_map([], work)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// One unresolved research request, as the album-level refusals (merge,
/// multi-disc conversion and gather) name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unresolved {
    pub album_id: String,
    /// The id the desktop's job routes answer to.
    pub group_id: String,
    pub kind: String,
    pub state: String,
    /// The old job vocabulary the refusals keep: `queued`; `running` for
    /// claimed or running; `completed` for awaiting review.
    pub status: String,
}

/// The unresolved requests (queued, claimed, running, awaiting review) of the
/// current epoch whose album is one of `album_ids`, by album, oldest first.
/// The one predicate a merge or a conversion refuses on: a request made for
/// one album id is about that folder and those files. Only the current epoch
/// can hold an unresolved request (an epoch rotation cancels the rest).
pub fn unresolved_for_albums(conn: &Connection, album_ids: &[&str]) -> Result<Vec<Unresolved>> {
    if album_ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids = serde_json::to_string(album_ids).expect("strings serialize");
    let mut stmt = conn.prepare(&format!(
        "SELECT album_id, group_id, kind, state,
                CASE state WHEN 'queued' THEN 'queued'
                           WHEN 'awaiting_review' THEN 'completed'
                           ELSE 'running' END
         FROM delegated_work
         WHERE library_epoch=(SELECT epoch FROM library_epoch WHERE singleton=1)
           AND state IN {UNRESOLVED}
           AND album_id IN (SELECT value FROM json_each(?1))
         ORDER BY album_id, created_at, id"
    ))?;
    let rows = stmt.query_map([ids], |r| {
        Ok(Unresolved {
            album_id: r.get(0)?,
            group_id: r.get(1)?,
            kind: r.get(2)?,
            state: r.get(3)?,
            status: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Pending migration candidates for the present album snapshots of the
/// currently configured library. Page by work id instead of loading history.
pub fn legacy_candidates(conn: &Connection, library: &str, after: &str) -> Result<Vec<WorkRow>> {
    let mut stmt = conn.prepare(
        "SELECT w.* FROM delegated_work AS w
         WHERE w.library_epoch=(SELECT epoch FROM library_epoch WHERE singleton=1)
           AND w.id>?2 AND w.legacy_job_id IS NOT NULL
           AND ((w.base_revision='' AND w.state IN ('queued','awaiting_review','failed'))
                OR (w.state='awaiting_review' AND w.result_id IS NULL
                    AND w.last_error='legacy_result_unconverted'))
           AND EXISTS (SELECT 1 FROM albums AS a
                       WHERE a.id=w.album_id AND a.library_path=?1 AND a.missing_since IS NULL)
         ORDER BY w.id LIMIT 64",
    )?;
    let rows = stmt.query_map(params![library, after], work)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn result(conn: &Connection, id: &str) -> Result<Option<ResultRow>> {
    Ok(conn
        .query_row(
            "SELECT id, work_id, input_digest, digest, result_json, validation, created_at
         FROM work_results WHERE id=?1",
            [id],
            |r| {
                Ok(ResultRow {
                    id: r.get(0)?,
                    work_id: r.get(1)?,
                    input_digest: r.get(2)?,
                    digest: r.get(3)?,
                    result_json: r.get(4)?,
                    validation: r.get(5)?,
                    created_at: r.get(6)?,
                })
            },
        )
        .optional()?)
}

/// A group id remains usable if the requested children were combined into
/// another review after the caller originally opened it.
pub fn resolve_group(conn: &Connection, id: &str) -> Result<String> {
    Ok(conn
        .query_row(
            "SELECT group_id FROM work_group_aliases WHERE old_group_id=?1",
            [id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_else(|| id.to_owned()))
}

pub fn enqueue(conn: &Connection, work: &[NewWork<'_>], now: i64) -> Result<Vec<WorkRow>> {
    let tx = immediate(conn)?;
    let rows = enqueue_in(&tx, work, now)?;
    tx.commit()?;
    Ok(rows)
}

/// What made a batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatchOrigin {
    /// A check's Fix all.
    #[default]
    FixAll,
    /// Research all unresolved albums (spec 015).
    ResearchAll,
    /// The research after a scan (spec 019).
    AfterScan,
}

impl BatchOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FixAll => "fix_all",
            Self::ResearchAll => "research_all",
            Self::AfterScan => "after_scan",
        }
    }

    /// The value of the `origin` column: a batch of a scan is told apart by
    /// its `scan_id` (`research_v29.sql`).
    fn stored(self) -> &'static str {
        match self {
            Self::FixAll => "fix_all",
            Self::ResearchAll | Self::AfterScan => "research_all",
        }
    }

    /// What the two columns say; `None` for an origin this build does not
    /// know.
    fn parse(origin: &str, scan_id: Option<&str>) -> Option<Self> {
        match (origin, scan_id) {
            (_, Some(_)) => Some(Self::AfterScan),
            ("fix_all", None) => Some(Self::FixAll),
            ("research_all", None) => Some(Self::ResearchAll),
            _ => None,
        }
    }
}

/// [`BatchOrigin::parse`] for a row being read.
fn read_origin(
    column: usize,
    origin: &str,
    scan_id: Option<&str>,
) -> rusqlite::Result<BatchOrigin> {
    BatchOrigin::parse(origin, scan_id).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            format!("unknown batch origin {origin:?}").into(),
        )
    })
}

/// The bulk run a request belongs to: its `work_batches` row is created by
/// the transaction of the run's first request, so a run that makes no request
/// makes no batch.
#[derive(Clone, Copy, Debug)]
pub struct NewBatch<'a> {
    pub id: &'a str,
    pub origin: BatchOrigin,
    /// The check of a [`BatchOrigin::FixAll`] batch.
    pub check_id: Option<&'a str>,
    /// The scan of a [`BatchOrigin::AfterScan`] batch.
    pub scan_id: Option<&'a str>,
    /// When the run started, ms.
    pub started_at: i64,
}

pub fn enqueue_in(tx: &Transaction<'_>, items: &[NewWork<'_>], now: i64) -> Result<Vec<WorkRow>> {
    enqueue_items(tx, items, None, now)
}

/// [`enqueue_in`] for a bulk run: each request it inserts carries `batch.id`
/// (an existing unresolved request it returns keeps its own batch, if any).
/// Creates the batch row on the first call (`INSERT OR IGNORE`); a batch of
/// another library epoch is refused, writing nothing.
pub fn enqueue_batched_in(
    tx: &Transaction<'_>,
    items: &[NewWork<'_>],
    batch: &NewBatch<'_>,
    now: i64,
) -> Result<Vec<WorkRow>> {
    enqueue_items(tx, items, Some(batch), now)
}

/// [`enqueue_batched_in`] in its own transaction.
pub fn enqueue_batched(
    conn: &Connection,
    items: &[NewWork<'_>],
    batch: &NewBatch<'_>,
    now: i64,
) -> Result<Vec<WorkRow>> {
    let tx = immediate(conn)?;
    let rows = enqueue_batched_in(&tx, items, batch, now)?;
    tx.commit()?;
    Ok(rows)
}

/// Creates the batch row unless it is there; a batch of another library
/// epoch is refused.
fn insert_batch(tx: &Transaction<'_>, epoch: &str, batch: &NewBatch<'_>) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO work_batches(id,library_epoch,check_id,started_at,origin,scan_id)
         VALUES (?1,?2,?3,?4,?5,?6)",
        params![
            batch.id,
            epoch,
            batch.check_id.unwrap_or(""),
            batch.started_at,
            batch.origin.stored(),
            batch.scan_id
        ],
    )?;
    let owner: String = tx.query_row(
        "SELECT library_epoch FROM work_batches WHERE id=?1",
        [batch.id],
        |r| r.get(0),
    )?;
    if owner != epoch {
        return Err(crate::Error::ForeignBatch(batch.id.to_owned()));
    }
    Ok(())
}

/// What [`enqueue_new`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inserted {
    Queued,
    /// An unresolved request for the album and kind is there; it is left as it
    /// is, its batch, hint and group included.
    AlreadyRequested,
    /// The library is not the one of `epoch` any more; nothing was written.
    OtherEpoch,
}

/// One request of a research-all run, in its own immediate transaction: it is
/// inserted unless the album has an unresolved request of its kind, so two
/// confirmations at once cannot both insert. The batch row is made by the
/// run's first insert.
pub fn enqueue_new(
    conn: &Connection,
    item: &NewWork<'_>,
    batch: &NewBatch<'_>,
    expected_epoch: &str,
    attempt_digest: Option<&str>,
    question_digest: Option<&str>,
    now: i64,
) -> Result<Inserted> {
    let tx = immediate(conn)?;
    let epoch = epoch(&tx)?;
    if epoch != expected_epoch {
        return Ok(Inserted::OtherEpoch);
    }
    let unresolved: bool = tx.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM delegated_work
             WHERE library_epoch=?1 AND album_id=?2 AND kind=?3 AND state IN {UNRESOLVED})"
        ),
        params![epoch, item.album_id, item.kind],
        |r| r.get(0),
    )?;
    if unresolved {
        return Ok(Inserted::AlreadyRequested);
    }
    insert_batch(&tx, &epoch, batch)?;
    insert_queued(&tx, &epoch, item, batch.id, attempt_digest, now)?;
    if let Some(digest) = question_digest {
        set_question_digest(&tx, item.id, digest)?;
    }
    tx.commit()?;
    Ok(Inserted::Queued)
}

/// The digests a request of a scan's research is made and compared by.
#[derive(Clone, Copy, Debug)]
pub struct Digests<'a> {
    /// The album's facts and rejected groups.
    pub attempt: Option<&'a str>,
    /// Those and the stored match.
    pub question: &'a str,
}

/// What [`enqueue_once`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Once {
    Queued,
    /// The batch has asked this album this kind already: a restarted run.
    ThisBatch,
    /// The question was asked before, or a request for it is open.
    AlreadyAsked,
    /// The library is not the one of `epoch` any more.
    OtherEpoch,
    /// The scan has no owed row any more.
    NotOwed,
}

/// One request of the research after a scan, in its own immediate
/// transaction, which also raises the scan's `queued` count. `batch` names
/// the scan. Nothing is written unless the answer is [`Once::Queued`].
///
/// The question (album and kind) is not asked when a request of it was made
/// from the same inputs, in any state and any epoch: by `question_digest`, or
/// by `attempt_digest` where a request has none. A request made before a rule
/// confirmed the album's release, from these inputs, is the same question
/// (spec 020). Nor while a request of the
/// kind (for metadata, of either metadata kind) is open.
pub fn enqueue_once(
    conn: &Connection,
    item: &NewWork<'_>,
    batch: &NewBatch<'_>,
    expected_epoch: &str,
    digests: Digests<'_>,
    now: i64,
) -> Result<Once> {
    let tx = immediate(conn)?;
    let epoch = epoch(&tx)?;
    if epoch != expected_epoch {
        return Ok(Once::OtherEpoch);
    }
    let exists = |sql: &str, params: &[&dyn rusqlite::ToSql]| -> Result<bool> {
        Ok(tx.query_row(&format!("SELECT EXISTS({sql})"), params, |r| r.get(0))?)
    };
    let Some(scan_id) = batch.scan_id else {
        return Ok(Once::NotOwed);
    };
    if !exists(
        "SELECT 1 FROM scan_dispatches WHERE scan_id=?1 AND state='owed'",
        &[&scan_id],
    )? {
        return Ok(Once::NotOwed);
    }
    if exists(
        "SELECT 1 FROM delegated_work WHERE album_id=?1 AND kind=?2 AND batch_id=?3",
        &[&item.album_id, &item.kind, &batch.id],
    )? {
        return Ok(Once::ThisBatch);
    }
    let asked = exists(
        "SELECT 1 FROM delegated_work WHERE album_id=?1 AND kind=?2
           AND (question_digest=?3 OR (question_digest IS NULL AND attempt_digest=?4)
             OR (attempt_digest=?4 AND question_digest=
                 (SELECT prior_question_digest FROM release_confirmations WHERE album_id=?1)))",
        &[
            &item.album_id,
            &item.kind,
            &digests.question,
            &digests.attempt,
        ],
    )?;
    let open = exists(
        &format!(
            "SELECT 1 FROM delegated_work WHERE library_epoch=?1 AND album_id=?2
               AND (kind=?3 OR (kind LIKE 'metadata.%' AND ?3 LIKE 'metadata.%'))
               AND state IN {UNRESOLVED}"
        ),
        &[&epoch, &item.album_id, &item.kind],
    )?;
    if asked || open {
        return Ok(Once::AlreadyAsked);
    }
    insert_batch(&tx, &epoch, batch)?;
    insert_queued(&tx, &epoch, item, batch.id, digests.attempt, now)?;
    set_question_digest(&tx, item.id, digests.question)?;
    let at = crate::backup::iso_seconds(
        std::time::UNIX_EPOCH + std::time::Duration::from_millis(now.max(0) as u64),
    );
    crate::scan_dispatches::add_queued(&tx, scan_id, &at)?;
    tx.commit()?;
    Ok(Once::Queued)
}

/// One queued request of a bulk run, with its audit, outbox and event rows.
fn insert_queued(
    tx: &Transaction<'_>,
    epoch: &str,
    item: &NewWork<'_>,
    batch_id: &str,
    attempt_digest: Option<&str>,
    now: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO delegated_work
           (id,group_id,kind,album_id,library_epoch,base_revision,state,input_json,input_digest,
            created_at,updated_at,available_at,max_attempts,batch_id,attempt_digest)
         VALUES (?1,?2,?3,?4,?5,?6,'queued',?7,?8,?9,?9,?9,?10,?11,?12)",
        params![
            item.id,
            item.group_id,
            item.kind,
            item.album_id,
            epoch,
            item.base_revision,
            item.input_json,
            item.input_digest,
            now,
            item.max_attempts,
            batch_id,
            attempt_digest
        ],
    )?;
    record_change(tx, epoch, Some(item.id), None, "queued", now)?;
    Ok(())
}

/// Cancel the queued requests of the current epoch that were made after a
/// scan (of `scan_id`, or of every scan); returns how many. Claimed, running
/// and answered requests are left as they are.
pub fn cancel_waiting_after_scan(
    conn: &Connection,
    scan_id: Option<&str>,
    now: i64,
) -> Result<usize> {
    let tx = immediate(conn)?;
    let rows: Vec<WorkRow> = {
        let mut stmt = tx.prepare(
            "SELECT w.* FROM delegated_work w JOIN work_batches b ON b.id = w.batch_id
             WHERE w.state = 'queued' AND b.scan_id IS NOT NULL
               AND (?1 IS NULL OR b.scan_id = ?1)
               AND w.library_epoch = (SELECT epoch FROM library_epoch WHERE singleton=1)
             ORDER BY w.created_at, w.id",
        )?;
        stmt.query_map([scan_id], work)?
            .collect::<rusqlite::Result<_>>()?
    };
    let cancelled = cancel_rows_in(&tx, &rows, now)?;
    tx.commit()?;
    Ok(cancelled)
}

/// Stores the digest of the facts and stored match a request was made from.
pub fn set_question_digest(tx: &Connection, work_id: &str, digest: &str) -> Result<()> {
    tx.execute(
        "UPDATE delegated_work SET question_digest=?2 WHERE id=?1",
        params![work_id, digest],
    )?;
    Ok(())
}

/// The albums and kinds a batch has asked about, in any state.
pub fn asked_in_batch(conn: &Connection, batch_id: &str) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare("SELECT album_id, kind FROM delegated_work WHERE batch_id=?1")?;
    let rows = stmt.query_map([batch_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Stores the digest of the facts a request was made against.
pub fn set_attempt_digest(tx: &Connection, work_id: &str, digest: &str) -> Result<()> {
    tx.execute(
        "UPDATE delegated_work SET attempt_digest=?2 WHERE id=?1",
        params![work_id, digest],
    )?;
    Ok(())
}

fn enqueue_items(
    tx: &Transaction<'_>,
    items: &[NewWork<'_>],
    batch: Option<&NewBatch<'_>>,
    now: i64,
) -> Result<Vec<WorkRow>> {
    let epoch = epoch(tx)?;
    if let Some(batch) = batch {
        insert_batch(tx, &epoch, batch)?;
    }
    let find = format!(
        "SELECT * FROM delegated_work WHERE library_epoch=?1 AND album_id=?2 AND kind=?3
          AND state IN {UNRESOLVED} AND (input_digest=?4 OR base_revision='')
         ORDER BY created_at, id LIMIT 1",
    );
    let mut rows: Vec<Option<WorkRow>> = items
        .iter()
        .map(|item| {
            Ok(tx
                .query_row(
                    &find,
                    params![epoch, item.album_id, item.kind, item.input_digest],
                    work,
                )
                .optional()?)
        })
        .collect::<Result<_>>()?;
    // When a combined request overlaps older single-kind requests, keep
    // their work IDs and leases and consolidate them under the oldest card.
    let group = rows
        .iter()
        .flatten()
        .min_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)))
        .map(|row| row.group_id.clone());
    for (item, row) in items.iter().zip(&mut rows) {
        let group = group.as_deref().unwrap_or(item.group_id);
        if let Some(existing) = row {
            if existing.group_id != group {
                let old_group = std::mem::replace(&mut existing.group_id, group.to_owned());
                tx.execute(
                    "UPDATE delegated_work SET group_id=?2 WHERE id=?1",
                    params![existing.id, group],
                )?;
                record_change(tx, &epoch, Some(&existing.id), None, "grouped", now)?;
                let remains: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM delegated_work WHERE group_id=?1)",
                    [&old_group],
                    |r| r.get(0),
                )?;
                if !remains {
                    tx.execute(
                        "UPDATE work_group_aliases SET group_id=?2 WHERE group_id=?1",
                        params![old_group, group],
                    )?;
                    tx.execute(
                        "INSERT INTO work_group_aliases(old_group_id,group_id) VALUES (?1,?2)",
                        params![old_group, group],
                    )?;
                }
            }
            continue;
        }
        let inserted = tx.query_row(
            "INSERT INTO delegated_work
               (id,group_id,kind,album_id,library_epoch,base_revision,state,input_json,input_digest,
                created_at,updated_at,available_at,max_attempts,batch_id)
             VALUES (?1,?2,?3,?4,?5,?6,'queued',?7,?8,?9,?9,?9,?10,?11) RETURNING *",
            params![
                item.id,
                group,
                item.kind,
                item.album_id,
                epoch,
                item.base_revision,
                item.input_json,
                item.input_digest,
                now,
                item.max_attempts,
                batch.map(|b| b.id)
            ],
            work,
        )?;
        record_change(tx, &epoch, Some(item.id), None, "queued", now)?;
        *row = Some(inserted);
    }
    Ok(rows.into_iter().flatten().collect())
}

pub fn hydrate_legacy(
    conn: &Connection,
    id: &str,
    base_revision: &str,
    input_json: &str,
    input_digest: &str,
    now: i64,
) -> Result<bool> {
    let tx = immediate(conn)?;
    let updated = tx.execute(
        "UPDATE OR IGNORE delegated_work SET base_revision=?2, input_json=?3, input_digest=?4,
         updated_at=?5, revision=revision+1 WHERE id=?1 AND base_revision='' AND legacy_job_id IS NOT NULL
         AND state IN ('queued','awaiting_review','failed')
         AND library_epoch=(SELECT epoch FROM library_epoch WHERE singleton=1)",
        params![id,base_revision,input_json,input_digest,now],
    )? != 0;
    if updated {
        record_change(&tx, &epoch(&tx)?, Some(id), None, "legacy_hydrated", now)?;
    }
    tx.commit()?;
    Ok(updated)
}

/// The queued requests of `album_id` in the current epoch, oldest first.
pub fn queued_for_album(conn: &Connection, album_id: &str) -> Result<Vec<WorkRow>> {
    let mut stmt = conn.prepare(
        "SELECT * FROM delegated_work WHERE album_id=?1 AND state='queued'
           AND library_epoch=(SELECT epoch FROM library_epoch WHERE singleton=1)
         ORDER BY created_at, id",
    )?;
    let rows = stmt.query_map([album_id], work)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The albums of queued requests that an attempt gave back and whose context
/// names another album id: held while their album was renamed, they were not
/// derived again with the queued ones.
pub fn returned_under_old_id(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT album_id FROM delegated_work WHERE state='queued'
           AND claim_generation>0 AND base_revision<>'' AND json_valid(input_json)
           AND json_extract(input_json,'$.albumId')<>album_id
           AND library_epoch=(SELECT epoch FROM library_epoch WHERE singleton=1)",
    )?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Writes a queued request's context derived again from its album as it is
/// now (after the album's id or path changed, the old `base_revision` would
/// refuse every claim as stale). Only a request still queued in the current
/// epoch changes; its revision goes up and the change is recorded in the
/// same transaction. `false` when nothing changed, including when another
/// unresolved request of the album already has that input (`OR IGNORE`).
pub fn rederive_queued(
    conn: &Connection,
    id: &str,
    base_revision: &str,
    input_json: &str,
    input_digest: &str,
    now: i64,
) -> Result<bool> {
    let tx = immediate(conn)?;
    let updated = tx.execute(
        "UPDATE OR IGNORE delegated_work SET base_revision=?2, input_json=?3, input_digest=?4,
         updated_at=?5, revision=revision+1 WHERE id=?1 AND state='queued'
         AND library_epoch=(SELECT epoch FROM library_epoch WHERE singleton=1)
         AND (base_revision<>?2 OR input_json<>?3 OR input_digest<>?4)",
        params![id, base_revision, input_json, input_digest, now],
    )? != 0;
    if updated {
        record_change(&tx, &epoch(&tx)?, Some(id), None, "rederived", now)?;
    }
    tx.commit()?;
    Ok(updated)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboxRow {
    pub sequence: i64,
    pub library_epoch: String,
    pub work_id: Option<String>,
    pub operation_id: Option<String>,
    /// The change is one of the attempts to find a cover that no-cover-art
    /// reads: a cover request ended or is asked again, or a request or an old
    /// job's record was removed. No other change of research is an input of a
    /// check (`musaic-checks`' `inputs`).
    pub cover_attempts: bool,
}

/// Audit and notification only; no event-history row. The v21 -> v22 step
/// uses it because the history tables do not exist yet at that point.
pub(crate) fn record_audit(
    conn: &Connection,
    epoch: &str,
    work_id: Option<&str>,
    operation_id: Option<&str>,
    transition: &str,
    now: i64,
) -> Result<i64> {
    let sequence: i64 = conn.query_row(
        "INSERT INTO delegation_audit(library_epoch,work_id,operation_id,transition,recorded_at)
         VALUES (?1,?2,?3,?4,?5) RETURNING sequence",
        params![epoch, work_id, operation_id, transition, now],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT INTO delegation_outbox(sequence,library_epoch,work_id,operation_id) VALUES (?1,?2,?3,?4)",
        params![sequence,epoch,work_id,operation_id],
    )?;
    Ok(sequence)
}

/// Commit the audit row, the notification reference and, when a work item is
/// new or its stored state differs from the one its last event reported, one
/// event-history row. All of it is in the caller's transaction, so a change
/// and its event are never apart (FR-015). A change that leaves the state as
/// it was (a renewal, a repeated progress report, a regrouping) writes no
/// event. The event names the work's state and revision as stored now, so
/// callers record after the update.
pub fn record_change(
    conn: &Connection,
    epoch: &str,
    work_id: Option<&str>,
    operation_id: Option<&str>,
    transition: &str,
    now: i64,
) -> Result<()> {
    let sequence = record_audit(conn, epoch, work_id, operation_id, transition, now)?;
    if let Some(id) = work_id {
        crate::delegation_events::record(conn, sequence, epoch, id, now)?;
    }
    Ok(())
}

pub fn outbox(conn: &Connection, limit: i64) -> Result<Vec<OutboxRow>> {
    // The event-history row of the same sequence says what the request was
    // and became; one is written for each change of state. What was removed
    // has none, and is taken as a cover request.
    let mut stmt = conn.prepare(
        "SELECT o.sequence,o.library_epoch,o.work_id,o.operation_id,
                a.transition='cleared' OR (e.kind IS 'cover.research'
                    AND (e.state IN ('failed','applied','discarded') OR a.transition='retried'))
         FROM delegation_outbox o
         JOIN delegation_audit a ON a.sequence=o.sequence
         LEFT JOIN delegation_events e ON e.sequence=o.sequence
         WHERE o.library_epoch=(SELECT epoch FROM library_epoch WHERE singleton=1)
         ORDER BY o.sequence LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |r| {
        Ok(OutboxRow {
            sequence: r.get(0)?,
            library_epoch: r.get(1)?,
            work_id: r.get(2)?,
            operation_id: r.get(3)?,
            cover_attempts: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn ack_outbox(conn: &Connection, row_epoch: &str, through: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM delegation_outbox WHERE library_epoch=?1 AND sequence<=?2",
        params![row_epoch, through],
    )?;
    Ok(())
}

pub struct Claim<'a> {
    pub work_id: &'a str,
    pub principal_id: &'a str,
    pub idempotency_key: &'a str,
    pub request_digest: &'a str,
    pub lease_token_hash: &'a str,
    pub now: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ClaimRow {
    pub work_id: String,
    pub claim_generation: i64,
    pub lease_expires_at: i64,
    pub input_digest: String,
}

#[derive(Clone, Copy)]
pub struct Lease<'a> {
    pub work_id: &'a str,
    pub principal_id: &'a str,
    pub claim_generation: i64,
    pub lease_token_hash: &'a str,
    pub now: i64,
}

pub struct Progress<'a> {
    pub sequence: i64,
    pub stage: &'a str,
    pub completed: Option<i64>,
    pub total: Option<i64>,
    pub message: Option<&'a str>,
}

pub struct Completion<'a> {
    pub key: &'a str,
    pub request_digest: &'a str,
    pub input_digest: &'a str,
    pub id: &'a str,
    pub digest: &'a str,
    pub result_json: &'a str,
    pub validation: &'a str,
}

fn replay<T: DeserializeOwned>(
    conn: &Connection,
    principal: &str,
    operation: &str,
    key: &str,
    digest: &str,
) -> QueueResult<Option<T>> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT request_digest,response_json FROM work_replays
         WHERE library_epoch=(SELECT epoch FROM library_epoch WHERE singleton=1)
           AND principal_id=?1 AND operation=?2 AND replay_key=?3",
            params![principal, operation, key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match row {
        Some((saved, _)) if saved != digest => Ok(Err(Refusal::IdempotencyConflict)),
        Some((_, response)) => Ok(Ok(Some(serde_json::from_str(&response).map_err(
            |error| {
                rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            },
        )?))),
        None => Ok(Ok(None)),
    }
}

fn save_replay(
    tx: &Transaction<'_>,
    principal: &str,
    operation: &str,
    key: &str,
    digest: &str,
    response: &impl Serialize,
) -> Result<()> {
    let response = serde_json::to_string(response)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    tx.execute(
        "INSERT INTO work_replays(library_epoch,principal_id,operation,replay_key,request_digest,response_json)
         VALUES ((SELECT epoch FROM library_epoch WHERE singleton=1),?1,?2,?3,?4,?5)",
        params![principal,operation,key,digest,response],
    )?;
    Ok(())
}

/// What a claim or a completion finds of the album a request is about
/// (spec 017): only a `Changed` one ends the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// The album is as it was asked about.
    Current,
    /// The album was read and its facts are other than those asked about.
    Changed,
    /// The album is Missing or could not be read: nothing can be said.
    Unknown,
}

/// Ends the leased request whose album has changed, when `context` says so.
/// For a completion refused before [`complete_with_context`] ran.
pub fn end_stale(
    conn: &Connection,
    lease: Lease<'_>,
    context: impl FnOnce(&Connection, &WorkRow) -> Result<Context>,
) -> Result<()> {
    let tx = immediate(conn)?;
    if let Ok(row) = leased(&tx, lease)?
        && context(&tx, &row)? == Context::Changed
    {
        cancel_stale(&tx, &row, lease.now)?;
    }
    tx.commit()?;
    Ok(())
}

/// Ends a request whose album is no longer what was asked about.
fn cancel_stale(tx: &Transaction<'_>, row: &WorkRow, now: i64) -> Result<()> {
    finish_attempt(tx, row, "stale_context", now)?;
    tx.execute(
        "UPDATE delegated_work SET state='cancelled', review_reserved=0,revision=revision+1,
           updated_at=?2, lease_token_hash=NULL,lease_expires_at=NULL,last_error='stale_context'
         WHERE id=?1",
        params![row.id, now],
    )?;
    record_change(
        tx,
        &row.library_epoch,
        Some(&row.id),
        None,
        "stale_context",
        now,
    )
}

/// Returns to the queue, or fails when its attempts are spent, everything
/// `principal` holds, in the caller's transaction. The claim generation is
/// raised, so a late reply is refused. Answers how many were released.
pub fn release_held_by(tx: &Transaction<'_>, principal: &str, now: i64) -> Result<usize> {
    let rows = {
        let mut stmt = tx.prepare(
            "SELECT * FROM delegated_work WHERE principal_id=?1 AND state IN ('claimed','running')",
        )?;
        stmt.query_map([principal], work)?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for row in &rows {
        let state = if row.attempts < row.max_attempts {
            "queued"
        } else {
            "failed"
        };
        close_lease(tx, row, "revoked", Some("revoked"), state, 0, now)?;
    }
    Ok(rows.len())
}

pub fn claim_replay(
    conn: &Connection,
    principal: &str,
    key: &str,
    request_digest: &str,
) -> QueueResult<Option<ClaimRow>> {
    replay(conn, principal, "claim", key, request_digest)
}

/// Whether the claimant was removed. Its rights were read before the claim's
/// transaction, and a revoke that committed since has released what it held:
/// it must not take more.
fn revoked(conn: &Connection, principal: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_pairings WHERE id=?1 AND revoked_at IS NOT NULL)",
        [principal],
        |r| r.get(0),
    )?)
}

pub fn claim(conn: &Connection, claim: Claim<'_>) -> QueueResult<ClaimRow> {
    claim_with_context(conn, claim, |_, _| Ok(Context::Current))
}

pub fn claim_with_context(
    conn: &Connection,
    claim: Claim<'_>,
    context_current: impl FnOnce(&Connection, &WorkRow) -> Result<Context>,
) -> QueueResult<ClaimRow> {
    let tx = immediate(conn)?;
    if revoked(&tx, claim.principal_id)? {
        return Ok(Err(Refusal::PolicyDenied));
    }
    match claim_replay(
        &tx,
        claim.principal_id,
        claim.idempotency_key,
        claim.request_digest,
    )? {
        Ok(Some(row)) => return Ok(Ok(row)),
        Err(refusal) => return Ok(Err(refusal)),
        Ok(None) => {}
    }
    expire_in(&tx, Some(claim.work_id), claim.now)?;
    let Some(row) = get(&tx, claim.work_id)? else {
        return Ok(Err(Refusal::NotFound));
    };
    let refusal = match row.state.as_str() {
        "claimed" | "running" => Some(Refusal::AlreadyClaimed),
        "queued" if row.library_epoch != epoch(&tx)? || row.base_revision.is_empty() => {
            Some(Refusal::StaleContext)
        }
        "queued" if row.available_at > claim.now => Some(Refusal::RateLimited),
        "queued" => None,
        _ if row.principal_id.as_deref() == Some(claim.principal_id) => Some(Refusal::PolicyDenied),
        _ => Some(Refusal::NotFound),
    };
    if let Some(refusal) = refusal {
        tx.commit()?;
        return Ok(Err(refusal));
    }
    let context = context_current(&tx, &row)?;
    if context != Context::Current {
        if context == Context::Changed {
            cancel_stale(&tx, &row, claim.now)?;
        }
        tx.commit()?;
        return Ok(Err(Refusal::StaleContext));
    }
    let generation = row.claim_generation + 1;
    let expires = claim.now.saturating_add(LEASE_MS);
    tx.execute(
        "UPDATE delegated_work SET state='claimed', revision=revision+1, updated_at=?2,
            principal_id=?3, lease_token_hash=?4, lease_expires_at=?5, claim_generation=?6,
            attempts=attempts+1, last_error=NULL WHERE id=?1",
        params![
            row.id,
            claim.now,
            claim.principal_id,
            claim.lease_token_hash,
            expires,
            generation
        ],
    )?;
    tx.execute(
        "INSERT INTO work_attempts(work_id,generation,principal_id,lease_token_hash,started_at,expires_at,last_heartbeat_at)
         VALUES (?1,?2,?3,?4,?5,?6,?5)",
        params![row.id,generation,claim.principal_id,claim.lease_token_hash,claim.now,expires],
    )?;
    record_change(
        &tx,
        &row.library_epoch,
        Some(&row.id),
        None,
        "claimed",
        claim.now,
    )?;
    let reply = ClaimRow {
        work_id: row.id,
        claim_generation: generation,
        lease_expires_at: expires,
        input_digest: row.input_digest,
    };
    save_replay(
        &tx,
        claim.principal_id,
        "claim",
        claim.idempotency_key,
        claim.request_digest,
        &reply,
    )?;
    tx.commit()?;
    Ok(Ok(reply))
}

/// What one multi-item claim asks for.
pub struct ClaimMany<'a> {
    pub principal_id: &'a str,
    pub idempotency_key: &'a str,
    pub request_digest: &'a str,
    pub batch_id: Option<&'a str>,
    pub kind: Option<&'a str>,
    /// How many items at most (the tool bounds it to 1..=25).
    pub max: i64,
    pub now: i64,
}

/// The saved answer of a multi-item claim: ids, generations and expiries,
/// never a token (the app derives each token again from the key).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct ClaimManyRow {
    pub claims: Vec<ClaimRow>,
}

pub fn claim_many_replay(
    conn: &Connection,
    principal: &str,
    key: &str,
    request_digest: &str,
) -> QueueResult<Option<ClaimManyRow>> {
    replay(conn, principal, "claim_many", key, request_digest)
}

/// Claims up to `max` eligible items in one IMMEDIATE transaction: current
/// epoch, queued, hydrated, available now, of the batch and kind asked for,
/// oldest first (`created_at, id`). Each is taken with a conditional update,
/// so no item is ever held by two principals; an item whose context is no
/// longer current is skipped (left queued), never an error. Each claim gets
/// its own attempt, lease and audit, outbox and event rows; one replay row
/// holds the whole answer. Winning fewer than `max`, or none, is a normal
/// answer. `lease_token_hash` gives the verifier of an item's token.
pub fn claim_many_with_context(
    conn: &Connection,
    claim: ClaimMany<'_>,
    mut lease_token_hash: impl FnMut(&str) -> String,
    mut context_current: impl FnMut(&Connection, &WorkRow) -> Result<Context>,
) -> QueueResult<ClaimManyRow> {
    let tx = immediate(conn)?;
    if revoked(&tx, claim.principal_id)? {
        return Ok(Err(Refusal::PolicyDenied));
    }
    match claim_many_replay(
        &tx,
        claim.principal_id,
        claim.idempotency_key,
        claim.request_digest,
    )? {
        Ok(Some(row)) => return Ok(Ok(row)),
        Err(refusal) => return Ok(Err(refusal)),
        Ok(None) => {}
    }
    expire_in(&tx, None, claim.now)?;
    let epoch = epoch(&tx)?;
    let max = usize::try_from(claim.max.clamp(1, 25)).unwrap_or(1);
    let mut reply = ClaimManyRow::default();
    // Keyset pages: a stale item stays queued and must not hide the ones after it.
    let mut after: Option<(i64, String)> = None;
    'pages: while reply.claims.len() < max {
        let page: Vec<WorkRow> = {
            let mut stmt = tx.prepare(
                "SELECT * FROM delegated_work
                 WHERE library_epoch=?1 AND state='queued' AND base_revision<>''
                   AND available_at<=?2
                   AND (?3 IS NULL OR batch_id=?3) AND (?4 IS NULL OR kind=?4)
                   AND (?5 IS NULL OR created_at>?5 OR (created_at=?5 AND id>?6))
                 ORDER BY created_at, id LIMIT 64",
            )?;
            stmt.query_map(
                params![
                    epoch,
                    claim.now,
                    claim.batch_id,
                    claim.kind,
                    after.as_ref().map(|a| a.0),
                    after.as_ref().map(|a| a.1.as_str()),
                ],
                work,
            )?
            .collect::<rusqlite::Result<_>>()?
        };
        let Some(last) = page.last() else {
            break;
        };
        after = Some((last.created_at, last.id.clone()));
        for row in page {
            if reply.claims.len() >= max {
                break 'pages;
            }
            match context_current(&tx, &row)? {
                Context::Current => {}
                Context::Unknown => continue,
                Context::Changed => {
                    cancel_stale(&tx, &row, claim.now)?;
                    continue;
                }
            }
            let generation = row.claim_generation + 1;
            let expires = claim.now.saturating_add(LEASE_MS);
            let hash = lease_token_hash(&row.id);
            let taken = tx.execute(
                "UPDATE delegated_work SET state='claimed', revision=revision+1, updated_at=?2,
                    principal_id=?3, lease_token_hash=?4, lease_expires_at=?5, claim_generation=?6,
                    attempts=attempts+1, last_error=NULL WHERE id=?1 AND state='queued'",
                params![
                    row.id,
                    claim.now,
                    claim.principal_id,
                    hash,
                    expires,
                    generation
                ],
            )?;
            if taken == 0 {
                continue;
            }
            tx.execute(
                "INSERT INTO work_attempts(work_id,generation,principal_id,lease_token_hash,started_at,expires_at,last_heartbeat_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?5)",
                params![row.id, generation, claim.principal_id, hash, claim.now, expires],
            )?;
            record_change(&tx, &epoch, Some(&row.id), None, "claimed", claim.now)?;
            reply.claims.push(ClaimRow {
                work_id: row.id,
                claim_generation: generation,
                lease_expires_at: expires,
                input_digest: row.input_digest,
            });
        }
    }
    save_replay(
        &tx,
        claim.principal_id,
        "claim_many",
        claim.idempotency_key,
        claim.request_digest,
        &reply,
    )?;
    tx.commit()?;
    Ok(Ok(reply))
}

/// Renews each lease as [`renew`] does, in one transaction: a lease that is
/// refused (or whose context is no longer current, `StaleContext`) does not
/// stop the others. The answers are in the order asked: the new expiry, or
/// the refusal.
pub fn renew_many(
    conn: &Connection,
    leases: &[Lease<'_>],
    mut context_current: impl FnMut(&Connection, &WorkRow) -> Result<Context>,
) -> Result<Vec<std::result::Result<i64, Refusal>>> {
    let tx = immediate(conn)?;
    let mut out = Vec::with_capacity(leases.len());
    for lease in leases {
        let row = match leased(&tx, *lease)? {
            Ok(row) => row,
            Err(refusal) => {
                out.push(Err(refusal));
                continue;
            }
        };
        if context_current(&tx, &row)? != Context::Current {
            out.push(Err(Refusal::StaleContext));
            continue;
        }
        out.push(Ok(renew_in(&tx, &row, lease)?));
    }
    tx.commit()?;
    Ok(out)
}

fn renew_in(tx: &Transaction<'_>, row: &WorkRow, lease: &Lease<'_>) -> Result<i64> {
    let expires = lease.now.saturating_add(LEASE_MS);
    tx.execute(
        "UPDATE delegated_work SET lease_expires_at=?2,updated_at=?3,revision=revision+1 WHERE id=?1",
        params![row.id, expires, lease.now],
    )?;
    tx.execute(
        "UPDATE work_attempts SET expires_at=?3,last_heartbeat_at=?4 WHERE work_id=?1 AND generation=?2",
        params![row.id, lease.claim_generation, expires, lease.now],
    )?;
    record_change(
        tx,
        &row.library_epoch,
        Some(&row.id),
        None,
        "renewed",
        lease.now,
    )?;
    Ok(expires)
}

fn leased(conn: &Connection, lease: Lease<'_>) -> QueueResult<WorkRow> {
    let Some(row) = get(conn, lease.work_id)? else {
        return Ok(Err(Refusal::NotFound));
    };
    let active = matches!(row.state.as_str(), "claimed" | "running");
    if !active || row.claim_generation != lease.claim_generation {
        let previous: Option<Option<String>> = conn
            .query_row(
                "SELECT terminal_reason FROM work_attempts
             WHERE work_id=?1 AND generation=?2 AND principal_id=?3 AND lease_token_hash=?4",
                params![
                    lease.work_id,
                    lease.claim_generation,
                    lease.principal_id,
                    lease.lease_token_hash
                ],
                |r| r.get(0),
            )
            .optional()?;
        let Some(reason) = previous else {
            // A current owner with a current token but a wrong generation is
            // fenced even if they confused two attempt numbers.
            if row.principal_id.as_deref() == Some(lease.principal_id)
                && row.lease_token_hash.as_deref() == Some(lease.lease_token_hash)
            {
                return Ok(Err(Refusal::StaleGeneration));
            }
            return Ok(Err(Refusal::NotFound));
        };
        if row.library_epoch != epoch(conn)? || reason.as_deref() == Some("stale_context") {
            return Ok(Err(Refusal::StaleContext));
        }
        if reason.as_deref() == Some("expired")
            && (!active && row.claim_generation == lease.claim_generation + 1)
        {
            return Ok(Err(Refusal::LeaseExpired));
        }
        return Ok(Err(Refusal::StaleGeneration));
    }
    if row.principal_id.as_deref() != Some(lease.principal_id)
        || row.lease_token_hash.as_deref() != Some(lease.lease_token_hash)
    {
        return Ok(Err(Refusal::NotFound));
    }
    if row.library_epoch != epoch(conn)? {
        return Ok(Err(Refusal::StaleContext));
    }
    if row
        .lease_expires_at
        .is_none_or(|expires| expires <= lease.now)
    {
        return Ok(Err(Refusal::LeaseExpired));
    }
    Ok(Ok(row))
}

pub fn check_lease(conn: &Connection, lease: Lease<'_>) -> QueueResult<WorkRow> {
    leased(conn, lease)
}

pub fn renew(conn: &Connection, lease: Lease<'_>) -> QueueResult<i64> {
    let tx = immediate(conn)?;
    let row = match leased(&tx, lease)? {
        Ok(row) => row,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let expires = renew_in(&tx, &row, &lease)?;
    tx.commit()?;
    Ok(Ok(expires))
}

pub fn progress(
    conn: &Connection,
    lease: Lease<'_>,
    progress: Progress<'_>,
) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    let row = match leased(&tx, lease)? {
        Ok(row) => row,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let n = tx.execute(
        "UPDATE work_attempts SET progress_sequence=?3,stage=?4,completed=?5,total=?6,message=?7,
            last_heartbeat_at=?8
         WHERE work_id=?1 AND generation=?2 AND progress_sequence<?3",
        params![
            row.id,
            lease.claim_generation,
            progress.sequence,
            progress.stage,
            progress.completed,
            progress.total,
            progress.message,
            lease.now
        ],
    )?;
    if n == 0 {
        return Ok(Ok(row));
    }
    let updated = tx.query_row(
        "UPDATE delegated_work SET state='running',revision=revision+1,updated_at=?2
         WHERE id=?1 RETURNING *",
        params![row.id, lease.now],
        work,
    )?;
    record_change(
        &tx,
        &row.library_epoch,
        Some(&row.id),
        None,
        "progress",
        lease.now,
    )?;
    tx.commit()?;
    Ok(Ok(updated))
}

pub fn completion_replay(
    conn: &Connection,
    principal: &str,
    key: &str,
    request_digest: &str,
) -> QueueResult<Option<WorkRow>> {
    replay(conn, principal, "complete", key, request_digest)
}

pub fn complete(
    conn: &Connection,
    lease: Lease<'_>,
    completion: Completion<'_>,
) -> QueueResult<WorkRow> {
    complete_with_context(conn, lease, completion, |_, _| Ok(Context::Current))
}

pub fn complete_with_context(
    conn: &Connection,
    lease: Lease<'_>,
    completion: Completion<'_>,
    context_current: impl FnOnce(&Connection, &WorkRow) -> Result<Context>,
) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    match completion_replay(
        &tx,
        lease.principal_id,
        completion.key,
        completion.request_digest,
    )? {
        Ok(Some(row)) => return Ok(Ok(row)),
        Err(refusal) => return Ok(Err(refusal)),
        Ok(None) => {}
    }
    let row = match leased(&tx, lease)? {
        Ok(row) => row,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if row.input_digest != completion.input_digest {
        return Ok(Err(Refusal::StaleContext));
    }
    let context = context_current(&tx, &row)?;
    if context != Context::Current {
        if context == Context::Changed {
            cancel_stale(&tx, &row, lease.now)?;
            tx.commit()?;
        }
        return Ok(Err(Refusal::StaleContext));
    }
    if !valid_completion(&completion) {
        return Ok(Err(Refusal::InvalidResult));
    }
    insert_result(&tx, &row, &completion, lease.now)?;
    finish_attempt(&tx, &row, "completed", lease.now)?;
    let updated = tx.query_row(
        "UPDATE delegated_work SET state='awaiting_review',revision=revision+1,updated_at=?2,
            lease_token_hash=NULL,lease_expires_at=NULL,result_id=?3 WHERE id=?1 RETURNING *",
        params![row.id, lease.now, completion.id],
        work,
    )?;
    record_change(
        &tx,
        &row.library_epoch,
        Some(&row.id),
        None,
        "awaiting_review",
        lease.now,
    )?;
    save_replay(
        &tx,
        lease.principal_id,
        "complete",
        completion.key,
        completion.request_digest,
        &updated,
    )?;
    tx.commit()?;
    Ok(Ok(updated))
}

fn valid_completion(completion: &Completion<'_>) -> bool {
    completion.result_json.len() <= 262144
        && matches!(completion.validation, "pending" | "verified" | "rejected")
        && serde_json::from_str::<serde_json::Value>(completion.result_json).is_ok()
}

fn insert_result(
    tx: &Transaction<'_>,
    row: &WorkRow,
    completion: &Completion<'_>,
    now: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO work_results(id,work_id,input_digest,digest,result_json,validation,created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![
            completion.id,
            row.id,
            completion.input_digest,
            completion.digest,
            completion.result_json,
            completion.validation,
            now
        ],
    )?;
    Ok(())
}

/// A deterministic resolver result is part of the same transaction that
/// makes the sibling delegated work visible.
pub fn store_local_result(
    tx: &Transaction<'_>,
    row: &WorkRow,
    completion: Completion<'_>,
    now: i64,
) -> Result<WorkRow> {
    if row.state != "queued"
        || row.attempts != 0
        || row.legacy_job_id.is_some()
        || row.input_digest != completion.input_digest
        || !valid_completion(&completion)
    {
        return Ok(row.clone());
    }
    insert_result(tx, row, &completion, now)?;
    let updated = tx.query_row(
        "UPDATE delegated_work SET state='awaiting_review',result_id=?2,
            revision=revision+1,updated_at=?3,last_error=NULL WHERE id=?1 RETURNING *",
        params![row.id, completion.id, now],
        work,
    )?;
    record_change(
        tx,
        &row.library_epoch,
        Some(&row.id),
        None,
        "local_result",
        now,
    )?;
    Ok(updated)
}

pub fn store_legacy_result(
    conn: &Connection,
    id: &str,
    completion: Completion<'_>,
    now: i64,
) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    let row = match current_review(&tx, id)? {
        Ok(row) => row,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if row.legacy_job_id.is_none() || row.result_id.is_some() || row.review_reserved {
        return Ok(Err(Refusal::PolicyDenied));
    }
    if row.base_revision.is_empty() || row.input_digest != completion.input_digest {
        return Ok(Err(Refusal::StaleContext));
    }
    if !valid_completion(&completion) {
        return Ok(Err(Refusal::InvalidResult));
    }
    insert_result(&tx, &row, &completion, now)?;
    let row = tx.query_row(
        "UPDATE delegated_work SET result_id=?2,revision=revision+1,updated_at=?3,last_error=NULL
           WHERE id=?1 RETURNING *",
        params![id, completion.id, now],
        work,
    )?;
    record_change(
        &tx,
        &row.library_epoch,
        Some(id),
        None,
        "legacy_result_converted",
        now,
    )?;
    tx.commit()?;
    Ok(Ok(row))
}

fn finish_attempt(tx: &Transaction<'_>, row: &WorkRow, reason: &str, now: i64) -> Result<()> {
    tx.execute(
        "UPDATE work_attempts SET finished_at=?3,terminal_reason=?4
         WHERE work_id=?1 AND generation=?2 AND finished_at IS NULL",
        params![row.id, row.claim_generation, now, reason],
    )?;
    Ok(())
}

fn close_lease(
    tx: &Transaction<'_>,
    row: &WorkRow,
    reason: &str,
    error: Option<&str>,
    state: &str,
    interval: i64,
    now: i64,
) -> Result<WorkRow> {
    finish_attempt(tx, row, reason, now)?;
    let updated = tx.query_row(
        "UPDATE delegated_work SET state=?2,revision=revision+1,updated_at=?3,available_at=?4,
            principal_id=CASE WHEN ?2='queued' THEN NULL ELSE principal_id END,
            lease_token_hash=NULL,lease_expires_at=NULL,last_error=?5,
            claim_generation=claim_generation+CASE WHEN ?6 IN ('expired','revoked') THEN 1 ELSE 0 END
         WHERE id=?1 RETURNING *",
        params![
            row.id,
            state,
            now,
            now.saturating_add(interval),
            error,
            reason
        ],
        work,
    )?;
    record_change(tx, &row.library_epoch, Some(&row.id), None, reason, now)?;
    Ok(updated)
}

pub fn fail(
    conn: &Connection,
    lease: Lease<'_>,
    code: &str,
    message: &str,
    retryable: bool,
) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    let row = match leased(&tx, lease)? {
        Ok(row) => row,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let (state, backoff) = if retryable && row.attempts < row.max_attempts {
        ("queued", 1000 * (1 << row.attempts.clamp(0, 6)))
    } else {
        ("failed", 0)
    };
    let error = format!("{code}: {message}");
    let updated = close_lease(
        &tx,
        &row,
        "attempt_failed",
        Some(&error),
        state,
        backoff,
        lease.now,
    )?;
    tx.commit()?;
    Ok(Ok(updated))
}

pub fn release(conn: &Connection, lease: Lease<'_>, reason: &str) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    let row = match leased(&tx, lease)? {
        Ok(row) => row,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let state = if row.attempts < row.max_attempts {
        "queued"
    } else {
        "failed"
    };
    let updated = close_lease(&tx, &row, "released", Some(reason), state, 0, lease.now)?;
    tx.commit()?;
    Ok(Ok(updated))
}

fn expire_in(tx: &Transaction<'_>, id: Option<&str>, now: i64) -> Result<Vec<String>> {
    let mut stmt = tx.prepare(
        "SELECT * FROM delegated_work WHERE lease_expires_at <= ?1 AND (?2 IS NULL OR id=?2)",
    )?;
    let rows = stmt
        .query_map(params![now, id], work)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut changed = Vec::with_capacity(rows.len());
    for row in rows {
        let state = if row.attempts < row.max_attempts {
            "queued"
        } else {
            "failed"
        };
        close_lease(tx, &row, "expired", Some("lease_expired"), state, 0, now)?;
        changed.push(row.id);
    }
    Ok(changed)
}

pub fn expire(conn: &Connection, now: i64) -> Result<Vec<String>> {
    let tx = immediate(conn)?;
    let changed = expire_in(&tx, None, now)?;
    tx.commit()?;
    Ok(changed)
}

pub fn cancel(
    conn: &Connection,
    id: &str,
    principal: &str,
    expected_revision: i64,
    now: i64,
) -> QueueResult<WorkRow> {
    cancel_for(conn, id, Some(principal), expected_revision, now)
}

pub fn cancel_from_desktop(
    conn: &Connection,
    id: &str,
    expected_revision: i64,
    now: i64,
) -> QueueResult<WorkRow> {
    cancel_for(conn, id, None, expected_revision, now)
}

fn cancel_for(
    conn: &Connection,
    id: &str,
    principal: Option<&str>,
    expected_revision: i64,
    now: i64,
) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    let Some(row) = get(&tx, id)?.filter(|row| principal.is_none_or(|id| visible(row, id))) else {
        return Ok(Err(Refusal::NotFound));
    };
    if row.revision != expected_revision || row.library_epoch != epoch(&tx)? {
        return Ok(Err(Refusal::StaleContext));
    }
    if !matches!(row.state.as_str(), "queued" | "claimed" | "running") {
        return Ok(Err(Refusal::PolicyDenied));
    }
    let updated = close_lease(&tx, &row, "cancelled", None, "cancelled", 0, now)?;
    tx.commit()?;
    Ok(Ok(updated))
}

/// Cancels every unresolved item of `rows` that is waiting or held (queued,
/// claimed, running) as the desktop's "Cancel research" does, in the caller's
/// transaction: one audit, outbox and event row per item. Items awaiting
/// review or finished are left as they are. Returns how many were cancelled.
pub(crate) fn cancel_rows_in(tx: &Transaction<'_>, rows: &[WorkRow], now: i64) -> Result<usize> {
    let current = epoch(tx)?;
    let mut cancelled = 0;
    for row in rows {
        if row.library_epoch != current
            || !matches!(row.state.as_str(), "queued" | "claimed" | "running")
        {
            continue;
        }
        close_lease(tx, row, "cancelled", None, "cancelled", 0, now)?;
        cancelled += 1;
    }
    Ok(cancelled)
}

/// One bulk run's batch with its items counted by state (derived, never
/// stored).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchRow {
    pub id: String,
    pub library_epoch: String,
    pub origin: BatchOrigin,
    /// The scan of an after-scan batch.
    pub scan_id: Option<String>,
    /// `None` for a research-all or after-scan batch.
    pub check_id: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    /// `(state, count)` for every state that has an item.
    pub counts: Vec<(String, i64)>,
}

impl BatchRow {
    pub fn size(&self) -> i64 {
        self.counts.iter().map(|(_, n)| n).sum()
    }
    pub fn count(&self, state: &str) -> i64 {
        self.counts
            .iter()
            .find(|(s, _)| s == state)
            .map_or(0, |(_, n)| *n)
    }
}

fn batch_rows(conn: &Connection, id: Option<&str>) -> Result<Vec<BatchRow>> {
    let mut stmt = conn.prepare(
        "SELECT b.id, b.library_epoch, b.check_id, b.started_at, b.finished_at, b.origin, b.scan_id
         FROM work_batches b
         WHERE (?1 IS NULL OR b.id=?1)
           AND EXISTS (SELECT 1 FROM delegated_work w WHERE w.batch_id=b.id)
         ORDER BY b.started_at DESC, b.id",
    )?;
    let mut batches: Vec<BatchRow> = stmt
        .query_map([id], |r| {
            let scan_id: Option<String> = r.get(6)?;
            Ok(BatchRow {
                id: r.get(0)?,
                library_epoch: r.get(1)?,
                origin: read_origin(5, &r.get::<_, String>(5)?, scan_id.as_deref())?,
                scan_id,
                check_id: Some(r.get::<_, String>(2)?).filter(|c| !c.is_empty()),
                started_at: r.get(3)?,
                finished_at: r.get(4)?,
                counts: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut counts = conn.prepare(
        "SELECT state, count(*) FROM delegated_work WHERE batch_id=?1 GROUP BY state ORDER BY state",
    )?;
    for batch in &mut batches {
        batch.counts = counts
            .query_map([&batch.id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(batches)
}

/// Every batch that still has a request, of any library epoch, newest first.
pub fn batches(conn: &Connection) -> Result<Vec<BatchRow>> {
    batch_rows(conn, None)
}

/// One batch, `None` when unknown or when no request is left in it.
pub fn batch(conn: &Connection, id: &str) -> Result<Option<BatchRow>> {
    Ok(batch_rows(conn, Some(id))?.pop())
}

/// The items of a batch as the desktop lists them: held first, then queued,
/// awaiting review, failed, cancelled, applied, discarded; newest first within
/// a state. Any epoch; Missing albums are listed too.
pub fn batch_items(conn: &Connection, id: &str) -> Result<Vec<DesktopItem>> {
    let mut stmt = conn.prepare(&format!(
        "{DESKTOP_SELECT}
         WHERE w.batch_id=?1
         ORDER BY CASE w.state WHEN 'running' THEN 0 WHEN 'claimed' THEN 1 WHEN 'queued' THEN 2
                  WHEN 'awaiting_review' THEN 3 WHEN 'failed' THEN 4 WHEN 'cancelled' THEN 5
                  WHEN 'applied' THEN 6 ELSE 7 END,
                  w.created_at DESC, w.id",
    ))?;
    let rows = stmt.query_map([id], desktop_item)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Records that the run which made the batch reached its end. A batch the run
/// made no request for has no row; nothing to do then.
pub fn finish_batch(conn: &Connection, id: &str, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE work_batches SET finished_at=?2 WHERE id=?1 AND finished_at IS NULL",
        params![id, now],
    )?;
    Ok(())
}

/// Cancels every waiting or held item of a batch in one transaction (see
/// [`cancel_rows_in`]). `None` when the batch is unknown or empty.
pub fn cancel_batch(conn: &Connection, id: &str, now: i64) -> Result<Option<usize>> {
    let tx = immediate(conn)?;
    if batch(&tx, id)?.is_none() {
        return Ok(None);
    }
    let rows: Vec<WorkRow> = {
        let mut stmt = tx.prepare(
            "SELECT * FROM delegated_work WHERE batch_id=?1
               AND state IN ('queued','claimed','running') ORDER BY created_at, id",
        )?;
        stmt.query_map([id], work)?
            .collect::<rusqlite::Result<_>>()?
    };
    let cancelled = cancel_rows_in(&tx, &rows, now)?;
    tx.commit()?;
    Ok(Some(cancelled))
}

/// Removes the batches no request names any more (after Clear or a card's
/// delete), in the caller's transaction.
pub(crate) fn drop_empty_batches(tx: &Connection) -> Result<()> {
    tx.execute(
        "DELETE FROM work_batches
         WHERE NOT EXISTS (SELECT 1 FROM delegated_work w WHERE w.batch_id=work_batches.id)",
        [],
    )?;
    Ok(())
}

fn current_review(conn: &Connection, id: &str) -> QueueResult<WorkRow> {
    let Some(row) = get(conn, id)? else {
        return Ok(Err(Refusal::NotFound));
    };
    if row.library_epoch != epoch(conn)? {
        return Ok(Err(Refusal::StaleContext));
    }
    if row.state != "awaiting_review" {
        return Ok(Err(Refusal::PolicyDenied));
    }
    Ok(Ok(row))
}

pub fn set_verification(
    conn: &Connection,
    id: &str,
    result_digest: &str,
    validation: &str,
    now: i64,
) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    let row = match current_review(&tx, id)? {
        Ok(row) => row,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if row.review_reserved {
        return Ok(Err(Refusal::PolicyDenied));
    }
    let n = tx.execute(
        "UPDATE work_results SET validation=?3 WHERE id=?1 AND digest=?2 AND validation<>?3",
        params![row.result_id, result_digest, validation],
    )?;
    if n == 0 {
        return Ok(
            match row
                .result_id
                .as_deref()
                .map(|id| result(&tx, id))
                .transpose()?
                .flatten()
            {
                Some(result) if result.digest == result_digest => Ok(row),
                _ => Err(Refusal::StaleContext),
            },
        );
    }
    let row = tx.query_row(
        "UPDATE delegated_work SET revision=revision+1,updated_at=?2 WHERE id=?1 RETURNING *",
        params![id, now],
        work,
    )?;
    record_change(&tx, &row.library_epoch, Some(id), None, validation, now)?;
    tx.commit()?;
    Ok(Ok(row))
}

pub fn reserve_review(
    conn: &Connection,
    id: &str,
    result_digest: &str,
    expected_revision: i64,
    now: i64,
) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    let row = match current_review(&tx, id)? {
        Ok(row) => row,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if row.revision != expected_revision || row.review_reserved {
        return Ok(Err(Refusal::StaleContext));
    }
    let Some(saved) = row
        .result_id
        .as_deref()
        .map(|id| result(&tx, id))
        .transpose()?
        .flatten()
    else {
        return Ok(Err(Refusal::InvalidResult));
    };
    if saved.digest != result_digest {
        return Ok(Err(Refusal::StaleContext));
    }
    if saved.validation != "verified" {
        return Ok(Err(Refusal::InvalidResult));
    }
    let row = tx.query_row(
        "UPDATE delegated_work SET review_reserved=1,revision=revision+1,updated_at=?2
         WHERE id=?1 RETURNING *",
        params![id, now],
        work,
    )?;
    record_change(
        &tx,
        &row.library_epoch,
        Some(id),
        None,
        "review_reserved",
        now,
    )?;
    tx.commit()?;
    Ok(Ok(row))
}

pub fn finish_review(
    conn: &Connection,
    id: &str,
    expected_revision: i64,
    disposition: &str,
    now: i64,
) -> QueueResult<WorkRow> {
    finish_review_with_error(conn, id, expected_revision, disposition, None, now)
}

pub fn finish_review_with_error(
    conn: &Connection,
    id: &str,
    expected_revision: i64,
    disposition: &str,
    error: Option<&str>,
    now: i64,
) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    let row = match current_review(&tx, id)? {
        Ok(row) => row,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if row.revision != expected_revision || !row.review_reserved {
        return Ok(Err(Refusal::StaleContext));
    }
    if !matches!(disposition, "applied" | "failed") {
        return Ok(Err(Refusal::PolicyDenied));
    }
    let row = tx.query_row(
        "UPDATE delegated_work SET review_reserved=0,state=?2,revision=revision+1,updated_at=?3,
            last_error=?4 WHERE id=?1 RETURNING *",
        params![
            id,
            disposition,
            now,
            (disposition == "failed").then(|| error.unwrap_or("review_apply_failed"))
        ],
        work,
    )?;
    record_change(&tx, &row.library_epoch, Some(id), None, disposition, now)?;
    tx.commit()?;
    Ok(Ok(row))
}

pub fn discard(
    conn: &Connection,
    id: &str,
    result_digest: Option<&str>,
    expected_revision: i64,
    now: i64,
) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    let row = match current_review(&tx, id)? {
        Ok(row) => row,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if row.revision != expected_revision || row.review_reserved {
        return Ok(Err(Refusal::StaleContext));
    }
    let saved = row
        .result_id
        .as_deref()
        .map(|id| result(&tx, id))
        .transpose()?
        .flatten();
    if saved.as_ref().map(|r| r.digest.as_str()) != result_digest {
        return Ok(Err(Refusal::StaleContext));
    }
    let row = tx.query_row(
        "UPDATE delegated_work SET state='discarded',revision=revision+1,updated_at=?2
         WHERE id=?1 RETURNING *",
        params![id, now],
        work,
    )?;
    record_change(&tx, &row.library_epoch, Some(id), None, "discarded", now)?;
    tx.commit()?;
    Ok(Ok(row))
}

pub fn retry(
    conn: &Connection,
    id: &str,
    expected_revision: i64,
    now: i64,
) -> QueueResult<WorkRow> {
    let tx = immediate(conn)?;
    let Some(row) = get(&tx, id)? else {
        return Ok(Err(Refusal::NotFound));
    };
    if row.revision != expected_revision
        || row.library_epoch != epoch(&tx)?
        || row.base_revision.is_empty()
    {
        return Ok(Err(Refusal::StaleContext));
    }
    if !matches!(row.state.as_str(), "cancelled" | "failed") {
        return Ok(Err(Refusal::PolicyDenied));
    }
    let sql = format!(
        "UPDATE delegated_work AS candidate SET state='queued',revision=revision+1,
          updated_at=?2,available_at=?2,attempts=0,last_error=NULL,result_id=NULL,principal_id=NULL
         WHERE id=?1 AND NOT EXISTS (
             SELECT 1 FROM delegated_work AS active WHERE active.library_epoch=candidate.library_epoch
               AND active.album_id=candidate.album_id AND active.kind=candidate.kind
               AND active.input_digest=candidate.input_digest AND active.state IN {UNRESOLVED})
         RETURNING *",
    );
    let Some(row) = tx.query_row(&sql, params![id, now], work).optional()? else {
        return Ok(Err(Refusal::AlreadyClaimed));
    };
    record_change(&tx, &row.library_epoch, Some(id), None, "retried", now)?;
    tx.commit()?;
    Ok(Ok(row))
}

pub fn recover_reserved(conn: &Connection, now: i64) -> Result<()> {
    let tx = immediate(conn)?;
    let reserved = {
        let mut stmt = tx.prepare("SELECT * FROM delegated_work WHERE review_reserved=1")?;
        stmt.query_map([], work)?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for row in reserved {
        let change = row
            .result_id
            .as_deref()
            .map(|id| crate::agent::change_of_proposal(&tx, id))
            .transpose()?
            .flatten();
        // The apply may already have committed its final file outcomes before
        // the desktop stopped. Never repeat those writes during recovery.
        let applied = change.is_some_and(|change| change.state == "applied");
        let state = if applied { "applied" } else { "failed" };
        tx.execute(
            "UPDATE delegated_work SET state=?2,review_reserved=0,revision=revision+1,
               updated_at=?3,last_error=?4 WHERE id=?1",
            params![
                row.id,
                state,
                now,
                (!applied).then_some("review_interrupted_check_backup_and_refresh")
            ],
        )?;
        record_change(
            &tx,
            &row.library_epoch,
            Some(&row.id),
            None,
            if applied {
                "applied"
            } else {
                "review_interrupted"
            },
            now,
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn active_external_count(conn: &Connection, now: i64) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM delegated_work WHERE lease_expires_at>?1
         AND library_epoch=(SELECT epoch FROM library_epoch WHERE singleton=1)",
        [now],
        |r| r.get(0),
    )?)
}

fn invalidate(
    tx: &Transaction<'_>,
    active_epoch: &str,
    album: Option<&str>,
    now: i64,
) -> Result<()> {
    let rows = {
        let mut stmt = tx.prepare(&format!(
            "SELECT * FROM delegated_work WHERE library_epoch=?1 AND state IN {UNRESOLVED}
             AND (?2 IS NULL OR album_id=?2)",
        ))?;
        stmt.query_map(params![active_epoch, album], work)?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for row in rows {
        cancel_stale(tx, &row, now)?;
    }
    Ok(())
}

pub fn invalidate_album(conn: &Connection, album_id: &str, now: i64) -> Result<()> {
    let tx = immediate(conn)?;
    invalidate(&tx, &epoch(&tx)?, Some(album_id), now)?;
    tx.commit()?;
    Ok(())
}

fn rotate_in(tx: &Transaction<'_>, root: Option<&str>, now: i64) -> Result<String> {
    let old = epoch(tx)?;
    invalidate(tx, &old, None, now)?;
    crate::agent_operations::invalidate_epoch(tx, &old, now)?;
    let new = uuid(tx)?;
    tx.execute(
        "UPDATE library_epoch SET epoch=?1,root=?2,root_bound=1 WHERE singleton=1",
        params![new, root],
    )?;
    // A restored snapshot can contain unsent events. None may leave the
    // outbox as fresh work from the current collection.
    tx.execute(
        "DELETE FROM delegation_outbox WHERE library_epoch<>?1",
        [&new],
    )?;
    // The event history is per epoch too; a cursor of the old epoch is
    // answered as truncated, so nothing needs the old rows.
    crate::delegation_events::drop_other_epochs(tx, &new)?;
    record_change(tx, &new, None, None, "epoch_changed", now)?;
    Ok(new)
}

pub fn rotate_epoch(conn: &Connection, root: Option<&str>, now: i64) -> Result<String> {
    let tx = immediate(conn)?;
    let new = rotate_in(&tx, root, now)?;
    tx.commit()?;
    Ok(new)
}

pub fn rotate_restored_epoch(conn: &Connection, now: i64) -> Result<String> {
    let tx = immediate(conn)?;
    let root: Option<String> = tx.query_row(
        "SELECT root FROM library_epoch WHERE singleton=1",
        [],
        |row| row.get(0),
    )?;
    let new = rotate_in(&tx, root.as_deref(), now)?;
    tx.commit()?;
    Ok(new)
}

pub fn sync_root(conn: &Connection, root: Option<&str>, now: i64) -> Result<bool> {
    let tx = immediate(conn)?;
    let (bound, current): (bool, Option<String>) = tx.query_row(
        "SELECT root_bound, root FROM library_epoch WHERE singleton=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let same_root = match (current.as_deref(), root) {
        (Some(old), Some(new)) => same_file::is_same_file(old, new).unwrap_or_else(|_| {
            // When the volume is absent, retain an unchanged configured root.
            // Equality here does not establish that any file exists.
            old == new
        }),
        (None, None) => true,
        _ => false,
    };
    let changed = bound && !same_root;
    if changed {
        rotate_in(&tx, root, now)?;
    } else {
        tx.execute(
            "UPDATE library_epoch SET root=?1,root_bound=1 WHERE singleton=1",
            [root],
        )?;
    }
    tx.commit()?;
    Ok(changed)
}
