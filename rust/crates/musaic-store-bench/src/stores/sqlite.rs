//! The eight workloads with the calls the app makes, through `musaic-db`.
//! No query is written here: reading a table back for comparison and the one
//! version change of the start-up copy are all the SQL there is.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use musaic_db::delegated_work::{self, Claim, ResultRow, WorkRow};
use musaic_db::delegation_events::{self, EventRow};
use musaic_db::findings::{self, FindingFilter, FindingRow};
use musaic_db::{Db, albums, open_connection, review};
use musaic_services::startup::{PreUpgradeCopy, snapshot_before_schema_step};
use rusqlite::types::ValueRef;
use serde_json::{Value, json};

use super::{Connection, Input, Measured, Store, Workload, timed};
use crate::canonical::{sorted, summarize};
use crate::fixture::{SCANNED_AT, library_epoch};
use crate::{Result, text};

/// How many event rows one page of `events_read` asks for.
const PAGE: i64 = 100;

#[derive(Default)]
pub struct Sqlite {
    held: Option<rusqlite::Connection>,
}

/// Every row of every table, as objects keyed by column.
pub fn dump(path: &Path) -> Result<Vec<(String, Vec<Value>)>> {
    let conn = open_connection(path).map_err(text)?;
    let mut names = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' \
             AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .map_err(text)?;
    let names: Vec<String> = names
        .query_map([], |r| r.get(0))
        .map_err(text)?
        .collect::<rusqlite::Result<_>>()
        .map_err(text)?;
    let mut out = Vec::new();
    for name in names {
        let mut stmt = conn
            .prepare(&format!("SELECT * FROM {name}"))
            .map_err(text)?;
        let columns: Vec<String> = stmt.column_names().map(str::to_owned).collect();
        let mut rows = stmt.query([]).map_err(text)?;
        let mut table = Vec::new();
        while let Some(row) = rows.next().map_err(text)? {
            let mut object = serde_json::Map::new();
            for (i, column) in columns.iter().enumerate() {
                let value = match row.get_ref(i).map_err(text)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => Value::from(n),
                    ValueRef::Real(n) => Value::from(n),
                    ValueRef::Text(t) => Value::from(String::from_utf8_lossy(t).into_owned()),
                    ValueRef::Blob(_) => return Err(format!("{name}.{column} is a blob")),
                };
                object.insert(column.clone(), value);
            }
            table.push(Value::Object(object));
        }
        out.push((name, table));
    }
    Ok(out)
}

/// The content of the catalog at `path`, per table.
pub fn content(path: &Path) -> Result<Value> {
    let epoch = library_epoch(path)?;
    Ok(summarize(dump(path)?, &epoch))
}

fn finding(f: &FindingRow) -> Value {
    json!([
        f.id,
        f.check_id,
        f.album_id,
        f.severity,
        f.summary,
        f.detail_json,
        f.first_seen_at,
        f.last_seen_at,
        f.resolved_at,
        f.ignored_at,
        f.ignored_reason
    ])
}

fn event(e: &EventRow) -> Value {
    json!([
        e.sequence,
        e.work_id,
        e.event_type,
        e.kind,
        e.state,
        e.revision,
        e.committed_at,
        e.batch_id
    ])
}

fn work(w: &WorkRow) -> Value {
    let mut value = serde_json::to_value(w).unwrap_or(Value::Null);
    value["lease_token_hash"] = json!(w.lease_token_hash);
    value["library_epoch"] = json!("<epoch>");
    value
}

impl Sqlite {
    fn file_in(dir: &Path) -> PathBuf {
        dir.join("library.db")
    }

    fn held(&mut self) -> Result<&mut rusqlite::Connection> {
        self.held
            .as_mut()
            .ok_or_else(|| "no connection is open".to_owned())
    }

    /// Run `call` on the held connection, or on one opened inside the time.
    /// The connection opened is closed outside it.
    fn on<T>(
        &mut self,
        dir: &Path,
        call: impl FnOnce(&rusqlite::Connection) -> Result<T>,
    ) -> Result<(f64, T)> {
        match self.held.as_ref() {
            Some(conn) => timed(|| call(conn)),
            None => {
                let path = Self::file_in(dir);
                let (millis, (_conn, out)) = timed(|| {
                    let conn = open_connection(&path).map_err(text)?;
                    let out = call(&conn)?;
                    Ok((conn, out))
                })?;
                Ok((millis, out))
            }
        }
    }
}

