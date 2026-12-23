//! The same eight workloads on the prototype, with the same answers.
//!
//! The app would hold one handle on a redb file (its default mode locks it),
//! so only `open` and the start-up copy open one inside the time.

use std::path::{Path, PathBuf};

use musaic_db::delegation_events::RETENTION_MS;
use musaic_db_proto::{ClaimRequest, Db, Event, Finding, Options, ScannedAlbum, TABLES, Work};
use serde_json::{Value, json};

use super::{Connection, Input, Measured, Store, Workload, sqlite, timed};
use crate::canonical::{sorted, summarize};
use crate::fixture::SCANNED_AT;
use crate::{Result, text};

/// How many event rows one page of `events_read` holds, as for SQLite.
const PAGE: usize = 100;

#[derive(Default)]
pub struct Redb {
    pub options: Options,
    held: Option<Db>,
}

/// Fill a new file at `redb` from the SQLite catalog at `from`, and compare
/// the row count of every table.
pub fn fill(from: &Path, redb: &Path) -> Result<()> {
    let _ = std::fs::remove_file(redb);
    let tables = sqlite::dump(from)?;
    let db = Db::create(redb, &Options::default()).map_err(text)?;
    let mut expected = Vec::new();
    for (name, rows) in tables {
        if rows.is_empty() {
            continue;
        }
        if !TABLES.contains(&name.as_str()) {
            return Err(format!(
                "the prototype has no table {name}, which holds rows"
            ));
        }
        expected.push((name.clone(), rows.len()));
        db.import(&name, rows).map_err(text)?;
    }
    let held = db.dump().map_err(text)?;
    for (name, count) in expected {
        let found = held
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(0, |(_, rows)| rows.len());
        if found != count {
            return Err(format!("{name}: {count} rows in SQLite, {found} in redb"));
        }
    }
    db.check_indexes().map_err(text)
}

/// The content of the catalog at `path`, per table, comparable with SQLite's.
pub fn content(path: &Path) -> Result<Value> {
    let db = Db::open(path, &Options::default()).map_err(text)?;
    let epoch = db.epoch().map_err(text)?;
    Ok(summarize(db.dump().map_err(text)?, &epoch))
}

