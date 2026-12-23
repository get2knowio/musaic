# Tasks: Decide with evidence whether the catalog moves to another store (part 1)

**Input**: `specs/012-redb-catalog-store/` (spec.md, plan.md, research.md, data-model.md, contracts/, quickstart.md)

**Scope**: part 1 only: the evaluation (user story 1), ending at the stop (user story 2). User stories 3 and 4 have no tasks here (see "Part 3" at the end).

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phases 2 to 5 are the plan's slices 1 to 4, in order. `[P]` marks a task that shares no file with, and does not depend on, the other `[P]` tasks beside it.

**Tests**: required. Write them first, see them fail for the stated reason, then implement. A slice is finished only at its checkpoint.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules 1–7 are binding: (1) publish events, and never invoke the fan-out; (2) findings store references, and dialogs re-derive; (3) path identity by same-file, never by string; (4) one accessor per album-field cascade; (5) SSE-driven cache invalidation: the UI never calls `invalidateQueries` from a mutation handler, and uses `staleTime: Infinity` unless a comment says why; (6) presence is data: scans observe, users decide, and anything that touches album files skips Missing albums; (7) every face goes through `musaic_app::ops`: routes only parse, call one operation and render, and every new route gets a row in `docs/operations.md`. The security posture holds too: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, and keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` must be clean.
- Never point a development run at `~/.musaic` or at a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. This part needs none. Fixture databases are copied to a temp dir before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.
- Keep workspaces clean: remove the collection, venv, build directories and scratch you made; stop only the programs you started.
- **This part changes no operation, event, route, UI, schema or line of `musaic-db`'s sources.** If a task seems to need one, stop and report it.

## Notes for the implementer

Found in the code and in redb 5.0.1's published source while writing the tasks. **Where they differ from the plan, research or contracts, these notes win.** Line numbers are at `437aa4a`; T001 re-checks them. Paths are under `rust/crates/` unless they start with another top-level directory.

- **N1. No crate can be "excluded from the default build" and still be gated.** `members = ["crates/*"]` takes in every folder there. CI runs clippy and tests with `--workspace`, which ignores `default-members`; a workspace `exclude` would give the crate its own lockfile and take it out of fmt, clippy and the `[workspace.lints]` that forbid `unsafe`. So both new crates are ordinary members with `publish.workspace = true` (which is `false`) and `[lints] workspace = true`. They stay out of the app because nothing the app links depends on them, and T022 and T032 test that. Each costs `--workspace` runs its own compile, so tests use at most 200 synthetic album rows, no audio and no timing. Installers are built from `musaic-desktop` alone, and `scripts/desktop_notices.py` reads that crate's manifest, so neither is affected.
- **N2. Dependency direction.** `musaic-db-proto` depends on `redb`, `musaic-core`, `serde`, `serde_json` and `thiserror`, never on `musaic-db` or `rusqlite`; otherwise its build time and binary size would include SQLite. It has its own row types. `musaic-store-bench` depends on both stores and converts both answers to one canonical JSON form for the equality check. All redb code of the harness sits in `musaic-store-bench/src/stores/redb.rs`, one match arm, one binary's worth of build rows and one dependency line, so that T048 can take it out cleanly.
- **N3. `review_read` on this branch.** Spec 011's one consistent read (`musaic-db/src/review.rs`, `begin` and `read`) is on the unmerged branch `011-one-review-decision` (PR #438), although `CLAUDE.md` may already describe it. Without it, the workload is the store reads behind today's Review: `findings::list_findings` (`findings.rs:423`), `findings::open_counts` (`:453`) and `last_runs` (`:144`), `delegated_work::desktop_items` (`delegated_work.rs:267`) and `batches` (`:1582`), `research_jobs::latest` (`research_jobs.rs:29`) and `research_history::list_history_only` (`research_history.rs:123`). Today they run on separate connections; the harness runs them in one read transaction for both stores and says so. If #438 is on `main` when T001 runs, use `review::begin` + `review::read` instead. 011 leaves the schema at v24.
- **N4. What each workload calls.**

  | Workload | `musaic-db` calls for one sample | State before each sample |
  |---|---|---|
  | `open` | `Db::open_or_create` (`lib.rs:270`), as the app does, then `delegated_work::epoch` (`delegated_work.rs:122`) as the first read; close is outside the timing | unchanged |
  | `snapshot_save` | `albums::save_snapshot` (`albums.rs:184`, which is `save_snapshot_adopting` `:205`, the call in `musaic-services/src/scan.rs:1489`) with the scanned albums less 100, so rows are refreshed and 100 go Missing | fresh copy |
  | `review_read` | N3 | unchanged |
  | `findings_list` | `findings::list_findings` (`findings.rs:423`) twice: the default filter, and one `check_id` with `limit: Some(i64::MAX)` as `musaic-checks/src/runner.rs:454` asks | unchanged |
  | `work_change` | `delegated_work::claim` (`delegated_work.rs:786`): request, attempt, replay, audit, outbox and event row in one transaction | fresh copy per series; each sample claims another queued request |
  | `events_read` | in one read transaction, as `musaic-app/src/agent/events.rs:192`: `epoch`, `delegation_events::head` (`delegation_events.rs:77`), `pruned_through` (`:93`), `page` (`:120`) in pages of 100, and `delegated_work::get` (`:209`) per row | unchanged |
  | `events_trim` | `delegation_events::prune` (`delegation_events.rs:167`) with the cutoff of `agent/events.rs:310` | fresh copy |
  | `startup_copy` | N5 | fresh copy |

  Every connection is opened with `open_connection` (`lib.rs:127`) unless the row says otherwise. The connection's opening is inside the timing for reads and for `work_change`, because the app opens one per operation; for redb the one shared handle is open beforehand. That difference is a real gain of the candidate, so also record SQLite with the connection already open.
- **N5. The start-up copy does nothing on a current catalog.** `snapshot_before_schema_step` (`musaic-services/src/startup.rs:330`) returns `NotNeeded` at v24, so calling it on the measured catalog would time nothing. Run it on a scratch copy whose `schema_version` row is set to 23: the function reads only that number, then does the real work (`backup::vacuum_into`, `backup.rs:267`, removal of secret rows, a second `VACUUM`). Assert that it returned `Taken`. This one `UPDATE` on a throwaway copy is the only raw write statement the harness may hold. An ordinary start makes no copy at all: the decision says so and does not count this workload as start-up time.
- **N6. The catalog can be built through `musaic-db` alone.** `make_job_fixtures.rs` is no model: it inserts raw rows into the old job table. Use `tests/delegated_work.rs` as the pattern. The scan is `musaic_scan::scan_library` (`musaic-scan/src/scan.rs:266`) on `py_resolve(root)`, then `albums::save_snapshot`. Findings: `insert_run` (`findings.rs:85`), `upsert_finding` (`:176`), `ignore_finding` (`:464`), `resolve_unseen` (`:320`), `complete_run` (`:100`). Requests: `enqueue` (`delegated_work.rs:395`) and `enqueue_batched` (`:431`) give `queued`; `claim` `claimed`; `progress` (`:1133`) `running`; `complete` (`:1188`) with `validation: "verified"` `awaiting_review`; then `reserve_review` (`:1714`) and `finish_review` (`:1762`, `"applied"`) `applied`; `discard` (`:1807`) `discarded`; `fail` (`:1391`, not retryable) `failed`; `cancel_from_desktop` (`:1475`) `cancelled`. Every call takes `now`, so events older than the seven days of `RETENTION_MS` are made by passing an older time. Holders need `agent::insert_pairing` (`agent.rs:44`). Fingerprints: `fingerprints_ext::upsert_track_fingerprint` (`fingerprints_ext.rs:83`); tags: `track_tags::add_track_tag` (`track_tags.rs:69`). Each call commits by itself with a disk sync, so `prepare` sets `synchronous = OFF` on its own connection; the measured connections never do.
- **N7. Same content on both sides.** File size and the copy mean something only if the prototype holds everything the generated catalog holds, fingerprints and tags included (a real catalog's bulk is fingerprints; the bench albums have one track each, so generate about 12 fingerprint rows an album with a realistic text length). Generate only record kinds the prototype models, list every table left empty, and compare row counts of every non-empty table. The redb file is filled by the harness from the SQLite catalog, never generated a second time: the library epoch is random (`delegated_work.rs:129`).
- **N8. The collection is cheap.** `scripts/bench/gen_bench_library.py` needs the four pinned Python packages, which this container's `python3` lacks: make the venv of `scripts/bench/README.md`. 500 albums took 1.9 s and 16 MB here, so 10,000 need about 40 s and 320 MB (the README says about 300 MB). The 10 GB the README asks for are mostly builds; T041's clean release builds need several GB too, so give them their own `CARGO_TARGET_DIR` under the scratch folder and delete it. 40 GB were free.
- **N9. Memory, cold cache and platforms.** A process's peak (`VmHWM` in `/proc/self/status`) never falls, so `run` starts one child process per workload and store. A file's cached pages are dropped without root and without `unsafe` by syncing the file, then `dd if=FILE iflag=nocache count=0` (checked here: 4,883 cached pages before, 0 after); do it for the `-wal` file too. Both exist only on Linux: elsewhere the field is `null` and only warm runs are made. The crates must still compile and pass their tests on macOS and Windows, which CI requires.
- **N10. The app cannot be built on redb in part 1**, since nine crates link `rusqlite`. The build row of data-model.md, `target = app`, exists only for SQLite. Measure per store: the store's crate alone (`-p musaic-db`, `-p musaic-db-proto`) and one minimal binary each that opens, writes and reads. The app with redb is an estimate (the app, less SQLite's share, plus redb's) and is labelled as one everywhere.
- **N11. Three rules are not yet decidable as written.** (a) "Slower by more than 10%" (spec) meets "a difference inside the spread is no difference" (data-model.md) and "reproduced within 15%" (SC-002). (b) "Start-up" has no defined measure. (c) "The work is judged smaller than what it saves" is a judgement. T004 fixes the reading before any sample exists, which FR-001 requires.
- **N12. "The inventory agrees with the script" holds at one commit.** Line numbers move with every later change, so `inventory.md` records the commit it was made at, `--check` is run at that commit, and no CI step or Rust test runs it. A quick pattern search found about 400 statements in `musaic-db` and 58 outside it, not 437 and 71: the script's own definition decides, and the decision uses its counts.
- **N13. Facts about redb 5.0.1, read from the crate source** (`https://static.crates.io/crates/redb/redb-5.0.1.crate`, also in `~/.cargo/registry` after `cargo fetch`). docs.rs is not needed; `docs/design.md` and `CHANGELOG.md` are in the crate. T031 re-verifies each with file and line.
  - *One handle*: the default `ExclusiveWriter` locks the whole file, and a second open answers `DatabaseAlreadyOpen`. But `ConcurrencyMode::SingleWriter` and `MultiWriter` (`src/db.rs`) allow several processes, so research.md's "one process and one open handle per file" is the default, not a limit. `MultiWriter` always commits in two phases and records allocator state. Measure the default.
  - *Transactions*: one writer (`begin_write` waits), snapshot readers beside it.
  - *Durability*: `Immediate` (default, one sync per commit) or `None`. `Immediate` is the counterpart of SQLite's WAL with `synchronous = FULL`; never measure `None`.
  - *After a crash* the next open walks the whole file unless commits used `set_quick_repair(true)`, which makes commits slower. Measure both ways.
  - *Corruption*: a plain open trusts the file and may panic on one damaged from outside; `set_check_integrity_on_open` reports it instead, reading the whole file.
  - *Cache*: 1 GiB by default, against about 2 MB for a SQLite connection. Measure the default and 64 MiB, or the memory figures mislead.
  - *After an I/O error* every later call answers `PreviousIo` until the file is reopened.
  - *Format*: version 3 only; v1 and v2 files need 2.6 to upgrade. Major versions 3.0, 4.0 and 5.0 came out within 16 months (2025-08, 2026-04, 2026-11), and 5.0 changed the stored encoding of some `Option` types.
  - *`unsafe`*: used in six source files. *Dependencies*: only `libc` on Linux and Apple platforms with default features. *Licence*: MIT OR Apache-2.0.
