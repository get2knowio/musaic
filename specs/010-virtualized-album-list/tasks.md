# Tasks: Browse a 10,000-album collection without losing one's place

**Input**: `specs/010-virtualized-album-list/` (spec.md, plan.md, research.md, data-model.md, contracts/, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phases 1 to 9 are the plan's slices 0 to 8, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, the other `[P]` tasks beside it. T073 was added by the cross-document analysis and sits in Phase 7, where it belongs; ids are not renumbered.

**Tests**: required. In every slice the failing tests come first: write them, run them, see them fail for the stated reason, then implement. A slice is finished only at its checkpoint.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules 1-7 are binding:
  1. publish events, and never invoke the fan-out;
  2. findings store references, and dialogs re-derive;
  3. path identity by same-file, never by string;
  4. one accessor per album-field cascade;
  5. SSE-driven cache invalidation: the UI never calls `invalidateQueries` from a mutation handler, and uses `staleTime: Infinity` unless a comment says why;
  6. presence is data: scans observe, users decide, and anything that touches album files skips Missing albums;
  7. every face goes through `musaic_app::ops`: routes only parse, call one operation and render, and every new route gets a row in `docs/operations.md`.
- The security posture holds: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, and keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` must be clean.
- Never point a development run at `~/.musaic` or at a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. This feature needs none. Fixture databases are copied to a temp dir before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.
- Keep workspaces clean, because disk is tight. Remove the worktree, fixture, venv and scratch dirs you made; stop only the programs you started.

**What applies to the selftest control** `POST /__musaic/selftest/bench-sample` (plan, DECISION-1). It is a route of the desktop shell, not an `/api` route and not an operation. So it gets **no** ops test, **no** row in `docs/operations.md` and no entry in the API inventory: that inventory lists the routes `musaic-api` serves (`/api` and the agent family), and the shell's own routes (dialog, reveal, menu state, the other selftest controls) have no row either. It gets `gate_http` tests, unit tests in `report.rs`, a case in the ignored boot test and an entry in `docs/desktop.md`. The boundary tests (`ops_boundary`, `thin_handlers`, `operations_inventory`, `ops_all_groups`) must pass **unchanged**. This feature adds no `/api` route and no operation; if a task seems to need one, stop and report it.

## Notes for the implementer

Found in the code while writing the tasks. The design documents were amended where they said otherwise (N1 to N3, N6). The cross-document analysis read the code again for N1 to N6 and extended N1, N2, N4, N5 and N6.

- **N1. Refusal order.** As the sibling routes in `gate.rs`: 403 without the cookie or the app's own Host; 403 unless `POST` with the app's own Origin (no Origin is refused too); then the 404 outside a selftest run, answered before the body is read. A body over the cap is 413, as `menu-state` and `dialog` answer; a body that is not a JSON object is 400, as `menu-state` answers a malformed one. A report file that cannot be written is 500, never 200: today the hook's `Err` is always rendered as 400, so the hook has to say which of the two it is. The full table is in `contracts/benchmark.md`.
- **N2. Webview storage.** It lies outside the config dir and is shared with an installed Musaic (`docs/desktop.md`, "Data locations": the folder is named after the app identifier, and the window sets no data directory of its own). The runner never deletes it. `--port N` exists on the desktop binary (`options.rs`). "Unprepared" is a port not used before, "prepared" is a second launch on the same `--port`. Three things follow, all in `contracts/benchmark.md`: cover addresses are the same for both versions and both views, so every unprepared launch needs a port no launch of either version or view used; the storage also holds the page's local storage (a fixed tile column count, among others), so the probe reports whether it finds the app's keys at the start, and an unprepared launch that does is invalid and repeated on another port; and a run with `--selftest-report` ignores the saved window state, so the native window is always 1280 × 860.
- **N3. Entry heights are not uniform today.** A tile with neither year nor track count has one caption line less; `SkeletonTile` and the row skeleton have their own heights; in the stacked row a badge can be taller than its text line. The windowing arithmetic and FR-041 need one height, so T032 and T041 fix this first.
- **N4. Row borders.** `last:border-0` on the row link would match every link once each sits in its own list item. The border rule moves to the item, by index. Today the last row is 1 px lower than the others because it has no border; the arithmetic needs one pitch, so the separator must not change any row's height (the first and the last included).
- **N5. Unmeasured layout.** Without a fake layout jsdom reports zero sizes. `known = false` must then draw the first batch and restore `top` as it is, unclamped, so the existing few-album tests stay valid. In that state only `top` is stored, no marker is re-applied, and a reveal draws the entry (pinned if it lies outside the first batch) and focuses it without setting a scroll offset. `libraryFlow.test.tsx` runs this way, which is why it can pass unchanged.
- **N6. Option+Tab on macOS, and the way out.** WebKit reaches links with Option+Tab unless keyboard navigation is on; plain Tab skips them. The Tab handler accepts Alt; it ignores Ctrl and Meta. It behaves the same on every platform, so a Mac user whose focus was put on an album link (Home, End, closing the panel, F6) moves album by album on plain Tab. The list must never hold them: `/`, End then Tab, Home then Shift+Tab and F6 always lead out (`contracts/keyboard-focus.md`). The handler therefore prevents the default for its own keys only, and never for Tab on the last or Shift+Tab on the first album. T030, T051, T073, T065 and T068 pin this.
- **N7. Report file during a run.** In a selftest run the shell also writes one line per first request of each path, cover requests included. Both versions pay for it; the summary says so.

## Phase 1: Slice 0 - Gate (blocks everything)

- [X] T001 **Gate.** Confirm that spec 009 (`009-music-folder-browse`) is on `origin/main` (`git log origin/main`, and `specs/009-music-folder-browse/` exists there); if not, stop and report. Merge `main` into `010-virtualized-album-list`. Re-check every row of "Dependency on spec 009" in `specs/010-virtualized-album-list/plan.md` against the merged code: `ScrollPersistedArea` (restore rule, label), `useScanStream.ts` (seeding, which request is the first `GET /api/albums`), `panelFocus.ts` (fallback order), `contracts/library-view-state.md` rules 2, 3, 4 and 6, `ScanStatus.tsx`, the empty states, `useRememberedLibraryUrl.ts`, `DetailSheet/index.tsx`, and the request recorder (the last row of the table). With `ScanStatus.tsx`, confirm that it replaced `FirstScanReport.tsx`, that `<AcoustidPrompt>` is gone from the page, and that the status area sits above the scrolling element, outside the part that becomes inert. The table has nine rows; record a result for each. For `frontend/src/pages/libraryFlow.test.tsx` as merged, also record that no test renders more albums than the first batch (24 rows, 28 tiles), and that none reads or asserts the stored value of `mm.library.scroll.<view>` as a bare number. If either fails, stop and report: that file is not edited by this feature. Re-check "Findings from the code" too. Where anything moved, correct `plan.md`, `contracts/*.md` and this file. Record each result in `specs/010-virtualized-album-list/evidence/checks.md` (new). Nothing else starts before this is done.
- [X] T002 On the merged, otherwise untouched branch: build the UI (`cd frontend && npm ci && npm run build`), generate the synthetic library per `CLAUDE.md` if absent (then `git checkout rust/testdata/synthetic-library/library.manifest.json`), run the gate commands of T003 and record the counts as the starting point in `evidence/checks.md`, with `ops_boundary`, `thin_handlers`, `operations_inventory` and `ops_all_groups` named.
- [X] T003 Checkpoint, and the **gate commands** every later checkpoint repeats: in `frontend/` `npm run lint`, `npm run typecheck`, `npm run typecheck:test`, `npm test`, `npm run build`; in `rust/` `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. A failure that T002 already recorded (for example, tests that fail only as root) is named, not hidden. Record counts in `specs/010-virtualized-album-list/evidence/checks.md`.

## Phase 2: Slice 1 - Harness and baseline (US5, P2; first because its commit is the baseline)

**Goal**: the version before the change is measured by the tooling the candidate will use. Contract: `contracts/benchmark.md`.

**Independent test**: following only `scripts/bench/README.md`, a second run of the generator gives the same digest, and the runner writes valid samples for the baseline.

**No file under `frontend/src/` changes in this phase.**

### Failing tests first

- [X] T004 [P] [US5] `rust/crates/musaic-desktop/tests/gate_http.rs`: extend the test hooks to record the body they receive and to say whether the run is a selftest run. Cases for `bench-sample`: a normal run answers 404 with the cookie and own Origin, for an empty, a valid and an over-cap body, and the hook is never called; no cookie, a foreign Origin, no Origin and `GET` are 403 in both kinds of run; in a selftest run a JSON object reaches the hook byte for byte and answers 200, a body of exactly 1 MiB is accepted, one byte more is 413 and the hook is not called; a hook that reports the body as malformed gives 400 and one that reports a failed write gives 500; the CSP header is on every answer. The existing `selftest_controls_are_absent_in_normal_runs` still passes.
- [X] T005 [P] [US5] `rust/crates/musaic-desktop/src/report.rs` unit tests: one accepted body appends exactly one line with `event: "bench-sample"`, `ts` and the sample; an array, a number, broken JSON and empty input are refused and write nothing; a body with its own `event` or `ts` cannot pose as another event; a report file that cannot be written gives an error, not a success; a disabled report writes nothing.
- [X] T006 [P] [US5] `scripts/bench/test_bench.py` (new, standard library `unittest`, run by hand, not in CI): `summarize.py` on small made-up samples gives the known median, minimum, maximum, interquartile range and 95th percentile; native and browser stay apart; launches with wrong `scroll_reached` ids, and unprepared launches that found stored keys, are listed and not averaged; a measure recorded as not measured stays so in the summary; fewer than 5 launches or 100 search samples is flagged; the generator's naming and artwork plan for 40 albums is the same twice.

### Implementation

- [X] T007 [US5] `rust/crates/musaic-desktop/src/gate.rs`: `Hooks` gains a default-`false` answer to "is this a selftest run"; the selftest branch keeps its cookie, Host, method and Origin checks, then answers 404 when it is not, then reads the body with a 1 MiB cap (413 above it) and passes it to `Hooks::selftest`. A body that is not a JSON object is 400; a report that cannot be written is 500 (N1). Update the module docs of the selftest controls. `rust/crates/musaic-desktop/src/report.rs`: the parse-and-append function of T005. `rust/crates/musaic-desktop/src/lib.rs`: implement both in the shell's hooks with one new match arm, `bench-sample`; the other controls ignore the body.
- [X] T008 [US5] `rust/crates/musaic-desktop/tests/boot.rs` (the ignored hidden-window test): post one sample to the real shell and find it in the report file. Run it once with `cargo test -p musaic-desktop --test boot -- --ignored --nocapture` where a display (or a virtual one) exists; otherwise record it as not run.
- [X] T009 [P] [US5] `docs/desktop.md`: the control in "Options" beside `--selftest-report` (what it accepts, the cap, 404 in every normal run, what it writes, that it reads and starts nothing), one line in "Security", and a short "Measuring the Library" under "Running and testing" that points at `scripts/bench/README.md`.
- [X] T010 [P] [US5] `scripts/bench/gen_bench_library.py` and `scripts/bench/bench-library.digest.json`: 10,000 folders `Artist NNN - Album NNNNN [FLAC]` (400 artists × 25), one very short FLAC each, with year and track tags; eight in ten with an embedded cover, one with `cover.jpg`, one without. Each cover shows its album's number, so a wrong cover is visible. Seeded, fixed modification times, the pinned tool versions of `rust/testdata/synthetic-library/gen_fixture_library.py`, `--out`, `--count`, and a refusal to write outside a directory named `work` or the temp dir. Generate twice, compare digests, commit the digest and never the library.
- [X] T011 [P] [US5] `scripts/bench/probe.js`: every measure of the contract's "Measures" table, using only what both versions have. It sets the view in the address before the app's module script runs, writes no preference, and reports first whether the page's local storage already holds any of the app's keys (N2). It marks "collection available" at the request T001 confirmed. It starts the scroll and the search edits only after the launch's own scan has ended, and records that wait. It samples `[data-album-id]` counts every frame, sends samples to the control in the native window and hands them to the automation in a browser, and splits any body that would exceed 1 MiB.
- [X] T012 [US5] `scripts/bench/run_library_bench.py` (after T007, T010, T011): takes two prepared builds and copies each `dist` with the probe's script tag added. Scans the library once into a config dir and waits until the scan, the checks and the fingerprinting have finished before the app is stopped and the dir becomes the template. Launches a fresh copy per run with `--dev-memory-secrets --network offline --selftest-report --frontend-dir --port` at 1280 × 860. Alternates the versions so that drift of the machine hits both. Implements "unprepared" and "prepared" per N2: a port of its own for every unprepared launch across versions and views, the prepared launch next on the same port, every port logged, and a launch that found stored keys under a new port reported as invalid and repeated on another port. Counts `cover_requests_served` from the report's `request` lines. Samples memory every 100 ms: the app's process and its webview processes, which are its children on Linux and Windows but not on macOS; there, attribute the WebKit processes that appeared with the launch and say how in `environment.json`, or record the measure as not measured, never the shell's process alone. Writes `samples.jsonl`, `environment.json` and `run.log` as the contract says. Never writes the launch token, a user name, a host name or a home path to any output, deletes the selftest report, and refuses `~/.musaic` and any config dir outside the temp dir or `work`.
- [X] T013 [P] [US5] `scripts/bench/summarize.py`: `summary.md` per the contract (per surface: one table per measure with n, median, min, max, IQR; p95 for search; baseline against candidate; platforms not measured; a place for "what got worse and why"). Make T006 pass.
- [X] T014 [P] [US5] `scripts/bench/browser/package.json` and `scripts/bench/browser/run.mjs`: the browser diagnostics against a release `musaic-api` with `MUSAIC_FRONTEND_DIR` and `--verification-memory-secrets --network offline`, with the same probe. Labelled `browser` everywhere. Outside `frontend/` and outside CI.
- [X] T015 [US5] `scripts/bench/README.md`: the whole procedure from a clean machine (Python environment, generating, building both versions with identical commands in a temporary worktree, running, summarising, cleaning up), the disk space it needs, that no threshold is ever applied to a duration, that no other Musaic runs during a measurement, and how to label a virtual display or software rendering. Follow it once with `--count 200` and correct what does not work.
- [X] T016 [US5] Keep durations out of the automated checks: confirm that no file under `.github/workflows/`, `frontend/` or `rust/` runs anything in `scripts/bench/`, and that no test compares a measured duration with a number. Record the search used in `specs/010-virtualized-album-list/evidence/checks.md`; T069 repeats it on the final diff.
- [X] T017 Checkpoint: the gate commands of T003; the boundary tests unchanged and green; `git diff --stat origin/main...HEAD -- frontend/` is empty (three dots: against the merge-base, after T001's merge). Commit. **This commit is the baseline**; record its id and the diff stat against the merge-base with `main` in `specs/010-virtualized-album-list/evidence/checks.md`.
- [ ] T018 [US5] **Measure the baseline, before any Library change.** Build it as a release and run rows and tiles, covers unprepared and prepared, at least 5 launches each and 100 search edits per launch, in the desktop app's own window on the platform at hand (native); then the browser set if a browser is available. Check that every launch reached album 10,000 and came back and that `peak_links` is 10,000. Commit the raw samples under `specs/010-virtualized-album-list/evidence/bench/`. Keep the fixture, the config template and the baseline binaries under `work/bench/` for T066. If the native window cannot be measured here at all, stop and report: FR-050 needs one platform.

## Phase 3: Slice 2 - The range, as numbers (foundation of US1 to US3)

**Goal**: the arithmetic of the drawn range and of the place marker, tested without a DOM. Nothing in the UI uses it yet.

**Independent test**: `npm test -- virtualRange placeMarker listGeometry`.

### Failing tests first

- [X] T019 [P] `frontend/src/lib/virtualRange.test.ts` (new): for 0, 1, 7, 1,000 and 10,000 entries, columns 1 and 3 to 7, offsets at the start, middle, end and beyond it: rows, indexes, `padBefore`, `padAfter`, total height and the count against `(visibleRows + 2 × margin) × columns + 1` of `contracts/drawn-range.md`, including its four-row table. 1,000 and 10,000 give the same count at the same window and offset. Partial last row; pinned index inside and outside; first batch when `known` is false; placeholders after the albums; a window lower than one entry still draws one; negative and over-long offsets are clamped; the offset that reveals an index ("nearest": none when fully in view). For SC-001 and SC-002 without a DOM: with 10,000 entries, step the offset from 0 to the end in thirds of a row pitch for each row of the contract's table and never exceed the table's number; for every index, the reveal offset puts its row fully inside the window and inside the drawn rows.
- [X] T020 [P] `frontend/src/lib/placeMarker.test.ts` (new): the choice by FR-013 (focused entry at least partly in view, else open album at least partly in view, else first entry fully in view); re-applying `id` and `offset` after a change of width, height, columns and entry height, and after albums inserted or removed above it; clamping to `[0, totalHeight − windowHeight]`; an absent `id` keeps the offset, clamped; format and parse of `{"v":1,"id","offset","top"}`, a bare number read as `top`, broken JSON and an unknown version read as nothing.
- [X] T021 [P] `frontend/src/lib/listGeometry.test.ts` (new), written against `frontend/src/test/layout.ts`: sizes of the scrolling element, entry height from the first drawn entry, columns from the resolved grid template, gap and `padTop`; `known` is false while any of them is zero; a resize reports once.

### Implementation

- [X] T022 [P] `frontend/src/test/albums.ts` (new): `makeAlbums(n)`, built on `makeAlbum` of `src/test/fixtures.ts`, in the order and with the names of the generated collection.
- [X] T023 [P] `frontend/src/test/layout.ts` (new): the fake layout of research R11 (window size, 44 px rows, 280 px tiles, 16 px tile gap, column count, a `ResizeObserver` stand-in the test fires, `requestAnimationFrame` under fake timers, a `scrollTo(n)` helper), with a restore function.
- [X] T024 [P] `frontend/src/lib/virtualRange.ts` (new) per `data-model.md` "Drawn range": `margin = min(visibleRows, max(minimum, ceil(visibleRows / 2)))`, minimum 3 (rows) or 1 (tiles); `visibleRows = ceil(windowHeight / rowPitch) + 1`. Pure.
- [X] T025 [P] `frontend/src/lib/placeMarker.ts` (new) per `data-model.md` "Place marker" and "Remembered position". Pure.
- [X] T026 `frontend/src/lib/listGeometry.ts` (new): the only module of the list that reads layout (T021, T023).
- [X] T027 Checkpoint: the gate commands of T003, counts recorded in `specs/010-virtualized-album-list/evidence/checks.md`.

## Phase 4: Slice 3 - Rows draw a window (US1, US3; P1) 🎯

**Goal**: the rows view draws a bounded window, with nothing lost of keyboard travel past its edge or of focus return. Contracts: `drawn-range.md`, `keyboard-focus.md`.

**Independent test**: `npm test -- libraryLarge virtualAlbums`; the rows view with 10,000 albums draws as many links as with 1,000.

### Failing tests first

- [X] T028 [US1] `frontend/src/pages/libraryLarge.test.tsx` (new), rows: **the count test, first.** 1,000 and 10,000 albums in the windows of the `drawn-range.md` table, at the same scroll offsets (offset 0, and the offset of album 500): `querySelectorAll("[data-album-id]").length` is the same for both sizes, exactly the table's number away from the ends and the smaller number `virtualRange` gives at an end. For 10,000 also at album 5,000 and at the end. On the code before the change it finds 10,000 and fails. Then: every element that carries an album id or title is a drawn one (no hidden copy, FR-005); album 10,000 is drawn at the end and album 1 on return; a search only the last album matches gives one result, "1 of 10,000" and, once cleared, the start of the list; filter and search together, each sort order, and the counts equal those of the complete array (FR-008); placeholders of a running scan are bounded and not counted (FR-004).
- [X] T029 [US1] In `frontend/src/pages/libraryLarge.test.tsx`: 0, 1 and 5 albums, and a search with a single result: every album drawn, no scroll range beyond the window, no padding; the empty, no-results, loading, unset-folder, unreachable-folder and unreadable-settings states as before (FR-010, FR-011).
- [X] T030 [P] [US3] `frontend/src/components/virtualAlbums.test.tsx` (new): `role="list"`, items with `aria-posinset` and `aria-setsize` (album 9,500 reads 9500 of 10000), the link's name, `aria-current` and `data-album-id` unchanged; placeholders are not links, hidden from assistive technology and without a position; the focused entry stays the same DOM element when scrolled out of range, count + 1, in page order before or after the range; one state update per frame and none while the drawn rows stay the same; while inert the range does not change; `revealAlbum` returns `shown` or `absent`, draws, scrolls without smooth behaviour and focuses with `preventScroll`; Tab and Shift+Tab 100 times across the edge advance the index by exactly one; focus album 3, scroll to the end, Tab gives album 4; Tab on the last and Shift+Tab on the first are not prevented; Alt+Tab as Tab and Shift+Alt+Tab as Shift+Tab, Ctrl and Meta ignored; `/`, `?`, `,`, F6 and Escape on a focused link are not prevented by the list; with geometry unknown a reveal draws and focuses the entry and leaves `scrollTop` alone (N5).
- [X] T031 [US3] `frontend/src/pages/libraryLarge.test.tsx`, focus hand-offs, rows: album 9,500 opened by `/library/<id>` before and after the collection has loaded is in view beside the panel; Enter moves focus to the panel's heading; list scrolled away, then Escape, the close button and Back each return focus to its entry, in view; closed while filtered out, focus is on the list region; while covered nothing in the list can be focused.

### Implementation

- [X] T032 [US4] `frontend/src/components/AlbumList.tsx`: one height for every row of a layout, whatever its badges or cover state, and the same for `SkeletonRow` (N3), in units that follow enlarged text. No text, badge or marking is cut off, hidden or removed to get there (FR-011, FR-038); the separator changes no row's height (N4). A test in `frontend/src/components/albumListLayout.test.tsx` that badge, no-badge, Missing and skeleton rows, the first and the last row included, carry the same height rule in both layouts, and that each badge and marking is still in the row.
- [X] T033 [US1] `frontend/src/components/VirtualAlbums.tsx` (new): the drawn range inside the element it is given, padding for the rows not drawn, list semantics, keys by album id, the pinned focused entry at its true offset, one passive scroll listener with one update per frame, tail placeholders, the first batch before measurement (N5).
- [X] T034 [US3] `frontend/src/components/VirtualAlbums.tsx`: `revealAlbum(id, { focus, align })` over an id → index map of the results, registered with `frontend/src/components/DetailSheet/panelFocus.ts`, and Tab / Shift+Tab continuity (N6). `panelFocus.ts`: `focusAlbumEntry(id)` reveals first, then falls back in spec 009's order (list region, `<main>`), never `<body>`.
- [X] T035 [US1] `frontend/src/components/AlbumList.tsx`: rows through `VirtualAlbums`; the header stays outside the list element; borders by index (N4); `Row` takes the search string and the open album's id as props instead of calling the router hooks.
- [X] T036 [US3] `frontend/src/pages/Library.tsx`: pass the scrolling element down; `closePanel`, the Back effect, F6, the deep link and "keep the open entry in view" go through reveal. Keep a DOM path only for tiles, which are not windowed until T042; T042 removes it.
- [X] T037 [US1] Adapt `frontend/src/pages/albumPanel.test.tsx` and `frontend/src/components/albumListLayout.test.tsx` only where the markup changed. `frontend/src/pages/libraryFlow.test.tsx` passes **unchanged**; if it cannot, the implementation is wrong.
- [X] T038 Checkpoint: the gate commands of T003, counts recorded in `specs/010-virtualized-album-list/evidence/checks.md`.

## Phase 5: Slice 4 - Tiles draw a window (US1; P1)

**Goal**: the same for tiles, with automatic and fixed columns.

**Independent test**: `npm test -- libraryLarge`; both views bounded.

### Failing tests first

- [X] T039 [US1] `frontend/src/pages/libraryLarge.test.tsx`: run the tests of T028, T029 and T031 for tiles too: automatic columns and 3, 5 and 7 fixed, the counts of the `drawn-range.md` table, a partly filled last row (End of the list lands on a real album), placeholders in the same row as the last albums.
- [X] T040 [P] [US4] `frontend/src/components/tileHeight.test.tsx` (new): a tile without year and track count, one with both, a Missing one, one with a badge, one whose cover failed, and `SkeletonTile` all have the same caption lines and height rule.

### Implementation

- [X] T041 [US4] `frontend/src/components/Tile.tsx` and `frontend/src/components/SkeletonTile.tsx`: always reserve the third caption line; the link fills its list item (N3). Nothing shown today is removed or cut off: the only visible difference allowed is the reserved line on a tile that has neither year nor track count (FR-011).
- [X] T042 [US1] `frontend/src/components/TileGrid.tsx`: tiles through `VirtualAlbums`, the page's CSS grid kept, columns from `useTileColumns` (fixed) or `listGeometry` (automatic); `Tile` takes the search string and the open album's id as props. Remove the DOM path T036 kept in `frontend/src/pages/Library.tsx` and the now unused helpers of `frontend/src/components/DetailSheet/panelFocus.ts`: no hand-off queries the page for an album any more.
- [X] T043 Checkpoint: the gate commands of T003, counts recorded in `specs/010-virtualized-album-list/evidence/checks.md`.

## Phase 6: Slice 5 - Keeping one's place (US2; P1)

**Goal**: the album the collector was looking at stays in view through every change of layout and content. Contract: `place-keeping.md`.

**Independent test**: `npm test -- libraryPlace`.

### Failing tests first

All in `frontend/src/pages/libraryPlace.test.tsx` (new), in rows and in tiles, so in order. After each step assert the drawn album id, the computed offset and `document.activeElement`.

- [X] T044 [US2] `frontend/src/pages/libraryPlace.test.tsx`: Geometry, at album 9,500: dock the panel, narrow until it covers, widen, change the window's height (as when the scan status area appears), close; rows across 460 px both ways; the entry height changes (enlarged text); tiles automatic → 3 → 7 → automatic; the marker is the focused, the open, or the first fully visible album in turn.
- [X] T045 [US2] `frontend/src/pages/libraryPlace.test.tsx`: Results: a scan `album` event that sorts before the marker moves `scrollTop` by exactly one row pitch when it adds a row above, and the marker stays put; a removal above it; a refresh that changes nothing moves nothing and writes nothing to storage; the marker's album leaves; the results shrink and no empty space shows below the last row.
- [X] T046 [US2] `frontend/src/pages/libraryPlace.test.tsx`: The collector's own changes: search, collection and sort each go to the start; with an open album among the new results its entry is in view instead; clearing a search does not restore the earlier position; a filter leaving 12 albums while at 9,500 gives `scrollTop` 0.
- [X] T047 [US2] `frontend/src/pages/libraryPlace.test.tsx`: The remembered position: rows at 3,000 and tiles at 7,000, switched twice; leaving for Review and returning; returning at a different width still shows the same album; a stored bare number restores; the stored album is gone; nothing is written while the list is empty, covered or not yet restored; a deep link's reveal is not stored until the collector scrolls or closes the panel. One test runs the whole sequence of SC-004 in one go, in each view: dock the panel, resize, change columns (tiles), switch views and back, leave for Review and return, close the panel; the marker's album is in view after every step.

### Implementation

- [X] T048 [US2] `frontend/src/components/VirtualAlbums.tsx`: choose the marker after the collector's scrolling and re-apply it in a layout effect after a change of geometry or results, only when the computed offset differs; tell the collector's own change by the triple (`q`, `filter`, `sort`); never while inert. A scroll the code makes is not taken for one the collector made.
- [X] T049 [US2] `frontend/src/pages/Library.tsx` `ScrollPersistedArea`: store `{"v":1,"id","offset","top"}` under `mm.library.scroll.<view>`, at most once per frame, and restore once per mount when results and geometry are known (N5 when geometry stays unknown), keeping spec 009's rule and label; reset or reveal on the collector's own change.
- [X] T050 [US2] Checkpoint: the gate commands of T003 with `frontend/src/pages/libraryFlow.test.tsx` unchanged; counts recorded in `specs/010-virtualized-album-list/evidence/checks.md`.

## Phase 7: Slice 6 - Keyboard and focus (US3; P1)

**Goal**: every album by keyboard, and focus never lost. Contract: `keyboard-focus.md`.

**Independent test**: `npm test -- libraryKeyboard`.

### Failing tests first

All in `frontend/src/pages/libraryKeyboard.test.tsx` (new), 10,000 albums, rows and tiles. A helper asserts after every step that focus is not on `<body>`.

- [X] T051 [US3] `frontend/src/pages/libraryKeyboard.test.tsx`: Keys: End is album 10,000 and reads 10000 of 10000, Home is album 1; Page Down moves `visibleRows × columns` and stops at the last album, Page Up back; with Ctrl, Alt, Meta or Shift these four are left alone; arrow keys and any key on the list region itself are not handled; no reveal asks for smooth scrolling. The way out (FR-026), from album 5,000 with the panel docked: `/` focuses the search field; End then Tab lands inside the panel; Home then Shift+Tab lands on the last control before the list; the same with Alt held on the Tab; focus is never on `<body>`.
- [X] T052 [US3] `frontend/src/pages/libraryKeyboard.test.tsx`: Journeys: End, Shift+Tab to album 9,500, Enter, heading focused, scroll the list to the start, Escape: focus on album 9,500's link, in view; the same from a direct link; F6 with the entry not drawn, and back; F6 with the open album not in the results goes to the first entry in view, and with no entry to the region.
- [X] T053 [US3] `frontend/src/pages/libraryKeyboard.test.tsx`: Focus that would be lost: a snapshot without the focused album, and a filter arriving through the address, move focus to the list region; a snapshot that still has it keeps focus on the same album; scrolling, a badge change and a scan result do not move focus, and the list is no live region; the panel covering the list moves focus to the heading; Tab from the controls before the list and Shift+Tab from the panel land on a drawn album link.

### Implementation

- [X] T054 [US3] `frontend/src/components/VirtualAlbums.tsx`: Home, End, Page Up and Page Down; focus to the list region when the focused album leaves the results.
- [X] T055 [US3] `frontend/src/pages/Library.tsx`: F6 by the rules of `keyboard-focus.md` ("Focus that comes into the list").
- [X] T073 [US3] `frontend/src/components/KeyboardShortcutsDialog.tsx`, "Library" rows, failing test first in `frontend/src/lib/commands.test.tsx` (it already reads this dialog): Tab / Shift+Tab (next and previous album), Home / End (first and last album), Page Up / Page Down (one window of albums), and how to leave the list (`/`, or End then Tab, or Home then Shift+Tab). Plain wording, no new command in the registry: these are navigation keys on a focused entry (FR-027). `docs/desktop.md`: the same keys beside the sentence that lists `/`, `,`, `?`, F6 and Esc.
- [X] T056 [US3] Checkpoint: the gate commands of T003, counts recorded in `specs/010-virtualized-album-list/evidence/checks.md`.

## Phase 8: Slice 7 - Covers and live updates (US4; P2)

**Goal**: covers and badges land on their album, and browsing starts nothing.

**Independent test**: `npm test -- libraryCovers`.

### Failing tests first

All in `frontend/src/pages/libraryCovers.test.tsx` (new), rows and tiles.

- [X] T057 [US4] `frontend/src/pages/libraryCovers.test.tsx`: Covers: only drawn entries have an `<img>`, each `src` is its album's `coverUrl`; `load` and `error` fired late and out of order after fast scrolling never touch another album; a failed cover shows the placeholder for that album only, also after scrolling away and back; a new cover address (after the snapshot refresh an `AlbumCoverChanged` causes) is tried again without the collector doing anything, and when the entry was not drawn at the time the new cover is the one shown when it is next drawn; albums without artwork keep the placeholder; "Folder missing" stays with its album.
- [X] T058 [US4] `frontend/src/pages/libraryCovers.test.tsx`: Live updates: a research badge that changes while scrolling is on its album; focus stays on the same element through a cover, a badge and a scan result; a keystroke that keeps an entry, and a badge change on one album, do not re-render the other drawn entries (count renders, not time).
- [X] T059 [US4] `frontend/src/pages/libraryCovers.test.tsx`: Request trace: record every `fetch` and `EventSource` URL while scrolling through all 10,000 albums and back, using spec 009's recorder if it exists: nothing beyond what was there before the scroll, and no request with a method other than `GET` (FR-043, SC-008).

### Implementation

- [X] T060 [US4] `frontend/src/components/Tile.tsx` and `frontend/src/components/AlbumList.tsx`: the failed-cover state becomes React state keyed by the cover's address, replacing `style.display`; `loading="lazy"` stays; no cover store.
- [X] T061 [US4] `Row` in `frontend/src/components/AlbumList.tsx` and `Tile` in `frontend/src/components/Tile.tsx` memoised, with stable props from `frontend/src/pages/Library.tsx`.
- [X] T062 [US4] Checkpoint: the gate commands of T003, counts recorded in `specs/010-virtualized-album-list/evidence/checks.md`.

## Phase 9: Slice 8 - Evidence, docs and follow-ups

- [X] T063 [P] `CLAUDE.md`: "Layout" (`scripts/bench/`); a short passage beside rule 5 on the Library list: it draws a window, albums are resolved against the results before the DOM (`VirtualAlbums`, `panelFocus.ts`), layout is read only in `lib/listGeometry.ts`, and entries of a view have one height; "Checks that need a Mac" if T065 adds a helper setting. Rule 5 itself is unchanged. The `musaic-desktop` crate row only if its text is no longer true.
- [X] T064 [P] `CHANGELOG.md`, Unreleased, Changed: what the collector notices (a large collection opens and searches without drawing every album, the place is kept, Home, End, Page Up and Page Down, position announced). No numbers that T067 does not show.
- [X] T065 [P] `scripts/mac-checks/30-spec-010-virtualized-list.sh` in the manner of `10-spec-008-scoped-cleanup.sh`, skipped with a `note` when this spec's quickstart is absent. The checks past the drawn range need the 10,000-album folder and `start_app` copies the small synthetic one, so let `scripts/validate_on_mac.sh` take another folder from a variable (default unchanged), and say how to generate it. `auto`: the runner of T012 against two prepared builds named by variables, with a `note` and no failure when they are not set. `manual`, each with its own id: VoiceOver reads a deep entry as a link with its position and the size of the results; Tab and Option+Tab past the drawn range both ways, with keyboard navigation on and off in System Settings; leaving the list (its own id): with keyboard navigation off and again on, put focus on a deep album by opening it and pressing Escape, then plain Tab moves to the next album, and `/`, End then Tab, Home then Shift+Tab and F6 each leave the list with focus visible where it lands, and `?` lists these keys; Home, End, Page Up, Page Down; focus back on the album after Escape; the place while the panel docks and the window is resized; enlarged text at 720 × 480 and 1280 × 860; fast scrollbar dragging shows no wrong cover. Check with `scripts/validate_on_mac.sh --list` and `bash -n`.
- [X] T066 [US5] Measure the candidate: a release build of the last slice's commit, the same machine, fixture, config template, probe and runner as T018. If the machine or the probe changed, measure the baseline again too. Commit the raw samples under `specs/010-virtualized-album-list/evidence/bench/`.
- [ ] T067 [US5] `specs/010-virtualized-album-list/evidence/bench/summary.md` with `scripts/bench/summarize.py`: medians and spread, p95 of search, native and browser apart, the environment, both commits, N7, every supported platform not measured by name. It must show `peak_links` within the limit in every launch and a lower median `first_albums_ms` for rows and for tiles on each surface. Investigate and explain every measure that got worse. If a median did not improve, say so and do not mark this task done.
- [X] T068 Real app, per `quickstart.md` section 3, on a scratch config dir with the generated collection, memory secrets and no network, keyboard only: at **1280 × 860** and again at **720 × 480**, each in rows and in tiles: travel to album 10,000 and back, open and close album 9,500, leave the list from a deep album by `/`, by End then Tab and by Home then Shift+Tab, F6, panel docked and covering, columns changed, visible focus at every step, text enlarged twice (no overlap, no gap, last album reachable), measured entry heights equal with and without badge and cover, the accessible name, position and set size of a deep entry read from the accessibility tree, the shown count and the scan status announced as before. Watch `server.log` and the Activity panel: scrolling starts nothing. Also 0, 1 and a few albums. Write what was and was not verified, with platform and webview, to `specs/010-virtualized-album-list/evidence/checks.md`. Screenshots stay out of the repository.
- [X] T069 Repeat T016 on the final diff against `main` and confirm that no test asserts that 10,000 entries exist at once (FR-053, FR-054), and that the diff adds no store of covers in the UI (FR-042). Record both in `specs/010-virtualized-album-list/evidence/checks.md`.
- [X] T070 File the deferred work in `get2knowio/musaic`, one issue each, after searching the open issues so nothing is filed twice. Public-text rule. Items from `plan.md` "Deferred": arrow keys in the list; merging scan results in batches; windowing for Review and the Activity panel; native measurements on the platforms T067 names as not measured; restoring the position after a restart; holding cover requests back during fast scrolling only if T067 shows them piling up. Record the numbers in `specs/010-virtualized-album-list/evidence/checks.md`. Filed: #419, #420, #421, #422, #423, #424.
- [X] T071 Clean up: remove `work/bench/`, the baseline worktree, the Python environment, scratch config dirs and the browser package's `node_modules`; stop what you started. `git status` shows only intended files, and no committed file holds a launch token, a user name or a home path (`specs/010-virtualized-album-list/evidence/`).
- [X] T072 Final checkpoint: the gate commands of T003 on the complete branch; `ops_boundary`, `thin_handlers`, `operations_inventory` and `ops_all_groups` unchanged and green; `cargo run -p musaic-cli -- catalog --check`; `docs/operations.md`, `rust/testdata/golden/` and `frontend/package.json` untouched. Record in `specs/010-virtualized-album-list/evidence/checks.md`.

## Dependencies

- T001 blocks everything. T017 and T018 block T028 and all later UI work: the baseline is measured before the Library changes.
- Slices are done in order. Slices 3 to 7 share `VirtualAlbums.tsx` and `Library.tsx`; between slices 3 and 5 a resize can lose the place, so they are not released separately.
- If `main` moves and is merged again after T018 with changes to the Library, the baseline no longer matches: measure it again.
- Slice 1: T007 after T004 and T005; T008 after T007; T012 after T007, T010 and T011; T013 after T006; T015 after T012 to T014.
- Slice 2: T026 after T021 and T023.
- Slice 3: T032 before T033; T034 after T033; T035 after T033; T036 after T031 and T034; T037 after T035 and T036.
- Slice 6: T073 after T054, before the checkpoint T056.
- Slice 8: T066, T067, T068 in order; T069 after T063 to T068, on the final diff; T070 after T067; T071 after T068 and T069, since T066 to T068 use what T018 kept under `work/bench/`; T072 last.

| Story | Tasks | Priority |
| --- | --- | --- |
| US1 | T028, T029, T033, T035, T037, T039, T042 | P1 |
| US2 | T044 to T050 | P1 |
| US3 | T030, T031, T034, T036, T051 to T056, T073 | P1 |
| US4 | T032, T040, T041, T057 to T062 | P2 |
| US5 | T004 to T016, T018, T066, T067 | P2 |
| All | T001 to T003, T017, T019 to T027, T038, T043, T063 to T065, T068 to T072 | - |

### Parallel examples

- Slice 1: T004, T005, T006 together; then T009, T010, T011, T013, T014 beside T007.
- Slice 2: T019, T020, T021 together; then T022 to T025.
- Slice 3: T030 beside T028. Slice 4: T040 beside T039.
- Slice 8: T063, T064, T065.

## Implementation strategy

The smallest version that shows the gain is slices 0 to 4, but it can lose one's place on a resize. The smallest version worth merging adds slices 5 and 6 (all P1 stories). Slice 7 completes the covers, slice 8 the evidence the specification requires. The branch is merged as a whole. Commit at each checkpoint, never with a red gate.

## Requirement coverage

| Requirement | Tests or evidence | Implementation |
| --- | --- | --- |
| FR-001, FR-002 | T019, T028, T039 | T024, T033, T042 |
| FR-003 | T019, T030 | T033 |
| FR-004 | T019, T028, T039 | T033, T035, T042 |
| FR-005 | T028, T039 | T033 |
| FR-006, FR-007 | T019, T028, T039, T051 | T024, T033, T054 |
| FR-008 | T028, T039 | none (unchanged, pinned) |
| FR-009 | T031, T052 | T034, T036 |
| FR-010, FR-011 | T029, T039, T068; the differences FR-011 allows: T032, T040 | T033, T032, T041 |
| FR-012, FR-013 | T020, T044 | T025, T048 |
| FR-014, FR-015, FR-016 | T044, T068 | T026, T048 |
| FR-017 | T020, T045 | T048 |
| FR-018 | T047 | T049 |
| FR-019 | T046 | T048, T049 |
| FR-020, FR-021 | T020, T045, T047 | T025, T048 |
| FR-022 | T030, T044, T047 | T033, T048 |
| FR-023 | T045 | T048 |
| FR-024, FR-025 | T030, T068 | T033, T035, T042 |
| FR-026 | T030, T051, T065, T068 | T034 |
| FR-027 | T051, T073 | T054, T073 |
| FR-028, FR-029, FR-030 | T031, T039, T052 | T034, T036 |
| FR-031 | T052 | T055 |
| FR-032 | T031, T039, T052 | T036 |
| FR-033 | T031, T053 | T036 |
| FR-034 | T053 | T054 |
| FR-035 | T030, T053 | T033 |
| FR-036 | T030, T051 | T034, T054 |
| FR-037, FR-038 | T057, T058 | T033, T060 |
| FR-039, FR-040 | T057 | T060 |
| FR-041 | T032, T040, T068 | T032, T041 |
| FR-042 | T057, T069 | none (no store added) |
| FR-043 | T059, T068 | none (pinned) |
| FR-044 | T006, T010 | T010 |
| FR-045, FR-046, FR-047, FR-048 | T004, T005, T008, T018, T066 | T007, T011, T012, T015 |
| FR-049, FR-050, FR-051, FR-052 | T006, T017, T018, T067 | T012, T013 |
| FR-053 | T016, T069 | T015 |
| FR-054, FR-055 | T019, T028, T029, T039, T069 | T022, T023 |
| FR-056 | T044, T051, T052 | - |
| FR-057 | T028, T045, T053, T057 | - |
| FR-058 | T068 | - |
| FR-059 | T065 | T065 |

| Success criterion | Tests or evidence |
| --- | --- |
| SC-001 | T019 (every offset), T028, T039, T067 (`peak_links`) |
| SC-002 | T019 (every index revealed), T030, T051, T052, T068 |
| SC-003 | T018, T066, T067 |
| SC-004 | T044, T047 (the whole sequence) |
| SC-005 | T052, and the `<body>` helper of T051 to T053 |
| SC-006 | T030, T051, T068 |
| SC-007 | T057 |
| SC-008 | T059, T068 |
| SC-009 | T015, T018, T066, T067 |
| SC-010 | T029, T039, T068 |
| SC-011 | T016, T069 |

Tasks that serve no single requirement, and why they exist: T001 to T003 (the gate and its commands), T009, T063 and T064 (the constitution: docs change with the code), T014 (the optional browser diagnostics FR-050 keeps apart), T070 (deferred work becomes issues), T071 (clean workspaces), and the checkpoints.
