# Tasks: Approve one album and recover interrupted changes

**Input**: `specs/014-approve-one-album/` (spec.md, plan.md, research.md, data-model.md, contracts/album-saves.md, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phase 1 is the starting point; Phases 2 to 8 are the plan's slices 1 to 7, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, an unfinished task beside it. Paths starting with a crate name are under `rust/crates/`; paths starting with `components/`, `hooks/`, `lib/`, `pages/` or `test/` are under `frontend/src/`. `N#` points to "Notes for the implementer" at the end.

**Tests**: required. In every slice the failing tests come first: write them, run them, see them fail for the stated reason, then implement. A slice is finished only at its checkpoint, which leaves the workspace green.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules 1–7 are binding: (1) publish events, and never invoke the fan-out; (2) findings store references, and dialogs re-derive; (3) path identity by same-file, never by string; (4) one accessor per album-field cascade; (5) SSE-driven cache invalidation: the UI never calls `invalidateQueries` from a mutation handler, and uses `staleTime: Infinity` unless a comment says why; (6) presence is data: scans observe, users decide, and anything that touches album files skips Missing albums; (7) every face goes through `musaic_app::ops`: routes only parse, call one operation and render, and every new route gets a row in `docs/operations.md`. The security posture holds too: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, and keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` must be clean.
- Never point a development run at `~/.musaic` or at a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. Fixture databases are copied to a temp dir before opening.
- Public-text rule. Code, docs, commits, issues and PR bodies carry no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, and no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.
- Never commit the synthetic-library manifest or link, `rust/target`, temp libraries, private data, or `rust/crates/musaic-desktop/gen/schemas/linux-schema.json`.

For this feature's tests, also:

- Compare names relative to the album's folder, with `/` as the separator. Windows CI is required.
- A test that waits for background work polls for the state it needs, up to a deadline. It never assumes the work gate stays free after one look: a rerun or the sweep may take it again.
- Do not make a file unwritable with file modes (they do not bind root, and differ on Windows). Use a stub or the save's test seam.
- A test of "nothing written" compares every file's bytes and modification time, and the database tables, before and after.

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

- [X] T001 Settle the notes at the end of this file (N1 to N32) and amend the design documents where a note changes them, before any code: `spec.md` only for wording, `data-model.md`, `contracts/album-saves.md`, `plan.md`, `research.md` in `specs/014-approve-one-album/`. A task below that cites a note assumes its recommended resolution.
- [X] T002 Build the UI (`npm ci` first), generate the synthetic library if absent (restore `rust/testdata/synthetic-library/library.manifest.json` afterwards), run the Gate, and record the result in `specs/014-approve-one-album/evidence/checks.md`: date, commit, test counts, and every failure that exists before this feature. `specs/013-edition-compare-preview/evidence/checks.md` lists the failures known when running as root.

## Phase 2: Slice 1 - Mode (US5; FR-030 to FR-035)

**Goal**: Assisted or Manual, kept across restarts, obeyed by the preview and by the two several-album operations.

**Independent test**: in Manual a preview opens with nothing ticked, Fix all is absent and refused, the choice survives a restart, and an assistant's request is handled as before.

### Failing tests first

- [X] T003 [P] [US5] `musaic-app/tests/ops_settings.rs`: the mode is `assisted` when absent, including on an upgraded database; `manual` survives reopening the app; `automatic`, an empty string and other values are `InvalidInput` and store nothing; a stored unknown value reads as `assisted`; a write publishes one `SettingsChanged(["cleanup_mode"])`; pairings, policies and queued work are identical before and after (FR-030, FR-033, FR-034; N27).
- [X] T004 [P] [US5] `musaic-app/tests/ops_fixes.rs`: in Manual `quick_fix_all` and `apply_cluster_sort` answer `Refused` with code `manual_mode`, and no file, row, research request or batch changes; in Assisted both behave as today; a bulk run already going when the mode changes finishes (FR-032, FR-033).
- [X] T005 [P] [US5] `musaic-app/tests/ops_editions.rs` and `musaic-services/tests/change_plan.rs`: in Manual every change has `ticked: false` except those named in `ticked`; in Assisted `unticked` behaves as in spec 013; sending both is `InvalidInput` (FR-031; N10).
- [X] T006 [P] [US5] `musaic-app/tests/ops_agent.rs`: one permission decision, one apply and one undo give the same result in both modes (FR-035).
- [X] T007 [P] [US5] `musaic-api/tests/cleanup_mode_http.rs` (new): `PUT /api/settings/cleanup-mode` answers `{mode}`; 422 for anything else; 403 `manual_mode` from both several-album routes; the settings read carries `cleanup_mode`. Add the route to `the_extra_route_list_is_exactly_this` in `musaic-api/tests/inventory.rs`.
- [X] T008 [P] [US5] `hooks/useCleanupMode.test.tsx` (new), `pages/settingsNavigation.test.tsx`, `components/BulkQuickFixDialog.test.tsx`, `pages/reviewRows.test.tsx`: the control shows both modes and an automatic one that is disabled and says "not available yet"; Manual removes Fix all and the artist-sort apply; a mode change clears unsent ticks in an open preview and announces it (FR-031 to FR-034).

### Implementation

- [X] T009 [US5] Add `Refused { code, message }` to `OpError` in `musaic-services/src/error.rs` and map it to 403 in `musaic-api/src/render/mod.rs` (N9).
- [X] T010 [US5] Add `cleanup_mode` to `musaic-app/src/ops/settings.rs` (`cleanup_mode`, `set_cleanup_mode`: validate, guard, write, publish) and to `SettingsRecord` in `musaic-app/src/ops/record.rs`. Say in the same change why the settings body of `rust/testdata/golden/settings-defaults.json` or its comparison gains a key (N26).
- [X] T011 [US5] Refuse in Manual in `musaic-app/src/ops/fixes.rs` (`quick_fix_all`, `apply_cluster_sort`), before anything is read for the run.
- [X] T012 [US5] Mode-aware ticks in `musaic-services/src/change_plan.rs` and `musaic-app/src/ops/editions.rs`; the request's `ticked` in `musaic-api/src/routes/editions.rs`.
- [X] T013 [US5] Route in `musaic-api/src/routes/` and `EXTRA_ROUTES` in `musaic-api/src/lib.rs`; row and totals in `docs/operations.md` (119 → 120 rows, 51 → 52 extra routes, 115 → 116 naming an operation; correct them if the baseline differs).
- [X] T014 [US5] `hooks/useCleanupMode.ts` (new), the control in `pages/Settings.tsx` and `lib/settingsSections.ts`, the mode refresh on `SettingsChanged` in `hooks/useLibraryEventsStream.ts`, and hidden bulk controls in `pages/Review.tsx`, `components/ReviewGroupRow.tsx`, `components/ArtistSortResolveDialog.tsx`. Clear ticks in `components/EditionsDialog/Preview.tsx`.
- [X] T015 Checkpoint: Gate green; result in `specs/014-approve-one-album/evidence/checks.md`.

## Phase 3: Slice 2 - Collector's choice (US1; FR-008, FR-029, FR-043)

**Goal**: a match can be marked as the collector's choice, and nothing but a save replaces it.

**Independent test**: with a chosen match, a lookup, a scan, a check, a fix and an identification all leave it; clearing removes it and the mark; the mark survives upgrade, rename, merge, adoption, backup and restore.

### Failing tests first

- [X] T016 [US1] Extend the generator `musaic-db/tests/make_job_fixtures.rs` with `rust/testdata/db/v24-library.db`, stopped at v24 by `migrate::upgrade_to(24)`: synthetic albums with and without a match, a blocked match, a Missing album, findings, a queued request. Generate it once while the build is still v24, commit it, and describe it in `rust/testdata/db/README.md`.
- [X] T017 [US1] `musaic-db/tests/v25_migration.rs` (new; test names contain `v25`): the fixture upgrades with every row's other columns unchanged and `mb_anchor_chosen` 0; the column is `INTEGER NOT NULL DEFAULT 0` and accepts only 0 and 1; a second open changes nothing; an interrupted step commits nothing and the next open completes it; a newer file is refused (FR-043).
- [X] T018 [P] [US1] `musaic-api/tests/schema_upgrade_copy.rs` and `musaic-services/tests/startup_snapshot.rs`: opening the v24 fixture first keeps a snapshot at v24, which can be restored and upgrades again (FR-043).
- [X] T019 [P] [US1] `musaic-db/tests/backup_restore.rs`: a backup carries the mark; a restore brings it back; a restored v24 file has 0 everywhere (FR-043).
- [X] T020 [P] [US1] `musaic-db/tests/mb_anchor.rs`: `set_album_mb_anchor` and `set_album_mb_anchor_if` answer `Ok(false)` and change nothing on a chosen row, with the same group and with another; the new setter for a save replaces it and sets the mark; clearing clears both (FR-008).
- [X] T021 [P] [US1] `musaic-db/tests/merge_album_rows.rs`: the merge table of N15 (chosen beside unchosen, two chosen agreeing, two chosen differing).
- [X] T022 [P] [US1] `musaic-api/tests/scan_adopt.rs` and the rename tests in `musaic-fsops/src/rename.rs`: the mark follows the album; an ordinary rescan does not reset it.
- [X] T023 [P] [US1] `musaic-resolve/tests/anchor_compare_and_set.rs`, `musaic-resolve/tests/tier1_decided.rs`, `musaic-services/tests/fix_name_search_anchor.rs`, `musaic-services/tests/track_gaps_multi_disc.rs`, `musaic-services/tests/sources_resolve.rs`: every automatic writer meets a chosen match of the same group with another release, and of another group, and leaves it. The resolver still answers from the chosen match, and no `AlbumMbAnchorSet` is published when nothing was written (FR-008, FR-029; N14).

### Implementation

- [X] T024 [US1] `musaic-db/src/migrate.rs` (`v24_to_v25`, literal version), `SCHEMA_VERSION = 25` and its docs in `musaic-db/src/lib.rs`, the fresh schema.
- [X] T025 [US1] Update the tests that assert the version or list tables and columns: `musaic-db/tests/{delegation_events,fresh_db,old_schemas,python_written_db,v24_migration,delegated_work,snapshot_scenario}.rs`, `musaic-db/tests/support/delegation_schema.rs`, `musaic-api/tests/{capture_replay,binary_cli,golden_cases,fresh_state}.rs`, `musaic-secrets/tests/migration.rs`, `musaic-store-bench/src/stores/sqlite.rs`, `frontend/src/test/noProviderWording.test.tsx`. Prefer the constant to a literal where the test is not about one version.
- [X] T026 [US1] `musaic-db/src/mb_anchor.rs`: the mark in `MbAnchorRow`, both setters guard on it in their SQL, `set_chosen_mb_anchor` for the save, clear clears it. Keep the column out of `upsert_sql` in `musaic-db/src/albums.rs` and out of the album JSON lists in `musaic-services/src/albums.rs`; add it to the column inventory in `musaic-db/src/renames.rs`; merge in `musaic-db/src/merge.rs` (N15).
- [X] T027 [US1] Callers: `musaic-resolve/src/resolver.rs` (`persist` skips a chosen row without an error), `musaic-resolve/src/db_store.rs`, `musaic-services/src/production.rs`, `musaic-services/src/sources.rs` (publish only when written), `musaic-services/src/library_ops.rs`, `musaic-services/src/check_fixes.rs`.
- [X] T028 Checkpoint: Gate green; result in `specs/014-approve-one-album/evidence/checks.md`.

## Phase 4: Slice 3 - Binding and exact writes (US1, US2, US4; FR-001 to FR-020, FR-040 to FR-042, FR-044)

**Goal**: an approval that still matches the present saves exactly what was shown, once, with an outcome per change; anything else writes nothing.

**Independent test**: `cargo test -p musaic-app --test ops_album_saves` and `cargo test -p musaic-api --test album_saves_http` on generated data, offline.

### Failing tests first

- [X] T029 [US2] `musaic-services/tests/change_plan.rs`: the five digests are stable for an unchanged album and lower-case 64-digit hex; each input of the data model's table changes its own part only; an unticked file does not enter `files`; a file replaced by another with the same name, size and time changes `files` (FR-009, FR-011; N8).
- [X] T030 [P] [US1] `musaic-services/tests/album_write.rs` (new): the write list holds the selected changes and nothing else; a file whose value differs only as the preview ignores (inner spaces, a longer date of the same year) gets no write; prerequisites are listed; an empty or inconsistent selection is refused (FR-005, FR-006).
- [X] T031 [US1] `musaic-services/tests/album_save.rs` (new), record and outcomes: the record is on disk before the first write; a failed record write means no write; each step is recorded after it ends; read-back decides `confirmed`; a file changed just before its write fails with `file_changed` and is left alone; a dependent step is `skipped`; mixed outcomes read `partly_saved` (FR-014, FR-018 to FR-020; N2).
- [X] T032 [US1] Same file, covers: the full-size image of the artwork shown is fetched, normalised and saved; a supplied cover is saved as supplied; a refused address, a failed fetch, offline and a too large image each fail with their own reason, before any library write, and skip their dependents (FR-007, FR-018, FR-044; N24).
- [X] T033 [US1] Same file, names: the two-pass rename records names as the folder lists them; two spellings of one file are not a collision; a target that is another file fails with `name_taken` and the track keeps its name (FR-041).
- [X] T034 [US1] `musaic-app/tests/ops_album_saves.rs` (new), exactness: for the selections all, tags only, names only, cover only, match only and one track, the album differs in exactly the ticked changes, and every other album's files and rows are unchanged; the match is stored as chosen; the events are those of the existing pipeline plus `AlbumSaveChanged` (SC-001; FR-005, FR-008, FR-040, FR-042).
- [X] T035 [US2] Same file, mismatch matrix: replaced file, edited tag, changed template, new cover in the folder, library switched away and back, snapshot restored, changed held evidence, changed values, album gone Missing. Each is refused, names its part, and changes no file, row or record (SC-002; FR-001, FR-010 to FR-013; N6, N7).
- [X] T036 [US4] Same file, identity: a repeat while running and after the end returns the first save, with bytes and modification times unchanged; another selection under the same key is `KeyReused`; two requests at once make one save (SC-003; FR-016).
- [X] T037 [US4] Same file, one writer: with a save held at the seam, each writer of N23 on that album is refused or skipped and reported, another album is not blocked, and a scan cannot start reading it (FR-015; N21).
- [X] T038 [P] [US1] `musaic-events/tests/album_save_changed.rs` (new): the payload is ids only; report only (no rerun, no sweep wake, no findings notify); the relay carries it. Extend `musaic-events/tests/golden_events.rs` and `rust/testdata/golden/events/` as an addition, saying why.
- [X] T039 [P] [US1] `musaic-api/tests/album_saves_http.rs` (new): 202 then 200 for a repeat; every status and body of the contract's error table; no absolute path in any answer; the save goes on after the client leaves; the existing gates refuse a foreign Host, Origin and a missing cookie. Add the routes to `musaic-api/tests/inventory.rs`.
- [X] T040 [P] [US1] `musaic-api/tests/editions_http.rs`, `musaic-api/tests/editions_reads_only.rs`: the preview carries `approval`, `effects`, `blocked`, `unfinished_save`; `approval` is null whenever `blocked` is not; asking for previews still writes nothing.

### Implementation

- [X] T041 [US2] `musaic-services/src/change_plan.rs`: file fingerprints (stream header signature, metadata hash, same-file identity through its `Hash`), the five digests, `effects`, `blocked`; the process instance id in `evidence` (N6, N8). Keep `derived_from` as it is.
- [X] T042 [P] [US4] `musaic-services/src/gate.rs`: album slots with a guard, and `WorkKind::AlbumSave` so quitting asks first (N30); `Conflict` details `Stale`, `KeyReused`, `AlbumBusy` in `musaic-services/src/error.rs` and `musaic-api/src/render/mod.rs` (N9).
- [X] T043 [P] [US1] `musaic-events/src/{event,catalog,relay}.rs`: `AlbumSaveChanged { save_id, album_id }`, family `saves`, report only.
- [X] T044 [P] [US1] `musaic-services/src/album_save_record.rs` (new): the record of the data model with N1 to N5, atomic fsynced writes as in `musaic-fsops/src/conversion_log.rs`, the files directory beside it, the in-memory index and its request keys.
- [X] T045 [P] [US1] `musaic-net/src/caa.rs`: the full-size front of a release, through `check_public_url` and the typed `CoverError` (N24).
- [X] T046 [US1] `musaic-services/src/album_write.rs` (new): the pure write list and its ordered steps.
- [X] T047 [US1] Exact entry in `musaic-services/src/apply.rs` and `musaic-tags/src/apply.rs` beside `apply_restore`: only the listed fields and files; an explicit result for `cover.jpg`; a rename whose temporary names are chosen and reported before the first pass (`musaic-fsops/src/rename.rs`; N20).
- [X] T048 [US1] `musaic-services/src/album_save.rs` (new): take the slot, derive and compare, record, fetch the cover, write and read back each file, rename, cover beside the music, match, refresh and publish; a `StopAt` test seam as in `multi_disc_convert.rs`.
- [X] T049 [US4] Take the slot in every writer of N23: `musaic-app/src/ops/{apply,analyze,fixes,library,tags}.rs`, `musaic-app/src/agent/{run,undo}.rs`, `musaic-services/src/{check_fixes,multi_disc_convert,multi_disc_gather}.rs`. Bulk loops skip and report a held album.
- [X] T050 [US1] `musaic-app/src/ops/album_saves.rs` (new; `approve`, `current`, `list`, `get`), registered in `musaic-app/src/ops/mod.rs` and covered by `musaic-app/tests/ops_all_groups.rs`; the approval in `musaic-app/src/ops/editions.rs`, whose module doc no longer says nothing writes after it (N28); index, `AlbumRenamed` subscriber and running-save hold wired in `musaic-app/src/app.rs`; shutdown waits a bounded time for a running save.
- [X] T051 [US1] `musaic-api/src/routes/album_saves.rs` and its render module (new), `musaic-api/src/routes/editions.rs`, `EXTRA_ROUTES`; four rows and totals in `docs/operations.md` (→ 124 rows). `musaic-app/tests/ops_boundary.rs`, `musaic-api/tests/thin_handlers.rs` and `musaic-api/tests/operations_inventory.rs` pass unchanged.
- [X] T052 Checkpoint: Gate green, `cargo test -p musaic-services album_save` included; result in `specs/014-approve-one-album/evidence/checks.md`.

## Phase 5: Slice 4 - Interruption (US3; FR-021 to FR-025, FR-039)

**Goal**: a stop at any moment is accounted for from the files, and a retry offers only what is outstanding.

**Independent test**: stop at each step of the seam, reopen the app on the same config folder, and read the save.

### Failing tests first

- [X] T053 [US3] `musaic-services/tests/album_save_reconcile.rs` (new): stop before the first write, after a write but before its record, after the first track, after the cover file, between and inside the rename passes, before the match, before the final refresh. Each reopening gives every step an outcome, writes no audio, tag or picture, and finds every track under its old or new name (SC-004; FR-019, FR-021, FR-022; N1, N2).
- [X] T054 [US3] Same file: a value that is neither the earlier nor the intended one is `unverified` and is left; an unreadable folder leaves the save unfinished; a caught rename completes when the target is free, reverses otherwise, and gets a visible name of its own when both are taken; a temporary name the record does not hold is not touched; running it twice changes nothing more (FR-021, FR-022; N20, N25).
- [X] T055 [US3] `musaic-app/tests/ops_album_saves.rs`: opening the album reconciles; no fresh preview while unfinished (`blocked: "save_unfinished"`); after a restart the preview of the outstanding changes holds neither saved nor unticked changes as selected, needs its own approval, and a retry writes only those (SC-005; FR-023, FR-024; N3, N4).
- [X] T056 [US3] Same file: a save of another library is listed as such, not reconciled, and is picked up when that library is current; after a snapshot restore the save is still found and checked against the files; a rename of the album moves its record (N7).
- [X] T057 [P] [US3] `musaic-app/tests/ops_scan.rs`: a scan leaves an album with an unfinished save alone (no refresh, not Missing, no new row), beside an unfinished multi-disc conversion that is also held; the hold ends once reconciled (FR-025; N21, N22).
- [X] T058 [P] [US6] `musaic-services/src/album_save_record.rs` unit tests with a fixed clock: resolved records go after 90 days with their files directory; unresolved ones stay; a running or unfinished save cannot be dismissed; a damaged record is kept and logged, and does not stop the start (FR-039).
- [X] T059 [P] [US3] `musaic-api/tests/album_saves_http.rs`: `reconcile` and `dismiss`, with their 404 and 409 answers.

### Implementation

- [X] T060 [US3] `musaic-services/src/album_save_reconcile.rs` (new), with the present / before / intended comparison of `musaic-services/src/agent_changes.rs`, and one shared `is_rename_temp` in `musaic-fsops`.
- [X] T061 [US3] The `save` source and per-step default ticks in `musaic-services/src/change_plan.rs` (N3, N4).
- [X] T062 [US3] `musaic-app/src/app.rs`: reconcile after the database opens and before the first scan, without delaying the window; one `set_held` closure joining conversions and saves; retention at startup (N21, N25).
- [X] T063 [US3] `reconcile` and `dismiss` in `musaic-app/src/ops/album_saves.rs` and `musaic-api/src/routes/album_saves.rs`; two rows and totals in `docs/operations.md` (→ 126 rows, 58 extra routes, 122 naming an operation); `musaic-api/tests/inventory.rs`.
- [X] T064 Checkpoint: Gate green; result in `specs/014-approve-one-album/evidence/checks.md`.

## Phase 6: Slice 5 - UI (US1, US4, US6; FR-002 to FR-004, FR-017, FR-036 to FR-038)

**Goal**: approve, watch, close, and find the result again in Activity.

**Independent test**: `npm test`, then an approval by keyboard in the running app.

### Failing tests first

- [X] T065 [US1] `components/AlbumChangesDialog/approve.test.tsx` (new): four groups with counts, the sentence that a catalog backup cannot undo changes to music files, and the note that a full-size cover is fetched on approval; Enter in a field, choosing an edition and ticking do not approve; Approve is unavailable, with its reason, when blocked (FR-001 to FR-004, FR-007).
- [X] T066 [US4] Same file: a double click and a repeated Enter send one request; a retry of a lost answer reuses the key; a changed selection makes a new one (FR-016, FR-017).
- [X] T067 [P] [US1] `components/AlbumChangesDialog/outcome.test.tsx` (new): running, each outcome with its reason, partly saved with the outstanding preview, unfinished; closing and reopening shows the same save; the save's own events do not mark its dialog out of date; `Stale` names what changed and keeps no tick on a changed value; each change of state is announced once (FR-020, FR-037, FR-038; N29).
- [X] T068 [P] [US6] `components/activityPanel.test.tsx`, `lib/albumSave.test.ts` (new), `hooks/useLibraryEventsStream.test.tsx`: the section lists album, time, overall result and each change's; it survives a reload; it updates from `AlbumSaveChanged` alone; an unresolved save can be opened and dismissed; saves older than 90 days are not expected (SC-007; FR-036, FR-038, FR-039).

### Implementation

- [X] T069 [US1] Rename `components/EditionsDialog/` to `components/AlbumChangesDialog/` and update its importers (`pages/Review.tsx`, `pages/Library.tsx`, `test/editions.ts`, its tests). Change the spec 013 assertion that no control writes to "none but Approve" (N28).
- [X] T070 [P] [US1] `lib/albumSave.ts` (wording, counts, reasons), `lib/types.ts`, `lib/api.ts`, `hooks/useAlbumSaves.ts` (new; key `["album-saves"]`, `staleTime: Infinity`).
- [X] T071 [US6] `hooks/useLibraryEventsStream.ts`: `AlbumSaveChanged` → `["album-saves"]`, and the same key on resync; no mutation handler invalidates.
- [X] T072 [US1] Approve and the outcome in `components/AlbumChangesDialog/{index,Preview,Approve,Outcome}.tsx`.
- [X] T073 [US6] "Album saves" in `components/ActivityPanel.tsx`, with its states in `lib/activityModel.ts`.
- [X] T074 Checkpoint: Gate green; result in `specs/014-approve-one-album/evidence/checks.md`.

## Phase 7: Slice 6 - Other sources (US7; FR-027)

**Goal**: the stored match, a supplied cover and the naming template feed the same preview.

**Independent test**: each old control opens the preview with its changes listed, and nothing is written before Approve.

### Failing tests first

- [X] T075 [US7] `musaic-services/tests/change_plan.rs`: each source gives exact old and new values; edition change ids are unchanged from spec 013; one value from two sources is one change, two values are a conflict; genre from the stored match starts unticked in both modes (N11, N12).
- [X] T076 [P] [US7] `musaic-app/tests/ops_editions.rs`: `stored_match` with nothing memoized answers that a lookup is needed and contacts nobody; a cover from a file or a link is staged, not written; `file_names` equals `derive_plan` without its folder rename (FR-027; N13, N18).
- [X] T077 [P] [US7] `musaic-app/tests/ops_album_saves.rs`: approve once from each source; the binding refuses when that source's evidence changed (FR-009, FR-027).
- [X] T078 [P] [US7] `components/AlbumChangesDialog/sources.test.tsx` (new), `components/filenameResolvePreviewGate.test.tsx`, `components/FindingFixButton.test.tsx`, `pages/albumPanel.test.tsx`: every control of FR-026 opens the dialog with its source and sends no writing request.

### Implementation

- [X] T079 [US7] Sources in `musaic-services/src/change_plan.rs` and `musaic-app/src/ops/editions.rs`; the request in `musaic-api/src/routes/editions.rs`, with the spec 013 form read as one edition; the row in `docs/operations.md`.
- [X] T080 [US7] Stage a cover from a link through `check_public_url` as an uploaded one is staged, in `musaic-app/src/ops/editions.rs`.
- [X] T081 [US7] Open the dialog from `components/DetailSheet/{index,CorrectionsDiff,CoverUploadDialog,AlbumHero}.tsx`, `components/DetailSheet/corrections.ts`, `components/FindingFixButton.tsx`, `components/FilenameMismatchResolveDialog.tsx`, `lib/{findingActions,fixConsequences,actionEffects,suggestions}.ts`. An assistant's finished result opens its own decision in Review (N12).
- [X] T082 Checkpoint: Gate green; result in `specs/014-approve-one-album/evidence/checks.md`.

## Phase 8: Slice 7 - Withdraw the shortcuts, document, verify (US7; FR-026, FR-028)

**Goal**: no desktop route or control writes one album's tags, cover, track names or match without the approval.

**Independent test**: the withdrawn routes answer 404 or refuse, the separate flows are unchanged, and the real app passes the checks below.

### Failing tests first

- [X] T083 [US7] `musaic-api/tests/deliberate.rs` and `musaic-api/tests/inventory.rs`: `apply/stream` and `cover/upload` are not routed; the one-finding fix refuses tags out of sync, track gaps and no cover art, and still serves unidentified albums and research requests; the filename apply refuses track names and still renames the folder (SC-008; FR-026, FR-028; N16 to N19).
- [X] T084 [P] [US7] `musaic-app/tests/ops_fixes.rs`: duplicates, artist sort, multi-disc conversion, removal, the collector's own tags, the agent's apply and undo, and the bulk fix behave as before (FR-028).
- [X] T085 [P] [US7] `frontend/src/test/noDirectWrites.test.ts` (new): no source file names a withdrawn route or its client function (SC-008).

### Implementation

- [X] T086 [US7] Remove the two routes from `musaic-api/src/lib.rs`, `musaic-api/src/starlette_routing.rs` and `musaic-api/src/routes/`; narrow `fixes.fix` and the filename apply in `musaic-app/src/ops/fixes.rs`. Keep the services the bulk fix, the agent, undo and research use.
- [X] T087 [US7] Move the tests that drove a removed route to the operation or service they exercised: `musaic-api/tests/{apply_clear,capture_replay,cover_download_http,deliberate,editions_reads_only,genre_hint,golden_apply,misc,multi_disc_convert_http,request_order,sse_socket,stream_equivalence,fix_name_search_anchor,check_fixes_http,golden_check_fixes,quick_fix_no_pause}.rs`. Drop only the recorded wire shapes of removed routes from `rust/testdata/golden/api/{cases,deliberate,route_order,routes,wired}.json`, saying why in the same change.
- [X] T088 [US7] Remove `hooks/useApplyStream.ts`, `lib/applyRegistry.ts`, `components/DetailSheet/ApplyProgress.tsx` and the client functions in `lib/api.ts` that no longer have a caller, with their tests.
- [X] T089 [US7] `docs/operations.md`: remove the two rows and correct every total (→ 124 rows, 120 naming an operation, 8 streamed), the notes on the apply run and the album_saves group.

### Documentation

- [X] T090 [P] `CLAUDE.md`: crate map (schema v25, album saves in `musaic-services` and `musaic-app`), rule 1 (`AlbumSaveChanged`; the exact entry), rule 5 (`["album-saves"]`), rule 6 (the scan holds unfinished saves; the chosen mark in a merge), the fixture list.
- [X] T091 [P] `docs/desktop.md`: `album-saves/` among the data locations, quitting during a save, what the next start does.
- [X] T092 [P] `CHANGELOG.md`, Unreleased: approval, recovery, Activity, the mode, the collector's choice, the withdrawn direct controls and routes.
- [X] T093 [P] `scripts/mac-checks/60-spec-014-album-save.sh`, in the form of `50-spec-013-edition-preview.sh`: VoiceOver on Approve, outcome and Activity; Tab and Option+Tab; an input method's Enter does not approve; force quit during a save and reopen; a case-only rename on a case-insensitive volume; enlarged text at both sizes. `scripts/validate_on_mac.sh --list` shows them.

### Real-app verification

On generated data with offline or replayed answers (`musaic-api/tests/editions_fixture.rs`, `--network replay`). Record each in `specs/014-approve-one-album/evidence/checks.md` with screenshots beside it.

- [X] T094 Keyboard only at 1280 × 860 and 720 × 480: open a preview, untick, approve, read the outcome, open and dismiss it in Activity; focus is always visible and returns to where it was (SC-009).
- [X] T095 The same sizes with text at 200%: nothing cut off, no sideways page scroll, Approve and Close reachable (SC-009).
- [X] T096 Announced status: approval, progress end, partly saved, out of date and mode change are each announced once, read from the live regions (SC-009; FR-038).
- [X] T097 Quickstart steps 1 to 5: approve, stale, twice, interrupted, Manual with a restart (SC-001 to SC-006).
- [X] T098 Time a twelve-track tag save on a local disk: first visible progress within one second, finished within ten. Record the numbers and the machine; no test asserts them (SC-010; N31).

### Follow-ups and close

- [X] T099 [P] File an issue in `get2knowio/musaic`: undo of a desktop save from Activity (the record keeps what each file held before). Filed as #454.
- [X] T100 [P] File an issue: moving the bulk fix to exact writes. Filed as #455.
- [X] T101 [P] File an issue: whether a lookup should stop storing a match without approval. Filed as #456.
- [X] T102 [P] File an issue: approving several albums at once. Filed as #457.
- [X] T103 Checkpoint: the Gate and `cargo test -p musaic-desktop --test boot -- --ignored --nocapture` on the final commit. Complete `specs/014-approve-one-album/evidence/checks.md` with one line per FR and SC naming its test or check, the numbers of the issues filed, and what only a Mac can confirm.
- [ ] T104 Close issue #445 through the pull request (`Closes #445` in its body). Issue #446 stays open.

## Dependencies

- T001 and T002 come first. The phases run in order: each builds on the one before.
- Slice 1 needs nothing but Phase 1. Slice 2 does not depend on slice 1, but both touch `docs/operations.md` or shared test lists, so run them in order.
- In slice 2, T016 must run before T024: the fixture is written by a build that is still v24.
- Slice 3 needs both: ticks follow the mode (T012) and a save stores a chosen match (T026).
- In slice 3: T041 to T045, then T046 and T047, then T048, then T049 to T051.
- Slice 4 needs the record and the seam (T044, T048). Slice 5 needs the routes of slices 3 and 4. Slice 6 needs the dialog (T069, T072). Slice 7 needs slice 6: a direct route goes only when its replacement is there.
- T099 to T102 need the user's agreement if the session may not file issues; name them in the report if so.

**User stories**: US1 and US2 are complete after slice 3 (without a UI) and usable after slice 5; US4 after slice 5; US3 after slice 4; US5 after slice 1, checked again in slice 5; US6 after slice 5; US7 after slice 7. The smallest useful release is slices 1 to 5.

**In parallel**: within a slice, the test tasks marked `[P]`. In slice 3 also T042, T043, T044 and T045; in slice 7 the four documentation tasks. Several tasks extend `musaic-app/tests/ops_album_saves.rs` or `musaic-services/tests/album_save.rs`: those run one after another.

## Coverage

| Requirement | Tests | Implementation |
|---|---|---|
| FR-001 to FR-004 | T065, T035 | T072, T041 |
| FR-005, FR-006 | T030, T034 | T046, T047 |
| FR-007, FR-044 | T032, T065 | T045, T048 |
| FR-008, FR-029 | T020 to T023, T034 | T026, T027, T048 |
| FR-009 to FR-013 | T029, T035, T077 | T041, T048 |
| FR-014 | T031 | T048 |
| FR-015 | T037 | T042, T049 |
| FR-016, FR-017 | T036, T066 | T044, T050, T072 |
| FR-018 to FR-020 | T031, T032, T053, T067 | T044, T048 |
| FR-021, FR-022 | T053, T054 | T060, T062 |
| FR-023, FR-024 | T055 | T061 |
| FR-025 | T057 | T062 |
| FR-026, FR-028 | T083 to T085 | T081, T086 to T088 |
| FR-027 | T075 to T078 | T079 to T081 |
| FR-030 to FR-035 | T003 to T008 | T009 to T014 |
| FR-036 to FR-038 | T067, T068, T039 | T070 to T073 |
| FR-039 | T058, T068 | T044, T062 |
| FR-040 to FR-042 | T033, T034, T051 | T047, T048, T050 |
| FR-043 | T017 to T019 | T024 |

| Success criterion | Evidence |
|---|---|
| SC-001 | T034 (`musaic-app/tests/ops_album_saves.rs`), T097 |
| SC-002 | T035 (`musaic-app/tests/ops_album_saves.rs`), T097 |
| SC-003 | T036 (`musaic-app/tests/ops_album_saves.rs`), T039 (`musaic-api/tests/album_saves_http.rs`) |
| SC-004 | T053 (`musaic-services/tests/album_save_reconcile.rs`) |
| SC-005 | T055 (`musaic-app/tests/ops_album_saves.rs`) |
| SC-006 | T003 to T005 (`musaic-app/tests/ops_settings.rs`, `ops_fixes.rs`, `ops_editions.rs`), T008 |
| SC-007 | T068 (`frontend/src/components/activityPanel.test.tsx`), T058 |
| SC-008 | T083 (`musaic-api/tests/deliberate.rs`), T085 (`frontend/src/test/noDirectWrites.test.ts`) |
| SC-009 | T065 to T068, T094 to T096 in `evidence/checks.md`, T093 |
| SC-010 | T098 in `evidence/checks.md` |

## Notes for the implementer

Where the plan leaves a gap or the code contradicts it. Each gives a recommended resolution; T001 settles them in the design documents first.

- **N1. "Not saved" is not an outcome.** FR-021 uses it, FR-020 and the data model do not have it. Record `failed` with reason `interrupted`; the UI says "not saved".
- **N2. One file write carries several changes.** FR-019 allows one change in doubt, but the tag writer saves all fields and the picture of a file at once. Read it as "at most one file's write". A step is one change in one file; the steps of one write are recorded together; a change's result is the combination of its steps.
- **N3. The record does not hold what was unticked.** FR-024 and SC-005 need it. Add the unticked changes (kind, file, field) to the record.
- **N4. After a restart there is no edition to preview from.** Held editions live in memory, and the preview answers `Gone` without them. Add a fifth source, `{kind: "save", save_id}`: the record's outstanding intended values against the present files. It needs its own approval like any other.
- **N5. "Values or fingerprints" cannot restore or retry a picture.** The deferred undo relies on the earlier bytes, and a retry on the supplied cover. Keep both in `<config dir>/album-saves/<save id>.files/`, as `agent_changes::change_dir` does, and delete them with the record.
- **N6. A preview could be approved after a restart.** The epoch persists and the held revision restarts at the same numbers. Put a random id of the process into `evidence`.
- **N7. The library's identity.** The epoch rotates on a switch and on a restore, so switching away and back is detected. For approvals use the epoch; to find a save again after a restore, use the root's same-file identity.
- **N8. No stable file index on Windows.** The standard library does not expose one and `unsafe` is forbidden. Feed `same_file::Handle`, which implements `Hash`, into the digest through a small `Hasher`. Do not store it in the record: it is not evidence across restarts.
- **N9. Error types.** `OpError` has no `Stale`, `KeyReused`, `Refused` or busy album. Use `Conflict` with typed details for the first two and the busy album, and add `Refused` (403) for Manual. The contract differs from the rest of the app twice: a Missing album is 409 elsewhere, not 410, and a restore in progress is the existing `Busy` 409, not 403. Recommended: 409 in both, and amend the contract.
- **N10. Request names.** The real preview request has `staged_art` and `kinds`; the contract says `art` and omits `kinds`. Keep the existing names. `ticked` belongs to Manual, `unticked` to Assisted; both together are refused.
- **N11. Change ids contain the release.** Other sources have none. Hash the source's identity in its place and leave edition ids as they are.
- **N12. The corrections panel shows more than the plan proposes.** It offers genre (unticked), and a finished research result, which it applies through the route being withdrawn. Add genre to `stored_match`, unticked by default. Research results awaiting review still exist: keep them out of the save, since assistant decisions stay separate, and link to their decision in Review.
- **N13. The stored match's corrections are held in memory only.** After a restart nothing is memoized. The source then answers that a lookup is needed; a preview never contacts the network.
- **N14. An event without a change.** `production.rs` and `sources.rs` publish `AlbumMbAnchorSet` whenever the setter did not fail, also when it wrote nothing. Publish only when it wrote.
- **N15. Merging chosen matches.** The plan says the mark follows a merge, but not how. A chosen release wins over unchosen ones and stays chosen. If two members chose different releases, clear the release and the mark, keep the group if they share it, and report it.
- **N16. The unidentified-album fix writes a match** and is not in FR-026. Treat it as a lookup the collector asked for (FR-029): it stays and respects the mark.
- **N17. The one-finding fix route cannot be removed.** It also serves unidentified albums and starts research. Refuse the three migrated checks in the operation, and offer their research request separately in the UI.
- **N18. The filename apply also renames the folder**, which stays separate. Keep the route for the folder only and refuse track names. The dialog does files first, then the folder.
- **N19. The apply stream can also remove tags and do a dry run.** The UI uses neither. Withdraw the route; keep the service and its tests.
- **N20. Rename temporary names.** There are three forms (`.NAME.renaming.tmp`, `.NAME.renaming.N.tmp`, and `.musaic-N.tmp` for long names), and no hook between the passes. Choose and record the names before the first pass, and recover only names the record holds.
- **N21. The scan reads its hold list once, at its start.** A save that begins later would not be on it. Register the save first, then refuse if a scan is running. `set_held` takes one function, so join both sources in it. Do not use `hold_layout`: it is single and would block saves of other albums.
- **N22. What is held.** FR-025 says unfinished. Hold running and unfinished saves of the current library only; a partly saved one that is not dismissed is not held.
- **N23. More writers than the plan lists.** Besides apply, cover upload, one-album fixes, filename fix, agent apply and undo, and conversion, these touch an album's files or row: analysis that writes tags (tempo, ReplayGain), deleting a duplicate, the artist-sort apply, removal from the library, and the tags sidecar. All take the slot.
- **N24. The full-size cover.** Only a 500-pixel address exists, so add one for the full image. A thumbnail cannot prove the full image is the same artwork: bind the release and the thumbnail's hash, and say so. `CoverSource` loses the reason of a failure: use the typed client. Downloads stop at 8 MiB: add the reason `cover_too_large`. The data model fetches before the record exists, but the failure must be recorded and 202 answered first: write the record, then fetch, then touch the library.
- **N25. Reconciling at startup.** It takes the album slot and the work guard, waits for a restore, runs before the first scan, and does not hold up the window. A folder that cannot be read leaves the save unfinished.
- **N26. `cleanup_mode` in the settings read** changes a body recorded from the Python app. Treat it as a deliberate addition, handled as `keys_pending_removal` is.
- **N27. The UI preferences, the model for the mode, answer 400** for a bad value; the contract says 422. Follow the contract.
- **N28. Spec 013 states that nothing writes**, in the module doc of `ops/editions.rs` and in `preview.test.tsx`. Change both on purpose. `editions_reads_only.rs` stays, for everything before approval.
- **N29. A save changes the album it was previewed from**, so its own events would mark the dialog out of date. While its save runs, the dialog shows the save.
- **N30. Quitting during a save.** Without a work kind the app would quit without asking. Add `AlbumSave`, wait a bounded time at shutdown, and leave the rest to reconciling.
- **N31. SC-010 is a time on a real disk.** Measure it by hand; a threshold in CI would fail at random.
- **N32. A lookup that is running when the collector approves** could store its match after the save. The setters check the mark in the same SQL statement that writes, so the order does not matter; T023 covers it.