- **N14. Full disk without root.** `StorageBackend` (`src/db.rs:72`) can be wrapped so that writes fail after a number of bytes, and so that writes since the last sync are thrown away, which imitates a power cut. For the same trial on SQLite, `PRAGMA max_page_count` gives a full-disk error. Killing a process is not a power cut: the system still writes its cached pages. The decision says which was tried.
- **N15. A squash merge drops the prototype's commit from `main`**, and deleting the branch leaves it reachable only through the pull request's ref. Push the branch and have the pull request open **before** T048 removes the crate, and record the full commit id.

---

## Phase 1: Before anything is measured

- [X] T001 **Gate.** Check whether PR #438 (spec 011) is on `origin/main`. If it is, merge `main` into `012-redb-catalog-store` and use `review::begin`/`read` for `review_read` (N3); if not, go on with today's reads. Re-check every file:line of N3 to N6 and correct this file and `specs/012-redb-catalog-store/research.md` where they moved. Record the results, the base commit and which `review_read` is measured in `specs/012-redb-catalog-store/evidence/checks.md` (new).
- [X] T002 [P] Correct the design documents where the notes win: `specs/012-redb-catalog-store/plan.md` and `research.md` D3 (N1, N2), D5 (N9, N10) and "The candidate" (N13); `data-model.md` (build row targets `app`, `app-estimated`, `store-crate`, `minimal-binary`; sample fields `cache_setting` and `connection`; `null` allowed for `rss_peak_kib`); `contracts/measurement.md` ("the same process" becomes "the same harness binary, one child process per workload and store"); `quickstart.md` (the venv, `--store redb` only at the recorded commit, the inventory check at its commit).
- [X] T003 [P] Record the measuring machine in `specs/012-redb-catalog-store/evidence/environment.json` (new): processor model and count, memory, file system of the scratch folder (it must not be tmpfs), kernel, `rustc`, `rusqlite` and bundled SQLite versions, redb version. No host name, user name or home path.
- [ ] T004 [US1] Write section 1, "Rules", of `specs/012-redb-catalog-store/decision.md` (new) and have it committed **before the first sample** (FR-001). Quote the clarification's rules, then fix their reading (N11):
  - *Left open in this run*: section 1 is written and was fixed before the first sample (its hash and time are in `evidence/checks.md`), but the run could not commit, so the "committed before" part is not done. The parent commits.
  - *difference*: a difference counts only if the p10–p90 ranges of the two stores do not overlap; "slower" is then a median above 1.10 times SQLite's, "better" a median at or below 0.80 times it. Each cache state is judged by itself;
  - *start-up* is the cold `open` workload; *the scan's save* is `snapshot_save`;
  - *build time and binary size together* means both, for the app, by N10's estimate; if the measured shares cannot carry 20%, that branch is not met;
  - *configuration*: redb's defaults decide; other cache sizes and quick repair are reported beside them;
  - *loses nothing a collector relies on* is answered per guarantee of FR-005 and per item of FR-006;
  - *the work is smaller than what it saves* is a judgement: list the counts it rests on, and say that the owner may judge otherwise.

