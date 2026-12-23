# Research: the store behind the catalog

Verified on `main` at `c362a9a` (2026-12-23) by a read-only survey. Paths are under
`rust/crates/`. Counts come from pattern searches and are approximate.

## What exists

### The store is not behind one crate today

- `rusqlite` 0.42.0 (`bundled`, `backup`) is a normal dependency of nine crates:
  `musaic-db`, `-ai`, `-secrets`, `-api`, `-services`, `-checks`, `-app`, `-resolve`,
  `-fsops`; dev-only in `-desktop`.
- About 70 non-test source files outside `musaic-db` name `Connection`, `Transaction` or
  `params!` (services 27, app 23, checks 11, fsops 4, secrets 2, ai, api, resolve 1 each).
- About 71 SQL statements live outside `musaic-db`, in 18 files: checks 26
  (`inputs.rs` 8, `duplicate_tracks` 5, `no_cover_art` 3, `unidentified_album` 3, …),
  services 25 (`check_fixes` 8, `startup` 5, `sidecar_import` 4, …), secrets `migrate.rs`
  13, fsops `multi_disc.rs` 7.
- Tests outside `musaic-db` hold about 460 SQL statements (api 216, app 72, services 53,
  secrets 40, checks 37, fsops 32).
- `musaic-db`'s public API is SQLite-shaped: `Error::Sqlite(rusqlite::Error)`,
  `Db::connection()`, `open_connection` (`lib.rs:127`), `immediate() -> Transaction`
  (`lib.rs:201`); nearly every public function takes `&Connection` or `&Transaction`.
- About 40 call sites open **a connection per operation or thread**; readers run beside
  one writer in WAL mode. Restore swaps the file under `DbGate`.

The prompt's premise "all SQL lives in `musaic-db`" does not hold. Closing that boundary is
the first and largest cost of any move, and is counted in the decision.

### Schema

34 live tables at v24. Version in a `schema_version` row. v16 text in `schema_v16.rs`,
v1–16 chain in `schema_migrations.rs` / `python_chain.rs`, v17–v24 in `migrate.rs:323-526`
and four `.sql` files. Foreign keys with cascades, partial unique indexes (the unresolved
research request per album, kind and digest), `CHECK`s including `json_valid` and a size
cap, `COLLATE NOCASE` on the tag vocabulary, autoincrement ids on runs and findings. No
triggers, views or text search. WAL, `foreign_keys ON`, `synchronous FULL`,
`busy_timeout` 30 s, `defer_foreign_keys` for the rename re-key.

### Query shapes

About 437 statements in `musaic-db` (delegated_work 85, migrate 41, agent 34, findings 28,
agent_operations 26, track_tags 25, renames 23, research_jobs 22, …). No window functions,
`UNION`, `OFFSET` or text search; joins reach three tables; two CTEs. Common: `ORDER BY …
LIMIT`, upserts, `RETURNING`, `IN` lists, correlated `EXISTS`, JSON functions. Some code
relies on implicit `rowid` order; ids come from `randomblob`.

Hardest, as a starting list for the inventory: `musaic-checks/src/checks/no_cover_art.rs:50`;
`fingerprints_ext.rs:240`; `research_jobs.rs:31`, `:55`, `:186`; `delegated_work.rs:269`
(twin at `:1596`), `:347`; `findings.rs:366`, `:146`; `renames.rs:140`.

### Transactions

About 65 `immediate()` sites in `musaic-db`, more in app and services, one raw `BEGIN` in
secrets. Guarantees: snapshot save with Missing marks and adoption (`albums.rs:205`); the
rename re-key with deferred foreign keys (`renames.rs:64,83`); the disc merge
(`merge.rs:363,448`) and track-row moves (`:263`); work change with audit, outbox and
event (`delegated_work.rs:616-655`); claim, lease, replay, base-revision and epoch checks;
removal's check-then-delete (`musaic-services/src/library_ops.rs:245`). Read snapshots in
`musaic-app/src/agent/events.rs:201`, `agent/tasks.rs:124`. No savepoints, `ATTACH`, pool.

### Backup and restore

