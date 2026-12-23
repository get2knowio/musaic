//! The record kinds the generated catalog holds, column for column as SQLite
//! names them, and their indexes.

use redb::{ReadTransaction, ReadableTable, WriteTransaction};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Index, Key, Record, Result, put, table};

/// A column's bytes in a record.
pub(crate) trait Column: Sized {
    fn write(&self, out: &mut Vec<u8>);
    fn read(input: &mut &[u8]) -> Result<Self>;
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (head, rest) = input
        .split_at_checked(n)
        .ok_or_else(|| Error::Corrupt("it ends early".into()))?;
    *input = rest;
    Ok(head)
}

fn eight(input: &mut &[u8]) -> Result<[u8; 8]> {
    let mut out = [0; 8];
    out.copy_from_slice(take(input, 8)?);
    Ok(out)
}

impl Column for i64 {
    fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.to_le_bytes());
    }
    fn read(input: &mut &[u8]) -> Result<Self> {
        Ok(i64::from_le_bytes(eight(input)?))
    }
}

impl Column for f64 {
    fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.to_le_bytes());
    }
    fn read(input: &mut &[u8]) -> Result<Self> {
        Ok(f64::from_le_bytes(eight(input)?))
    }
}

impl Column for String {
    fn write(&self, out: &mut Vec<u8>) {
        // A value over 4 GiB is beyond what redb itself takes.
        out.extend_from_slice(&u32::try_from(self.len()).unwrap_or(u32::MAX).to_le_bytes());
        out.extend_from_slice(self.as_bytes());
    }
    fn read(input: &mut &[u8]) -> Result<Self> {
        let mut len = [0; 4];
        len.copy_from_slice(take(input, 4)?);
        let bytes = take(input, u32::from_le_bytes(len) as usize)?;
        String::from_utf8(bytes.to_vec()).map_err(|e| Error::Corrupt(e.to_string()))
    }
}

impl<T: Column> Column for Option<T> {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            None => out.push(0),
            Some(value) => {
                out.push(1);
                value.write(out);
            }
        }
    }
    fn read(input: &mut &[u8]) -> Result<Self> {
        Ok(match take(input, 1)?[0] {
            0 => None,
            _ => Some(T::read(input)?),
        })
    }
}

macro_rules! records {
    ($(
        $name:ident in $table:literal {
            $($column:ident: $type:ty),* $(,)?
        }
        key($row:ident) $key:expr,
        indexes $indexes:expr;
    )*) => {
        $(
            #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
            #[serde(deny_unknown_fields)]
            pub struct $name {
                $(pub $column: $type,)*
            }

            impl Record for $name {
                const TABLE: &'static str = $table;

                fn key(&self) -> Vec<u8> {
                    let $row = self;
                    $key.done()
                }

                fn indexes(&self) -> Vec<Index> {
                    let build: fn(&Self) -> Vec<Index> = $indexes;
                    build(self)
                }

                fn encode(&self) -> Vec<u8> {
                    let mut out = Vec::new();
                    $(self.$column.write(&mut out);)*
                    out
                }

                fn decode(mut input: &[u8]) -> Result<Self> {
                    let input = &mut input;
                    Ok(Self {
                        $($column: Column::read(input)?,)*
                    })
                }
            }
        )*

        /// Every table, by its SQLite name.
        pub const TABLES: [&str; [$($table),*].len()] = [$($table),*];

        pub(crate) fn import(txn: &WriteTransaction, name: &str, rows: Vec<Value>) -> Result<()> {
            match name {
                $($table => {
                    for row in rows {
                        let row: $name = serde_json::from_value(row)
                            .map_err(|e| Error::Corrupt(format!("{name}: {e}")))?;
                        put(txn, &row)?;
                    }
                    Ok(())
                })*
                other => Err(Error::Corrupt(format!("the prototype has no table {other}"))),
            }
        }

        pub(crate) fn dump(txn: &ReadTransaction) -> Result<Vec<(String, Vec<Value>)>> {
            let mut out = Vec::new();
            $({
                let mut rows = Vec::new();
                for entry in txn.open_table(table($table))?.iter()? {
                    let row = $name::decode(entry?.1.value())?;
                    rows.push(serde_json::to_value(row).map_err(|e| Error::Corrupt(e.to_string()))?);
                }
                out.push(($table.to_owned(), rows));
            })*
            Ok(out)
        }

        /// Every index entry the records call for, with the key that owns it.
        pub(crate) fn indexes(
            txn: &ReadTransaction,
            found: &mut dyn FnMut(Index, Vec<u8>),
        ) -> Result<()> {
            $(
                for entry in txn.open_table(table($table))?.iter()? {
                    let (key, value) = entry?;
                    for index in $name::decode(value.value())?.indexes() {
                        found(index, key.value().to_vec());
                    }
                }
            )*
            Ok(())
        }
    };
}