**Checkpoint**: the rules exist in a commit older than every sample.

---

## Phase 2: Slice 1, the inventory (User Story 1, P1)

**Goal**: every question the app asks its store, with its answer without SQL.

**Independent test**: pick any statement in a non-test source file; it is in the table. `inventory.py --check` reports equal counts.

- [X] T005 [P] [US1] `scripts/bench/store/test_inventory.py` (new, standard library, run by hand as `python3 -m unittest discover -s scripts/bench/store -p "test_*.py"`), on small invented sources in a temp dir. It finds one-line, multi-line, raw and `format!` literals and the statements of `.sql` files and `execute_batch` text; skips comments, `#[cfg(test)]` modules, `tests/` folders and `musaic-testdata`; counts a statement assembled from parts once, at its verb. The count check passes for a matching table and fails, naming file and line, for a table with a row missing, a row too many, and a row at another line. Must fail before T006.
- [X] T006 [US1] `scripts/bench/store/inventory.py` (new, standard library): lists every SQL statement in the non-test sources of `rust/crates/`, with file, line, module, kind and tables. The definition of "one statement" stands in the module's text. `--write FILE` makes the table skeleton and keeps the annotations of rows it recognises by file and statement text; `--check FILE` compares count and rows, exits 1 on a difference, and warns when the tree is not at the commit the file names (N12). It leaves out `musaic-store-bench` and `musaic-db-proto` by name.
- [X] T007 [US1] `specs/012-redb-catalog-store/inventory.md` (new): commit, definition, totals per crate and per class, and one row per statement with the fields of data-model.md: `class` is one of `point`, `range`, `index`, `join`, `aggregate`, `json`, `hard`; `transactional` names the guarantee, if any; `sketch` is required for every class but `point` and `range`. Rows that share one shape may point to one sketch. Migration statements are grouped and described as what part 3 would keep to read old files.
- [X] T008 [US1] In `specs/012-redb-catalog-store/inventory.md`, "Hard cases": a worked sketch (tables, keys, what is kept by hand, what each write must update) for each case of research.md's starting list, re-found at their current lines, and any the classification added. Say where a result relies on implicit `rowid` order, `COLLATE NOCASE` or SQLite's date functions.
- [X] T009 [US1] In `specs/012-redb-catalog-store/inventory.md`, "Guarantees" (FR-005): one row per guarantee with its file:line, what breaks without it, how it would hold with one writer and typed tables, and which constraint (foreign key, cascade, partial unique index, `CHECK`) must become code. At least: the scan's save as the commit point (`albums.rs:205`); the merge of album rows (`merge.rs`); the rename and adoption re-key (`renames.rs`); a change with audit, outbox and event (`delegated_work.rs:644`); claim, lease and replay; base revision, revision and epoch checks on decisions; one unresolved request per album, kind and digest; removal's check then delete (`musaic-services/src/library_ops.rs`); the one-snapshot reads (`musaic-app/src/agent/events.rs`, `agent/tasks.rs`).
- [X] T010 [US1] Run the count check at the recorded commit and put its output into `specs/012-redb-catalog-store/evidence/checks.md` (SC-003). Then take 20 statements found by a plain search for SQL verbs, not by the script, and confirm that each has a row.

