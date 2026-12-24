# Tasks: Approve a reviewed batch in Assisted mode

**Input**: `specs/016-approve-reviewed-batch/` (spec.md, plan.md, research.md, data-model.md, contracts/batches.md, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phase 1 is the starting point; Phases 2 to 6 are the plan's slices 1 to 5, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, an unfinished task beside it. Paths starting with a crate name are under `rust/crates/`; paths starting with `components/`, `hooks/`, `lib/`, `pages/` or `test/` are under `frontend/src/`. `N#` points to "Notes for the implementer" at the end.

**Tests**: required. In every slice the failing tests come first: write them, run them, see them fail for the stated reason, then implement. Record the failing run in `evidence/checks.md`. A slice is finished only at its checkpoint, which leaves the workspace green.

## Invariants

Binding for every task.

From `CLAUDE.md` (read it first):

1. Publish events; never invoke the fan-out. A bulk loop runs under `in_bulk_run` and publishes `BulkBatchCompleted` once at its end.
2. Findings store references; dialogs re-derive.
3. Path identity by same-file, never by string.
4. One accessor per album-field cascade (`album_fields`).
5. SSE-driven cache invalidation: no mutation handler calls `invalidateQueries`; `staleTime: Infinity` unless a comment says why.
6. Presence is data: scans observe, users decide; whatever touches album files skips Missing albums.
7. Every face goes through `musaic_app::ops`: a route parses, calls one operation, renders, and has a row in `docs/operations.md`.

From this feature:

- **Nothing is written before approval.** Preparing, paging, sorting, ticking and discarding write no file, row or record, publish nothing and contact nobody.
- **Every byte in a library is written by the single-album save** (`album_save::begin` and `album_save::run`). The batch adds no writer and no setter of a match.
- **Membership is fixed at preparation.** Nothing joins later; the page cannot name an album into a batch.
- **No research request is sent**, by any path of a batch.
- **No check-wide quick fix for a subset**: `fixes.quick_fix_all` is never called for a batch.
- **Manual refuses**: preparing and approving answer `manual_mode`, and the UI offers no batch.
- **A batch is never carried out again** from its record.

General:

- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` are clean. No database schema change.
- Never point a run at `~/.musaic` or a real library: `--config-dir "$(mktemp -d)/config"` with the memory-secrets flag. No live request without the user's go-ahead.
- Goldens change only as a deliberate change that says why, in the same change. Fixture databases are copied before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids, no private planning links, no private test data.
- Deferred work becomes a GitHub issue, never an inline TODO.

Tests must hold on Windows (required in CI):

- Compare paths relative to the library, with `/` as the separator.
- Never read, copy or compare a database's own files (`library.db`, `-wal`, `-shm`) while a connection is open. Compare tables through a connection; leave the config dir out of file snapshots.
- Never assume the work gate stays free after one look: a rerun or the sweep may take it again. Retry a `Busy` answer up to a deadline (`when_free` in `musaic-app/tests/ops_album_saves.rs`).
- Wait for background work by polling for the state, flag or log line it leaves, never by a fixed sleep. Hold a save at a known point with a gated transport or a test seam.
- Do not make files unwritable with file modes.
- "Nothing written" compares every library file's bytes and modification time, and the database tables, before and after.

**Gate** (used by every checkpoint):

```bash
(cd frontend && npm run lint && npm run typecheck && npm run typecheck:test && npm test && npm run build)
cd rust
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p musaic-cli -- catalog --check
```

## Phase 1: Starting point

- [ ] T001 Build the UI (`npm ci` first), generate the synthetic library if absent (restore `rust/testdata/synthetic-library/library.manifest.json` afterwards), run the Gate, and start `specs/016-approve-reviewed-batch/evidence/checks.md`: date, commit, test counts, and every failure that exists before this feature.
- [ ] T002 Settle the notes at the end of this file (N1 to N26) and amend `spec.md` (wording only), `plan.md`, `research.md`, `data-model.md`, `contracts/batches.md` and `quickstart.md` in `specs/016-approve-reviewed-batch/` where a note changes them, before any code. Every task below assumes the recommended resolutions; if one is settled otherwise, amend the tasks that cite it too.

## Phase 2: Slice 1 - Eligibility and the batch plan (US1, US3; FR-001 to FR-004, FR-009, FR-012)

**Goal**: from the catalog and what this run holds, the app says which albums are eligible for what, with totals, and can derive the single-album plan of exactly those changes.

**Independent test**: `cargo test -p musaic-services --test batch_plan --test change_plan --test album_save`.

### Failing tests first

- [ ] T003 [US1] `musaic-services/tests/common/batch.rs` (new fixture, included with `#[path]` like `editions.rs`; N22): Night Drive, Sunday, Tides, Burn Bright, Horizon, and the clean West, Mirror, Morning, eight FLACs each, invented names. Night Drive: a stored match with an edition the comparison cannot tell apart from it, its own artwork, and wrong numbers and file names. Sunday: a match already chosen, no cover, no year. Tides: a stored match at score 88 or more, no cover. Burn Bright: such a match and wrong file names. Horizon: such a match only. Covers of Sunday and Tides held through the stub transport. All other tags complete, so nothing else is found. Also a helper that inserts N catalog-only albums with empty folders (as `clone_finding_albums` does).
- [ ] T004 [US1] `musaic-services/tests/batch_plan.rs` (new), eligibility and totals: the eight albums give 5 changes, 4 albums, 16 music files, 2 cover files (matches on Tides, Burn Bright, Horizon; covers on Sunday, Tides); without Sunday 4, 3, 8, 1; without one change of Tides only that change leaves; with nothing included all four are 0; every change starts included; the stub transport was asked for nothing (SC-002; FR-001, FR-002, FR-004, FR-012).
- [ ] T005 [US1] Same file, what is never eligible, one case each: score 87, a score of NULL, no release id, a match already chosen, a blocked group, a held set in which the stored release is indistinguishable from another, a picture in a track other than the scanner's sample, a cover file beside the music, art not held (never asked, or none), a match that is neither eligible nor chosen (no cover either), a Missing album, an unfinished save, a member of an unfinished multi-disc conversion, a request awaiting review. A request only queued leaves the album eligible (N14). An album with nothing held has an eligible match, marked `editions_compared: false` (N5) (FR-001, FR-003).
- [ ] T006 [US3] Same file, folders: two rows whose folders are one folder (through a symlink on Unix; through two spellings where the volume folds case, probed at run time) and a folder inside another are both left out with `shared_folder`; siblings whose names share a prefix (`Tides`, `Tides II`) are not. No path text decides (FR-009).
- [ ] T007 [US1] `musaic-services/tests/change_plan.rs`: the new chosen-match source gives exactly one ticked `Match` row for an album with no other difference and nothing held, with no file effects and `touched` limited to the folder's cover files; it gives no row for a chosen match; an edition request for the stored release with kinds `match` and `cover` gives those two rows and no tag, name or file row; the plans of spec 014's sources keep their ids and digests (N1, N2).
- [ ] T008 [US1] `musaic-services/tests/album_save.rs`: a match-only approval through `begin` and `run` stores the album's own group and release with the chosen mark, never an empty group; it writes no file (bytes and modification times), publishes `AlbumMbAnchorSet`, and its record names the release, so `derive_save` can offer an outstanding match or cover again (N1).

### Implementation

- [ ] T009 [US1] The chosen-match source in `musaic-services/src/change_plan.rs` (`Others`, its row, `evidence_of`) and in `musaic-services/src/album_save.rs` (`ApproveRequest`, `other_sources`, and the group read from the stored anchor in `begin`). `Mark`, digests and ids of the other sources stay as they are (N1, N2).
- [ ] T010 [US1] `musaic-services/src/batch_plan.rs` (new, registered in `lib.rs`): eligibility over one read of the catalog, the held editions and the saves; `HIGH_CONFIDENCE_SCORE` from `musaic_resolve::find_release`, not a literal; files read only for cover candidates (N3); totals and their digest over the batch id, the included change ids and their frozen values (N11); display names from `album_fields`; a light state per member (N4).
- [ ] T011 [US3] The folder check in `musaic-services/src/batch_plan.rs`: one `same_file` identity per member, and an ancestor walk that remembers folders already seen.
- [ ] T012 Checkpoint: Gate green; result in `specs/016-approve-reviewed-batch/evidence/checks.md`.

## Phase 3: Slice 2 - Prepare, page, select (US1, US2, US3, US5; FR-005 to FR-008, FR-011 to FR-014, FR-021, FR-028, FR-029)

**Goal**: a batch is prepared for a stated scope, read in pages, and narrowed by exclusions the app keeps; nothing is written.

**Independent test**: `cargo test -p musaic-app --test ops_batches` and `cargo test -p musaic-api --test batches_http`.

### Failing tests first

- [ ] T013 [US5] `musaic-app/tests/ops_batches.rs` (new, with the fixture of T003), scopes: `all` gives the acceptance numbers; `category` with `check:no-cover-art` gives only Sunday and Tides, `all_open` only albums listed in Review; `page` and `selection` give only the ids sent, and a ticked album with nothing eligible is in `left_out` with `nothing_eligible`; unknown ids, group findings and permission requests are never members; an unknown filter or scope is `InvalidInput` (FR-005; N8, N9).
- [ ] T014 [US5] Same file, incomplete results: `all` is refused with `incomplete`, naming why, for each of a scan running, a check running, the sweep running or waiting, a check with no completed run, and a snapshot part that could not be read; `category`, `page` and `selection` are still prepared (FR-006; N10).
- [ ] T015 [US3] Same file, frozen membership on a 10,000-album catalog (a few eligible, the rest catalog rows): after preparing `all`, one more album becomes eligible; every page still has the same members and totals, and `new_items_in_review` turns true only when Review has a row it did not have at preparation, not because Review was merely read again (FR-007; N12). No time limit is asserted.
- [ ] T016 [US2] Same file, exclusions: an album left out on page 1 stays out after sorting by `artist`, `album` and `kind`, reading page 3 and returning, and the totals do not move; including it again restores them; an id outside the batch is refused and changes nothing; every order is total and stable, so pages neither repeat nor drop a member (FR-008, FR-012).
- [ ] T017 [US1] Same file, nothing written: preparing each scope, paging, sorting, excluding and discarding leave every library file and database table as they were, make no save or batch record and no research request, publish no event, and send nothing over the network (FR-002, FR-014).
- [ ] T018 [US3] Same file, lifetime: a batch is `Gone` after discard (twice is fine), another library folder, a restore, a switch to Manual, and when a fifth is prepared; a batch prepared again starts with everything included. Evicting the album's held editions by 64 other lookups does not change a prepared batch or its image (FR-008; N6).
- [ ] T019 [US5] Same file, Manual: preparing is `Refused` with `manual_mode` for all four scopes, before anything is read for it (FR-021).
- [ ] T020 [P] [US1] `musaic-api/tests/batches_http.rs` (new): status and body of prepare (201), page, select, discard (204) and the cover image, with every error of the contract; `limit` over 200 and a bad `sort` are 422; `left_out` holds at most 200 with a count of the rest; no answer holds an absolute path, `/` or `\` form; foreign Host, foreign Origin and a missing cookie are refused. Add the routes to `the_extra_route_list_is_exactly_this` in `musaic-api/tests/inventory.rs` (FR-013, FR-028, FR-029).

### Implementation

- [ ] T021 [US3] `musaic-app/src/ops/batches.rs` (new): group `batches` with `prepare`, `page`, `select`, `discard`, `cover`; the store of at most four prepared batches; the member's edition and image kept by the batch itself (N6). Register in `musaic-app/src/ops/mod.rs`; hold the store and drop its batches on library change (`ops/library.rs`), restore (`ops/database.rs`) and Manual (`ops/settings.rs`) through `musaic-app/src/app.rs`.
- [ ] T022 [US5] The Review filter in Rust, over one `review.snapshot`, in `musaic-app/src/ops/batches.rs`; the completeness rule beside it, using the scan service, the running checks and the sweep's state (N9, N10).
- [ ] T023 [US1] Typed conflict details `Incomplete`, `TotalsChanged`, `BatchBusy` in `musaic-services/src/error.rs` and `musaic-api/src/render/mod.rs`; `Gone` carries the code `batch_gone`.
- [ ] T024 [US1] `musaic-api/src/routes/batches.rs` and `musaic-api/src/render/batches.rs` (new), `EXTRA_ROUTES` in `musaic-api/src/lib.rs`; five rows, the group in the list and the totals in `docs/operations.md` (124 → 129 rows, 58 → 63 extra routes, 120 → 125 naming an operation; correct them if the baseline differs). `musaic-app/tests/ops_boundary.rs`, `musaic-app/tests/ops_all_groups.rs`, `musaic-api/tests/thin_handlers.rs`, `musaic-api/tests/operations_inventory.rs` and `musaic-api/tests/stream_equivalence.rs` pass unchanged.
- [ ] T025 Checkpoint: Gate green; result in `specs/016-approve-reviewed-batch/evidence/checks.md`.

## Phase 4: Slice 3 - Approve, run, stop (US1, US3, US4; FR-015 to FR-020, FR-022 to FR-026)

**Goal**: one approval starts one run that saves the included members through the single-album save, can be stopped between albums, and is accounted for after any stop.

**Independent test**: `cargo test -p musaic-services --test batch_run`, `cargo test -p musaic-app --test ops_batches`.

### Failing tests first

- [ ] T026 [P] [US4] `musaic-events/tests/album_batch_changed.rs` (new, after `album_save_changed.rs`): `AlbumBatchChanged { batch_id }` carries the id only, is not album-scoped, round-trips, causes no rerun, sweep wake or findings notify, and reaches the relay. Add the kind to `ADDED_KINDS` in `musaic-events/tests/golden_events.rs`, saying why. The agent event catalog lists no bus event; `catalog --check` stays green without a regeneration.
- [ ] T027 [P] [US4] Unit tests in `musaic-services/src/batch_record.rs` (new) with a fixed clock: the record is on disk before the first member; each outcome is appended, so writing N outcomes does not rewrite the member list N times; a cut last line is ignored and that member's outcome comes from its save; a `running` record opens as `interrupted` with the rest `not_reached`; exclusions and left-out albums are kept; a damaged record is kept, logged and does not stop the start; resolved records go after 90 days, others stay; no path is in the file (FR-023, FR-024, FR-029; N13, N18, N19).
- [ ] T028 [US1] `musaic-services/tests/batch_run.rs` (new), exactness: approving all five changes alters exactly the match marks of Tides, Burn Bright and Horizon, the pictures of the 16 files and the two `cover.jpg` of Sunday and Tides; every tag, file name and audio signature, and every other album's files and rows, are identical. With Sunday, then one change of Tides, left out, those are untouched. Each saved member has a save record with the `batch_id` (SC-004; FR-016; US2 scenario 3).
- [ ] T029 [US3] Same file, stale members: between preparation and its turn, a member's music file edited on disk (also a tag the batch does not write), a cover file added, its match changed or blocked, or the album saved on its own: each is `skipped` with `changed`, nothing of it is written, and the others are saved. An unrelated file in the folder and a rescan that changes nothing do not make a member stale (FR-017; N4).
- [ ] T030 [US3] Same file, members that cannot be saved: Missing (`missing`), its slot held by another writer (`busy`), an unfinished save (`unfinished_save`), a folder that became shared (`shared_folder`): skipped with that reason, the run goes on, and the state is `finished_with_problems` (FR-009, FR-017).
- [ ] T031 [US4] Same file, offline: matches are saved; each cover is reported with reason `offline`; Tides is `partly_saved`, Sunday `failed`, no picture or cover file is written, and both keep their finding (FR-017; edge case).
- [ ] T032 [US4] Same file, stop: with the second member held at the gated transport, a stop lets it end completely, starts no third, and gives `stopped` with the rest `not_reached` and byte-identical. A stop before the first member writes nothing; a stop after the last leaves `finished`; stopping twice is one stop (SC-006; FR-022).
- [ ] T033 [US1] Same file, no other path: during a run no research request is made, `quick_fix_all` is not reached, `BulkBatchCompleted` is published once, after the last save and only if something was saved, and no member starts a rerun of its own (FR-020; N15).
- [ ] T034 [US3] `musaic-app/tests/ops_batches.rs`, approval: refused with nothing written, and no record, for an unknown batch, a stale totals digest, a digest from before an exclusion was swapped for another with the same four numbers, nothing included, another library, a restore in progress, a scan running, Manual, and a second batch while one runs. A member folder that became shared refuses with `shared_folder` (FR-009, FR-015, FR-019, FR-021; N11, N16).
- [ ] T035 [US1] Same file, identity: the same key and content sent twice, one after the other, at once from two threads, after the end, after a restart and after a switch to Manual, returns the first run and leaves bytes and modification times alone; the same key with other content is `KeyReused` (SC-007; FR-018; N17).
- [ ] T036 [US3] Same file, late arrival: on the 10,000-album catalog of T015, an album made eligible after preparation is unchanged after approval (files, row, mark) and still in Review if it was listed (SC-005; FR-007).
- [ ] T037 [US1] Same file, Review afterwards, with subscribers on: before the batch Review lists Night Drive, Sunday, Tides and Burn Bright; after it exactly Night Drive, Sunday and Burn Bright, reached by polling `review.snapshot` with no call that refreshes it. Horizon is listed neither before nor after (SC-003; FR-026; N7, N15).
- [ ] T038 [US4] Same file, the app around a run: a restore and a library change are refused as busy and the run goes on; a scan started during the run makes it wait between members, not skip them, and Stop works while it waits; shutdown stops the run after the album in hand, within the existing wait; changing to Manual lets it finish (FR-021, FR-022; N16, N20).
- [ ] T039 [US4] Same file, kill and restart: with `save_stop_at` in the second member (before its first write, after the first file, before the match) and with a stop between a save's end and its outcome being recorded, reopen the app on the same config dir. The album in hand is reconciled as a single save is, the batch is `interrupted`, the others are `not_reached` and byte-identical, and nothing is carried out again after a second restart (SC-006; FR-024; N18).
- [ ] T040 [US4] Same file, results: `list` gives counts per outcome, newest first; `get` gives members with outcome, reason and save id; `album_saves.list` leaves a batch's saves out unless asked; a batch with problems stays unresolved until dismissed, dismissing it dismisses its ended saves too, and a running batch or one with an unfinished save cannot be dismissed (FR-025; N19, N21).
- [ ] T041 [US4] `musaic-api/tests/batches_http.rs`: approve 202, then 200 for a repeat; every refusal of the contract with its code; stop 202, twice; list, get and dismiss; the run goes on after the client leaves; no absolute path. Add the routes to `musaic-api/tests/inventory.rs`.

### Implementation

- [ ] T042 [P] [US4] `AlbumBatchChanged` in `musaic-events/src/event.rs` and `musaic-events/src/catalog.rs`, report only.
- [ ] T043 [US4] `musaic-services/src/batch_record.rs`: the header file and its appended outcomes, both flushed; the store with its index by request key; retention. Reuse `write_atomic` (N13).
- [ ] T044 [US4] `batch_id: Option<String>` with `#[serde(default)]` on `SaveRecord` in `musaic-services/src/album_save_record.rs` (version unchanged) and on `ApproveRequest` in `musaic-services/src/album_save.rs`; every place that builds a record.
- [ ] T045 [US1] `musaic-services/src/batch_run.rs` (new): for each included member, wait while a scan runs, look at the stop flag, take the slot, derive the batch-kind plan, compare it and the light state with what was frozen, call `begin` and `run`, record the outcome. Under `run_bulk`. A record that cannot be written ends the run before the next member (N4, N15, N16).
- [ ] T046 [US1] `approve`, `stop`, `list`, `get`, `dismiss` in `musaic-app/src/ops/batches.rs`; the run on its own thread with a `WorkGuard` of kind `AlbumSave` for its length. Share the `SaveEnv` construction with `musaic-app/src/ops/album_saves.rs` instead of copying it, and filter batch saves in its `list`.
- [ ] T047 [US4] `musaic-app/src/app.rs`: open the store, mark interrupted batches after the saves' store is open, retention, and set the stop flag first in `begin_shutdown` and `shutdown`, before the wait for a running save.
- [ ] T048 [US4] `musaic-api/src/routes/batches.rs`, `musaic-api/src/render/batches.rs`, `musaic-api/src/render/album_saves.rs` (`batch_id`), `EXTRA_ROUTES`; five rows and totals in `docs/operations.md` (129 → 134 rows, 63 → 68 extra routes, 125 → 130 naming an operation).
- [ ] T049 Checkpoint: Gate green, the boundary tests named in T024 included; result in `specs/016-approve-reviewed-batch/evidence/checks.md`.

## Phase 5: Slice 4 - UI (US1, US2, US4, US5; FR-010, FR-011, FR-013, FR-025 to FR-027, FR-030)

**Goal**: open Review, preview, approve, watch or stop, and find the result in Activity.

**Independent test**: `npm test`, then one batch by keyboard in the running app.

### Failing tests first

- [ ] T050 [US5] `pages/reviewBatch.test.tsx` (new), entries: with results complete, "Preview batch" is one press and prepares `all`; a menu offers this category, the albums on screen and the selected albums, each with its number; `all` is absent, with its reason, while a scan, check or sweep runs, a check has not completed, or the sweep's state is unknown, and the first press then prepares the category; the entry is also there when Review lists nothing; in Manual there is no entry, no tick box and no request; no entry calls the quick fix (SC-001, SC-009; FR-005, FR-006, FR-021; N7, N8).
- [ ] T051 [US5] Same file, ticks: a row is ticked by pointer and by Space; ticks survive scrolling out of the drawn window and Review's own refreshes; a row that leaves drops its tick and says so; changing the filter clears ticks and says so; group and permission rows have none; ticking sends no request; closed rows keep one height (`pages/reviewLarge.test.tsx` stays green) (FR-010).
- [ ] T052 [US1] `components/BatchDialog.test.tsx` (new), preview: changes grouped by album, the cover as an image, four totals as text from the app's answer, the scope in words with its number, a note that the full-size covers are fetched on approval, `left_out` with reasons, "other editions were not looked up" where so. Enter in the filter menu, on a tick or on a row does not approve. With nothing included Approve is unavailable and the dialog says nothing is selected (FR-005, FR-011, FR-012; N5, N23, N24).
- [ ] T053 [US2] Same file, exclusions: unticking an album or one change shows the totals the app returns, and Approve is unavailable until they arrive; quick successive ticks are sent in order and the last answer wins; sorting and paging keep exclusions; another scope discards the batch, prepares anew with everything ticked, and says the selection was reset; new items in Review are said, and the list does not move (FR-007, FR-008, FR-012).
- [ ] T054 [US1] Same file, large: with 10,000 members only a page is asked for at a time, and at most as many images are mounted as rows drawn (SC-008; FR-013).
- [ ] T055 [US1] Same file, approval: a double click and a repeated Enter on Approve send one request; a retry of a lost answer reuses the key; `totals_changed` and `batch_gone` prepare again and approve nothing; closing before approval discards; closing after it does not stop the run (FR-014, FR-018).
- [ ] T056 [US4] Same file, running: progress, Stop, "finishing the album in hand", and each end state with its counts. Announced with fake timers: start and end once, and in between at most one message per interval of N25, never one per album (FR-022, FR-027; N25).
- [ ] T057 [P] [US4] `components/activityPanel.test.tsx` and `hooks/useLibraryEventsStream.test.tsx`: a batch is one entry with counts per outcome, its albums beneath it, each with its save's own detail, skipped and not reached with their reason; problems stay until dismissed; it survives a reload; `AlbumBatchChanged` refreshes `["album-batches"]` and nothing else, also on resync; a batch's saves are not listed or announced one by one; no event touches the open preview (FR-025 to FR-027; N21).
- [ ] T058 [US1] `components/BatchDialog.test.tsx`, keyboard: focus starts on the dialog, stays in it, reaches sort, pages, ticks, Approve, Stop and Close, and returns to the control that opened it, or the heading if that is gone; every control has a name and state (FR-030).

### Implementation

- [ ] T059 [P] [US1] Types and client functions in `lib/types.ts` and `lib/api.ts`; `lib/albumBatch.ts` (new: words for scopes, reasons, outcomes and announcements) with `lib/albumBatch.test.ts`.
- [ ] T060 [US1] `hooks/useBatch.ts` (new: the prepared batch, outside the invalidation map, with a comment saying why) and `hooks/useAlbumBatches.ts` (new, key `["album-batches"]`, `staleTime: Infinity`); `hooks/useLibraryEventsStream.ts` with its map comment and resync.
- [ ] T061 [US1] `components/BatchDialog.tsx` and `components/BatchRow.tsx` (new): rows drawn a window at a time, images mounted only when drawn.
- [ ] T062 [US5] Ticks and entries in `pages/Review.tsx` and `components/ReviewAlbumRow.tsx`; the shared completeness rule in `lib/reviewEmpty.ts` with `lib/reviewEmpty.test.ts` (N10). The dialog belongs to the page, as the comparison of editions does.
- [ ] T063 [US4] The batch entry in `components/ActivityPanel.tsx` and `components/AlbumSaves.tsx`, reusing the detail of a single save.
- [ ] T064 Checkpoint: Gate green; result in `specs/016-approve-reviewed-batch/evidence/checks.md`.

## Phase 6: Slice 5 - Document and verify

**Goal**: the docs match the code, and the real app passes at both sizes and on a large catalog.

### Documentation

- [ ] T065 [P] `CLAUDE.md`: crate map (`musaic-services`: `batch_plan.rs`, `batch_run.rs`, `batch_record.rs`; `musaic-app`: `ops/batches.rs`), rule 1 (`AlbumBatchChanged`, the run under `in_bulk_run`), rule 5 (`["album-batches"]`; the batch preview outside the map), rule 6 (Missing albums are never members; records under `<config dir>/album-save-batches/`), the group list of rule 7.
- [ ] T066 [P] `docs/operations.md`: read every new row against the code, the groups, the totals and a note on the `batches` group. `docs/desktop.md`: the new folder among the data locations, and quitting during a batch.
- [ ] T067 [P] `CHANGELOG.md`, Unreleased: preview and approve a batch, its scopes, leaving albums out, Stop, the batch in Activity; what is never in a batch.
- [ ] T068 [P] `scripts/mac-checks/70-spec-016-batch.sh`, in the form of `60-spec-014-album-save.sh`: VoiceOver on ticks, totals, progress and Activity; Tab and Option+Tab; an input method's Enter does not approve; force quit during a batch and reopen; a case-insensitive volume with a folder known under two spellings; enlarged text at both sizes. `scripts/validate_on_mac.sh --list` shows them.

### Real-app verification

On generated data in a scratch config dir. Record each in `specs/016-approve-reviewed-batch/evidence/checks.md`, with screenshots beside it.

- [ ] T069 Keyboard only at 1280 × 860 and 720 × 480, then both with text at 200%, `--network offline` for everything after the lookups were replayed (N10): scan, open Review, "Preview batch", leave Sunday out, sort, page, include it again, approve; count the primary actions; read the result in Activity. Focus is always visible, nothing is cut off, the page does not scroll sideways, Approve, Stop and Close stay reachable (SC-001 to SC-003; FR-030).
- [ ] T070 The same app: stop during the second album; kill the server during a batch and start it again; approve with the network off; switch to Manual with a batch open. Read the live regions for each announcement (SC-006, SC-009; FR-022, FR-024, FR-027).
- [ ] T071 A 10,000-album library from `scripts/bench/gen_bench_library.py`, or a store-bench catalog where files are not needed (`scripts/bench/store/README.md`): time the first page of `all` (three seconds is the target), count images requested against rows shown, add a late arrival, approve a large batch, stop it, reopen the app, and time the start with that many save records. Record numbers and machine; no test asserts a time (SC-005, SC-008; N3, N13).

### Follow-ups and close

- [ ] T072 [P] File an issue in `get2knowio/musaic`, or add to the open one on held editions if there is one: keep lookup evidence across restarts, so that a cover is eligible without a lookup in this run. Search first; the public-text rule applies to T072 to T074.
- [ ] T073 [P] File an issue: tag corrections (year, numbering) as batch changes.
- [ ] T074 [P] File an issue: undo of a batch.
- [ ] T075 Checkpoint: the Gate and `cargo test -p musaic-desktop --test boot -- --ignored --nocapture` on the final commit. Complete `specs/016-approve-reviewed-batch/evidence/checks.md` with one line per FR and SC naming its test or check, the issue numbers, and what only a Mac can confirm.
- [ ] T076 Open the pull request (the parent session does it): what a batch contains and never contains, the evidence, the deviations from the design settled in T002, and the follow-up issues.

## Dependencies

- T001, then T002, come before any code. The phases run in order: each builds on the one before and ends green.
- Slice 1: T003 before T004 to T006; T009 before T010; T010 before T011.
- Slice 2 needs `batch_plan` (T010, T011). T013 to T019 share one file and run one after another; T021 before T022, both before T024.
- Slice 3 needs the prepared batch (T021) and the chosen-match source (T009). T028 to T033 share one file; T034 to T040 share `ops_batches.rs`. T042, T043 and T044 before T045, then T046, T047, T048.
- Slice 4 needs the routes of T024 and T048. T059 before T060, then T061, T062, T063.
- T072 to T074 may need the user's agreement; name them in the report if the session may not file issues.

**User stories**: US3's membership and US2's exclusions are enforced after slice 2 and proven through a run in slice 3; US1 and US4 work without a UI after slice 3; all five are usable after slice 4. The smallest useful release is slices 1 to 4: an approval without Stop, records or the UI is not shippable.

**In parallel**: T020 beside the tests of `ops_batches.rs`; T026 and T027; T042 beside T043; T057 beside the dialog's tests; T065 to T068; T072 to T074.

## Coverage

| Requirement | Tests | Implementation |
|---|---|---|
| FR-001 | T004, T005, T007 | T009, T010 |
| FR-002 | T004, T017 | T010, T021 |
| FR-003 | T005 | T010 |
| FR-004 | T004 | T010 |
| FR-005 | T013, T050, T052 | T021, T022, T062 |
| FR-006 | T014, T050 | T022, T062 |
| FR-007 | T015, T036, T053 | T021, T061 |
| FR-008 | T016, T018, T053 | T021, T061 |
| FR-009 | T006, T030, T034 | T011, T045, T046 |
| FR-010 | T051 | T062 |
| FR-011 | T020, T052 | T021, T061 |
| FR-012 | T004, T016, T052, T053 | T010, T021, T061 |
| FR-013 | T020, T054 | T021, T061 |
| FR-014 | T017, T055 | T021 |
| FR-015 | T016, T034, T041 | T046 |
| FR-016 | T008, T028 | T009, T045 |
| FR-017 | T029 to T031 | T045 |
| FR-018 | T035, T041, T055 | T043, T046 |
| FR-019 | T034 | T046 |
| FR-020 | T033, T050 | T045, T062 |
| FR-021 | T019, T034, T038, T050 | T021, T046, T062 |
| FR-022 | T032, T038, T056 | T045 to T047 |
| FR-023 | T027 | T043 |
| FR-024 | T027, T039 | T043, T047 |
| FR-025 | T040, T057 | T046, T063 |
| FR-026 | T037, T057 | T045, T060 |
| FR-027 | T056, T057, T070 | T059, T061, T063 |
| FR-028 | T020, T024, T049 | T021, T024, T048 |
| FR-029 | T020, T027, T041 | T024, T043, T048 |
| FR-030 | T058, T069 | T061 |

| Success criterion | Evidence |
|---|---|
| SC-001 | T050 (`pages/reviewBatch.test.tsx`), T069 |
| SC-002 | T004 (`musaic-services/tests/batch_plan.rs`), T013, T069 |
| SC-003 | T037 (`musaic-app/tests/ops_batches.rs`), T069 |
| SC-004 | T028, T029 (`musaic-services/tests/batch_run.rs`) |
| SC-005 | T036 (`musaic-app/tests/ops_batches.rs`), T071 |
| SC-006 | T032, T039, T070 |
| SC-007 | T035, T055 |
| SC-008 | T054, T071 |
| SC-009 | T019, T034, T050, T070 |

## Notes for the implementer

Where the design leaves a gap or the code contradicts it, most important first within each group. Each gives a recommended resolution; T002 settles them in the design documents before any code.

### The save and the plan

- **N1. `begin` cannot take a match-only plan today.** `change_plan::candidates` adds the row "this match is now the collector's" only for a held edition, and only when some other row exists. Horizon, or any album with nothing held, gives no row or `Gone`. With no edition, `album_save::begin` passes an empty group id, which `Op::Match` would store. Add one source to `Others` and `ApproveRequest`: the stored match itself. Its row has the stored release as old and new value, needs nothing, and requires no FLAC to be read; the plan's `release_id` is the stored release, and `begin` takes the group from the stored anchor. Record the source as the edition's release (plus `stored_match`): `derive_save` finds the release there, and `refresh` publishes `AlbumMbAnchorSet` only when a source is recorded.
- **N2. A held cover needs no change.** Ask for the stored release as the edition with kinds `match` and `cover`, and name the selection in `only`. The kinds filter drops tag rows, so no tag or rename can slip in, and a cover does not need the match when the release is the stored one. Use this for members with an included cover and N1's source for match-only ones. If the match was blocked or changed, the same request would propose a new match: compare the anchor with the frozen one before deriving.
- **N3. `derive` is too slow, and the row too coarse, for preparation.** `derive` lists the folder, reads every FLAC header and hashes the touched files. `has_embedded_cover` describes only the scanner's sample track. So decide matches from the database alone, and read each file's picture count only for cover candidates, which are few: at most 64 albums hold editions.
- **N4. As designed, an edited file is not noticed.** D4 derives a fresh `Approval` at the member's turn and hands it to `begin`, so the digests are compared with themselves; they protect only the moment between the two. The frozen selection does not change when a tag or an audio file does, yet US3 scenario 2 and FR-017 require a skip. Freeze per member, at preparation, name, size and modification time of its FLACs and cover files, and the anchor; compare them at its turn. That costs one `stat` per file and reads none. Measure it at 10,000 albums (T071); if it breaks SC-008, take the states in the background after the first page and hold Approve until they are complete. Drop D4's sentence that unrelated tag edits do not make a member stale. The process id in `evidence` does no harm, because derivation and save share a process.
- **N5. "No other edition the app cannot tell apart" is unknown when nothing was looked up.** `indistinguishable` exists only over held editions, which are gone after every restart. Requiring them would make SC-001 impossible after a plain scan. Keep D2 (nothing held: eligible), but do not claim more: return `editions_compared`, and say in the row that other editions were not looked up. Amend the clarification. The score hardly filters either, since automatic lookups store only matches of 88 or more; treat a NULL score as not eligible.
- **N6. Pinning is not needed, and the cap of 500 covers cannot be reached.** Held editions are capped at 64 albums. A pin would also have to survive `rekey`, `remove` and `clear`. Let the batch keep a copy of the one edition each cover comes from: its bytes are an `Arc`, and `ApproveRequest.editions` is supplied by the caller. Drop `cover_limit`. Serve the image from the batch (`GET /api/review/batches/{id}/covers/{album_id}`, operation `batches.cover`), because the held-art route loses it on eviction.

### Review and scopes

- **N7. Review has no row for an unconfirmed match.** Its rows are open findings and requests; no check reports a match nobody chose. Horizon is therefore in Review neither before nor after, and Tides leaves because `no-cover-art` runs again, not because its match was chosen. SC-003 still holds: four rows before, three after. Consequences: only `all` can give the acceptance numbers, so the one-press entry must prepare `all` when it is offered; the entry must exist when Review is empty; and the dialog says how many member albums are not listed in Review. Amend US1's "leave Review". A row for unconfirmed matches would be a feature of its own.
- **N8. Review has no pages.** It is one list drawn a window at a time. Define the scope `page` as the album rows on screen when the entry is pressed, without the overscan rows, and name it "the N albums on screen".
- **N9. The Review filter exists only in TypeScript** (`matches` in `pages/Review.tsx`). Write it in Rust for `category`: `all_open`, `check:<id>`, `proposed`, `failed`. Test both against one shared table of cases. `approvals`, the ignored view and an album-narrowed view offer no category. Rows under "Skip for now" are known only to the page: it sends their ids, and the app leaves them out with reason `skipped_for_now`.
- **N10. "Incomplete" is not one flag, and offline it never clears.** `review.snapshot` reports unreadable parts and checks without a completed run; it knows nothing of a scan, a running check or the sweep. Its `working` means queued research and must not withhold `all`; `lib/reviewEmpty.ts` counts it as working, so it is not the same rule. The sweep skips network checks when offline, so on a fresh offline config some checks have no completed run and `all` is always refused. Keep FR-006. The quickstart must first complete the checks: replayed answers as in spec 014 (`musaic-api/tests/editions_fixture.rs`, `--network replay`), or each check run by hand, then go offline.
- **N11. The totals digest must bind the set, not the numbers.** Swapping one excluded album for a similar one leaves all four numbers alike. Hash the batch id, the included change ids and their frozen values with the totals. The approval then needs to name no album, and an id outside the batch can appear only in `select`.
- **N12. Review's revision cannot say "new items".** It rises each time anyone reads the snapshot and restarts with the app. Keep the set of Review's album, group and request ids at preparation and compare it with a new snapshot when a page is asked for. The dialog asks for its current page again when `["review"]` changes; only the notice may change.

### Running, records, events

- **N13. Rewriting the record after each member grows with the square of the batch.** At 10,000 members that is gigabytes of flushed JSON. Write the header (scope, members, exclusions) once, append one line per outcome to `<id>.outcomes.jsonl`, and rewrite only the header at the end. Publish `AlbumBatchChanged` at the start, at the end and at most twice a second between, not on every write.
- **N14. D2 excludes more than FR-003.** `unresolved_for_albums` also returns queued and claimed requests; FR-003 and the clarification name only a waiting proposal, as `change_plan` does. Exclude `awaiting_review` only.
- **N15. Each member would start its own check reruns.** Rule 1 asks for `in_bulk_run` and one `BulkBatchCompleted`. The flag is per thread, so the saves must run on the run's own thread, as D7 says. Holding the work gate does not block these reruns (`begin_rerun` refuses only during a restore), so covers are current soon after the end. It does block the sweep, which waits while any work is held: `tags-out-of-sync`, `filename-mismatch` and `multi-disc-layout` are refreshed after the run. That is acceptable, because no batch change settles those findings; say so in D7.
- **N16. A restore or library change cannot stop a run.** Both begin with `begin_restore`, which is refused while any work guard is held, and the run holds one throughout. Keep the refusal: it is what every other long work does, and the collector can press Stop first. Amend FR-022 and the edge case. A scan is the opposite: nothing refuses it during a run, and `begin` then answers that the album is busy, so every remaining member would be skipped. Refuse approval while a scan runs, and let a running batch wait between members until the scan ends.
- **N17. Replays come before the mode.** The contract checks Manual first, so a retry after a switch would be refused although FR-018 promises the first result. Order: key shape, recorded run, Manual, the rest, as `album_saves.approve` does. A replay writes nothing, so SC-009 holds. The key of a member's save is a hash of batch key and album id: both together can pass the limit of 128 characters.
- **N18. Reconciling is asynchronous at start.** `reconcile_at_start` works on its own thread, so a batch cannot be closed "after" it. Mark it `interrupted` at once. The outcome of the album in hand is always read from its save, found by the member's derived key, also when the stop fell between the save's end and its outcome line. Add the outcome `unfinished` for a save that cannot be accounted for yet.
- **N19. Nothing in the contract dismisses a batch.** A skipped or unreached album has no save to dismiss, so FR-025's "until dismissed" cannot be met. Add `POST /api/album-batches/{id}/dismiss` (`batches.dismiss`), refused while the batch runs or one of its saves is open; it dismisses the batch and its ended saves. The data model also lacks the exclusions FR-023 asks for: add them.
- **N20. Shutdown waits before it stops anything.** `App::shutdown` first waits up to 30 seconds for work of kind `AlbumSave`. Set the stop flag before that wait, or a batch goes on through all of it.
- **N21. The saves list does not scale to a batch.** `GET /api/album-saves` answers every record, is refetched on every `AlbumSaveChanged`, and the page announces each save that changed. Leave batch saves out of the list unless a batch is named, read their detail when an entry is opened, and keep them out of the announcer. FR-027 needs this.

### Fixtures and interface

- **N22. A fixture called Tides exists already** (`musaic-services/tests/common/editions.rs`): five tracks and a cover of its own. Build the acceptance albums in a new module and leave the old ones alone. `common::app` in `musaic-app/tests` starts with subscribers and the sweep off: T037 needs subscribers on. A blank genre, a missing sort name or missing fingerprints each make a finding, so the clean albums need complete tags and a finished fingerprint pass.
- **N23. The release title of a match is often unknown.** The database stores identifiers only. Give `release_title` from the held edition or the stored resolution, else null, and show "the match found earlier" with the album's own title rather than an empty value.
- **N24. The dialog has no search field**, though US1 scenario 3 mentions one. Add none; test Enter on the controls that exist.
- **N25. "Every tenth album or every five seconds, whichever is later"** can stay silent for minutes when covers are slow. Announce at most every ten seconds, and only if the count changed.
- **N26. A cover's preview is a thumbnail.** The full-size image is fetched at the member's turn, as in a single save, so an approval can still fail to fetch it, and the run contacts the archive although preparation contacts nobody. Say so in the dialog.