impl Store for Sqlite {
    fn name(&self) -> &'static str {
        "sqlite"
    }

    fn file(&self) -> &'static str {
        "library.db"
    }

    fn connections(&self, workload: Workload) -> &'static [Connection] {
        match workload {
            Workload::ReviewRead
            | Workload::FindingsList
            | Workload::WorkChange
            | Workload::EventsRead => &[Connection::PerOp, Connection::Open],
            Workload::Open | Workload::StartupCopy => &[Connection::PerOp],
            Workload::SnapshotSave | Workload::EventsTrim => &[Connection::Open],
        }
    }

    fn before_sample(&mut self, workload: Workload, dir: &Path) -> Result<()> {
        if workload == Workload::StartupCopy {
            // The copy is only made before a schema step, and a current
            // catalog has none: the throwaway copy says it is one behind.
            let conn = open_connection(Self::file_in(dir)).map_err(text)?;
            conn.execute(
                "UPDATE schema_version SET version = ?1",
                [musaic_db::SCHEMA_VERSION - 1],
            )
            .map_err(text)?;
        }
        Ok(())
    }

    fn start(&mut self, _workload: Workload, dir: &Path, connection: Connection) -> Result<()> {
        if connection == Connection::Open {
            self.held = Some(open_connection(Self::file_in(dir)).map_err(text)?);
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.held = None;
    }

    fn open(&mut self, _input: &Input, dir: &Path) -> Result<Measured> {
        let path = Self::file_in(dir);
        let (millis, (db, epoch)) = timed(|| {
            let (db, _) = Db::open_or_create(&path).map_err(text)?;
            let epoch = delegated_work::epoch(db.connection()).map_err(text)?;
            Ok((db, epoch))
        })?;
        Ok(Measured {
            millis,
            answer: Box::new(move || {
                let version = db.schema_version().map_err(text)?;
                Ok(json!({ "epoch": epoch, "schema_version": version }))
            }),
        })
    }

    fn snapshot_save(&mut self, input: &Input, dir: &Path) -> Result<Measured> {
        let conn = self.held()?;
        let (millis, result) = timed(|| {
            albums::save_snapshot(
                conn,
                &input.library,
                SCANNED_AT,
                &input.now_iso,
                &input.albums,
            )
            .map_err(text)
        })?;
        let path = Self::file_in(dir);
        Ok(Measured {
            millis,
            answer: Box::new(move || {
                Ok(json!({
                    "returned": [
                        result.upserted_count,
                        result.newly_missing,
                        result.returned,
                        result.inserted,
                    ],
                    "content": content(&path)?,
                }))
            }),
        })
    }

    fn review_read(&mut self, input: &Input, dir: &Path) -> Result<Measured> {
        let (millis, parts) = self.on(dir, |conn| {
            let tx = review::begin(conn).map_err(text)?;
            let parts = review::read(&tx, &input.library, &input.now_iso);
            Ok(parts)
        })?;
        Ok(Measured {
            millis,
            answer: Box::new(move || {
                let albums = parts.albums.map_err(text)?;
                let albums = albums
                    .iter()
                    .map(|a| {
                        json!([
                            a.id,
                            a.dir_name,
                            a.title,
                            a.artist,
                            a.album_artist,
                            a.dir_artist,
                            a.album_artist_sort,
                            a.artist_sort,
                            a.is_compilation,
                            a.missing
                        ])
                    })
                    .collect();
                let findings: Vec<Value> =
                    parts.findings.map_err(text)?.iter().map(finding).collect();
                let requests = parts.requests.map_err(text)?;
                let requests = requests
                    .iter()
                    .map(|r| {
                        json!([
                            r.work_id,
                            r.group_id,
                            r.album_id,
                            r.kind,
                            r.state,
                            r.outcome,
                            r.created_at
                        ])
                    })
                    .collect();
                let approvals: Vec<Value> = parts
                    .approvals
                    .map_err(text)?
                    .iter()
                    .map(|a| json!([a.id, a.action, a.album_id, a.expires_at]))
                    .collect();
                let runs = parts.runs.map_err(text)?;
                let runs = runs
                    .iter()
                    .map(|r| {
                        json!([
                            r.id,
                            r.check_id,
                            r.started_at,
                            r.completed_at,
                            r.status,
                            r.library_path,
                            r.scope,
                            r.issue_count,
                            r.error,
                            r.duration_ms
                        ])
                    })
                    .collect();
                Ok(json!({
                    "albums": sorted(albums),
                    "findings": findings,
                    "requests": sorted(requests),
                    "approvals": approvals,
                    "runs": sorted(runs),
                }))
            }),
        })
    }

    fn findings_list(&mut self, input: &Input, dir: &Path) -> Result<Measured> {
        let (millis, (all, one)) = self.on(dir, |conn| {
            let all = findings::list_findings(conn, &FindingFilter::default()).map_err(text)?;
            let one = findings::list_findings(
                conn,
                &FindingFilter {
                    check_id: Some(&input.check_id),
                    limit: Some(i64::MAX),
                    ..Default::default()
                },
            )
            .map_err(text)?;
            Ok((all, one))
        })?;
        Ok(Measured {
            millis,
            answer: Box::new(move || {
                Ok(json!({
                    "default": all.iter().map(finding).collect::<Vec<_>>(),
                    "one_check": one.iter().map(finding).collect::<Vec<_>>(),
                }))
            }),
        })
    }

    fn work_change(&mut self, input: &Input, dir: &Path, nth: usize) -> Result<Measured> {
        let work_id = input
            .queued
            .get(nth)
            .ok_or("no queued request is left to claim")?;
        let key = format!("bench-{nth}");
        let (millis, row) = self.on(dir, |conn| {
            delegated_work::claim(
                conn,
                Claim {
                    work_id,
                    principal_id: &input.principal,
                    idempotency_key: &key,
                    request_digest: "bench",
                    lease_token_hash: "bench-token",
                    now: input.now_ms,
                },
            )
            .map_err(text)?
            .map_err(|refusal| format!("the claim was refused: {refusal:?}"))
        })?;
        let path = Self::file_in(dir);
        Ok(Measured {
            millis,
            answer: Box::new(move || Ok(json!({ "returned": row, "content": content(&path)? }))),
        })
    }

    fn events_read(&mut self, _input: &Input, dir: &Path) -> Result<Measured> {
        type Read = (i64, i64, Vec<(EventRow, Option<WorkRow>)>);
        let (millis, (head, pruned, rows)) = self.on(dir, |conn| -> Result<Read> {
            let tx = conn.unchecked_transaction().map_err(text)?;
            let epoch = delegated_work::epoch(&tx).map_err(text)?;
            let head = delegation_events::head(&tx, &epoch).map_err(text)?;
            let pruned = delegation_events::pruned_through(&tx).map_err(text)?;
            let mut after = pruned;
            let mut out = Vec::new();
            loop {
                let page =
                    delegation_events::page(&tx, &epoch, after, &[], &[], PAGE).map_err(text)?;
                let last = (page.len() as i64) < PAGE;
                for row in page {
                    after = row.sequence;
                    let work = delegated_work::get(&tx, &row.work_id).map_err(text)?;
                    out.push((row, work));
                }
                if last {
                    break;
                }
            }
            Ok((head, pruned, out))
        })?;
        Ok(Measured {
            millis,
            answer: Box::new(move || {
                Ok(json!({
                    "head": head,
                    "pruned_through": pruned,
                    "rows": rows
                        .iter()
                        .map(|(e, w)| json!([event(e), w.as_ref().map(work)]))
                        .collect::<Vec<_>>(),
                }))
            }),
        })
    }

    fn events_trim(&mut self, input: &Input, dir: &Path) -> Result<Measured> {
        let cutoff = input.now_ms - delegation_events::RETENTION_MS;
        let conn = self.held()?;
        let (millis, gone) = timed(|| delegation_events::prune(conn, cutoff).map_err(text))?;
        let path = Self::file_in(dir);
        Ok(Measured {
            millis,
            answer: Box::new(move || Ok(json!({ "returned": gone, "content": content(&path)? }))),
        })
    }

    fn startup_copy(&mut self, input: &Input, dir: &Path) -> Result<Measured> {
        let path = Self::file_in(dir);
        let snapshots = dir.join("snapshots");
        let now = SystemTime::UNIX_EPOCH + Duration::from_millis(input.now_ms.unsigned_abs());
        let (millis, taken) =
            timed(|| snapshot_before_schema_step(&path, &snapshots, now).map_err(text))?;
        let PreUpgradeCopy::Taken(name) = taken else {
            return Err(format!("no copy was taken: {taken:?}"));
        };
        let copy = snapshots.join(name);
        Ok(Measured {
            millis,
            answer: Box::new(move || Ok(json!({ "content": content(&copy)? }))),
        })
    }

    fn compact(&mut self, path: &Path) -> Result<()> {
        let conn = open_connection(path).map_err(text)?;
        conn.execute_batch("VACUUM").map_err(text)?;
        drop(conn);
        musaic_db::checkpoint_on_close(path, musaic_db::BUSY_TIMEOUT).map_err(text)?;
        Ok(())
    }
}