**Checkpoint**: counts agree; no Rust file changed, so the workspace is as green as before.

---

## Phase 3: Slice 2, the measurement on SQLite (User Story 1, P1)

**Goal**: a repeatable measurement of the store the app has.

**Independent test**: `prepare`, `run --store sqlite` and `summary` on a fresh scratch folder reproduce each median within 15%.

### The crate and its refusals

- [X] T011 [US1] `rust/crates/musaic-store-bench/Cargo.toml`, `src/lib.rs`, `src/main.rs` (new): package keys from the workspace, `[lints] workspace = true`, a description that says dev-only (N1). Dependencies: `musaic-core`, `musaic-db`, `musaic-scan`, `musaic-services`, `musaic-api` (for `scratch_dir_ok`), `rusqlite`, `serde`, `serde_json`, `tempfile`. The argument parser accepts `prepare`, `run`, `build` and `summary` as in `contracts/measurement.md` and refuses anything else. Change nothing in `rust/Cargo.lock` beyond the new member.
- [X] T012 [P] [US1] `rust/crates/musaic-store-bench/tests/refusals.rs` (new): `prepare`, `run`, `build` and `summary` exit with a refusal, creating nothing, for a `--work` outside the temp directory and any `work` folder, for `~/.musaic` and any folder in it (with `HOME` set to a temp folder for the child process, also when that path contains a folder named `work`), and for a path that reaches such a place through a symlink (Unix). A folder under the temp directory is accepted. `prepare` refuses a non-empty folder it did not make. No option names a host, and the crate makes no network request. Must fail before T013.
- [X] T013 [US1] `rust/crates/musaic-store-bench/src/scratch.rs` (new): the refusal, on `musaic_api::verification::scratch_dir_ok` (`musaic-api/src/verification.rs:95`) plus the explicit `~/.musaic` refusal of `scripts/bench/run_library_bench.py`; a marker file; per-sample fresh copies (after a WAL checkpoint, so the main file is whole) that are removed afterwards. Evidence may be written only to `specs/012-redb-catalog-store/evidence/` or the scratch folder.

