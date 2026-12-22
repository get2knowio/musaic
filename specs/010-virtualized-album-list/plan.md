# Implementation Plan: Browse a 10,000-album collection without losing one's place

**Branch**: `010-virtualized-album-list` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/010-virtualized-album-list/spec.md`

## Summary

The Library draws every album at once: `AlbumList.tsx` and `TileGrid.tsx` map the whole filtered array to links. This plan makes both views draw the entries in the window plus a margin, and keeps everything that used to rely on "every entry is in the page" working:

1. **A measurement harness and a baseline come first**, before any Library code changes, so the version before the change is measured by the same tooling as the candidate.
2. **A pure windowing core** (`lib/virtualRange.ts`, `lib/placeMarker.ts`) computes the drawn range, the list's height and the place marker from numbers. It is tested without a DOM, with 10,000 and 1,000 albums.
3. **One windowing component** (`components/VirtualAlbums.tsx`) owns the drawn range inside the Library's existing scrolling element, pins the focused entry, exposes "bring this album into view (and focus it)" by album id, and gives the list its semantics (a list with position and size per entry). `AlbumList` and `TileGrid` render through it.
4. **Place keeping**: the remembered position per view names an album, not only a pixel offset, and the place marker is re-applied after every change of width, columns, row height or results.
5. **Keyboard**: Tab and Shift+Tab continue through the complete results; Home, End, Page Up and Page Down are added; every focus hand-off of the Library (close, Back, F6, deep link) resolves the album against the results before it asks the DOM for a link.
6. **Covers and badges**: entries are keyed by album id, never by slot, and the failed-cover state is tied to the cover's address.
7. **Evidence**: the candidate is measured, compared with the baseline, and the real app is walked through with the keyboard.

No new runtime dependency: windowing is hand-rolled (research R1). No backend API change, no schema change, no new event, no change to search, filters or sorting. How samples leave the desktop app's window touches the security posture, so the owner decided it (DECISION-1 below, 2026-12-22).

## Owner decisions

### DECISION-1: how measurement samples leave the desktop app's own window

**Decided by the owner on 2026-12-22: option A.** A selftest control `POST /__musaic/selftest/bench-sample` in `musaic-desktop`. It exists only in a run started with `--selftest-report`, its body is capped at 1 MiB, and it answers 404 otherwise.

The webview has no IPC, a strict CSP (`connect-src 'self'`) and a navigation lock, on purpose. A probe script can be served to it without touching the app (`--frontend-dir` points the shell at a copy of the built UI with one extra script file; `script-src 'self'` allows it). What does not exist is a way for that probe to hand its samples to the harness. This touches the security posture, so it was put to the owner. The table is the record of the alternatives.

| Option | What changes | Blast radius | Limits |
| --- | --- | --- | --- |
| **A (chosen)**: a selftest control `POST /__musaic/selftest/bench-sample` | `musaic-desktop`: the selftest hook receives the request body (capped at 1 MiB) and appends it to the selftest report file as an event. Exists only in a run started with `--selftest-report`, which already requires `--dev-memory-secrets` and therefore a config dir under the temp dir or `work/`; 404 in every normal run, like the other selftest controls. Behind the launch cookie. | `gate.rs` (`Hooks::selftest` signature, body read), `lib.rs` (one match arm), `report.rs` (parse and append), `tests/gate_http.rs`, one case in `tests/boot.rs`, `docs/desktop.md`. No `/api` route, no operation, no change to CSP, IPC or the navigation lock. Refusals follow the sibling shell routes in `gate.rs`: 403 without the cookie, own Host, `POST` and own Origin; then 404 outside a selftest run, before the body is read; then 413 over the cap and 400 for a body that is not a JSON object, as `menu-state` answers ([benchmark.md](./contracts/benchmark.md)). | The baseline is then the harness commit, not `main` itself: its Library code is byte-identical to `main` (shown by a diff in the evidence), and the shell differs by this one control. |
| B (not chosen): no app change; the probe shows its samples on the page and a person copies them out | Nothing in the app. | None in the product. | Every run needs a person (or screen automation) to copy text out of the window: 40 launches. An agent cannot run it unattended; errors of transcription. |
| C (not chosen): drive the window through WebDriver (`tauri-driver`) | Nothing in the app; a driver tool on the measuring machine. | None in the product. | No driver exists for WKWebView, so macOS cannot be measured this way; whether a release build accepts automation must be verified per platform. |

The slices below implement A.

## Dependency on spec 009 (not yet on `main`)

Spec `009-music-folder-browse` changes the same files and defines how the Library keeps one's place. Its design documents were read from `origin/009-music-folder-browse` (`plan.md`, `tasks.md`, `contracts/library-view-state.md`, `contracts/scan-status.md`); its code was not relied on. **The first task is a gate: spec 009 is on `main`; merge `main` into this branch; re-check every anchor below; correct this plan where the merged code differs.** No other task starts before it.

| Anchor (as spec 009 defines it) | What this plan relies on |
| --- | --- |
| `frontend/src/pages/Library.tsx` `ScrollPersistedArea` | Restores once "when its content first has height", does not store the clamped offset of an empty list, and is labelled (009 T059). This plan replaces the stored value with a position that names an album and keeps the key `mm.library.scroll.<view>`. |
| `frontend/src/hooks/useScanStream.ts` | Seeds the album map from the `["albums-snapshot"]` cache and does not pass through an empty loading state when seeded (009 T058); reads `/api/scan/follow`, never starts a scan. The list can therefore be placed on its first render. The probe's "collection available" mark is the first completed read of `GET /api/albums`; re-check which request that is after 009. |
| `frontend/src/components/DetailSheet/panelFocus.ts` | `focusAlbumTileOrMain` falls back to the list region before `<main>` (009 T061). This plan replaces the DOM query in front of that fallback with a reveal by album id and keeps the fallback order. |
| `contracts/library-view-state.md` rules 2, 3, 4 and 6 | Focus on the album's entry after closing, else the labelled list region, never `<body>`; scroll equal after closing, also under a covering panel; restore on return once the list has content; an update to the list moves neither focus nor scroll. The tests of 009 (`libraryFlow.test.tsx`, T056) must keep passing unchanged. They run in jsdom without a layout, so they pass through the "geometry not known" path ([place-keeping.md](./contracts/place-keeping.md)): the gate checks that they render no more albums than the first batch and that none asserts the stored value to be a bare number. If one does, that is reported to the owner; the test is not edited. |
| `frontend/src/components/ScanStatus.tsx` (replaces `FirstScanReport.tsx`) and the removal of `<AcoustidPrompt>` from the page | The status area sits above the scrolling element and outside the part that becomes inert. Its height changes the window's height; that is a geometry change the place marker must survive. |
| `frontend/src/pages/Library.tsx` empty states | `verified-empty` renders `EmptyLibrary` from the scan status, no longer from "no album and done". The no-results state (`EmptyFilter`) is unchanged. Both stay outside the windowing component. |
| `frontend/src/hooks/useRememberedLibraryUrl.ts` | An album opened from another page is not saved as the Library's address (009 T060). Not changed here; named because the deep-link tests cross it. |
| `frontend/src/components/DetailSheet/index.tsx` | The panel's order and requests change in 009; this plan touches none of it, and relies only on `data-panel-heading`, `requestPanelFocus` / `takePanelFocusRequest`, the Escape handler and the "covering the row moves focus to the heading" effect, which exist on `main` today. |
| The request allow-list of `contracts/album-panel-requests.md` | The request-trace test of this plan (scrolling causes only cover reads) uses the same recording helper if 009 adds one. |

Verified on this branch (`main` at `83ba836`, with spec 008): everything else cited in "Findings from the code" below.

## Findings from the code

Read in the worktree, not assumed.

- `AlbumList.tsx` and `TileGrid.tsx` map the whole array: one `<Link data-album-id>` per album. `Row` and `Tile` each call `useLocation()` and `useParams()`.
- `ScrollPersistedArea` is a function inside `pages/Library.tsx`, not a file. It is the real scrolling element (`overflow-y-auto`, `tabIndex=-1`, `inert` while the panel covers the row). It stores a bare `scrollTop` per view and restores it one frame after mount.
- The focus helpers (`components/DetailSheet/panelFocus.ts`) find an entry with `querySelector('[data-album-id="…"]')`. Four places in `Library.tsx` rely on the entry being in the page: `closePanel`, the Back effect (`lastOpenId`), the "keep the open tile in view" effect (`scrollIntoView`), and F6.
- Entries have no list semantics today: they are links in plain `div`s. Nothing exposes a position or a set size. The spec's "preserve position and total set size" therefore means adding them.
- There is no key handling in the list. Travel is the browser's Tab order over all links.
- Tile columns: `useTileColumns()` returns `null` (automatic: CSS `repeat(auto-fill, minmax(var(--tile-min), 1fr))`, `--tile-min: 208px`) or 3 to 7. The automatic count exists only in the browser's layout.
- Rows: `listLayout(width)` switches columns at 640, 540, 460 and 380 px and stacks album and artist below 460 px. All text is truncated, so entries of one view are nearly of one height at one width and text size. Exceptions to remove first: a tile with neither year nor track count has one line less, both placeholders have their own heights, and a badge can make a stacked row taller.
- Search is `FilterBar.tsx` `SearchField`: every keystroke replaces `?q=`; `Library.tsx` filters and sorts in `useMemo` over the complete array. Counts come from the complete arrays. None of this changes.
- Covers: `<img loading="lazy" src={coverUrl(album)}>`; the address carries `?v=<dir_mtime>`; the server answers `Cache-Control: public, max-age=86400` and an ETag for thumbnails. There is no cover store in the UI. A failed load hides the image with `style.display = "none"` on the element, which outlives a later change of the address.
- Cover invalidation: `AlbumCoverChanged` → `useLibraryEventsStream` invalidates `["albums-snapshot"]` → the album's `dir_mtime` and so its cover address change. Unchanged by this plan.
- Live research status: `useActiveJobAlbumMap()` builds one map from the jobs and delegated-work queries (kept fresh by the event stream) and the views take it as a prop.
- The panel: `panelFillsRow` decides covering; `Library.tsx` sets `inert` on the scrolling element; the panel's Escape handler calls `onClose`.
- Tests: Vitest, Testing Library, jsdom; `vi.stubGlobal("fetch", …)`; `MockEventSource` in `src/test/setup.ts`; a `FakeResizeObserver` pattern in `albumPanel.test.tsx` and `albumListLayout.test.tsx`. jsdom has no layout.
- `frontend/package.json` has no windowing library. `@tanstack/react-query` is the only TanStack package.
- Nothing for measurement exists: no script under `scripts/`, no section in `docs/desktop.md`. The desktop shell has `--frontend-dir`, `--selftest-report` (dev runs; the report carries the port and launch token) and selftest controls without a body.
- `scripts/validate_on_mac.sh` reads `scripts/mac-checks/*.sh`; `10-spec-008-scoped-cleanup.sh` is the model for a spec's file.

## Technical Context

**Language/Version**: TypeScript with React 19 (as pinned in `frontend/package.json`); Rust 1.99.1 for the one selftest control (DECISION-1); Python 3.10+ (standard library, plus the generator's pinned `numpy`, `soundfile`, `mutagen`, `Pillow`) for the fixture and the runner

**Primary Dependencies**: none added to the app. React Router, TanStack Query, Tailwind v4 as today. The optional browser diagnostics use a browser-automation package in `scripts/bench/browser/package.json`, outside `frontend/` and outside CI

**Storage**: `sessionStorage` key `mm.library.scroll.<view>`, value changed from a number to a small JSON record that names an album (a bare number is still read). No database change

**Testing**: Vitest + Testing Library + jsdom with a fake-layout helper (`src/test/layout.ts`) for deterministic geometry; pure-function tests for the range mathematics; `cargo test -p musaic-desktop` for the selftest control; the real app on a scratch config dir, offline

**Target Platform**: desktop (macOS WKWebView, Windows WebView2, Linux WebKitGTK) through the Tauri shell; the same UI against `musaic-api` in a browser for diagnostics

**Project Type**: desktop app: Rust workspace `rust/` plus React UI `frontend/`

**Performance Goals**: entries drawn independent of collection size; lower median time from "collection available" to "first albums visible" than the baseline in rows and in tiles; no regression in scrolling frame times, search-to-paint or small collections that is not explained. No absolute time is a pass criterion

**Constraints**: layouts from 720 × 480; keyboard-only operation with visible focus; no hidden copy of the collection in the page; no pagination; browsing starts no work; UI caches refreshed only by events (rule 5); no machine-specific timing threshold in CI

**Scale/Scope**: 10,000 albums. About 13 UI files and their tests, 3 Rust files and 2 Rust tests, 5 scripts and their test, 1 Mac check file and a variable in the Mac script, 3 docs

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status | How this plan meets it |
| --- | --- | --- |
| I. The Library Is the User's | Pass | Nothing writes to the library. The measurement uses a generated folder under `work/` and a scratch config dir with `--dev-memory-secrets` / `--verification-memory-secrets` and `--network offline`; it never points at `~/.musaic`. Missing albums keep their entry and marking. A request-trace test pins that scrolling causes cover reads only. |
| II. Local-First, Secure by Default | Pass | CSP, the launch cookie, the Host/Origin check, the navigation lock and "no IPC" are unchanged. DECISION-1 adds one selftest control that exists only in a dev run (`--selftest-report`, which requires `--dev-memory-secrets` and a temp or `work/` config dir), behind the launch cookie, with a body cap, writing only to the report file the operator named. It is a new entry in the shell's request surface, so the owner decided it. No key handling changes. |
| III. One Operations Surface, Events for Fan-Out | Pass | No `/api` route, no operation, no event. The selftest control is a route of the desktop shell, of the `/__musaic/selftest/` family, documented in `docs/desktop.md` like the shell's other routes (dialog, reveal, menu state). It is not a row of `docs/operations.md`: that inventory lists the routes `musaic-api` serves (`/api` and the agent family `/__musaic/agent/v1`), each over one operation, and this control calls none. No UI mutation handler calls `invalidateQueries`; no new query, so no new stale time. |
| IV. Derive From Current State | Pass | What is drawn, what a key moves to and what is focused are derived from the current results on every render; the remembered position stores a reference (album id and offset), never a copy of an entry. An album that left the results is reported by the fallback, not shown as an empty place. Display artist and sort stay on the existing accessors (rule 4). |
| V. Test-Backed, Deterministic Changes | Pass | Each slice starts with a failing test. Geometry in tests comes from a fake-layout helper, never from timers or real layout. Counts and identities are asserted; durations never. The benchmark is run by hand or by an agent and is not part of CI. No golden changes. |
| VI. Plain, Accessible Interface | Pass | Entries stay links with visible focus; position and set size are added; Tab order is the results' order; Home, End, Page Up and Page Down are navigation keys on a focused entry, not commands, so the command registry is not involved. The list never holds focus captive: the ways out are stated in [keyboard-focus.md](./contracts/keyboard-focus.md), tested, checked on a Mac, and listed in the Keyboard Shortcuts dialog. Browsing starts no work. Verified at 720 × 480 and 1280 × 860 with enlarged text. |

Post-design re-check: unchanged. The one point that needed the owner's answer is decided (DECISION-1). No entry in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/010-virtualized-album-list/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── drawn-range.md          # what is drawn, the limit, list semantics, covers
│   ├── place-keeping.md        # place marker, remembered position, what each change does
│   ├── keyboard-focus.md       # keys, focus hand-offs, fallbacks
│   └── benchmark.md            # fixture, probe, runner, samples, summary
├── checklists/requirements.md
├── evidence/                   # written by the implementation: bench/ raw samples, summary, checks.md
└── tasks.md                    # written by /speckit-tasks
```

### Source Code (repository root)

```text
frontend/src/
├── lib/virtualRange.ts               # NEW, pure: rows, drawn range, total height, offset of an index, scroll target for an index
├── lib/placeMarker.ts                # NEW, pure: choose the marker (FR-013), re-apply it, clamp, parse/format the remembered position
├── lib/listGeometry.ts               # NEW: the only code that reads layout (window height, entry height, resolved column count)
├── components/VirtualAlbums.tsx      # NEW: drawn range inside the Library's scrolling element; list semantics; focused pin; reveal by id; Tab/Home/End/Page keys
├── components/AlbumList.tsx          # rows through VirtualAlbums; Row memoised, takes search and open id as props
├── components/TileGrid.tsx           # tiles through VirtualAlbums; columns from listGeometry (automatic) or useTileColumns (fixed)
├── components/Tile.tsx               # the link fills its list item; cover failure tied to the cover address
├── components/SkeletonTile.tsx       # same height as a tile (three caption lines); drawn as tail entries of the range
├── components/KeyboardShortcutsDialog.tsx # "Library": Tab / Shift+Tab, Home / End, Page Up / Page Down, how to leave the list
├── components/DetailSheet/panelFocus.ts   # focusAlbumEntry(id): reveal by id through the registered list, then the fallback of spec 009
├── pages/Library.tsx                 # ScrollPersistedArea stores and restores a position that names an album; closePanel, Back, F6, deep link and "keep the open entry in view" go through reveal; resets on search/collection/sort
├── test/layout.ts                    # NEW: fake layout for jsdom (window size, entry heights, columns, ResizeObserver)
├── test/albums.ts                    # NEW: makeAlbums(n): n generated albums in a fixed order
└── tests beside each file: lib/virtualRange.test.ts, lib/placeMarker.test.ts, lib/listGeometry.test.ts, components/virtualAlbums.test.tsx,
    components/tileHeight.test.tsx, pages/libraryLarge.test.tsx (10,000 and 1,000), pages/libraryPlace.test.tsx, pages/libraryKeyboard.test.tsx,
    pages/libraryCovers.test.tsx; pages/albumPanel.test.tsx, components/albumListLayout.test.tsx and lib/commands.test.tsx
    adapted where the markup or the shortcuts list changed; pages/libraryFlow.test.tsx unchanged

rust/crates/musaic-desktop/               # the selftest control (DECISION-1)
├── src/gate.rs                       # Hooks::selftest receives the body (capped); docs of the selftest controls
├── src/lib.rs                        # "bench-sample": append the body to the report as an event
├── src/report.rs                     # parses the body and writes the event; unit tests
├── tests/gate_http.rs                # 404 outside a selftest run, whatever the body; cap; the body reaches the hook
└── tests/boot.rs                     # the ignored hidden-window test posts one sample and finds it in the report

scripts/bench/
├── gen_bench_library.py              # NEW: 10,000 generated albums, deterministic; digest file bench-library.digest.json (committed)
├── probe.js                          # NEW: in-page probe, the same file for every version measured
├── run_library_bench.py              # NEW: builds nothing; takes two prepared builds, runs every configuration, writes raw samples
├── summarize.py                      # NEW: medians, spread, p95, the comparison table
├── test_bench.py                     # NEW: unittest for the summariser and the generator's plan; run by hand, not in CI
├── README.md                         # NEW: the procedure
└── browser/                          # NEW, optional diagnostics: package.json + run.mjs (browser automation; not in CI)

scripts/mac-checks/30-spec-010-virtualized-list.sh   # NEW: what only a Mac can verify
scripts/validate_on_mac.sh            # the music folder start_app copies can be named by a variable (default unchanged)

docs/desktop.md                       # the selftest control; "Measuring the Library" pointing at scripts/bench/README.md; the list's keys beside the other shortcuts
CLAUDE.md                             # Layout (scripts/bench), rule 5 unchanged; a line under Frontend: the Library list draws a window, resolve albums against the results before the DOM
CHANGELOG.md                          # what changes for the user
```

**Structure Decision**: The existing layout is kept. Range mathematics and place keeping are pure modules so the 10,000-album assertions need no layout. One component owns the drawn range for both views; the two views keep their own markup. All layout reads go through one module so tests replace it in one place. The harness lives under `scripts/bench/`, outside the app and outside CI.

## Design

Contracts: [drawn-range.md](./contracts/drawn-range.md), [place-keeping.md](./contracts/place-keeping.md), [keyboard-focus.md](./contracts/keyboard-focus.md), [benchmark.md](./contracts/benchmark.md). Entities: [data-model.md](./data-model.md). Reasons: [research.md](./research.md).

### The drawn range

- `virtualRange.ts` works in rows. Input: number of entries (albums plus scan placeholders), columns (1 for rows), row pitch (entry height plus gap), the padding above the first row, the window's scroll offset and height, the margin in rows, and the index of the pinned entry, if any. Output: first and last row drawn, the entries they hold, the list's total height, and whether the pinned entry lies outside.
- Margin: half the visible rows on each side, at least 3 rows in rows view and 1 row in tiles, never more than the visible rows. The drawn count is at most `(visible rows + 2 × margin) × columns + 1`, inside the spec's limit of three window heights counted in whole rows. [drawn-range.md](./contracts/drawn-range.md) states the formula and the numbers the tests assert.
- `VirtualAlbums` renders one container of the full height (padding above and below the drawn rows), so the browser's scrollbar spans the results and the tiles' CSS grid keeps laying out the drawn tiles. No transform, no absolute positioning for the range itself.
- The focused entry is pinned: while an album entry holds focus it stays drawn. Outside the range it is positioned at its true offset, placed before or after the range in the page order, so the browser never loses the focused element and scrolling to it lands where it belongs.
- Geometry: the window height and width come from the scrolling element (`ResizeObserver`); the entry height from the first drawn entry (`ResizeObserver`, so enlarged text and the stacked layout are measured, not assumed); the automatic column count from the grid's resolved template. Until measured, a fixed first batch is drawn (the entries that fit an 860 px window), never the whole collection.
- Entries are keyed by album id. A slot is never reused for another album, so a late cover, an error state or a badge cannot land on a neighbour.
- Scroll handling: one passive listener on the scrolling element, one state update per animation frame, and only when the drawn rows change.
- Scan placeholders are the tail of the same range: bounded, not links, not counted in the set size.
- The empty, no-results, loading and recovery states are rendered by `Library.tsx` as today, outside `VirtualAlbums`.

### List semantics

The container gets `role="list"`; each entry is a `role="listitem"` wrapper with `aria-posinset` and `aria-setsize` (the number of albums in the results) around the existing link. The link keeps `data-album-id`, its accessible name, `aria-current` and its focus ring. In tiles the wrapper is the grid child and the link fills it. The column header of the rows view stays outside the list element.

### Reveal by album id

`VirtualAlbums` registers a handle (`revealAlbum(id, { focus, align })`) with `panelFocus.ts`, in the manner of the existing `requestPanelFocus` registration. Reveal looks the id up in an id → index map of the current results; when absent it reports so and the caller uses the fallback. Otherwise it computes the scroll offset that brings the entry's row into view ("nearest": no scroll when already fully visible), sets it, renders the new range synchronously, and then focuses the link with `preventScroll`. `closePanel`, the Back effect, F6, the deep-link effect and the "keep the open entry in view" effect in `Library.tsx` all call it; none queries the DOM for an entry any more.

### Place keeping

- `placeMarker.ts` chooses the marker (focused entry in view, else open album in view, else the first entry fully in view) and records its offset from the top of the window.
- After any change of geometry (width, window height, columns, entry height) or of the results that the collector did not ask for (a refresh, scan results, a removal), the marker's new row is computed and the scroll offset is set so the marker sits at the same offset, clamped so the window never shows space below the last row. This runs in a layout effect, before paint.
- A change of `q`, `filter` or `sort` is the collector's own: the list goes to the start, or reveals the open album when it is among the results.
- `ScrollPersistedArea` stores `{ id, offset, top }` under the existing key per view and restores by id when the album is in the results, else by `top`, clamped. Restoration keeps 009's rule: once, when the list has content. While `inert` (covered) nothing is stored or moved.

### Keyboard

One key handler on the list container, acting only when the event target is an album link:

- Tab / Shift+Tab: the neighbour in the results' order. When there is one, default handling is prevented and the neighbour is revealed and focused. On the last or first album the browser's default runs and focus leaves the list (the pinned entry's place in the page order makes that correct). Alt (Option) with Tab is treated as Tab, because WebKit on macOS reaches links with Option+Tab unless the system's keyboard navigation is on; Ctrl and Meta are left alone.
- One behaviour on every platform, and always a way out: `/` (the search field), End then Tab, Home then Shift+Tab, and F6 with a docked panel. The handler prevents nothing but its own keys, so these keep working from a focused entry. They are listed in the Keyboard Shortcuts dialog and in `docs/desktop.md`, tested in `libraryKeyboard.test.tsx` and checked on a Mac with keyboard navigation off and on.
- Home / End: first and last album. Page Up / Page Down: the visible row count times the columns.
- Enter is the link's own activation, unchanged.
- Smooth scrolling is never used for these moves, so reduced motion needs no special case.

Focus fallbacks follow [keyboard-focus.md](./contracts/keyboard-focus.md): when the focused album leaves the results, focus moves to the list region; when a return target is absent, the fallback of spec 009 applies.

### Covers and live updates

- Covers are requested only by drawn entries, because only they have an `<img>`. `loading="lazy"` stays.
- The failed-cover state becomes React state keyed by the cover's address, so a replaced cover is tried again and a failure never outlives its address (FR-039).
- `Row` and `Tile` are memoised and take `search` and the open album id as props, so a keystroke or a status change re-renders only entries whose props changed.
- No cover store is added (FR-042).
- Not done here: holding cover requests back during very fast scrolling. The measurement counts cover requests during the scripted scroll; if it shows requests piling up, that becomes an issue (see Deferred).

### Measurement

[benchmark.md](./contracts/benchmark.md) is the contract; `scripts/bench/README.md` the procedure.

- **Fixture**: `gen_bench_library.py` writes 10,000 album folders (400 artists × 25 albums, zero-padded names so every sort order is fixed), each with one very short generated FLAC; eight in ten with an embedded cover, one with a `cover.jpg`, one without artwork. It writes to `work/bench/library` (ignored by git), and its digest is committed.
- **Probe**: one script, identical for every version measured, using only what both versions have: `[data-album-id]` links, the search field, the `GET /api/albums` request, the scrolling ancestor of the first entry. It records the time from "collection available" to "first entries painted", the largest number of entries in the page, frame intervals during a fixed scripted scroll from the first album to the last and back, cover requests started and finished, and 100 search-to-paint times from a fixed list of queries.
- **Runner**: `run_library_bench.py` takes two prepared release builds (baseline and candidate: the desktop binary and its `frontend/dist`), copies each `dist` beside the probe, and for each version × view × cover state launches the app five times on a fresh copy of a scanned config dir, at 1280 × 860, offline. It samples the memory of the app's processes from outside while the probe runs (on macOS the webview's processes are not children of the app; the contract says how they are attributed).
- **Cover states and the webview's storage**: the storage lies outside the config dir, is shared with an installed Musaic and is never deleted; it is keyed by address, port included. "Unprepared" is a `--port` no launch of either version or view used before, with the thumbnail folder removed; "prepared" is the next launch of the same version and view on that port. A launch that finds the app's stored keys under a supposedly new port is invalid and repeated on another port. Raw samples go to `specs/010-virtualized-album-list/evidence/bench/<run>/samples.jsonl` with an `environment.json`.
- **Baseline**: the last commit before the first change to Library code, which is the harness commit of slice 1. The evidence includes the diff between `main` and that commit to show the UI is unmodified.
- **Native and browser** are separate result sets with separate labels. The browser set is optional diagnostics. Platforms not measured are listed.
- **CI** runs none of it. The automated tests assert counts and identities only.

## Slices

Each slice leaves `cargo test --workspace`, clippy, fmt, lint, both typechecks, Vitest and the build green.

| # | Slice | Contains | Requirements |
| --- | --- | --- | --- |
| 0 | Gate | Spec 009 is on `main`; merge `main`; re-check the anchor table; correct this plan and the contracts where the merged code differs | all |
| 1 | Harness and baseline | `scripts/bench/` (generator with its digest, probe, runner, summariser, README); the selftest control and its tests (DECISION-1); `docs/desktop.md`; the baseline measured at this commit and its raw samples committed under `evidence/bench/` | FR-044–FR-051, FR-053 |
| 2 | The range, as numbers | `lib/virtualRange.ts`, `lib/placeMarker.ts`, `lib/listGeometry.ts`, `test/layout.ts`, `test/albums.ts`, with tests for 0, 1, few, 1,000 and 10,000 entries, every column count, partial last rows, the pinned entry, clamping. Nothing in the UI uses them yet | FR-001–FR-004, FR-012, FR-013, FR-020, FR-021 |
| 3 | Rows draw a window | One height for every row and row placeholder first (FR-041); `VirtualAlbums` with list semantics, the pinned focused entry, reveal by id and Tab / Shift+Tab continuity; `AlbumList` on it; `panelFocus.ts` and the four hand-offs in `Library.tsx` through reveal; failing test first: `pages/libraryLarge.test.tsx` counts drawn entries for 10,000 and 1,000 albums in rows | FR-001–FR-011, FR-024–FR-026, FR-028–FR-030, FR-032, FR-033, FR-041 (rows) |
| 4 | Tiles draw a window | One height for every tile and tile placeholder first (FR-041); `TileGrid` on `VirtualAlbums`: automatic and fixed columns, partial last row, placeholders; the same failing test for tiles | FR-001–FR-011, FR-015, FR-041 (tiles) |
| 5 | Keeping one's place | The marker re-applied on width, window height, columns, entry height and results changes; the remembered position names an album; reset on search, collection and sort; clamp when the results shrink; the covered list; `pages/libraryPlace.test.tsx` | FR-012–FR-023 |
| 6 | Keyboard and focus | Home, End, Page Up, Page Down; F6 with an entry not drawn; the focused album leaving the results; entering the list from outside; the ways out of the list and their listing in the Keyboard Shortcuts dialog; `pages/libraryKeyboard.test.tsx` (album 10,000 and back, album 9,500 by keyboard and by link, leaving the list from album 5,000, in both views) | FR-026–FR-036 |
| 7 | Covers and live updates | Failed-cover state by address; memoised entries (the uniform heights of FR-041 were made in slices 3 and 4); `pages/libraryCovers.test.tsx` (delayed cover, missing artwork, replaced cover, a status badge changing while scrolling, focus kept, request trace: cover reads only) | FR-037–FR-043 |
| 8 | Evidence | The candidate measured with the slice-1 harness; `evidence/bench/summary.md` with medians, spread, p95, the environment and the platforms not measured; any regression investigated; the real-app pass at both sizes with keyboard and enlarged text; `evidence/checks.md` with what was not verified; `scripts/mac-checks/30-spec-010-virtualized-list.sh`; `CLAUDE.md`, `CHANGELOG.md`; deferred work filed as issues | FR-046–FR-052, FR-058, FR-059, SC-001–SC-011 |

Slice 1 comes before any Library change because its commit is the baseline. Slice 3 carries reveal and Tab continuity so that no slice leaves the rows view without a way to return focus or to travel past the drawn range. Slices 3 to 7 share `VirtualAlbums.tsx` and `Library.tsx` and are done in order. The branch is merged as a whole; between slices 3 and 5 a resize can lose the place, which is why they are not released separately.

## Testing approach

- **Failing first.** Slices 3 and 4 start with the count test: 10,000 albums, a fake window of 1280 × 860 (and 720 × 480), drawn album links counted with `querySelectorAll("[data-album-id]").length`. On the code before the change it finds 10,000 and fails. It never asserts that 10,000 links exist.
- **Deterministic geometry.** jsdom lays nothing out. `test/layout.ts` installs: a `ResizeObserver` stand-in that reports sizes the test sets; `clientHeight` / `clientWidth` for the scrolling element; a fixed entry height per view and layout; a column count for the tiles (as the resolved grid template would give). All of it enters the app through `lib/listGeometry.ts`. A scroll is `element.scrollTop = n` plus a `scroll` event, and a frame is advanced with fake timers for `requestAnimationFrame`. With these, the drawn range for a given offset is an exact set of ids.
- **1,000 against 10,000.** The same window and the same scroll offset (one both collections have) must give the same count for both. Away from the ends the count is exactly the number of [drawn-range.md](./contracts/drawn-range.md); at the ends it is the smaller number the clamped margin gives; plus one when an entry outside the range holds focus. The pure tests step the offset through the whole list and reveal every index, which is how "at every moment of a scroll" and "every album reachable" are shown without drawing 10,000 entries.
- **Small collections.** 0, 1, and fewer than fit: every album drawn, no scroll range, the empty states unchanged. The existing tests (`libraryFlow`, `albumPanel`, `albumListLayout`, `firstRun`) run with their few albums and without the fake layout, through the first-batch rule.
- **Journeys** (`libraryPlace`, `libraryKeyboard`), each in rows and in tiles: to album 10,000 and back to the first; album 9,500 opened with Enter and by `/library/<id>`; the panel docked, the row narrowed until the panel covers, widened again; columns changed from automatic to 3 and to 7; the panel closed. After each step: the expected album id is drawn, the scroll offset equals the computed one, and `document.activeElement` is the expected link.
- **Results changes**: a search matching only the last album, then cleared; a collection and a search together; each sort order; a scan `album` event that sorts before the marker; a snapshot replacement that removes the focused album.
- **Covers**: `fetch` is not how images load, so the test inspects the `src` of drawn `<img>` elements and fires `load` and `error` on them by hand, in an order that would mis-assign under slot reuse.
- **Requests**: every `fetch` URL and `EventSource` URL is recorded during a scroll through the collection; nothing but the requests present before scrolling may appear.
- **Rust**: the selftest control answers 403 without the cookie, the app's own Origin or `POST`; 404 without `--selftest-report`, before the body is read; 413 over the cap; 400 for a body that is not a JSON object; and writes one event per accepted body.
- **Real app**: a scratch config dir, memory secrets, offline, the generated collection, at 720 × 480 and 1280 × 860, keyboard only, with enlarged text. See [quickstart.md](./quickstart.md). What cannot be verified in the environment at hand goes into `evidence/checks.md` as not verified, and what needs a Mac into the Mac check file.

## Deferred (each becomes a GitHub issue during implementation, none an inline TODO)

- Arrow-key movement inside the list.
- Holding cover requests back during very fast scrolling, if the measurement shows them piling up.
- Merging scan results into the collection in batches: `useScanStream` rebuilds and re-sorts the whole list for every album a scan reports. Measured if it shows up; not changed here.
- Windowing for the other long lists (Review, the Activity panel).
- Native measurements on the platforms the evidence lists as not measured.
- Restoring the remembered position after a restart of the app.

## Complexity Tracking

No violations.