/// Every index table.
pub(crate) const INDEXES: [&str; 12] = [
    "ix_albums_library",
    "ix_albums_path",
    "ix_finding_key",
    "ix_open_by_seen",
    "ix_open_by_check",
    "ix_runs_by_check",
    "ix_work_by_state",
    "ix_unresolved",
    "ix_leases",
    "ix_events_by_time",
    "ix_events_by_work",
    "ix_pending_approvals",
];

fn index(table: &'static str, key: Key) -> Index {
    Index {
        table,
        key: key.done(),
        unique: false,
    }
}

fn unique(table: &'static str, key: Key) -> Index {
    Index {
        unique: true,
        ..index(table, key)
    }
}

fn k() -> Key {
    Key::default()
}

pub(crate) const UNRESOLVED: [&str; 4] = ["queued", "claimed", "running", "awaiting_review"];

records! {
    SchemaVersion in "schema_version" { version: i64 }
    key(_row) k().number(1),
    indexes |_| Vec::new();

    Library in "libraries" { path: String, scanned_at: String }
    key(r) k().text(&r.path),
    indexes |_| Vec::new();

    AlbumRow in "albums" {
        id: String, library_path: String, path: String, dir_name: Option<String>,
        title: Option<String>, artist: Option<String>, album_artist: Option<String>,
        year: Option<String>, genre: Option<String>, track_count: i64, total_seconds: f64,
        has_embedded_cover: i64, cover_file: Option<String>, sample_track: String,
        dir_mtime: f64, dir_artist: Option<String>, dir_album: Option<String>,
        is_compilation: i64, disc_number: Option<i64>, disc_total: Option<i64>,
        sample_rate: Option<i64>, bits_per_sample: Option<i64>, channels: Option<i64>,
        track_numbers_json: Option<String>, mb_release_group_mbid: Option<String>,
        mb_release_mbid: Option<String>, mb_match_score: Option<i64>,
        mb_last_checked_at: Option<String>, album_artist_sort: Option<String>,
        artist_sort: Option<String>, album_sort: Option<String>,
        track_artists_json: Option<String>, metadata_ai_acted_on_at: Option<String>,
        missing_since: Option<String>, track_discs_json: Option<String>,
        tag_disc_total: Option<i64>,
    }
    key(r) k().text(&r.id),
    indexes |r| vec![
        index("ix_albums_library", k().text(&r.library_path).text(&r.id)),
        unique("ix_albums_path", k().text(&r.path)),
    ];

    Setting in "settings" { key: String, value: String }
    key(r) k().text(&r.key),
    indexes |_| Vec::new();

    CheckRun in "check_runs" {
        id: i64, check_id: String, started_at: String, completed_at: Option<String>,
        status: String, library_path: String, scope: String, issue_count: i64,
        error: Option<String>, duration_ms: Option<i64>,
    }
    key(r) k().number(r.id),
    indexes |r| if r.status == "running" {
        Vec::new()
    } else {
        vec![index("ix_runs_by_check", k().text(&r.check_id).number(r.id))]
    };

    Finding in "check_findings" {
        id: i64, check_id: String, album_id: Option<String>, severity: String,
        summary: String, detail_json: Option<String>, first_seen_at: String,
        last_seen_at: String, resolved_at: Option<String>, ignored_at: Option<String>,
        ignored_reason: Option<String>,
    }
    key(r) k().number(r.id),
    indexes |r| {
        let mut out = vec![unique(
            "ix_finding_key",
            finding_key(&r.check_id, r.album_id.as_deref(), &r.summary),
        )];
        if r.resolved_at.is_none() && r.ignored_at.is_none() {
            out.push(index(
                "ix_open_by_seen",
                k().backwards(&r.last_seen_at).number(r.id),
            ));
            out.push(index(
                "ix_open_by_check",
                k().text(&r.check_id).backwards(&r.last_seen_at).number(r.id),
            ));
        }
        out
    };

    Fingerprint in "track_fingerprints" {
        album_id: String, filename: String, fingerprint: String, duration_s: f64,
        acoustid_recording_mbid: Option<String>, acoustid_score: Option<f64>,
        last_computed_at: String, fingerprint_impl: String,
        acoustid_lookup_state: Option<String>, acoustid_lookup_failures: i64,
        acoustid_retry_after: Option<String>,
    }
    key(r) k().text(&r.album_id).text(&r.filename),
    indexes |_| Vec::new();

    TrackTag in "track_tags" { album_id: String, filename: String, tag: String, created_at: String }
    key(r) k().text(&r.album_id).text(&r.filename).text(&r.tag),
    indexes |_| Vec::new();

    LibraryEpoch in "library_epoch" {
        singleton: i64, epoch: String, root_bound: i64, root: Option<String>,
    }
    key(r) k().number(r.singleton),
    indexes |_| Vec::new();

    Work in "delegated_work" {
        id: String, schema_version: i64, group_id: String, kind: String, album_id: String,
        library_epoch: String, base_revision: String, state: String, revision: i64,
        input_json: String, input_digest: String, created_at: i64, updated_at: i64,
        available_at: i64, principal_id: Option<String>, lease_token_hash: Option<String>,
        lease_expires_at: Option<i64>, claim_generation: i64, attempts: i64,
        max_attempts: i64, last_error: Option<String>, result_id: Option<String>,
        legacy_job_id: Option<String>, review_reserved: i64, batch_id: Option<String>,
    }
    key(r) k().text(&r.id),
    indexes |r| {
        let mut out = vec![index("ix_work_by_state", k().text(&r.state).text(&r.id))];
        if UNRESOLVED.contains(&r.state.as_str()) {
            out.push(unique(
                "ix_unresolved",
                k().text(&r.library_epoch)
                    .text(&r.album_id)
                    .text(&r.kind)
                    .text(&r.input_digest),
            ));
        }
        if let Some(expires) = r.lease_expires_at {
            out.push(index("ix_leases", k().number(expires).text(&r.id)));
        }
        out
    };

    GroupAlias in "work_group_aliases" { old_group_id: String, group_id: String }
    key(r) k().text(&r.old_group_id),
    indexes |_| Vec::new();

    Attempt in "work_attempts" {
        work_id: String, generation: i64, principal_id: String, lease_token_hash: String,
        started_at: i64, expires_at: i64, progress_sequence: i64, stage: Option<String>,
        completed: Option<i64>, total: Option<i64>, message: Option<String>,
        finished_at: Option<i64>, terminal_reason: Option<String>,
        last_heartbeat_at: Option<i64>,
    }
    key(r) k().text(&r.work_id).number(r.generation),
    indexes |_| Vec::new();

    WorkResult in "work_results" {
        id: String, work_id: String, input_digest: String, digest: String,
        result_json: String, validation: String, created_at: i64,
    }
    key(r) k().text(&r.id),
    indexes |_| Vec::new();

    Replay in "work_replays" {
        library_epoch: String, principal_id: String, operation: String, replay_key: String,
        request_digest: String, response_json: String,
    }
    key(r) k().text(&r.library_epoch)
        .text(&r.principal_id)
        .text(&r.operation)
        .text(&r.replay_key),
    indexes |_| Vec::new();

    Audit in "delegation_audit" {
        sequence: i64, library_epoch: String, work_id: Option<String>,
        operation_id: Option<String>, transition: String, recorded_at: i64,
    }
    key(r) k().number(r.sequence),
    indexes |_| Vec::new();

    Outbox in "delegation_outbox" {
        sequence: i64, library_epoch: String, work_id: Option<String>,
        operation_id: Option<String>,
    }
    key(r) k().number(r.sequence),
    indexes |_| Vec::new();

    Event in "delegation_events" {
        sequence: i64, library_epoch: String, work_id: String, event_type: String,
        kind: String, state: String, revision: i64, committed_at: i64,
        batch_id: Option<String>,
    }
    key(r) k().number(r.sequence),
    indexes |r| vec![
        index("ix_events_by_time", k().number(r.committed_at).number(r.sequence)),
        index("ix_events_by_work", k().text(&r.work_id).number(r.sequence)),
    ];

    EventState in "delegation_event_state" { singleton: i64, pruned_through: i64 }
    key(r) k().number(r.singleton),
    indexes |_| Vec::new();

    Batch in "work_batches" {
        id: String, library_epoch: String, check_id: String, started_at: i64,
        finished_at: Option<i64>,
    }
    key(r) k().text(&r.id),
    indexes |_| Vec::new();

    Pairing in "agent_pairings" {
        id: String, name: String, scopes: String, secret_fingerprint: String,
        created_at: String, last_used_at: Option<String>, revoked_at: Option<String>,
    }
    key(r) k().text(&r.id),
    indexes |_| Vec::new();

    Proposal in "agent_proposals" {
        id: String, pairing_id: String, album_id: String, base_revision: String,
        patch: String, digest: String, kinds: String, diff: String, created_at: String,
        expires_at: String,
    }
    key(r) k().text(&r.id),
    indexes |_| Vec::new();

    Approval in "agent_approvals" {
        id: String, pairing_id: String, action: String, proposal_id: Option<String>,
        request: Option<String>, request_digest: String, album_revision: Option<String>,
        kinds: String, state: String, reason: Option<String>, created_at: String,
        expires_at: String, decided_at: Option<String>, operation_id: Option<String>,
    }
    key(r) k().text(&r.id),
    indexes |r| if r.state == "pending" {
        vec![index("ix_pending_approvals", k().text(&r.created_at).text(&r.id))]
    } else {
        Vec::new()
    };
}

/// A library-level finding (no album) has its own place in the key.
pub(crate) fn finding_key(check_id: &str, album_id: Option<&str>, summary: &str) -> Key {
    let key = k().text(check_id);
    match album_id {
        Some(album) => key.text("a").text(album),
        None => key.text("-"),
    }
    .text(summary)
}