### The generated catalog

- [X] T014 [P] [US1] `rust/crates/musaic-store-bench/tests/fixture.rs` (new), 200 invented album rows, no audio: requests in all eight states (`queued`, `claimed`, `running`, `awaiting_review`, `applied`, `discarded`, `failed`, `cancelled`), findings open, ignored and resolved for every registered check id and at least one without an album, runs completed and failed, a batch, attempts, results, replays, audit, outbox and event rows on both sides of the seven days, some albums Missing, fingerprints and tags. Two generations with one seed give equal content digests, with the random epoch left out. Must fail before T015.
- [X] T015 [US1] `rust/crates/musaic-store-bench/src/fixture.rs` (new): the generator of N6 and N7, only through `musaic-db`'s functions, with a fixed clock and seed. For 10,000 albums: 100 Missing, about 12,000 open findings (more than the default limit of `list_findings`, 10,000), 2,000 ignored and 5,000 resolved, 3,000 requests with at least 200 in every state and 500 queued for `work_change`, 20,000 event rows of which half are older than seven days, 12 fingerprints and 2 tags an album. State the numbers in the README as chosen, not observed.
- [X] T016 [US1] `prepare` in `rust/crates/musaic-store-bench/src/prepare.rs` (new): refuse a library without the generator's `.bench-library` marker; scan with `musaic_scan::scan_library`; save; keep the scanned albums for `snapshot_save`; generate; checkpoint; write the content digest and the row count of every table to `catalog.json`.

### The workloads

- [X] T017 [P] [US1] `rust/crates/musaic-store-bench/tests/equality.rs` (new): the canonical form (`src/canonical.rs`) keeps order where the call promises one and sorts where it does not; two answers that differ in one field, one row or the order are unequal and the difference is named; for a write, what is compared is the store's content afterwards, not only the returned value. With an invented store whose `findings_list` returns one row too few, `run` reports that workload as failed, writes **no** sample for it and exits 1, while the other workloads are still measured. Must fail before T018 and T020.
- [X] T018 [US1] `rust/crates/musaic-store-bench/src/canonical.rs` and `src/stores/mod.rs` (new): the `Store` trait with one method per workload id of data-model.md (`open`, `snapshot_save`, `review_read`, `findings_list`, `work_change`, `events_read`, `events_trim`, `startup_copy`), a `content` dump for the comparison, and the canonical JSON.
- [X] T019 [US1] `rust/crates/musaic-store-bench/src/stores/sqlite.rs` (new): the eight workloads with exactly the calls of N4 and N5. Nothing is reimplemented in SQL here but the version `UPDATE` of N5. Test in the same file: `startup_copy` answers `Taken`, and the copy opens and has the same content.
- [X] T020 [US1] `run` in `rust/crates/musaic-store-bench/src/run.rs` (new): equality first (against the content digest and the reference answers of the SQLite store, kept by `prepare`), then 3 warm-ups and `--runs` samples (15 or more for evidence), warm and cold, in one child process per workload and store (N9); each sample is one line of `samples.jsonl` with every field of data-model.md. File size after closing and after compaction (`VACUUM`; redb: `compact`). For SQLite reads and `work_change`, both connection states of N4. Off Linux, `rss_peak_kib` is `null` and cold runs are skipped with a message.
- [X] T021 [US1] `summary` and `build` in `rust/crates/musaic-store-bench/src/summary.rs` and `src/build.rs` (new). `summary`: median, p10 and p90 per workload, store, cache state and setting; no verdict and no threshold. `build`: clean and incremental release times and stripped binary sizes per N10 with a separate `CARGO_TARGET_DIR`, jobs fixed, at least three runs, dependency counts from `cargo metadata`; for the app, `-p musaic-desktop`. The minimal SQLite program is `src/bin/minimal-sqlite.rs`. Unit tests: the percentiles on known numbers, including an even count, and the summary of a file with a failed workload.
- [X] T022 [P] [US2] `rust/crates/musaic-cli/tests/no_db_owner.rs`: a test beside the existing two that the normal dependency closures of `musaic-app`, `musaic-api`, `musaic-desktop` and `musaic-cli` contain neither `musaic-store-bench` nor `musaic-db-proto`. It uses the file's `closure`. Show that it can fail by asserting, in the same test, that the closure of `musaic-store-bench` does contain `musaic-db`.

### Documents and samples