Start-up copy and user backups: `VACUUM INTO` (`musaic-services/src/startup.rs:331-407`,
`backup.rs:267`), with secret rows scrubbed. v16 and older: the SQLite backup API
(`migrate.rs:216`). Restore checks the `SQLite format 3` header, copies, migrates, swaps.
`musaic-secrets/src/migrate.rs` opens the live file, backups and snapshots directly to
scrub keys. The frontend's restore picker accepts `.db`.

### Other dependents

Fixture catalogs `rust/testdata/db/` (five files) and `golden/persistence/old-schemas/`
(v01–v16 with JSON); goldens that embed schema text (`fresh-db.json`). The bench
(`scripts/bench/`) generates the 10,000-album collection and measures the Library page; it
**times no store operation**. README promises that copying the v16 file back returns a
collector to the Python app. The constitution's Technical Constraints say "Storage is the
SQLite database, migrated in place with a snapshot first."

### The candidate

redb 5.0.1 (2026-12-02), MIT OR Apache-2.0, minimum Rust 1.90 (the workspace pins 1.99.1),
not in `Cargo.lock` today. To verify from its source and documentation during the work,
not from memory: one open handle per file by default (the `ExclusiveWriter` mode, which
would end the connection-per-operation pattern; `SingleWriter` and `MultiWriter` modes allow
several processes); one writer with concurrent snapshot readers; durability
settings; whether it uses `unsafe` itself and its dependency count; file-format stability
across major versions; behaviour on a full disk and after a kill.

## Decisions

**D1. Measure the store, not the app.** A new measurement drives `musaic-db`'s own
functions for the six workloads on a catalog built from the bench collection. *Why*: the
existing bench times the page, where the store is a small part. *Rejected*: timing the UI.

**D2. Build the measured catalog once, by the app's own scan**, then add findings and
research requests in every state with a generator through `musaic-db`'s API, never by raw
inserts. *Why*: the shape is then what the app writes.

**D3. The prototype is a separate dev-only crate**, `musaic-db-proto`, an ordinary workspace
member (`publish = false`; CI's `--workspace` gates it) that nothing the app links depends on,
and which depends on neither `musaic-db` nor `rusqlite`: typed tables for albums, track rows,
findings, research requests with audit, outbox and events, and hand-kept indexes for the
measured reads. It answers the same calls as the measured `musaic-db` functions and its
results are compared with SQLite's for equality before any timing counts. *Why*: FR-009;
"do not ship two engines". *Rejected*: a feature flag inside `musaic-db`.

**D4. Whether the prototype's code reaches `main`.** The measurement harness, the
generator, the inventory and the documents do. The prototype crate is kept on the branch
and removed from the pull request unless the recommendation is to move; the decision
document records the commit that holds it.

**D5. Measures.** Median and spread of at least 15 runs after 3 warm-ups, cold and warm
file cache stated; file size after the workload and after compaction; peak resident memory
of the measuring process; release build time from clean and incremental, and binary size,
for the app with SQLite (the app cannot be built on redb in part 1; that figure is an estimate),
for each store's crate alone and for one minimal binary each. Peak memory is read per child
process (`VmHWM`, Linux only); cold runs drop the file's cached pages (Linux only).

**D6. The inventory is generated, then annotated.** A script lists every SQL statement in
the workspace's non-test sources with file and line; each gets a class (point read, range
by key, needs a hand-kept index, join in code, aggregate in code, JSON, hard) and, for the
hard ones, a sketch. SC-003 compares the script's count with the table's.

**D7. Costs are counted in the decision, not only speeds**: closing the boundary (71
statements, 70 files, 460 test statements outside `musaic-db`); 34 tables' indexes and
constraints kept by hand; replacing `VACUUM INTO`, the backup API and the key scrub; the
connection-per-operation pattern; fixture catalogs and goldens; the README's way back to
the Python app; the constitution's storage line.

**D8. The migration is designed only in outline here.** Part 3 gets its own plan after the
go-ahead, starting with a constitution amendment in the same pull request.

## Open for the owner at the stop

- The recommendation itself.
- If "move": amending the constitution's storage constraint, and giving up the documented
  way back to the Python app after later changes.
