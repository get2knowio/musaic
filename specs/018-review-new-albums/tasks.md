# Tasks: Review only new albums after a rescan

**Input**: `specs/018-review-new-albums/` (spec.md, plan.md, research.md, data-model.md, contracts/scan-records.md, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phase 1 is the starting point; Phases 2 to 6 are the plan's slices 1 to 5, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, an unfinished task beside it, and that does not build Rust while another one does. Paths starting with a crate name are under `rust/crates/`; paths starting with `components/`, `hooks/`, `lib/`, `pages/` or `test/` are under `frontend/src/`. `N#` points to "Notes for the implementer" at the end.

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
- The security posture holds too: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, and keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` must be clean.
- Never point a development run at `~/.musaic` or at a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. Fixture databases are copied to a temp dir before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.

From this feature:

- **The scan's record is written only by the snapshot save, in its transaction.** Nothing else creates one.
- **Newness comes only from that commit**: never from events, timestamps, path text or what is on screen.
- **A scope from one scan never grows.** It can shrink (removal) or follow an album to its new id (rename, merge).
- **An interrupted scan records nothing, marks nothing Missing and starts nothing.**
- **Nothing here writes to a music file, applies a fix, prepares a batch or sends a research request by itself.**
- **A scan still never deletes an album row.**

Tests must hold on Windows (required in CI): compare paths relative to the library with `/`; never read a database's own files while a connection is open, compare tables through a connection; wait by polling for state, never by a fixed sleep; retry a `Busy` answer up to a deadline; do not make files unwritable with file modes. "Nothing written" compares every library file's bytes and modification time, and the database tables, before and after.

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

- [X] T001 If spec 017 is on `main`, merge `main` into this branch first and resolve the shared files (N29). Then build the UI (`npm ci` first), generate the synthetic library if absent (restore `rust/testdata/synthetic-library/library.manifest.json` afterwards), run the Gate, and start `specs/018-review-new-albums/evidence/checks.md`: date, commit, test counts, and every failure that exists before this feature.
- [X] T002 Settle the notes at the end of this file (N1 to N30) and amend `spec.md` (N1, N2 and N3 need wording there), `plan.md`, `research.md`, `data-model.md`, `contracts/scan-records.md` and `quickstart.md` in `specs/018-review-new-albums/` where a note changes them, before any code. Every task below assumes the recommended resolutions; if one is settled otherwise, amend the tasks that cite it too.
- [X] T003 Take the next free schema number (v27 if 017 is not merged, v28 if it is: **v28**) and record it in `data-model.md`. **Before any bump**, add an ignored generator to `musaic-db/tests/make_job_fixtures.rs` that writes a synthetic library (Present, Missing, a finding, finished check runs, a research request, invented names) with the current build, run it, and commit `rust/testdata/db/v<current>-scans.db` with its paragraph in `rust/testdata/db/README.md` (N4).

**Settled (T002)**: every note's recommended resolution is taken. Added to them, from reading the code: N6 also leaves out, for rows an older version wrote, `track_numbers_json`, `sample_rate`, `bits_per_sample` and `channels` going from NULL to a value, compares `sample_track` by file name, and for an adopted row leaves out the folder's spelling (`dir_artist`, `dir_album`, a folder-derived `title`); N7 adds `seq`, the commit order (N12); N12 counts a record as listing albums by its stored counts; N14 also waits while a scan is running, since the pool starts only when it ends; N18 leaves an empty `scan_id` out of the event's fields. N19 to N27 belong to later slices and stand as written. The issues for N2 and N3 are filed by T066.

## Phase 2: Slice 1 - The record (US1, US3; FR-001 to FR-007, FR-019, FR-020)

**Goal**: every committed scan leaves one durable record of what it found; nothing else does.

**Independent test**: `cargo test -p musaic-db --test scan_commits` and `cargo test -p musaic-services --test scan_record`, with no route or UI.

### Failing tests first

- [X] T004 `musaic-db/tests/scan_commits_migration.rs` (new, shaped like `v25_migration.rs`): a copy of T003's fixture gains the two tables and the new `check_runs` column, empty; every other table is unchanged row for row; running twice changes nothing; a new database has the same tables. Extend `musaic-api/tests/schema_upgrade_copy.rs` and whatever `musaic-db/tests/old_schemas.rs` and `fresh_db.rs` compare (N4).
- [X] T005 [US1] `musaic-db/tests/scan_commits.rs` (new), what a save records: a new, a changed, a returned and a newly missing album each get exactly one row of their kind; an untouched one gets none; the stored counts equal the rows; id, library path, epoch and time are set; a save that fails inside its transaction leaves no record and no other change (FR-001, FR-002; N7).
- [X] T006 [US1] `musaic-db/tests/scan_commits.rs`, "changed": a difference in a recorded tag or in the track count is a change. Not a change, one case each: a different `dir_mtime` only; a zeroed `dir_mtime` after `drop_snapshot`; NULL against empty text; the same JSON written with other spacing; track discs filled in for the first time; folder-name fields that differ only because the parser changed; the app's own earlier write of the row (FR-005; N6).
- [X] T007 [US1] `musaic-db/tests/scan_commits.rs`, first scan: true for a library with no rows and no earlier record; false for an upgraded library that has rows; false for the second scan of a folder that was empty at its first (FR-007; N5).
- [X] T008 [US3] `musaic-db/tests/scan_commits.rs`, following ids: a rename and an adoption move the row; a removed album's rows go; a merge moves each member's row to the survivor, one row per scan, "new" winning; stored counts do not move (FR-006, US2.3; N9). Extend `musaic-db/tests/merge_album_rows.rs` so its holder list includes the new table.
- [X] T009 [US3] `musaic-db/tests/scan_commits.rs`, retention: after 25 saves that each list an album, 20 remain and they are the newest by commit order, also when the clock goes backwards; another library's records are untouched; the newest record is kept even when empty, and empty ones never push out one with albums (FR-006; N1, N12).
- [X] T010 [US1] `musaic-services/tests/scan_record.rs` (new), through `ScanService`: the acceptance scan (**an older backlog; three new albums, one existing album changed, two known folders reconnected**) records 3 new, 1 changed, 2 returned, 0 missing; nothing of the backlog is in the record. The same scan again records nothing in any list (SC-001; FR-003).
- [X] T011 [US1] `musaic-services/tests/scan_record.rs`, **an aborted scan**: aborted by the sanity check, aborted because the folder went away, cancelled in each phase, failed in the save (injected): no record, no row marked Missing, no `LibraryScanCompleted`, no check run and no fingerprint pool start (SC-003; FR-002, FR-019).
- [X] T012 [US3] `musaic-services/tests/scan_record.rs`, **retry and replay of completion**: following a finished scan again from 0, publishing its `LibraryScanCompleted` twice, and rerunning the post-scan work leave one record, the same lists and no older item in them (FR-020).
- [X] T013 [US1] `musaic-services/tests/scan_record.rs`, held albums: a row held by an unfinished save or conversion gets no kind in that scan; a held folder without a row is new in the later scan that first records it (N8).
- [X] T014 [US1] Extend `musaic-api/tests/scan_adopt.rs`: a folder respelled between scans, found by a normal scan and by a **forced Rescan**, keeps its row, is neither new nor missing, and is adopted with `AlbumRenamed` published once. On a forced Rescan with two candidates, or with an old folder that still exists separately, adoption is refused as today. A forced Rescan of an unchanged library records nothing new and nothing changed (FR-004, FR-005; N10).

### Implementation

- [X] T015 `musaic-db/src/scan_commits.sql` (new), the step in `musaic-db/src/migrate.rs` with literal version numbers, `SCHEMA_VERSION` in `musaic-db/src/lib.rs`: `scan_commits` (`id` UUID, `library_path`, `library_epoch`, `committed_at`, `first_scan`, `album_count`, the four counts, `last_check_run_id`), `scan_commit_albums` (`scan_id` cascading, `album_id` referencing `albums(id)` `ON UPDATE CASCADE ON DELETE CASCADE`, `kind` one of `new | changed | returned | missing`, primary key (`scan_id`, `album_id`), index on `album_id`), and `check_runs.unevaluated_json` (nullable) (N4, N7, N9, N13).
- [X] T016 `musaic-db/src/scan_commits.rs` (new): the types `ScanId`, `Kind`, `ScanRecord`; `insert`, `latest_current`, `list`, `get`, `albums(id, kind)`, `trim`, and `is_current(conn, record, library)`; module docs say who writes and who reads. Make the UUID helper of `musaic-db/src/delegated_work.rs` `pub(crate)` (N7, N11, N12).
- [X] T017 `musaic-db/src/albums.rs` `save_snapshot_keeping`: replace the per-row existence query by one read of the scanner-owned columns, decide each row's kind before its upsert with the comparison of N6, and insert the record after adoptions, upserts and Missing marks, inside the same transaction, with one prepared statement. Return the scan id and counts in `SnapshotResult`. The two other entry points keep their signatures (N5, N6, N7, N8).
- [X] T018 `musaic-db/src/merge.rs` and `musaic-db/src/renames.rs`: move record rows to the survivor before the merged rows are deleted; add the table to `ALBUM_ID_HOLDERS` and to the documented inventory of album id holders; report the number moved like the other tables (N9).
- [X] T019 `musaic-services/src/scan.rs`: derive both `vanished` and `has_row` from the stored rows (`before_rows`), not from the cache a forced Rescan leaves empty; carry the scan id and counts from the save through `Outcome::Saved`. Update the module docs of `scan.rs` and `scan_adopt.rs`. `cached_count` stays 0 on a forced Rescan (N10).
- [X] T020 Run `golden_scan`, `scan_cancel`, `scan_held_row` and the sanity-check tests. Change a golden or its delta list in `musaic-api/tests/golden_scan.rs` only where N10 or the record explains it, with the reason beside the change.
- [X] T021 Checkpoint: Gate green; result in `specs/018-review-new-albums/evidence/checks.md`.

## Phase 3: Slice 2 - Reading it (US1, US2; FR-008, FR-009, FR-011, FR-020, FR-021)

**Goal**: one operation reads a record, one answers the summary with a truthful check state, one retries.

**Independent test**: `cargo test -p musaic-app --test ops_scan_records` and `cargo test -p musaic-api --test scan_records_http`.

### Failing tests first

- [X] T022 [US1] `musaic-app/tests/ops_scan_records.rs` (new): `scan.summary` is null before any scan, then the latest record of the current library; the same after the app object is rebuilt on the same config dir without scanning; null after a library change and after a restore until the next scan commits (**a restored library**); `scan.records` lists newest first with `current`; `scan.record` returns identity, library, commit time, first-scan mark and all four lists; an unknown id, and one from another epoch or library, is `Gone` with code `scan_gone` (FR-008, FR-016, FR-021; N11, N28).
- [X] T023 [US2] `musaic-app/tests/ops_scan_records.rs`, check state: `running` while a check has no finished run after the commit that covered every new album; `final` once all have; `incomplete` naming the check after a **failed check**, and after a run that could not evaluate a new album; still `incomplete` after a restart; an unreadable old folder does not affect it; an edit of a new album after its checks finished does not turn `final` back into `running`; a scan with no new albums is `final` (FR-011; N13).
- [X] T024 [US2] `musaic-app/tests/ops_scan_records.rs`: duplicate tracks is not finished while a new album's fingerprints are pending or newer than its covering run (N14); offline, a check that needs the network is `incomplete` and says that it needs the network, never `running` for ever (N15).
- [X] T025 [US2] `musaic-app/tests/ops_scan_records.rs`, `scan.retry_checks`: runs only the incomplete checks, scoped to the Present new albums of that record, and leaves other albums' findings alone; afterwards the state is `final`; it is `Gone` for a record that is not current, `Conflict` while a scan runs, `Busy` during a restore, and does nothing when all are finished; `ChecksRerunFinished` is published by the runs as for any run (N16).
- [X] T026 [P] `musaic-events/tests/golden_events.rs` and `rerun_guard.rs`: `LibraryScanCompleted` carries `scan_id` in its relay frame; an event built without one is still read; no subscriber is added and the catalog is unchanged (N18).
- [X] T027 [US1] `musaic-api/tests/scan_records_http.rs` (new): the shapes of `contracts/scan-records.md` for all four routes, 410 with `scan_gone`, 409 while a scan runs, 400 for an unknown `kind`; no filesystem path in any answer; the `done` event carries `scan_id`, `new_count` and `changed_count`, live and when followed again from 0 (FR-020).
- [X] T028 `musaic-api/tests/browse_reads_only.rs`: the three `GET` routes write nothing, publish nothing and start nothing.

### Implementation

- [X] T029 `musaic-checks/src/runner.rs` and `musaic-db/src/findings.rs`: store the album ids a run could not evaluate in `check_runs.unevaluated_json`, for completed runs; the rendered run keeps its shape (N13).
- [X] T030 `musaic-services/src/scan_checks.rs` (new): the check state of a set of albums, derived from `check_runs` after the record's `last_check_run_id`, the registry and whether checks may use the network; a `Check` method in `musaic-checks/src/base.rs` says that a check reads fingerprints, true for `duplicate_tracks.rs` (N13, N14, N15).
- [X] T031 `musaic-events/src/event.rs`: `scan_id` on `LibraryScanCompleted`, defaulting to empty when read from older fields. `musaic-services/src/scan.rs`: `scan_id`, `new_count` and `changed_count` on `ScanDone`, and the id on the published event. Fix the constructors in the tests and in `musaic-app/src/desktop_research.rs` (N18).
- [X] T032 `musaic-app/src/ops/scan.rs` (or `ops/scan_records.rs`, re-exported in the same group): `record`, `records`, `summary`, `retry_checks`, typed results, `OpError::Gone` with `scan_gone`; record and epoch read on one connection (N11, N16, N28).
- [X] T033 `musaic-api/src/routes/library.rs`, `musaic-api/src/render/library.rs`, `musaic-api/src/lib.rs` (`EXTRA_ROUTES`, route constants): the four routes, each one operation. `docs/operations.md`: four rows, the `scan` group's line and the three route counts, in the same commit, since `operations_inventory` checks them (N28).
- [X] T034 Update the expected `done` event in `musaic-api/tests/golden_scan.rs`, `scan_cancel.rs` and `stream_equivalence.rs`, saying why; `musaic-services/src/scan_run.rs` adds the new and changed counts to the log line.
- [X] T035 Checkpoint: Gate green, with `ops_boundary`, `thin_handlers`, `operations_inventory`, `ops_all_groups` and `stream_equivalence` named in `specs/018-review-new-albums/evidence/checks.md`.

## Phase 4: Slice 3 - The scope (US2, US3; FR-013 to FR-018)

**Goal**: Review, batch preview and Research all accept a scan and never go outside it.

**Independent test**: `cargo test -p musaic-app --test ops_review --test ops_batches --test ops_research`, `npx vitest run src/lib/reviewScope.test.ts`.

### Failing tests first

- [X] T036 [US2] `rust/testdata/review-filter-cases.json`: cases with a set of new albums, alone and combined with kind, check and album; a group finding with one new and one old member gives only the new one; an empty set gives nothing. Run by `musaic-app/tests/ops_review.rs` and `lib/reviewScope.test.ts`, so both sides fail until both are written (N20, N21).
- [X] T037 [US3] `musaic-app/tests/ops_scan_records.rs`, **an old scope never grows**: scan A, then an album added and scan B: A's list is unchanged and does not contain B's album; a rename and a merge are followed; a removal shrinks it; after **a restored library** and after a change of folder A is `Gone`, and still `Gone` after changing back to a different epoch (SC-002; FR-015, FR-016).
- [X] T038 [US2] `musaic-app/tests/ops_batches.rs`: `category`, `page` and `selection` with a scan contain only its new albums; an id outside it is refused with `InvalidInput` and nothing is prepared; `all` with a scan is refused; an unknown scan is `Gone`; a batch already prepared keeps its members after a later scan (FR-014; N22).
- [X] T039 [US2] `musaic-app/tests/ops_research.rs`: preview and confirm with a scan ask only about its new albums; a selection with an album outside is refused; an unknown scan is `Gone`; previewing queues nothing (FR-014, FR-018; N23).
- [X] T040 [US2] `musaic-api/tests/batches_http.rs` and `research_http.rs`: the `scan` key is parsed, an empty one is 400, 410 `scan_gone` is rendered; requests without it answer exactly as before.
- [X] T041 [P] [US3] `lib/reviewScope.test.ts` and `lib/reviewLinks.test.ts` (extend or add): an address with `scan` keeps it when kind, check or album changes and when a detail link is built and followed back; while the list of ids is loading the scope says so; 410 is stale and offers "Reset filters"; a failed read is unavailable; in none of the three is the whole list returned (FR-014, FR-016; N25).

### Implementation

- [X] T042 `musaic-app/src/ops/review.rs`: `matching_albums` takes the resolved set of new ids beside the filter; the operation face turns an optional scan id into that set through `scan_commits`, refusing with `Gone` (N20, N21).
- [X] T043 `musaic-app/src/ops/batches.rs`, `musaic-services/src/batch_record.rs`, `musaic-api/src/routes/batches.rs`: the optional scan on `category`, `page` and `selection`; the record's scope label names it; older records still load (N22).
- [X] T044 `musaic-app/src/ops/research.rs`, `musaic-api/src/routes/research.rs`: the optional scan on the matching and selected scopes, kept with the preview and checked again at confirmation (N23).
- [X] T045 `lib/reviewScope.ts`, `lib/reviewLinks.ts`, `hooks/useMatchingAlbums.ts`: `scan` in the address, the same matching rule over the set, the stale and loading states, the label "New in the scan of <time>" for the way back (N20, N21, N25).
- [X] T046 `docs/operations.md`: the changed rows of the batch and research operations.
- [X] T047 Checkpoint: Gate green; result in `specs/018-review-new-albums/evidence/checks.md`.

## Phase 5: Slice 4 - The UI (US1, US2, US3, US4; FR-007 to FR-013, FR-017)

**Goal**: the summary, the limited view, dismissal and Activity.

**Independent test**: `npx vitest run src/lib/scanStatus.test.ts src/components/ScanStatus.test.tsx src/pages/reviewNewAlbums.test.tsx`.

### Failing tests first

- [X] T048 [P] [US1] `lib/scanStatus.test.ts` and `components/ScanStatus.test.tsx`: "3 new albums · 1 needs review · 1 changed · 2 folders returned"; a kind with zero is left out; nothing found says so with no "Review new"; singular and plural; the total stays beside it and is Review's number; shown after a restart while the scan phase is idle; no summary for an aborted, cancelled or failed scan, whose own message is unchanged (FR-008 to FR-010; N26).
- [X] T049 [US2] `lib/scanStatus.test.ts` and `components/ScanStatus.test.tsx`: checks still running labels the count as not final; incomplete says "at least", names what could not run and offers Retry; Retry sends one request and reports a refusal; a first scan says how many albums were added and offers only Review (FR-007, FR-011; N17, N26).
- [X] T050 [US3] `hooks/useLibraryEventsStream.test.tsx` and `components/ScanStatus.test.tsx`, **a lost stream**: the stream breaks during a scan, reconnects after the commit, and the summary is the record's; the end replayed twice gives one summary and one announcement; a summary answer older than the one held is not shown (US3.4, US3.5; N19).
- [X] T051 [US4] `components/ScanStatus.test.tsx`: Dismiss hides the summary for that scan id only and sends no request; it stays hidden after a remount and in a second window; the next scan's summary shows; storage that throws does not break it (FR-012; N26).
- [X] T052 [P] [US2] `pages/reviewNewAlbums.test.tsx` (new): **the shortcut opens exactly one new album**; the heading names the scan; "Show everything" is one activation and removes only the limit; filtering, opening an album, batch preview, Research all and coming back keep it; "Fix all", "Clear failed" and "Research all unresolved albums" for the whole library are not offered; an album that is renamed stays, a removed one leaves; no new album left has its own empty text; a gone scan lists nothing and offers "Reset filters" (FR-013 to FR-017; N24, N25).
- [X] T053 [P] [US4] `components/activityPanel.test.tsx`: recent scans with their time and counts; "Review new" for a current record with new albums that is not a first scan, also for a dismissed one; none for a record that is not current (US4.1; N1, N27).

### Implementation

- [X] T054 `lib/types.ts`, `lib/api.ts`, `hooks/useScanRecords.ts` (new), `hooks/useLibraryEventsStream.ts`: the summary, the records and one record's ids, `staleTime: Infinity`, refreshed only by the events of N19 through `lib/refreshSteadily.ts` and after a reconnect.
- [X] T055 [US1] `lib/scanStatus.ts`, `components/ScanStatus.tsx`: the summary from the record, the count of new albums needing review from the held Review answer and the shared matching rule, the actions "Review N new albums", "Review everything", "Retry" and "Dismiss", dismissal by scan id in localStorage, one announcement per scan and state (N17, N26).
- [X] T056 [US2] `pages/Review.tsx`: the limited view: heading, "Show everything", the limit kept by every address the page builds and in its remembered position and selection, whole-library actions not offered, empty and stale texts (N24, N25).
- [X] T057 [US2] `lib/albumBatch.ts`, `hooks/useBatch.ts`, `hooks/useResearchPreview.ts`, `components/ResearchAllDialog`: send the scan, name it in the dialogs, never offer "all" from the limited view (N22, N23).
- [X] T058 [US4] `lib/scanActivity.ts`, `lib/activityModel.ts`, `components/ActivityPanel.tsx`: counts from the record instead of events seen; recent scans with "Review new" (N27).
- [X] T059 Checkpoint: Gate green; result in `specs/018-review-new-albums/evidence/checks.md`.

## Phase 6: Slice 5 - Document and verify

### Acceptance

- [X] T060 `musaic-api/tests/scan_acceptance.rs` (new), over HTTP on a copy of the synthetic library: the whole story of SC-001, then a second scan, a cancelled scan, a restore and a folder change (SC-002, SC-003). **No automatic writes or research**: files, the catalog's decisions and the research queue are identical before and after reading the summary, opening the limited view, previewing a batch and Research all, and dismissing; what a batch preview holds in memory is discarded (SC-004; FR-018).

### Documentation

- [X] T061 [P] `CLAUDE.md`: the crate map (schema version and what it adds; `scan_commits.rs`, `scan_checks.rs`); rule 1 (`LibraryScanCompleted` names the scan); rule 5 (the new keys, what refreshes them, why the count comes from the held Review answer); rule 6 (the record, written only by the save; adoption on a forced Rescan; a merge moves record rows); the new fixture in "Tests and test data".
- [X] T062 [P] `docs/operations.md` and `rust/testdata/db/README.md`: read both against the final code; counts, refusals and the fixture's paragraph.
- [X] T063 [P] `scripts/mac-checks/95-spec-018-review-new-albums.sh` (new, `auto` and `manual` lines like its neighbours; N29): the summary and limited view in the packaged window, VoiceOver announcements, keyboard order, and a folder respelled by case on a case-insensitive volume, normal scan and Rescan.

### Real-app verification

- [X] T064 Run quickstart.md in the real desktop app: `--config-dir "$(mktemp -d)/config" --dev-memory-secrets --network offline`, a **copy** of the generated library. Keyboard only at 720 × 480 and 1280 × 860, each at 100% and 200% text (SC-006). Restart the app and record what the startup scan does to the summary (N1). Screenshots under `specs/018-review-new-albums/evidence/`; note in `evidence/checks.md` everything that could not be verified and why (the `final` state offline: N15).
- [X] T065 10,000 albums from `scripts/bench/gen_bench_library.py` under `work/`: time from the scan's `done` to the summary, time to open the limited view, and the save's duration with and without this feature, for a first scan, an unchanged rescan and a scan that adds 100 albums. Record the machine and the numbers against SC-005 in `specs/018-review-new-albums/evidence/checks.md`; add no threshold to any test.

### Follow-ups and close

- [X] T066 File GitHub issues in `get2knowio/musaic` for what is deferred, checking first that none exists: following a folder that was moved or renamed outside Musaic (N2); noticing edits the album row does not record (N3); whatever T064 and T065 found. Public-text rule. List the numbers in `specs/018-review-new-albums/evidence/checks.md`; if the session may not file issues, put the texts there and say so.
- [X] T067 Checkpoint: the Gate and `cargo test -p musaic-desktop --test boot -- --ignored --nocapture` on the final commit. Complete `specs/018-review-new-albums/evidence/checks.md` with one line per FR and SC naming its test or check, and what only a Mac can confirm.
- [ ] T068 Open the pull request (the parent session does it), its description drawn from `specs/018-review-new-albums/evidence/checks.md`: what a scan's record holds and who writes it, the evidence, the deviations from the design settled in T002, the limits of N1 to N3, and the follow-up issues.

## Dependencies

- T001, T002, T003 in that order, before any other code: T003's fixture cannot be made after the version is bumped.
- The phases run in order: each builds on the one before and ends green.
- Slice 1: T004 to T014 before T015; T015, T016, T017 in order; T018 and T019 after T017; T020 after both.
- Slice 2: T029 before T030; T030 and T031 before T032; T032 before T033 and T034.
- Slice 3: T036 before T042 and T045; T042 before T043 and T044.
- Slice 4: T054 first; T055 before T058; T056 before T057.
- Slice 5: T060 before T064; T066 after T064 and T065; T067 last before T068.

User stories: US1 needs slices 1 and 2 and the summary; US2 and US3 need slice 3 as well; US4 needs only the summary and Activity.

## Parallel work

- Phase 3: T026 can be written beside T022 to T025 (run one Rust build at a time).
- Phase 4: T041 beside T037 to T040.
- Phase 5: T048, T052 and T053 are different files; T049 to T051 follow T048 in the same ones.
- Phase 6: T061, T062 and T063.

## Implementation strategy

The smallest useful delivery is slices 1 to 3 with T048, T049, T052, T054, T055 and T056: a truthful summary and a limited view that cannot grow. Dismissal by scan and recent scans in Activity come after it. Do not ship slice 4 without slice 3: a link that names a scan the server does not limit by would open the whole backlog.

## Coverage

| Requirement | Tests | Implementation |
|---|---|---|
| FR-001 | T005, T010 | T015 to T017 |
| FR-002 | T005, T011 | T017 |
| FR-003 | T010, T012 | T017 |
| FR-004 | T014 | T019 |
| FR-005 | T006, T014 | T017 |
| FR-006 | T008, T009 | T015, T016, T018 |
| FR-007 | T007, T049 | T017, T055 |
| FR-008 | T022, T048 | T032, T055 |
| FR-009 | T048, T049 | T055 |
| FR-010 | T048 | T055 |
| FR-011 | T023 to T025, T049 | T029, T030, T032, T055 |
| FR-012 | T051 | T055 |
| FR-013 | T052 | T055, T056 |
| FR-014 | T038 to T041, T052 | T043 to T045, T056, T057 |
| FR-015 | T036, T037 | T042, T045 |
| FR-016 | T022, T037, T041, T052 | T032, T042, T045, T056 |
| FR-017 | T052 | T055, T056 |
| FR-018 | T028, T039, T060 | T032, T042 to T044 |
| FR-019 | T011 | T017, T019 |
| FR-020 | T012, T027, T050 | T017, T031 |
| FR-021 | T022 | T032 |

| Success criterion | Evidence |
|---|---|
| SC-001 | T010, T052, T060, T064 |
| SC-002 | T012, T037, T060 |
| SC-003 | T011, T060 |
| SC-004 | T060 |
| SC-005 | T065 |
| SC-006 | T048 to T053, T063, T064 |

## Notes for the implementer

Where the design leaves a gap or the code contradicts it. Each gives a recommended resolution; T002 settles them in the design documents before any code. Line numbers are those of the commit this file was written on. They come from reading the code; nothing was run.

### What the spec promises and the code cannot give

- **N1. Every launch starts a scan.** `frontend/src/lib/scanSession.ts:72-105` (`decideStartupScan`) starts a scan when the server's status is `idle`, as it is after every start. That scan usually finds nothing, commits a record, and so replaces "3 new albums" with "nothing new" seconds after a restart. US1.4 and FR-008 hold only until it commits, and 20 launches would push every useful record out. Resolution (changed during implementation): the summary shows the most recent committed scan that listed an album and names a later empty one beside it; Activity offers "Review new" for earlier current records (T053); retention keeps the newest record plus the 20 newest that list at least one album, and FR-006 is reworded to that.
- **N2. A moved folder cannot be recognised.** Adoption needs the old path to still open and be the same file (`musaic-services/src/scan_adopt.rs:29-32`), which is true of a respelling (case, Unicode form) and not of a folder renamed or moved elsewhere. No file identity is stored, so once the old path is gone nothing shows it was the same folder: it is recorded as one missing and one new. Resolution: FR-004 and the clarification say "respelled"; moves outside Musaic are named as a limit and filed as an issue (T066).
- **N3. "Changed" sees only what the album row records.** A scan stores one row per album (29 scanner-owned columns, `musaic-db/src/albums.rs:21`), no per-track titles, sizes or times. Editing only a track's title, or replacing a cover by one of the same shape, changes nothing recorded. FR-005's wording ("what is recorded about the album") is met; the clarification's "files or tags" is not. Resolution: amend the clarification, edit a recorded tag in the acceptance data, file an issue.

### The record

- **N4. Schema number and fixture.** `main` is v26 (`musaic-db/src/lib.rs:53`); 017 takes v27. Steps use literal versions, never `SCHEMA_VERSION` (`musaic-db/src/migrate.rs:561` is the last one), with the SQL in a file like `research_v26.sql`. The fixture must be written by a build still at the previous version.
- **N5. First scan.** "No rows before the commit" calls the second scan of a folder that was empty at first a first scan, and would withhold its new albums. Resolution: first = no earlier record for this library **and** no album row under its path, both read before the upserts. The `libraries` row says nothing: an upsert can create it, and `drop_snapshot` blanks its `scanned_at`.
- **N6. Compare, do not digest.** `musaic-checks/src/inputs.rs` (`album_digests`) covers fingerprints and research too and sits in a higher crate, so it cannot be reused; storing a digest is unnecessary, since the old row is still there when the save runs. Compare the scanner columns old against new, leaving out: `dir_mtime` (zeroed by `drop_snapshot` before a forced Rescan, and touched by copies), `path`, `library_path` and `dir_name`; the folder-name fields when only the parser changed (`folder_parse_is_stale`, `musaic-services/src/scan.rs:1158`); track discs and disc total going from NULL to a value (`scan.rs:1175`). NULL equals empty text; JSON columns compare as values.
- **N7. What else to store.** One kind per album, `new` before `returned` before `changed` before `missing`, so the primary key is (`scan_id`, `album_id`). The four counts are stored at commit, since a removal or merge later shrinks the rows and the summary says what the scan found; the scope uses the rows. `last_check_run_id` is the highest `check_runs.id` at commit, so "a run after the commit" needs no clock.
- **N8. Where newness is decided.** `save_snapshot_keeping` (`musaic-db/src/albums.rs:229-337`) already knows inserted, returned, newly missing and adopted. Inserted means no row with that id in any library, so going back to an earlier folder does not make its albums new. Rows in `keep` are neither written nor moved between states: they get no kind.
- **N9. Moves come free, merges do not.** With the foreign key cascading as `local_attempts` has it, rename, adoption and removal need no code. The merge does (`musaic-db/src/merge.rs:457`, before the delete at `:698`). The holder list is `musaic-db/src/renames.rs:179`, checked against the schema in `musaic-db/tests/merge_album_rows.rs`. A new disc merged into an old album makes the survivor count as new in that scan: that is US2.3 as written.
- **N10. A forced Rescan has two gaps, not one.** `vanished` (`musaic-services/src/scan.rs`, about `:1412`) and `has_row` both come from the cache, empty when forced (`:1268`). Fixing only the first would leave a folder that already has a row to the later in-use check alone. Use `before_rows` for both. Adopted rows then leave the count of vanished ones, so the sanity check sees fewer on a forced Rescan: intended.
- **N11. Current.** A record is current when its epoch equals `delegated_work::epoch` (`musaic-db/src/delegated_work.rs:124`) and its library path equals the resolved configured root. The epoch is read inside the save's transaction; a folder change and a restore cannot run while a scan holds the gate. A restore brings the snapshot's records with their old epoch: all are gone, and the summary is null until the scan the UI then starts. That scan calls albums the snapshot did not have "new", which is true by the definition. `GET /api/scan/status` and the scan's replay still hold the scan from before the restore, so the UI never takes the summary from them.
- **N12. Order.** Trim by insertion order, not `committed_at`: clocks go backwards.

### Check state

- **N13. The planned rule never settles.** Judging by stale inputs digests turns `final` back into `running` with every later fingerprint, edit or lookup; a digest for the whole library covers every album; an unreadable old folder makes the multi-disc check record no inputs at all (`musaic-checks/src/runner.rs`, about `:297-320`); runs limited to some albums record none for the library-wide checks, so Retry would never clear them; and what could not be evaluated is kept only in memory, so it is lost on restart. Resolution: judge from `check_runs`. For each registered check and each Present new album take the newest finished run after `last_check_run_id` whose scope covers the album (all, the check always looks at the whole library, or its list contains the id). Completed and not in `unevaluated_json` is done; failed or listed there is incomplete; no such run is running. Any running gives `running`; otherwise any incomplete gives `incomplete`; otherwise `final`. An album renamed since has no covering run until the sweep has looked at it: `running` is then true. Do not wait for the sweep to be idle; an old backlog can keep it busy for hours.
- **N14. Duplicate tracks runs too early.** The post-scan rerun covers it before the fingerprint pool has read the new albums. It is not done while a new album lacks a fingerprint or a recorded rejection for its files and the pool is running, nor when the newest fingerprint is later than the covering run's start. Check that both times are stored in the same format before comparing them.
- **N15. Offline is never final.** "Tags out of sync" needs the network and the sweep skips it offline. Report it as `incomplete` with that reason. So quickstart step 3 offline reads "at least 1 needs review": amend it, and test `final` with the replay transport.
- **N16. Retry.** `checks.run` is synchronous, one check at a time, under `WorkKind::CheckRun`, and the gate refuses only during a restore: the 409 while a scan runs needs its own look at `scan().is_running()`. Two checks always look at the whole library whatever the scope; say so in the operation's docs, since FR-011 says "limited to those albums".

### Reading and events

- **N17. One number.** A `newNeedingReview` computed on the server comes from another read of Review than the one the UI holds, and the two can disagree on screen. Resolution: leave it out of the answer; the UI counts the held `["review"]` answer against the record's ids with the matching rule both sides share.
- **N18. The event's shape.** `LibraryScanCompleted { album_count }` is written out in several tests and read by `from_fields` (`musaic-events/src/event.rs:136`, `:438`, `:560`). Make the new field optional when reading, so recorded goldens stay readable. `done` is rendered at `musaic-api/src/render/library.rs:214` and pushed before the event is published.
- **N19. The ids are not fetched once.** They change on a rename, a merge and a removal. Keys `["scan-summary"]`, `["scan-records"]`, `["scan-record-albums", id]`, refreshed on `LibraryScanCompleted`, `ChecksRerunFinished` (summary), `AlbumRenamed`, `AlbumDeleted`, `SettingsChanged`, `AgentStateChanged(work)` (published when the library changes) and after a reconnect.

### The scope

- **N20. The pure function needs the set.** `matching_albums` (`musaic-app/src/ops/review.rs:141-215`) and `matchingAlbums` (`lib/reviewScope.ts:125-215`) read no database. The faces pass a scan id; the operation resolves it once, on the connection that reads the epoch, and passes the ids. `useMatchingAlbums` must depend on them.
- **N21. Findings about several albums.** A group row brings all its members. With a limit it is listed when any member is new, and its albums are cut to the set; the old members appear only as names inside the finding.
- **N22. Batches.** No new kind of scope is needed: `category`, `page` and `selection` gain an optional scan (`musaic-app/src/ops/batches.rs`, `asked()`). `all` is refused with one, and `lib/albumBatch.ts` must not offer it in the limited view. Members are already frozen at preparation. The stored scope must still be readable without the field.
- **N23. Research.** The same for the matching and selected scopes (`musaic-app/src/ops/research.rs:48`). The confirmation already reads only what the preview listed.
- **N24. The Review page.** `select()` (`pages/Review.tsx`, about `:430`) builds fresh parameters and would drop the limit. The key that remembers scroll position, selection and batch must include it. "Fix all" for a check, "Clear failed" and "Research all unresolved albums" act on the whole library and must not be offered in the limited view. Permission requests belong to no album and are left out. The counts beside the filters stay the whole backlog's (FR-010); if they are shown in the limited view, say so.
- **N25. Three ways to have no list.** Loading, gone (410) and unreadable each have their own text. None may fall through to the unlimited list, also for one render.

### The interface

- **N26. The summary after a restart.** `shownStatus` (`lib/scanStatus.ts`) shows nothing unless the last scan's phase is `done`; after a restart it is `idle`. Both take the summary from the server; running, lost, cancelled, aborted, error and partly skipped keep their own text. Dismissal is in sessionStorage by end time today (`components/ScanStatus.tsx:22`, `:74`): move it to localStorage by scan id, guarded, with the `storage` event for a second window. For a first scan do not fetch the ids: 10,000 of them serve nothing.
- **N27. Activity counts events.** `reduceScan` (`lib/scanActivity.ts`, about `:125-140`) builds "new or updated" from the events that arrived. Replace it by the counts on `done`, and by the record when the stream was lost.
- **N28. Four operations, four routes.** The plan says four and names five, and one has no route. FR-021 asks for one operation: `scan.record(id)` returns everything, and `GET …/{id}/albums?kind=` renders one of its lists. `docs/operations.md` states the number of rows, of extra routes and of operation-bearing rows (about `:66-70`): update all three.

### Beside this feature

- **N29. Spec 017.** It changes `useLibraryEventsStream.ts`, `ActivityPanel.tsx`, `Review.tsx`, `ops/research.rs`, `render/research.rs`, `CLAUDE.md`, `docs/operations.md` and the schema version. Build after it if it can be merged first. It adds `scripts/mac-checks/90-…`; the scripts run in file-name order (`scripts/validate_on_mac.sh:170`), where `100-` would come before `20-`, so this one is `95-`.
- **N30. The plan's constitution table** numbers its principles unlike the constitution and `CLAUDE.md`. Correct it in T002 along with the count of operations.