- [X] T023 [P] [US1] `scripts/bench/store/README.md` (new): what is measured and what is not; the procedure from a clean checkout (venv and collection as in `scripts/bench/README.md`, `prepare`, `run`, `build`, `summary`, the inventory check at its commit), time and disk needed as observed in T025, nothing else running while measuring, no threshold ever applied by a script, the refusals, cleaning up. Link it from `scripts/bench/README.md` in one line.
- [X] T024 [P] [US1] `CLAUDE.md`: a crate map row for `musaic-store-bench` (dev-only: measures the catalog store on a generated catalog; nothing the app ships depends on it) and a short "Measuring the store" part under Commands that points to `scripts/bench/store/README.md`. The Layout line for `scripts/bench/` names the store measurement.
- [X] T025 [US1] Follow the README once with `--count 200` and correct what does not work. Then the full collection: check its digest, run `prepare`, `run --store sqlite --runs 15`, `build` for the SQLite rows, `summary`. Keep `samples.jsonl`, `catalog.json` and `summary.md` in `specs/012-redb-catalog-store/evidence/`. Repeat the whole `run` and record in `evidence/checks.md` whether each median comes back within 15% (SC-002); where it does not, raise the number of runs and say so, or mark the workload "not reproducible" in the decision. No evidence file holds a host name, user name or home path.
- [X] T026 Slice gate, from `rust/`: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`. Record in `specs/012-redb-catalog-store/evidence/checks.md` how much the new crate adds to the time of a `cargo test --workspace`.

**Checkpoint**: SQLite is measured, repeatably; the app is unchanged.

---

## Phase 4: Slice 3, the prototype and its measurement (User Story 1, P1)

**Goal**: the same workloads on redb, equal in result, then timed.

**Independent test**: every workload reports "equal" for both stores before any redb sample exists.

### The prototype

- [X] T027 [US1] `rust/crates/musaic-db-proto/Cargo.toml`, `src/lib.rs` (new, N1, N2): `redb = "=5.0.1"` in this crate only, not in `[workspace.dependencies]`. The description says prototype, never shipped. `rust/Cargo.lock` gains `redb` and the two members and changes nothing else.
- [X] T028 [P] [US1] `rust/crates/musaic-cli/tests/no_db_owner.rs`: add `redb` to the names forbidden to `musaic-cli`, and a test that `rusqlite` and `musaic-db` are not in `musaic-db-proto`'s closure (removed again with the crate in T048; the `redb` entry stays).
- [X] T029 [P] [US1] `rust/crates/musaic-db-proto/tests/indexes.rs` (new), invented rows: after each kind of write, every hand-kept index equals one rebuilt from its table (`check_indexes`), including a finding resolved, ignored and reopened, a request moved through all eight states, a prune, and a save that marks albums Missing and brings them back. A write that fails half-way changes nothing. A second unresolved request for the same album, kind and digest is refused. A stale revision, another epoch and an expired lease are refused. Must fail before T030.
  *Order in this run*: written after T030, so it was never seen to fail.
- [X] T030 [US1] `rust/crates/musaic-db-proto/src/{tables,albums,findings,work,events,copy}.rs` (new): typed tables for every record kind of N7 and the calls of N4, with the indexes the inventory's sketches name: open findings by last seen (newest first, then id) and by check, requests by state and by unresolved key, leases, events by sequence and by time. `claim` writes request, attempt, replay, audit, outbox and event in one transaction. `startup_copy` copies every table from one read transaction into a new file without the secret settings. Durability `Immediate`, default concurrency mode; cache size and quick repair are parameters.
- [X] T031 [P] [US1] Verify N13's facts in the crate source after `cargo fetch`, each with file:line, in `specs/012-redb-catalog-store/evidence/candidate.md` (new): handle rule and concurrency modes, readers beside the writer, durability, crash recovery and its cost, trust in a damaged file, behaviour after an I/O error, format version and what each major version changed, `unsafe` (files and purpose), dependencies per platform, licence, minimum Rust. Maintenance: releases of the last 24 months from `CHANGELOG.md`, contributors and open issues from its public repository, with the date looked up. What only a README claims is marked as claimed.
- [X] T032 [US1] `rust/crates/musaic-store-bench/src/stores/redb.rs` (new) and the `--store redb` arm: `prepare` fills the redb file from the SQLite catalog and compares row counts of every table (N7). Extend `rust/crates/musaic-store-bench/tests/equality.rs`: on the 200-row catalog all eight workloads give equal answers and equal content afterwards on both stores. The `closure` test of T022 must still pass.
- [X] T033 [US1] `rust/crates/musaic-db-proto/src/bin/minimal-redb.rs` (new), doing what `minimal-sqlite` does, and the redb rows of `build`.

### Trials

- [X] T034 [P] [US1] `rust/crates/musaic-db-proto/tests/kill.rs` (new): a child process claims requests in a loop and prints each committed one; the parent kills it after an observed number of lines, never after a fixed time, at no fewer than five different points, at least one of them inside a save. Reopened, the file holds every reported commit, no half change, and `check_indexes` passes. Tried with and without quick repair.
- [X] T035 [P] [US1] `rust/crates/musaic-db-proto/tests/full_disk.rs` (new) with a wrapped `StorageBackend` (N14): writes fail as "no space" at several byte counts during a claim, a save and a copy. Each reports an error, no panic; the handle then answers `PreviousIo`; after reopening with space the content is that before the failed change. Second trial: writes since the last sync are dropped at the cut, and the reopened file holds every commit that had returned.
- [X] T036 [P] [US1] `rust/crates/musaic-store-bench/tests/sqlite_trials.rs` (new): the same two trials on SQLite (the kill; `PRAGMA max_page_count` for the full disk), so the decision compares like with like.
- [X] T037 [US1] Measure recovery on the full catalog: the time of the first open after a kill for SQLite, redb by default, and redb with quick repair, with what quick repair adds to `work_change`. Add the rows to `specs/012-redb-catalog-store/evidence/samples.jsonl` with their setting named.

### Samples

- [X] T038 [US1] On the machine and collection of T025, at one commit for both stores: `run` for SQLite and redb in alternating series, 15 runs or more, warm and cold, redb with the default cache and with 64 MiB. Every workload must report "equal" first. A workload that cannot be made equal is reported as failed, with the reason, and gets no number. Keep raw samples and `summary.md` in `specs/012-redb-catalog-store/evidence/`; the SQLite rows of T025 stay in a file of their own.
- [X] T039 [US1] Repeat T038 once and record in `specs/012-redb-catalog-store/evidence/checks.md` which medians came back within 15% (SC-002).
- [X] T040 [P] [US1] Count the hand-kept work from the prototype, for research D7, in `specs/012-redb-catalog-store/evidence/checks.md`: indexes and constraints kept by code, lines per workload against `musaic-db`'s, and what the prototype leaves out. Extrapolate to the 34 tables as an estimate and label it so.
- [X] T041 [US1] Run `build` for all rows of N10, add them to `specs/012-redb-catalog-store/evidence/summary.md` with the estimate for the app and its arithmetic, then delete the build directories.
- [ ] T042 Slice gate, from `rust/`: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`. The pull request is open and pushed (N15), so CI has run both crates on Linux, macOS and Windows; record the results in `specs/012-redb-catalog-store/evidence/checks.md`.
  *Left open in this run*: the gate itself passed here (`evidence/checks.md`, final gate), but the run could not commit or push, so there is no pull request and CI has not run the two crates on macOS or Windows. The parent does both and records the results.