fn finding(f: &Finding) -> Value {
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

fn event(e: &Event) -> Value {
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

/// The request in the shape of `musaic-db`'s row.
fn work(w: &Work) -> Value {
    let mut value = serde_json::to_value(w).unwrap_or(Value::Null);
    if let Some(map) = value.as_object_mut() {
        map.remove("schema_version");
    }
    value["review_reserved"] = json!(w.review_reserved != 0);
    value["library_epoch"] = json!("<epoch>");
    value
}

impl Redb {
    pub fn with(options: Options) -> Self {
        Self {
            options,
            held: None,
        }
    }

    fn file_in(dir: &Path) -> PathBuf {
        dir.join("catalog.redb")
    }

    fn held(&self) -> Result<&Db> {
        self.held
            .as_ref()
            .ok_or_else(|| "no handle is open".to_owned())
    }

    fn content_after(&mut self, dir: &Path) -> impl FnOnce() -> Result<Value> + 'static {
        // The writer's handle locks the file; the reader of the content needs
        // its own.
        self.held = None;
        let path = Self::file_in(dir);
        move || content(&path)
    }
}

impl Store for Redb {
    fn name(&self) -> &'static str {
        "redb"
    }

    fn file(&self) -> &'static str {
        "catalog.redb"
    }

    fn connections(&self, workload: Workload) -> &'static [Connection] {
        match workload {
            Workload::Open | Workload::StartupCopy => &[Connection::PerOp],
            _ => &[Connection::Open],
        }
    }

    fn before_sample(&mut self, workload: Workload, dir: &Path) -> Result<()> {
        if workload == Workload::StartupCopy {
            let db = Db::open(&Self::file_in(dir), &self.options).map_err(text)?;
            db.set_schema_version(musaic_db::SCHEMA_VERSION - 1)
                .map_err(text)?;
        }
        Ok(())
    }

    fn start(&mut self, _workload: Workload, dir: &Path, connection: Connection) -> Result<()> {
        if connection == Connection::Open && self.held.is_none() {
            self.held = Some(Db::open(&Self::file_in(dir), &self.options).map_err(text)?);
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.held = None;
    }

    fn open(&mut self, _input: &Input, dir: &Path) -> Result<Measured> {
        let path = Self::file_in(dir);
        let (millis, (db, epoch)) = timed(|| {
            let db = Db::open(&path, &self.options).map_err(text)?;
            let epoch = db.epoch().map_err(text)?;
            Ok((db, epoch))
        })?;
        let version = db.schema_version().map_err(text)?;
        drop(db);
        Ok(Measured {
            millis,
            answer: Box::new(move || Ok(json!({ "epoch": epoch, "schema_version": version }))),
        })
    }

    fn snapshot_save(&mut self, input: &Input, dir: &Path) -> Result<Measured> {
        let db = self.held()?;
        let (millis, saved) = timed(|| {
            let albums: Vec<ScannedAlbum> = input
                .albums
                .iter()
                .map(|a| ScannedAlbum::new(&input.library, a))
                .collect();
            db.save_snapshot(&input.library, SCANNED_AT, &input.now_iso, &albums)
                .map_err(text)
        })?;
        let content = self.content_after(dir);
        Ok(Measured {
            millis,
            answer: Box::new(move || {
                Ok(json!({
                    "returned": [
                        saved.upserted_count,
                        saved.newly_missing,
                        saved.returned,
                        saved.inserted,
                    ],
                    "content": content()?,
                }))
            }),
        })
    }

    fn review_read(&mut self, input: &Input, _dir: &Path) -> Result<Measured> {
        let db = self.held()?;
        let (millis, parts) =
            timed(|| db.review_read(&input.library, &input.now_iso).map_err(text))?;
        Ok(Measured {
            millis,
            answer: Box::new(move || {
                let albums = parts
                    .albums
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
                            a.is_compilation != 0,
                            a.missing_since.is_some()
                        ])
                    })
                    .collect();
                let requests = parts
                    .requests
                    .iter()
                    .map(|r| {
                        json!([
                            r.work.id,
                            r.work.group_id,
                            r.work.album_id,
                            r.work.kind,
                            r.work.state,
                            r.outcome,
                            r.work.created_at
                        ])
                    })
                    .collect();
                let approvals: Vec<Value> = parts
                    .approvals
                    .iter()
                    .map(|(a, album)| json!([a.id, a.action, album, a.expires_at]))
                    .collect();
                let runs = parts
                    .runs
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
                    "findings": parts.findings.iter().map(finding).collect::<Vec<_>>(),
                    "requests": sorted(requests),
                    "approvals": approvals,
                    "runs": sorted(runs),
                }))
            }),
        })
    }

    fn findings_list(&mut self, input: &Input, _dir: &Path) -> Result<Measured> {
        let db = self.held()?;
        let (millis, (all, one)) = timed(|| {
            // 10,000 is `list_findings`'s own default.
            let all = db.list_findings(None, 10_000).map_err(text)?;
            let one = db
                .list_findings(Some(&input.check_id), usize::MAX)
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
        let db = self.held()?;
        let (millis, reply) = timed(|| {
            db.claim(&ClaimRequest {
                work_id,
                principal_id: &input.principal,
                idempotency_key: &key,
                request_digest: "bench",
                lease_token_hash: "bench-token",
                now: input.now_ms,
            })
            .map_err(text)
        })?;
        // A series keeps its handle from sample to sample: the content is only
        // asked for when the answers are compared, after `stop`.
        let path = Self::file_in(dir);
        Ok(Measured {
            millis,
            answer: Box::new(move || Ok(json!({ "returned": reply, "content": content(&path)? }))),
        })
    }

    fn events_read(&mut self, _input: &Input, _dir: &Path) -> Result<Measured> {
        let db = self.held()?;
        let (millis, page) = timed(|| db.events_read(PAGE).map_err(text))?;
        Ok(Measured {
            millis,
            answer: Box::new(move || {
                Ok(json!({
                    "head": page.head,
                    "pruned_through": page.pruned_through,
                    "rows": page
                        .rows
                        .iter()
                        .map(|(e, w)| json!([event(e), w.as_ref().map(work)]))
                        .collect::<Vec<_>>(),
                }))
            }),
        })
    }

    fn events_trim(&mut self, input: &Input, dir: &Path) -> Result<Measured> {
        let cutoff = input.now_ms - RETENTION_MS;
        let db = self.held()?;
        let (millis, gone) = timed(|| db.prune_events(cutoff).map_err(text))?;
        let content = self.content_after(dir);
        Ok(Measured {
            millis,
            answer: Box::new(move || Ok(json!({ "returned": gone, "content": content()? }))),
        })
    }

    fn startup_copy(&mut self, _input: &Input, dir: &Path) -> Result<Measured> {
        let path = Self::file_in(dir);
        let snapshots = dir.join("snapshots");
        std::fs::create_dir_all(&snapshots).map_err(text)?;
        let target = snapshots.join("copy.redb");
        let (millis, ()) = timed(|| {
            let db = Db::open(&path, &self.options).map_err(text)?;
            db.copy_to(&target, &self.options, &musaic_secrets::SECRET_KEYS)
                .map_err(text)
        })?;
        Ok(Measured {
            millis,
            answer: Box::new(move || Ok(json!({ "content": content(&target)? }))),
        })
    }

    fn compact(&mut self, path: &Path) -> Result<()> {
        Db::open(path, &self.options)
            .map_err(text)?
            .compact()
            .map_err(text)
    }
}