/// What a result row of the catalog holds, for the candidate's equality test.
pub fn result_of(conn: &rusqlite::Connection, id: &str) -> Result<Option<ResultRow>> {
    delegated_work::result(conn, id).map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Params, generate, invented_albums};
    use crate::stores::Input;

    #[test]
    fn the_start_up_copy_is_taken_and_holds_the_same_records() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("library.db");
        let (db, _) = Db::open_or_create(&path).unwrap();
        drop(db);
        let mut conn = open_connection(&path).unwrap();
        let albums = invented_albums("/invented", 40);
        let facts = generate(&mut conn, "/invented", &albums, &Params::for_albums(40), 1).unwrap();
        drop(conn);
        let input = Input::from_facts("/invented", &albums, &facts);
        let mut store = Sqlite::default();
        store
            .before_sample(Workload::StartupCopy, tmp.path())
            .unwrap();
        let measured = store.startup_copy(&input, tmp.path()).unwrap();
        let copy = (measured.answer)().unwrap();
        let mut original = content(&path).unwrap();
        // The copy holds the version the step starts from and no secret.
        let settings = original["settings"]["rows"].as_u64().unwrap();
        assert_eq!(copy["content"]["settings"]["rows"], settings - 1);
        original["settings"] = copy["content"]["settings"].clone();
        assert_eq!(copy["content"], original);
    }
}