**Checkpoint**: both stores measured on equal results; the candidate's claims tried or marked as claims.

---

## Phase 5: Slice 4, the decision and the stop (User Stories 1 and 2, P1)

**Goal**: one document the owner can check, then nothing until the owner answers.

**Independent test**: a reader applies section 1 to the tables and reaches the recommendation without help.

- [X] T043 [US1] `specs/012-redb-catalog-store/decision.md`, sections 2 to 4 of `contracts/decision.md`: the summary and build tables with machine, commits, dates and cache state; what each number does not show (N4 connection cost, N5, N10, one track an album); inventory counts per class and crate with the hard cases; the guarantees of T009, each with "holds", "holds in code we would write" or "would not hold".
- [X] T044 [US1] `specs/012-redb-catalog-store/decision.md`, sections 5 and 6. Lost (FR-006): questions asked on the spot, joins, indexes and ordering done by the store, inspection and repair with a standard tool, the file shared with the earlier Python app, going back after later changes. Gained, each with its number. Costs from research D7 with the counts of T010 and T040. The candidate (FR-007) from `evidence/candidate.md`.
- [X] T045 [US1] `specs/012-redb-catalog-store/decision.md`, sections 7 and 8: apply each rule of section 1 in a table (rule, numbers, met or not) and state the recommendation they give; section 1 must be unchanged since T004 (show the diff in `evidence/checks.md`; a change needs its reason and date in the document). If "move": part 3 begins with a constitution amendment. "Not verified" names at least macOS and Windows timings, a real power cut, catalogs of real collections, and what the trials left out.
- [X] T046 [US1] Check the document against the spec, result per line in `specs/012-redb-catalog-store/evidence/checks.md`: FR-001 to FR-009 and FR-024; SC-001 (every workload and measure has a number for both stores or a reason), SC-003, SC-004. Follow `specs/012-redb-catalog-store/quickstart.md` from a clean checkout in a scratch folder and correct it where it fails.
- [ ] T047 [US2] Record in `specs/012-redb-catalog-store/decision.md` (section 6) and in `scripts/bench/store/README.md` the full id of the pushed commit that holds the prototype, and how to fetch it from the pull request's ref (N15).
  *Left open in this run*: placeholders `PLACEHOLDER-PROTOTYPE-COMMIT` (and `PLACEHOLDER-PR-NUMBER` in the README) stand in `decision.md` section 6 and `scripts/bench/store/README.md`. The parent fills them after it pushes.
