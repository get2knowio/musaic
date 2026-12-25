# Tasks: Opt in to automatic research after scans

**Input**: `specs/019-auto-research-after-scans/` (spec.md, plan.md, research.md, data-model.md, contracts/research-after-scan.md, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phase 1 is the starting point; Phases 2 to 7 are the plan's slices 1 to 6, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, an unfinished task beside it, and that does not build Rust while another one does. Paths starting with a crate name are under `rust/crates/`; paths starting with `components/`, `hooks/`, `lib/`, `pages/` or `test/` are under `frontend/src/`. `N#` points to "Notes for the implementer" at the end.

**Tests**: required. In every slice the failing tests come first: write them, run them, see them fail for the stated reason, then implement. Record the failing run in `evidence/checks.md`. A slice is finished only at its checkpoint, which leaves the workspace green.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules 1–7 are binding:
  1. publish events, and never invoke the fan-out;
  2. findings store references, and dialogs re-derive;
  3. path identity by same-file, never by string;
  4. one accessor per album-field cascade;
  5. SSE-driven cache invalidation: the UI never calls `invalidateQueries` from a mutation handler, and uses `staleTime: Infinity` unless a comment says why;
  6. presence is data: scans observe, users decide, and anything that touches album files skips Missing albums;
  7. every face goes through `musaic_app::ops`: routes only parse, call one operation and render, and every new route gets a row in `docs/operations.md`.
- The security posture is binding too: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, and keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` must be clean.
- Never point a development run at `~/.musaic` or at a real music library. Use a scratch config dir (`--config-dir "$(mktemp -d)/config"`), memory secrets (`--dev-memory-secrets` for the desktop, `--verification-memory-secrets` for the server) and `--network offline`. No live MusicBrainz, AcoustID or Cover Art Archive requests.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. Fixture databases are copied to a temp dir before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.

From this feature:

- **Consent is never inferred**: not from pairing an assistant, not from a restored database.
- **Nothing is dispatched for a scan committed while the preference was off or paused**, also after consent is given again.
- **A dispatch decides only from stored state, never from which event woke it.**
- **A dispatch writes no music file, approves nothing, prepares no batch and contacts no assistant.**
- **A scan still never deletes an album row.**

Tests must hold on Windows and macOS (both run in CI): compare paths relative to the library with `/`; never read a database's own files while a connection is open, compare tables through a connection; wait by polling for state up to a deadline, never by a fixed sleep; never assert how work was split over events (assert the totals and the final state, not the number or order of events, except where one event per change is the claim); retry a `Busy` answer up to a deadline; do not make files unwritable with file modes. "Nothing written" compares every library file's bytes and modification time, and the database tables, before and after.

**Gate** (used by every checkpoint; the frontend line may be skipped only in a slice that changed no file under `frontend/`):

```bash
(cd frontend && npm run lint && npm run typecheck && npm run typecheck:test && npm test && npm run build)
cd rust
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p musaic-cli -- catalog --check
```

## Phase 1: Starting point

- [X] T001 Build the UI (`npm ci` first), generate the synthetic library if absent (restore `rust/testdata/synthetic-library/library.manifest.json` afterwards), run the Gate, and start `specs/019-auto-research-after-scans/evidence/checks.md`: date, commit, test counts, and every failure that exists before this feature.
- [X] T002 Settle the notes at the end of this file (N1 to N31), taking each recommended resolution unless the code shows otherwise, and amend `spec.md` (N1 to N5, N12), `plan.md`, `research.md`, `data-model.md`, `contracts/research-after-scan.md` and `quickstart.md` in `specs/019-auto-research-after-scans/` where a note changes them, before any code. N1 is a product choice: if the lookup is refused, drop T040, T041 and T062 and apply N1's fallback. If any other note is settled otherwise, amend the tasks that cite it. Write a "Settled (T002)" paragraph under this phase.
- [X] T003 **Before any schema bump**, add an ignored generator `make_v28_dispatch_fixture` to `musaic-db/tests/make_job_fixtures.rs`, run it with the current (v28) build, and commit `rust/testdata/db/v28-research.db`: invented albums (Present and Missing), scan records with lists, a Fix all and a Research all batch, and one research request in each of the eight states, some with a NULL `attempt_digest`. Add its paragraph to `rust/testdata/db/README.md`.

### Settled (T002)

- **N1: settled by the collector (2026-12-25): look up first.** Once the collector has
  opted in, the dispatcher looks up the scan's new albums that have no attempt for their
  present inputs, through the background transport, paced, one at a time, before it
  classifies; the opt-in confirmation says that catalog requests are then made without a
  button press. The note's recommended resolution applies in full (waiting reasons
  `looking_up` and `lookups_incomplete`, three tries, then not askable).
- **N2 to N5**: taken. `spec.md` now says what the research inputs are, that a changed
  input asks nothing by itself (FR-010, US2.7), that a cleared request is not remembered
  (FR-009, SC-002), and what SC-006 counts from.
- **N6 to N10**: taken. No table is rebuilt; `scan_dispatches` has a row for every scan
  that lists new albums; `(album_id, kind)` is indexed; literal versions; a missing row
  is not an error.
- **N11 to N15**: taken. The epoch decides and the folder explains (FR-012 names a restore
  through the app); the set is the ids of the assistants that may take research; the save
  asks through a hook; a joined scan keeps its origin; the status read computes a pause and
  never writes it. Added while settling: consent needs a configured library folder (the
  enable operation refuses as for any library action, and `canEnable` is false), and the
  status says when the consent file is unreadable.
- **N16 to N23**: taken as recommended, for Phase 5.
- **N24 to N27**: taken, for Phases 5 and 6; `research.md` D11 now puts the offer in the
  preview.
- **N28 to N30**: taken; `quickstart.md`'s last paragraph is rewritten.
- **N31**: taken. `enqueue_once` blocks on an unresolved request of either metadata kind.

## Phase 2: Slice 1 - Storage (FR-006, FR-009, FR-011, FR-016)

**Goal**: the schema and the consent file exist; nothing uses them yet.

**Independent test**: `cargo test -p musaic-db --test v29_migration --test scan_dispatches` and `cargo test -p musaic-services --test research_consent`.

### Failing tests first

- [X] T004 `musaic-db/tests/v29_migration.rs` (new, shaped like `scan_commits_migration.rs`): a copy of T003's fixture gains `scan_commits.origin` (every old record `desktop`), an empty `scan_dispatches`, `work_batches.scan_id` and `delegated_work.question_digest` (both NULL) and the new index; every other column and table is unchanged row for row; both old batches keep their origin and every request keeps its `batch_id`; `PRAGMA foreign_key_check` is empty; running twice changes nothing; a new database has the same schema (N6, N8, N9).
- [X] T005 Extend for v29: `musaic-db/tests/{old_schemas,fresh_db,python_written_db,delegated_work,research_all_migration,v27_migration,scan_commits_migration}.rs`, `musaic-db/tests/support/delegation_schema.rs` and `musaic-api/tests/schema_upgrade_copy.rs`, wherever they name the newest version or list tables.
- [X] T006 [US2] `musaic-db/tests/scan_dispatches.rs` (new): a row goes `owed` to `done` or `skipped`; nothing leaves `done` or `skipped`; `waiting_reason` is only on `owed` and `reason` only on `skipped`; the owed rows of the current library come back in commit order; a pruned record takes its row with it and an update of the gone row is a no-op, not an error (FR-011; N7, N10).
- [X] T007 [US2] `musaic-db/tests/scan_dispatches.rs`, the insert (`enqueue_once`): a request of the same album and kind with the same `question_digest` blocks the insert in each of the eight states and in any epoch; another digest does not; a row with a NULL `question_digest` is compared by `attempt_digest`; the album and kind already asked by the same batch blocks whatever the digest; the request row and the dispatch row's `queued` count change in one transaction, or neither (FR-009; N2, N8, N18).
- [X] T008 [US4] `musaic-db/tests/scan_dispatches.rs`, origins: a batch with a `scan_id` reads as `after_scan` in both reads; an unknown stored origin is an error or its own value, never `fix_all`; the batch outlives its scan's record (FR-016; N6).
- [X] T009 [US4] `musaic-db/tests/scan_dispatches.rs`, cancel waiting: only `queued` requests of `after_scan` batches of the current epoch are cancelled, all of them or one scan's; claimed, running, awaiting-review and finished ones, and other origins' requests, are untouched (FR-013; N23).
- [X] T010 [P] [US1] `musaic-services/tests/research_consent.rs` (new): no file is off; written and read back; an unreadable file, or one of another version, is off and reported as unreadable, and is not overwritten by a read; a stopped write leaves the earlier file; pausing keeps what was agreed and adds the reason and time; pausing twice keeps the first reason; nothing but a new consent (with a new id) leaves `paused` (FR-001, FR-006, FR-012).
- [X] T011 [P] [US3] `musaic-services/tests/research_consent.rs`, the comparison as a pure function: the same set in another order matches; one assistant more, one fewer, or one that lost a right gives `assistants_changed`; another epoch in the same folder gives `restored`; another folder gives `library_changed`; a respelled path of the same folder matches (rule 3; N11, N12).

### Implementation

- [X] T012 `musaic-db/src/research_v29.sql` (new), `migrate.rs` (`v28_to_v29`, literal numbers), `lib.rs` (`SCHEMA_VERSION`): the four additions and the index, with no table rebuilt (N6, N8, N9).
- [X] T013 `musaic-db/src/scan_dispatches.rs` (new): insert, owed rows, set waiting reason, start (store the batch id), finish, skip, read for a list of scans (T006).
- [X] T014 `musaic-db/src/delegated_work.rs`: `BatchOrigin::AfterScan`, `scan_id` on `NewBatch` and in both reads (`DESKTOP_SELECT`, `batch_rows`), a strict `parse`, `enqueue_once` beside `enqueue_new`, `cancel_waiting_after_scan` (T007 to T009).
- [X] T015 `musaic-services/src/research_consent.rs` (new): the file, its states and the comparison, writing with `album_save_record::write_atomic` (T010, T011).
- [X] T016 Checkpoint: run the Gate; record counts and the T003 to T011 failing runs in `evidence/checks.md`.

## Phase 3: Slice 2 - Owed at commit (US2, US3; FR-004, FR-007, FR-011, FR-014)

**Goal**: a committed scan's record says who started it and whether research is owed for it.

**Independent test**: `cargo test -p musaic-services --test scan_owed`, with no dispatcher.

### Failing tests first

- [X] T017 [US2] `musaic-services/tests/scan_owed.rs` (new): with consent in force, a desktop scan that lists new albums commits one `owed` row carrying the consent id, in the record's transaction (a save that fails inside it leaves neither); a scan with no new album commits none; following the scan again and publishing its `LibraryScanCompleted` twice add nothing (FR-007, FR-011).
- [X] T018 [US1] `musaic-services/tests/scan_owed.rs`, **off by default**: with no hook, and with consent off or paused, the row of a scan with new albums is `skipped` with `off` or `paused`, and never `owed` (FR-001, FR-004; N7).
- [X] T019 [US2] `musaic-services/tests/scan_owed.rs`, **assistant scans**: an assistant's scan records origin `assistant` and `skipped` (`assistant_scan`); a desktop caller that joins it does not change that, nor does an assistant that joins a desktop scan (FR-014; N14).
- [X] T020 [US2] `musaic-services/tests/scan_owed.rs`, cancelled in each phase, aborted by the sanity check, aborted because the folder went away, failed in the save: no record and no dispatch row (FR-014).
- [X] T021 [US3] `musaic-services/tests/scan_owed.rs`, the question is asked once, just before the save's transaction: consent given or withdrawn while the folders are being read counts as it is then (N13).
- [X] T022 [US2] `musaic-app/tests/ops_scan.rs` and `musaic-app/tests/delegation.rs`: `scan.start` and `scan.rescan` record `desktop`; the assistant's scan tool records `assistant`.

### Implementation

- [X] T023 `musaic-db/src/albums.rs`, `scan_commits.rs`: the keeping save takes one struct (origin, and what is owed or why not) and writes the record's origin and the dispatch row in its transaction; the two other entry points pass `desktop` and nothing, and write no row (N13).
- [X] T024 `musaic-services/src/scan.rs`, `scan_run.rs`: the origin in `ScanDeps`, fixed by the caller that creates the scan; a hook `set_research_owed` beside `set_held`, asked just before the save (N13, N14).
- [X] T025 `musaic-app/src/{scan.rs, ops/scan.rs, agent/run.rs}`: pass the origin. The hook is wired in T036; until then nothing is owed and the reason is `off`.
- [X] T026 Checkpoint: run the Gate; record it.

## Phase 4: Slice 3 - Consent operations (US1, US3; FR-001 to FR-006, FR-012, FR-013, FR-019)

**Goal**: the collector's choice can be read, given and withdrawn, and it pauses by itself.

**Independent test**: `cargo test -p musaic-app --test ops_research_after_scan` and `cargo test -p musaic-api --test research_after_scan_http`.

### Failing tests first

- [X] T027 [US1] `musaic-app/tests/ops_research_after_scan.rs` (new), the ops test of `after_scan_status`, `after_scan_enable` and `after_scan_disable`: a new and an upgraded library are off; with no eligible assistant `canEnable` is false and enabling is refused (`no_assistant`); pairing or granting the research rights turns nothing on; enabling records time, assistants, library and epoch, publishes `SettingsChanged(["research_after_scan"])` and queues nothing for committed scans; a stale fingerprint is refused (`assistants_changed`) and writes nothing; disabling stops at once and leaves every queued request; the guard is taken by the two writes (FR-001 to FR-004, FR-006, FR-013).
- [X] T028 [US1] Same file, **independent of the cleanup mode**: changing either leaves the other as it was, in both directions (FR-005).
- [X] T029 [US3] Same file, **sticky pause**, one case each: the pairing revoked, a new eligible assistant, a research right set to Refuse, a right granted to a second assistant, a restore, a library folder change. Each gives `paused` with its reason, also after a restart; undoing the change (the same set again, the old folder again) does not resume it; agreeing again does, with a new consent id. A new pairing without research rights does not pause (FR-012; N12).
- [X] T030 [US3] Same file, a **restored database** changes nothing about consent but the pause: restoring a backup taken while on, off or paused never yields `on`; choosing the same folder again, or a respelling of it, does not pause (FR-012; N11).
- [X] T031 [US1] Same file, changes made while the app was not running (the file edited by the test between two starts, the pairing revoked in the database) are found at start, before any scan can commit. The status read itself writes nothing: file and tables are equal before and after (N15).
- [X] T032 [P] `musaic-api/tests/research_after_scan_http.rs` (new): the shapes of the contract; 409 codes `assistants_changed` and `no_assistant`; 422 for a missing fingerprint; the launch gate and Host/Origin check cover the three routes. Extend `musaic-api/tests/browse_reads_only.rs` with the GET, and `inventory.rs`.
- [X] T033 [P] `musaic-commands` and `musaic-app/tests/delegation.rs`: no tool's schema or answer names the preference, and no tool reads or changes it (contract; the catalog is unchanged).

### Implementation

- [X] T034 `musaic-app/src/research_after_scan.rs` (new): one store behind a mutex that owns the file; the eligible set from `agent::assistants()` with `may_take_work`, sorted, and its fingerprint; the effective state; `pause_if_changed` (N12, N15).
- [X] T035 `musaic-app/src/ops/research.rs`: the three operations, typed results and refusals (T027 to T031).
- [X] T036 `musaic-app/src/app.rs`, `ops/library.rs`, `ops/database.rs`: the pause check on `AgentStateChanged(pairings)` (an inline subscriber), after a folder change, after a restore and at start before scans are allowed; wire T024's hook to the store (N13, N15).
- [X] T037 `musaic-api/src/{routes,render}/research.rs`: three routes and their rendering, with their rows and the new totals in `docs/operations.md` in the same change (`operations_inventory`, `thin_handlers`, `ops_boundary`, `ops_all_groups` stay green).
- [X] T038 Checkpoint: run the Gate; record it.

## Phase 5: Slice 4 - The dispatcher (US2, US3, US4; FR-007 to FR-011, FR-013 to FR-018, FR-020)

**Goal**: what is owed is sent exactly once, or is accounted for.

**Independent test**: `cargo test -p musaic-app --test research_dispatch`, offline with a stub fingerprinter and a stub resolver.

### Failing tests first

- [X] T039 [US2] `musaic-app/tests/research_dispatch.rs` (new), **one request per question**: consent on, three albums added of which two are unresolved, one scan: once the checks are final, exactly two requests in one `after_scan` batch that names the scan, the row `done` with its counts, none for an existing album. **Repeated scans** (start and forced rescan) add none (FR-007, FR-008, FR-016; SC-002).
- [X] T040 [US2] Same file, **an album never looked up**: a new album with no recorded attempt is looked up once by Musaic and then asked about; one the lookup settles is not asked; a Missing or held album is not looked up; no lookup happens while the preference is off or paused, or for an album outside the scan (N1).
- [X] T041 [US2] Same file, a lookup that fails: offline leaves the row owed (`lookups_incomplete`) and goes on after the network returns; a service failure is tried again at most three times and then counts as `notAskable`; a lookup's own events do not start another (N1).
- [X] T042 [US2] Same file, **restart between commit and dispatch**, and **mid-dispatch** (a test seam stops it after the first of three requests; also between the batch id and the first request, and between the last request and `done`): after a new start, exactly one request per question, one batch, `queued` equal to the requests of the batch and none of them counted as already asked (FR-011; N18).
- [X] T043 [US2] Same file, **replayed completion** and order: publishing `LibraryScanCompleted`, `ChecksRerunFinished` and the other wakes twice, in any order, or not at all (only the timed recheck) gives the same requests (FR-011; N16).
- [X] T044 [US2] Same file, **equivalents**: a removed and re-added album whose earlier request is queued, claimed, awaiting review, applied, discarded, failed or cancelled is not asked again, one case each; **only a timestamp changed** (file times, attempt time, request time) is not a change; **a changed edition**, a changed title and a newly rejected release group each make it eligible again. "Send to assistant again" and Research all work as before on each (FR-009, FR-010; N2, N3).
- [X] T045 [US3] Same file, **no retroactive dispatch**: scans committed while off and while paused stay `skipped` after consent is given; consent given while a scan's checks are pending does not send it; consent paused or withdrawn between commit and dispatch ends the row `consent_lapsed`, and agreeing again does not revive it (FR-004, FR-012; SC-003).
- [X] T046 [US3] Same file, paused or turned off **during** a dispatch: it stops after the request in hand, what was queued stays, and the row is `skipped` (`consent_lapsed`) with its true `queued` count (US3.4, FR-013; N19).
- [X] T047 [US2] Same file, **Missing and held**: an album that goes Missing, is removed, is settled, or is held by an unfinished save or conversion before the dispatch gets no request and is counted under its reason; a *running* save, batch or conversion of one of the albums delays the dispatch, and it goes on when that ends (FR-007, FR-015; N17).
- [X] T048 [US2] Same file, **checks incomplete**: nothing is sent, `waiting_reason` is `checks_incomplete`; a retry that makes them final sends it; a newer scan whose checks are final is sent meanwhile; two scans that are both ready go in commit order (US2.5; N20).
- [X] T049 [US2] Same file: an album **renamed** or **merged** between commit and dispatch is asked about once under its present id; a record pruned before its dispatch, and one of an earlier epoch, send nothing and leave nothing pending (N10).
- [X] T050 [US2] Same file, **zero approvals and zero music-file writes**: over T039, T042, T046 and T047 every library file's bytes and modification time, `agent_proposals`, album save and batch records, tags and approvals are unchanged, and no assistant is called or notified beyond the ordinary work event (FR-017; SC-004).
- [X] T051 [US2] Same file, shutdown during a dispatch ends within its time limit, and a restore during one waits for it or is refused as for any other work; the app is dropped with the thread still parked (N16).
- [X] T052 [US1] Same file, the first scan of a library with consent already given is dispatched like any other; `neverScanned` is true before it and false after.
- [X] T053 [US4] `musaic-app/tests/ops_scan_records.rs`: the summary and each record carry `research`: `none` for a record older than v29 or with no new album; `owed` with its waiting reason; `done` with counts and batch; `skipped` with `off`, `paused`, `assistant_scan`, `scan_gone` or `consent_lapsed`. Every classifier reason lands in exactly one of the five left-out counts (FR-018; N7, N21).
- [X] T054 [US4] `musaic-app/tests/ops_research_after_scan.rs`: the ops test of `after_scan_cancel_waiting`: one scan's group or all; claimed and answered requests and other origins untouched; the guard; one work event; cancelled requests are not asked again by the next scan (FR-013).
- [X] T055 [P] `musaic-events/tests/scan_research_changed.rs` (new, shaped like `album_batch_changed.rs`): the event round-trips, is relayed, starts no rerun and wakes no sweep; extend `golden_events.rs`, `rerun_guard.rs` and any list of all kinds (rule 1; N24).
- [X] T056 [P] `musaic-api/tests/scan_records_http.rs`, `research_after_scan_http.rs`, `research_jobs_http.rs`: `research` on both scan answers, cancel-waiting, `origin` and `batchOrigin` `after_scan` with `scanId`; the two old origins render as before.
- [X] T057 [US2] `musaic-app/tests/ops_research.rs`, `musaic-services/tests/research_classify.rs`: **Research all is unchanged** (FR-020): preview, confirmation, counts and what a repeat asks again, with after-scan requests present. These cases pass before and after the shared code is factored out.

### Implementation

- [X] T058 `musaic-events/src/{event.rs, catalog.rs}`: `ScanResearchChanged(scan_id)` in every list, as a report event (N24).
- [X] T059 `musaic-services/src/{attempt.rs, research_classify.rs}`: the question digest (attempt inputs and the stored match) and a classification that takes which equivalence to use (N2); store it from `enqueue` and `enqueue_only` in `musaic-app/src/desktop_research.rs`.
- [X] T060 `musaic-app/src/ops/research.rs`: factor the read and the asking loop out of `confirm`, with no change to its answers (N22, T057).
- [X] T061 `musaic-app/src/research_after_scan.rs`: the dispatcher: one thread, its wakes, the steps of research.md D5 as amended, consent read before every request, the counts and the terminal states (N10, N16 to N21). Expose `checks_of` and `current` of `ops/scan_records.rs` inside the crate.
- [X] T062 `musaic-app/src/research_after_scan.rs`: the lookup step before classification, over the background transport, one album at a time, stoppable, with no guard held between albums (N1).
- [X] T063 `musaic-app/src/app.rs`: start it, subscribe its wakes (events, `pool.changed()`, `sweeper.changed()`), stop and join it at shutdown before the database closes, keep it out during a restore (N16).
- [X] T064 `musaic-app/src/ops/{research.rs, scan_records.rs}`: `after_scan_cancel_waiting`, and `research` on the summary and the records.
- [X] T065 `musaic-api/src/{routes,render}/research.rs`, `render/jobs.rs` and the scan records' rendering: the fourth route with its inventory row, and the new fields.
- [X] T066 Checkpoint: run the Gate, and `cargo test -p musaic-app --test research_dispatch` twenty times in a row; record both.

## Phase 6: Slice 5 - The UI (US1, US3, US4; FR-002, FR-003, FR-013, FR-016, FR-018, FR-019, FR-021)

**Goal**: the choice, its pause and each dispatch can be seen and acted on.

**Independent test**: `npx vitest run src/pages/SettingsCleanupMode.test.tsx src/components/ScanStatus.test.tsx src/components/activityPanel.test.tsx`.

### Failing tests first

- [X] T067 [P] [US1] `pages/SettingsCleanupMode.test.tsx`: with no eligible assistant the block says one must be connected first and has no switch; with one, turning on opens a confirmation that names what is shared, the lookup (N1), the assistants, that work waits until one picks it up, how to turn it off, and, when never scanned, that the first scan may send every album; Cancel changes nothing; a 409 shows the new list and asks again; off needs no confirmation and points to the separate cancel; paused shows the reason and "Agree again"; an unreadable file is said; the mode radios are untouched (FR-002, FR-003, FR-005).
- [X] T068 [P] [US1] `components/ResearchAllDialog/afterScan.test.tsx` (new): the offer shows in the preview only when `canEnable` and not already on, opens the same confirmation, and neither confirms the run nor is ticked by it.
- [X] T069 [P] [US4] `components/activityPanel.test.tsx`, `lib/researchBatches.test.ts`, `components/requestResearch.test.tsx`: a scan's entry says how many were sent and left out and why, or the one reason nothing was sent; "Cancel waiting requests" acts on that group only and is absent when none waits; after-scan batches are titled as such everywhere, and an unknown origin is not called "Fix all" (FR-016, FR-018; N25).
- [X] T070 [P] [US4] `lib/scanStatus.test.ts`, `components/ScanStatus.test.tsx`: one sentence for owed, sent, nothing to send and paused; none when off; "waiting for an assistant", never "being worked on" (FR-021); dismissal unchanged.
- [X] T071 [P] [US3] `hooks/useLibraryEventsStream.test.tsx`: `ScanResearchChanged`, `SettingsChanged`, `AgentStateChanged` of `pairings`, and the reconnect refresh `["research-after-scan"]`; the first also refreshes the scan summary and records; no mutation handler invalidates (rule 5; N26).
- [X] T072 [P] [US4] `components/WorkAnnouncer.test.tsx`: a dispatch and a pause are announced once each, not again on a refetch, a reload or a second event; focus does not move (US4.3).

### Implementation

- [X] T073 `lib/{api.ts, types.ts}`, `hooks/useResearchAfterScan.ts` (new), `hooks/useLibraryEventsStream.ts`: types, the four calls, the key and its events (T071).
- [X] T074 [US1] `components/ResearchAfterScanDialog.tsx` (new, the one confirmation) and the block in `pages/SettingsCleanupMode.tsx` (T067).
- [X] T075 [US1] `components/ResearchAllDialog/{Preview,Result}.tsx`: the offer (T068; N27).
- [X] T076 [US4] `components/{ActivityPanel.tsx, ResearchBatch.tsx}`, `components/DetailSheet/index.tsx`, `lib/researchBatches.ts`: the scan's research line, cancel waiting and the origin's name (T069).
- [X] T077 [US4] `lib/scanStatus.ts`, `components/ScanStatus.tsx`, `components/WorkAnnouncer.tsx`: the sentence and the announcements (T070, T072).
- [X] T078 Checkpoint: run the Gate, frontend included; record it.

## Phase 7: Slice 6 - Document and verify

### Acceptance

- [X] T079 `musaic-api/tests/scan_acceptance.rs`: over HTTP, quickstart steps 1 to 9 in one library with a stub resolver: off, enable, dispatch, repeat, restart, pause, agree again, restore, disable, cancel waiting, an assistant's scan; the files and approvals compared at the end (SC-001 to SC-004).
- [X] T080 SC-006: with the generated 10,000-album collection (`scripts/bench/`), release build, offline, 100 new albums with recorded attempts: the time from the checks becoming final to `done`, and the longest answer of `GET /api/review` meanwhile. Record both, and separately what an idle wake costs (N5, N16).

### Documentation

- [X] T081 [P] `CLAUDE.md`: the crate map (schema v29, `scan_dispatches.rs`, `research_consent.rs`, `research_after_scan.rs`); rule 1 (`ScanResearchChanged`, the dispatcher as a subscriber that decides from stored state); rule 5 (the key and its events); rule 6 (what a scan save now writes); the fixture list.
- [X] T082 [P] `docs/operations.md`: re-read the four rows, the changed scan rows and the totals against `route_table()`.
- [X] T083 [P] `docs/agents.md`: research after scans: what consent covers, what pauses it, what an assistant sees (`batchOrigin`), that it cannot read or change the preference.
- [X] T084 [P] `CHANGELOG.md` (Unreleased, Added) and `rust/testdata/db/README.md` (v28 fixture frozen, used by the v29 tests).
- [X] T085 [P] `scripts/mac-checks/96-spec-019-research-after-scans.sh`, shaped like `95-spec-018-review-new-albums.sh`: the setting and a dispatch in the packaged window, quitting between scan and dispatch, VoiceOver saying a dispatch and a pause once, keyboard with "Keyboard navigation" off and on. `scripts/validate_on_mac.sh --list` shows them.

### Real-app verification

- [X] T086 Follow `quickstart.md` (as amended, N28) in the release server with the built UI, on a scratch config dir with memory secrets and `--network offline`, with generated data and the bundled CLI as the assistant, at 720 × 480 and 1280 × 860. Write each step's outcome, with what did not work, to `evidence/checks.md`.
- [X] T087 Keyboard only, at both sizes, at 100% and 200% text: turn it on, agree again after a pause, cancel waiting requests, turn it off. On and off take under one minute each, focus is always visible, nothing is cut off (SC-005). Record times.

### Follow-ups and close

- [X] T088 File a GitHub issue for everything deferred, under the public-text rule: questions that open after a scan's dispatch (N3), what Clear forgets (N4), a database file replaced outside the app (N11), and anything T086 and T087 found. List the numbers in `evidence/checks.md`.
- [X] T089 Final checkpoint: the Gate from a clean build; the coverage tables below checked against the tests that exist; every box here ticked or explained; `git status` shows no generated library, manifest or scratch file.
- [ ] T090 The pull request (done by the parent session): what it does, the settled notes that changed the spec, the evidence, the issues filed.

## Dependencies

- Phase 1 blocks everything; T003 comes before T012 in any case.
- Slice 1 → slice 2 → slice 3 → slice 4 → slice 5 → slice 6. Slice 3 needs slice 2 only for wiring the hook (T036).
- In slice 4: T058 and T059 are independent; T060 needs T057 green first; T061 needs T058 to T060; T062 and T063 need T061; T064 and T065 come last.
- In slice 5: T073 before T074 to T077.

## Parallel work

- The two consent tests (T010, T011, one file) can be written beside the database tests; so can T032 and T033 beside T027 to T031.
- T055 and T056 beside the dispatcher's tests. T067 to T072 together, then T074 to T077 by different people.
- T081 to T085 together. Never two Rust builds at once in one target directory.

## Implementation strategy

Slices 1 to 3 change nothing a collector can notice: a choice that can be made and lapses correctly, and nothing sent. They can be reviewed alone. Slice 4 is the feature and the risk; do not begin slice 5 until T042 to T046 pass repeatedly. If time runs short, the scan status sentence and the offer in the Research all dialog can follow; Settings and Activity cannot, since consent and its record must be visible.

## Coverage

| Requirement | Tests |
|---|---|
| FR-001 | T010, T018, T027 |
| FR-002, FR-003 | T027, T067, T068 |
| FR-004 | T018, T027, T045 |
| FR-005 | T028, T067 |
| FR-006 | T010, T027 |
| FR-007 | T017, T039, T047, T048 |
| FR-008 | T039, T040, T047 |
| FR-009 | T007, T044 |
| FR-010 | T044 |
| FR-011 | T006, T017, T042, T043 |
| FR-012 | T010, T011, T029, T030, T045 |
| FR-013 | T009, T027, T046, T054 |
| FR-014 | T019, T020, T022 |
| FR-015 | T047 |
| FR-016 | T008, T039, T056, T069 |
| FR-017 | T050 |
| FR-018 | T053, T069 |
| FR-019 | T027, T032, T054, T055, T071, T072, T087 |
| FR-020 | T057 |
| FR-021 | T070 |

| Criterion | Shown by |
|---|---|
| SC-001 | T018, T079 |
| SC-002 | T039, T042 to T044, T079 |
| SC-003 | T045, T079 |
| SC-004 | T050, T079 |
| SC-005 | T087 |
| SC-006 | T080 |

## Notes for the implementer

Where the design leaves a gap or the code contradicts it. Each gives a recommended resolution; T002 settles them in the design documents before any code. Line numbers are those of the commit this file was written on; some are approximate. They come from reading the code; no build or test of the app was run. Only N6's rebuild was tried, on a small SQLite database.

### What the spec promises and the code cannot give

- **N1. Nothing looks a new album up after a scan, so it would never be sent.** A question needs a completed lookup of the album as it is: without one the whole album is left out as `NoAttempt` (`musaic-services/src/research_classify.rs`, `classify`). Attempts are written only by the resolver (`musaic-services/src/sources.rs:392`, `:606`). After a scan only one check calls it, and only for an album that already has a release group (`musaic-checks/src/checks/tags_out_of_sync.rs:346`); the fingerprint pool does not. So a new, unidentified album, the feature's main case, gets no request, and US2's independent test fails. FR-008 says "the same path a deliberate research request takes", and the single request does look up first (`musaic-app/src/desktop_research.rs:249`); Research all does not. Resolution: before classifying, the dispatcher looks up those of the scan's new albums that have no attempt for their present digest, through the sweep's background transport, one at a time, stopping for a pause, a scan, a restore or shutdown, with `waiting_reason` `looking_up`. Such a lookup can store a match and fingerprints and publishes `AlbumMbAnchorSet`, as any lookup does; then wait until the check sweep has nothing stale before classifying, or a question the new match opens is missed. Offline: stay owed, `lookups_incomplete`. A failing service: three tries with growing pauses, then `notAskable`. This sends catalog requests nobody pressed a button for, so the confirmation says so and spec.md gains the sentence. Fallback if refused: count these albums as `notAskable`, say "not looked up yet" with a link to them, and rewrite US2's independent test, since most new albums will then not be sent.
- **N2. "A different edition is held" is not a changed input today.** `attempt_digest` covers the album's facts and rejected groups (`musaic-services/src/attempt.rs:13`) and leaves the stored match out on purpose. So FR-010's own example (US2.7) changes nothing, and `asked()` already calls an applied or discarded request with that digest settled before D7 could look. Resolution: a second digest, `question_digest` (the attempt inputs, stored release group, release and whether it was chosen), nullable on `delegated_work`, written by both enqueue paths and used only by the after-scan path; a row without one is compared by `attempt_digest`. The classifier takes the equivalence as a parameter; Research all keeps its own (FR-020).
- **N3. "Eligible again at the next dispatch that covers it" is nearly never.** An album is new in one scan only, so a later scan covers it only after it was removed and added again. A changed input, or a metadata or cover question that opens once the album is identified (`WaitingForIdentification`), is therefore not sent by itself. Resolution: say so in US2.7 and FR-010; the ways left are Research all and "Send to assistant again". Issue in T088.
- **N4. "Whatever became of it" does not survive Clear.** Clearing finished or failed research, and removing a card, delete the `delegated_work` rows (`musaic-db/src/research_jobs.rs`). FR-009's "one that exists" holds; the clarification and SC-002 do not after a Clear, for an album that is new again. Removing the album itself keeps the rows. Resolution: say it in the spec; no ledger of deleted requests.
- **N5. Ten seconds.** Checks can become final with no event when the pool ends on files it rejects, and the tick is 30 s (`musaic-app/src/agent/mod.rs:669`). N16's wakes and short recheck close that. Lookups are paced at one request a second, so 100 of them take minutes. Resolution: SC-006 counts from the checks being final *and* the lookups done.

### Storage

- **N6. Do not rebuild `work_batches`.** `delegated_work.batch_id` references it, and `research_v26.sql:15` avoided a rebuild for that reason. With foreign keys on, create, copy, drop and rename inside a transaction fails with `FOREIGN KEY constraint failed`, with `defer_foreign_keys` too (tried), and the pragma cannot be turned off inside a transaction. Resolution: add only a nullable `scan_id`, without a foreign key (records are pruned, batches stay), insert the row with an origin the CHECK allows, and read `scan_id IS NOT NULL` as `after_scan` in both reads, with a comment in the SQL. `BatchOrigin::parse` (`musaic-db/src/delegated_work.rs:443`) must stop reading the unknown as `fix_all`.
- **N7. Why nothing was sent needs a row.** D4 writes none when consent is off or paused, so FR-018 could not tell those from an old record. Resolution: for every scan that lists new albums the save writes `owed`, or `skipped` with `off`, `paused` or `assistant_scan`. No new albums, or a record older than v29: no row, shown as `none`.
- **N8. An index.** Nothing covers `delegated_work(album_id, kind)` in every state; add one, since each question asks. The lookup ignores the epoch: a request made before a restore or a change of folder still exists.
- **N9. Migration conventions.** Literal version numbers, SQL in its own file, the version checked again inside the transaction (`musaic-db/src/migrate.rs:598`).
- **N10. Rows that vanish.** The row goes with its pruned record, so "gone" leaves nothing to mark, and a scan can commit and prune during a dispatch, since the work guard is shared: every update tolerates no row, and the next request is not made. `skipped` (`scan_gone`) is for rows a restored snapshot or an earlier folder left `owed`.

### Consent

- **N11. Bind by epoch, explain by path.** A restore and a real change of folder both rotate the epoch; a respelled root does not (`sync_root`, `musaic-db/src/delegated_work.rs:2249`). So the epoch decides, and the path, compared as the same file, only chooses between `restored` and `library_changed`. A database file put back outside the app keeps its epoch and is not noticed: a documented limit.
- **N12. The set is the ids.** `may_take_work` means unrevoked with both research rights allowed (`musaic-app/src/agent/delegation.rs:438`), so an eligible assistant's rights cannot differ, and losing one leaves the set. Compute it in one place; the fingerprint is a hash of the sorted ids. Keep `rights` in the file as the record FR-006 asks for. A change to other rights does not pause: say "research rights" in the spec.
- **N13. The save asks through a hook** given to the service like `set_held` (`musaic-services/src/scan.rs:544`), so no crate depends upwards. Ask just before the transaction. `save_snapshot_keeping` already has eight arguments; pass one struct. Many tests call the other two entry points.
- **N14. Joining.** `start_observed_scan` drops the deps of a caller that finds a scan running, under the lock, so an origin in `ScanDeps` is fixed at creation. The consequence: pressing Scan while an assistant's scan runs sends nothing for it. Activity says "started by an assistant".
- **N15. A GET writes nothing** (`musaic-api/tests/browse_reads_only.rs`), which contradicts D2's "at every read". Resolution: the status *computes* the pause; it is *written* at start, on a pairing change, a folder change, a restore, before the save's answer and by the dispatcher. Disabling deletes the file.

### The dispatcher

- **N16. Wakes.** `LibraryScanCompleted` is published before the scan's status leaves `running` (`musaic-services/src/scan.rs:904`), so that wake alone always finds a running scan. Use one thread of its own with a condition variable, as the sweep has: subscribers only set a flag; also listen to `pool.changed()` and `sweeper.changed()`, and recheck every 2 s only while a row is owed and waits for something that can pass. With nothing owed a wake is one indexed read. It holds the app weakly, stops between requests, is joined at shutdown and is suspended for a restore like the sweep.
- **N17. Unfinished is not running.** The app's hold list includes *unfinished* saves and conversions, which can last for ever, so D5 step 5 as written would never dispatch, against FR-015. Resolution: wait only for running ones; leave the others' albums out as `held`.
- **N18. Counting over a restart.** Requests queued before the stop would be found as equivalents and counted "already asked". Raise the row's `queued` in each request's transaction, and treat the batch's own requests as done, by album and kind whatever the digest: a lookup in between may have changed it.
- **N19. Consent before each request**, as Research all does for its assistants (`musaic-app/src/ops/research.rs`, `confirm`). A dispatch ended by a lapse is terminal and keeps its count.
- **N20. One stuck scan.** An owed row whose checks are incomplete is passed over, not waited for; the order of commits holds among those that are ready.
- **N21. Eleven reasons, five counts.** `missing`: Missing or gone. `held`: Held. `settled`: Settled, and albums with nothing open are not counted. `alreadyAsked`: a pending or equivalent request, AwaitingApproval. `notAskable`: RejectedRelease, AttemptFailed, NoAttempt, Ignored, WaitingForIdentification, Duplicates, LayoutOnly. Counts are of albums, `queued` is of requests. (Changed in review: AwaitingApproval has a count of its own, `awaitingApproval`, since the first lookup of a brand-new album can find a match nobody asked about; an album is in one count, and in none when the dispatch asked about it.)
- **N22. `confirm` cannot be called.** It needs a preview kept in memory. Factor out the read and the loop; the equivalence test belongs inside the insert's immediate transaction. Research all does not run under `in_bulk_run`, so neither does this. Hold the batch with `HeldBatch` while it runs, or it shows as unfinished. Take the work guard for the asking, not for the lookups or the waiting: it would keep a restore out and warn on quit.
- **N23. `cancel_batch` cancels too much**: claimed and running requests as well (`musaic-db/src/delegated_work.rs`, about `:1876`). "Still waiting" is `queued` only.

### Events and the interface

- **N24. A new event kind** touches `ALL`, `is_album_scoped`, `mro`, `fields`, `from_fields` (`musaic-events/src/event.rs`) and the report list in `catalog.rs:287`. The dispatcher must not subscribe to it. `SettingsChanged` with an unknown name marks no check stale (`checks_for_setting`), but wakes the sweep once; that is harmless.
- **N25. "Fix all" is the default everywhere**: `lib/api.ts:1384`, `:1406`, `components/DetailSheet/index.tsx:1162`, `lib/researchBatches.ts:18`. Name the three origins in one function.
- **N26. What refreshes the status.** Besides `SettingsChanged` it depends on pairings, so `AgentStateChanged` of `pairings` refreshes it too; a sticky pause publishes `SettingsChanged`, also after a restore or a folder change.
- **N27. Where the offer sits.** The spec says at the end of the preview, D11 after a confirmed run. Follow the spec, in the preview, set apart from the Confirm button; the result may repeat it.

### Verification

- **N28. Offline.** With `--network offline` a lookup fails, so no album becomes askable; and the tag check is never final for an album with a stored match. Tests use a stub resolver. For the real app, seed the new albums' attempts in the scratch database while the server is stopped, with the digest the app computes (a small ignored test can write them), or run `--network replay` with synthetic answers written for this. Amend quickstart's last paragraph: marking albums identified leaves nothing to send.
- **N29. Final checks need fingerprints.** The duplicate check waits for the pool (`musaic-services/src/scan_checks.rs`), so tests use the quiet pool and stub fingerprinter of `musaic-app/tests/common`.
- **N30. The same wait hides a failed check.** `Incomplete` is reported only when nothing is running, so the reason in Activity can change from "checks running" to "checks not finished"; both are owed.
- **N31. Two kinds for metadata.** Single requests and Fix all ask an anchored album as `metadata.correct`, while the classifier asks its edition as `metadata.identify`. "Same question" is album and kind; an unresolved request of either metadata kind still blocks, as Fix all already does.