- [ ] T048 [US2] **Unless the recommendation is "move"**: remove `rust/crates/musaic-db-proto/`, `rust/crates/musaic-store-bench/src/stores/redb.rs`, its dependency line and tests, and `redb` from `rust/Cargo.lock` (which then differs from `main`'s only by `musaic-store-bench`). `--store redb` answers that the prototype is at the recorded commit. The `redb` entry in `rust/crates/musaic-cli/tests/no_db_owner.rs` stays, and so do the evidence and `sqlite_trials.rs`. **If it is "move"**: the crate stays on the branch, and nothing is merged before the owner answers.
  *Left open in this run*: the recommendation is "stay", but the prototype is left in the working tree so that the parent can commit and push it first (N15). Then the parent removes `musaic-db-proto`; `stores/redb.rs`; the redb arms of `main.rs`, `prepare.rs` and `build.rs`; `tests/recovery.rs`; the redb test in `tests/equality.rs`; the `musaic-db-proto` and `musaic-secrets` optional dependencies; the test `the_prototype_shares_no_engine`; and `redb` from `Cargo.lock`.
- [X] T049 [US2] Confirm that the app is unchanged (SC-005), in `specs/012-redb-catalog-store/evidence/checks.md`: `git diff origin/main --stat -- rust frontend docs` lists only the measurement crate, `no_db_owner.rs`, `rust/Cargo.toml` if touched, and `rust/Cargo.lock`; `cargo tree -p musaic-app -e normal` and `-p musaic-desktop` show one store; `CHANGELOG.md` is untouched.
- [ ] T050 **Final gate**, after T048, from `rust/`: `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo test --workspace --locked` (the whole suite, with the synthetic library generated); `cargo run -p musaic-cli --locked -- catalog --check`. And `python3 -m unittest discover -s scripts/bench/store -p "test_*.py"`. The frontend is untouched, so its checks are left to CI. Read the whole diff for the public-text rule. Record the results in `specs/012-redb-catalog-store/evidence/checks.md`.
  *Left open in this run*: run with the prototype still in the tree; to be run again after T048.
- [ ] T051 [P] Clean up: the collection, venv, catalogs, copies and build directories are gone, `git status` is clean, and `rust/testdata/synthetic-library/library.manifest.json` is as committed.
  *Left open in this run*: the venv, collection, catalogs, copies and build directories of this run are deleted and `library.manifest.json` is as committed; `git status` cannot be clean before the parent commits.
- [ ] T052 [US2] **The stop (FR-010).** Present to the owner: the recommendation and the rule table, what would be lost, the cost in counts, what was not verified, a link to `specs/012-redb-catalog-store/decision.md`, and the questions only the owner can answer: "stay" or "move"; whether the judgement of the last rule is shared; if "move", amending the constitution's storage constraint and giving up the documented way back to the Python app after later changes. Then stop. No migration code, no amendment and no plan for part 3 is written before an explicit answer.
  *Left open in this run*: the parent presents it to the owner. No migration code, amendment or plan for part 3 was written.
- [ ] T053 [US2] **Only after the owner answers "stay"**, and only for work the inventory found worth doing anyway: search the open issues, then file in `get2knowio/musaic`, one each, (a) closing the storage boundary on SQLite (the statements outside `musaic-db`, by the script's count) and (b) keeping a store measurement in CI. File neither if the evidence does not support it, and say so. Record the numbers in `specs/012-redb-catalog-store/evidence/checks.md`. If the answer is "move", file nothing: both belong to part 3's plan.
  *Left open in this run*: nothing filed; the owner has not answered.

**Checkpoint**: the work is a question to the owner.

---

## Dependencies

- Phase 1 blocks everything. T004 must be committed before T025, the first sample.
- Slice 1 (T005 to T010) needs only T001. It can run beside slice 2, but T008 and T009 must be done before T030, which uses their sketches.
- Slice 2: T011 → T013 → T015 → T016 → T018 → T019 → T020 → T021 → T025 → T026. The tests T012, T014 and T017 come before what they test.
- Slice 3 needs slice 2: T027 → T030 → T032 → T033 → T037 → T038 → T039 → T041 → T042. T029 comes before T030; T034 and T035 follow T030.
- Slice 4 needs all of it: T043 → T044 → T045 → T046 → T047 → T048 → T049 → T050 → T052 → T053.
- User story 2 has no code of its own before the stop: T022 guards it from slice 2 on, and T047 to T053 complete it.
- **No other work runs on the machine during T025, T037, T038, T039 and T041.**

### Parallel examples

- Phase 1: T002 and T003.
- Slice 1 beside slice 2: T005 and T006 with T011 to T013.
- Slice 2: T012, T014 and T017 (three test files) once T011 is there; later T022, T023 and T024.
- Slice 3: T028, T029 and T031 after T027; T034, T035 and T036 after T030.

## Delivery

One pull request; each slice is a reviewable set of commits that leaves the workspace green. If the owner wants something earlier, slice 1 stands alone: the inventory is useful whatever the numbers say. The least that answers the question is all four slices.

## Part 3 (no tasks here)

The migration (user stories 3 and 4, FR-011 to FR-023, SC-006 to SC-009) gets its own plan and its own tasks after an explicit go-ahead from the owner, starting with a constitution amendment.
