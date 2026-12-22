# Research: Browse a 10,000-album collection without losing one's place

Each entry: what was decided, why, and what else was considered. Code references are to the worktree at `main` (`83ba836`) unless spec 009 is named.

## R1. Hand-rolled windowing or a library

**Decision**: hand-rolled, in two pure modules and one component. No runtime dependency is added.

**Rationale**:

| Criterion | Hand-rolled | `@tanstack/react-virtual` (the closest fit; `react-window` and `react-virtuoso` compare similarly) |
| --- | --- | --- |
| What this feature needs from it | Uniform entries: one height per view at a given width and text size (all text is truncated). The range is one division and one multiplication. | Built for the general case (unknown and varying sizes, measured per item). That machinery is unused here. |
| Grid | Tiles are rows of N equal columns; the page's own CSS grid lays out the drawn tiles. The automatic column count is read from the grid's resolved template. | Virtualises one axis; a grid is done by virtualising rows and laying out columns by hand, or with "lanes", which place items like a masonry layout and do not fit a row-major grid with a tab order. The column count must still be derived by us. |
| Variable heights | Not needed. Enlarged text and the stacked layout change the height of all entries of a view together; one measured sample covers it. | Supported, with per-item measurement and scroll corrections that we would have to keep from fighting our own place marker. |
| Accessibility | None comes from any library: list roles, position and set size, the focused entry staying in the page, Tab continuing past the drawn range, focus return by album id. All of it is written here either way. | Same. The library gives indexes and offsets only. |
| Place keeping | Ours either way: the marker is an album id, re-applied after width, columns, height and results changes. | The library offers "scroll to index" and its own adjustments on size change; anchoring to an id across a column change is still ours, layered on top of its state. |
| Size | About 250 lines of our own code, all of it covered by pure tests. | A small package (a framework adapter over a core package, both dependency-free), plus the same 150 or so lines of ours for the points above. Its exact shipped size was not measured for this plan. |
| Maintenance | Ours; the mathematics does not change with React versions. | Maintained by the team behind TanStack Query, which the app already uses; a second package to keep in step with React majors and to list in the notices. |
| Testing in jsdom | The range is a pure function; layout enters through one module that tests replace. | Needs the same layout stubs (element sizes, `ResizeObserver`), applied to the library's internals instead of our own module. |

The library would take over the easy fifth of the work and leave the hard part where it is, while adding state we do not control next to the place marker. The project's instruction is to prefer a small, accessible implementation and to justify any dependency; this one cannot be justified.

**Alternatives considered**: `@tanstack/react-virtual` (above). `react-window`: fixed-size lists and grids with its own scrolling element and absolute positioning, which conflicts with using the Library's existing scrolling element and its CSS grid. `react-virtuoso`: larger, with its own scroller and grouping features not needed. CSS `content-visibility: auto` on every entry: all 10,000 entries would still exist in the page, which the spec forbids (FR-005), and the cost of creating them is the cost being removed.

**No owner decision needed**: no dependency is added, so there is no blast radius to weigh. If the owner prefers the library, the change is confined to `VirtualAlbums.tsx` and `virtualRange.ts`.

## R2. Where the window scrolls

**Decision**: the Library's existing scrolling element (`ScrollPersistedArea` in `pages/Library.tsx`), not a new one.

**Rationale**: it already carries the scroll persistence, `inert` while the panel covers the row, `tabIndex=-1` as F6's and the fallback's target, and (after spec 009) the region's label and the restore-once rule. A second scroller inside it would split those responsibilities and break 009's tests. `VirtualAlbums` receives the element (a ref passed down from `Library.tsx`) and listens to its `scroll` events.

**Alternatives considered**: the window as scroller (the page is a fixed layout with an inner scrolling region, so the window does not scroll); a scroller owned by the component (above).

## R3. How the full height is represented

**Decision**: one container whose padding above and below the drawn rows makes up the height of the results. The drawn entries are ordinary children: rows in a block, tiles in the existing CSS grid.

**Rationale**: the browser's scrollbar then spans the results with no custom scrollbar, the tiles keep their `auto-fill` / `repeat(N)` template unchanged, and focus scrolling by the browser lands at true offsets. The largest height is about 3,334 rows of tiles at three columns, under a million pixels, far below any browser's element-size limit.

**Alternatives considered**: absolutely positioned entries with a transform per row (more style work per entry, and the grid template would have to be reimplemented); a spacer element before and after (equivalent, two more elements; padding is simpler and keeps the list element's children all list items).

## R4. Entry height and column count

**Decision**: measured, not assumed. The entry height is read from the first drawn entry and observed with `ResizeObserver`; the automatic column count is the number of tracks in the grid's resolved `grid-template-columns`; a fixed count comes from `useTileColumns()`. All three reads live in `lib/listGeometry.ts`.

**Rationale**: enlarged text, browser zoom, the stacked layout (`listLayout` switches below 460 px) and the tile width all change the height. Constants would be wrong in exactly the cases the spec lists. Reading the resolved template gives the count the browser really used, including the effect of `--tile-min` and the gap, without duplicating that arithmetic.

**Before the first measurement**: a fixed first batch is drawn (what fits an 860 px window with default sizes), then corrected in the same frame by a layout effect. In jsdom without the fake layout this batch is all that is ever drawn, which keeps the existing few-album tests valid.

**Alternatives considered**: computing columns from the width and the CSS variable (duplicates the browser's rule and breaks if the token changes); estimated heights corrected per entry (the general case, not needed).

## R5. The focused entry

**Decision**: while an album entry holds focus, it stays drawn. When it lies outside the range it is rendered before or after the range in page order and positioned at its true offset.

**Rationale**: removing the focused element makes the browser drop focus to `<body>`, which the spec and spec 009 forbid. Keeping it costs one entry, which the limit counts (FR-003). Its true position means a later "scroll into view" by the browser or by us lands correctly, and its page order makes Tab from the first or last album leave the list in the right direction.

**Alternatives considered**: moving focus to the list region when the focused entry scrolls away (the collector loses the album they were on); `aria-activedescendant` with focus on the container (changes the entries from links into options of a composite widget, against "preserve link semantics").

## R6. Keyboard travel

**Decision**: Tab and Shift+Tab are handled on a focused album link: the neighbour is taken from the results' order, revealed and focused. Home, End, Page Up and Page Down are added on a focused link. No arrow keys.

**Rationale**: today the list is a run of links in Tab order; that is the semantics to preserve. With a window, the browser's own Tab would stop at the edge of the drawn range or jump from a pinned entry to an unrelated one, so the neighbour has to come from the results. Handling every Tab the same way (not only at the edge) gives one code path and one test. Home, End and the Page keys make album 10,000 reachable without 10,000 key presses; they act only when a link has focus, so the browser's scrolling keys keep working when focus is on the region itself. Arrow keys would suggest a grid widget, which these links are not; they are left as separate work.

**macOS, and the way out**: WebKit on macOS skips links on plain Tab unless the system's keyboard navigation is on, and reaches them with Option+Tab. The page cannot read that setting. The handler therefore treats Tab and Option+Tab alike on a focused link, on every platform: one behaviour, one test. The cost is that a collector on a Mac with the setting off, whose focus was put on an album link by Home, End, closing the panel or F6, moves album by album on plain Tab where WebKit itself would have skipped every link. That is the clarified behaviour, so the way out is made explicit instead: `/` (search field), End then Tab, Home then Shift+Tab, and F6 with a docked panel; none of them is intercepted, each is tested, and all are listed in the Keyboard Shortcuts dialog (`contracts/keyboard-focus.md`). Leaving plain Tab to the browser on macOS only was rejected: it would need a platform sniff, would make the tests platform-dependent, and would break travel for the collectors who turned keyboard navigation on.

**Alternatives considered**: a roving tab stop (one Tab stop for the whole list, arrows inside): a change of interaction model the spec did not ask for and that screen-reader users in browse mode would not benefit from; leaving Tab to the browser and relying on the margin (works for slow travel inside the range, fails for a pinned entry and at the range's edge when the scroll has not caught up).

## R7. List semantics, position and size

**Decision**: `role="list"` on the container, `role="listitem"` with `aria-posinset` and `aria-setsize` on each entry's wrapper, the link inside unchanged.

**Rationale**: `aria-setsize` and `aria-posinset` are defined for list items and exist for exactly this case: the set in the page is a part of a larger set. Today the entries have no list semantics at all, so this is new information for assistive technology, not a preserved one. How VoiceOver in WKWebView speaks it is one of the Mac checks.

**Alternatives considered**: `role="grid"` with `aria-rowcount` (implies arrow-key navigation and cells; heavier and a different widget); a visually hidden "9,500 of 10,000" text in each link (duplicates what the attributes say and is read twice where they are supported).

## R8. The place marker and the remembered position

**Decision**: the marker is an album id plus its offset from the top of the window (spec FR-013). It is re-applied in a layout effect after any change that is not the collector's own change of search, collection or sort. The remembered position per view is `{ id, offset, top }` under the existing `sessionStorage` key.

**Rationale**: a pixel offset means a different album as soon as the columns, the entry height or the results change; an id does not. `top` is kept as the fallback for when the album has left the results, and so that a value written by the code before this change (a bare number) still restores. Applying before paint avoids a visible jump.

**Alternatives considered**: CSS scroll anchoring (`overflow-anchor`): it works on real elements near the window's edge, which this design removes and re-creates, and WebKit's support differs from Chromium's; storing only an index (shifts when a scan inserts albums above).

## R9. Changes of the results: who asked

**Decision**: compare the triple (`q`, `filter`, `sort`) between renders. When it changed, the collector asked: go to the start, or reveal the open album if it is among the results. When it did not change but the results did, keep the marker.

**Rationale**: the address is the single source of the collector's choice (`Library.tsx` reads all three from `useSearchParams`), so the comparison needs no new state. A scan, a snapshot refresh and a removal never touch the address.

## R10. Covers

**Decision**: no cover store and no request scheduling. Entries keyed by album id; the failure state keyed by the cover's address; `loading="lazy"` kept.

**Rationale**: only drawn entries have an `<img>`, so "near the window only" follows from the drawn range. The address already changes when the cover changes (`?v=<dir_mtime>` after `AlbumCoverChanged` refreshes the snapshot), and the server sends cache headers, so the webview's cache is the bounded store the spec allows. Mis-assignment can only come from reusing an element for another album or from element-level state that outlives its album; keys by id and state by address remove both. Today's `style.display = "none"` on error is such element-level state and is replaced.

**Alternatives considered**: an in-memory cache of decoded images (needs a bound and invalidation, duplicates the webview's cache); delaying `src` until scrolling pauses (hides covers the cache could show at once; kept as possible follow-up if the measurement shows request pile-up, see the plan's Deferred).

## R11. Deterministic geometry in jsdom

**Decision**: a test helper, `src/test/layout.ts`, that installs a fake layout: sizes for the scrolling element, one entry height per view and layout, a column count, and a `ResizeObserver` stand-in the test can fire. The app reads layout only through `lib/listGeometry.ts`, which the helper feeds. Scrolling is `scrollTop = n` and a `scroll` event; frames are advanced with fake timers.

**Rationale**: jsdom reports zero for every size and never lays out, so without this the drawn range cannot be asserted. One read path means one place to fake. The repository already uses a `FakeResizeObserver` in two test files; the helper generalises it. The pure tests of `virtualRange.ts` need none of it and carry the 10,000-album arithmetic.

**Alternatives considered**: a real browser in CI (a new test runner and a browser download for one feature; the constitution asks for deterministic tests on the existing suite); mocking the whole component (would test the mock).

## R12. The benchmark's baseline

**Decision**: the baseline is the commit that adds the harness and nothing else (slice 1). Its Library code is byte-identical to `main`; the evidence includes the diff between `main` and that commit.

**Rationale**: both versions must be measured identically. A probe served through `--frontend-dir` needs no change to the UI of either version. Only the way samples leave the desktop window needs the shell's help (plan DECISION-1: the selftest control `bench-sample`). Putting that help in the first commit makes "the parent revision of the change" and "a version the harness can measure" the same commit.

**What makes the comparison valid**: the baseline draws all 10,000 albums, as `main` does. No cap, no partial list (spec FR-051).

## R13. The benchmark's fixture

**Decision**: a generator, `scripts/bench/gen_bench_library.py`, in the manner of `rust/testdata/synthetic-library/gen_fixture_library.py` (seeded data, pinned tool versions, fixed modification times, a digest). 10,000 folders named `Artist NNN - Album NNNNN [FLAC]`, each with one very short FLAC; artwork embedded in eight of ten, a `cover.jpg` in one, none in one. It is generated into `work/bench/library`, scanned once into a config dir that the runner copies for every launch, and deleted when the evidence is written.

**Rationale**: the app must really scan it, serve its covers and build thumbnails, so real files are needed; a hand-written database would bypass the scanner and be marked unreachable or Missing at the first scan. One short track per album keeps it to a few hundred megabytes. Zero-padded names fix every sort order. The Vitest tests do not need files: they use `makeAlbums(n)` (`src/test/albums.ts`), which builds the same ordered names in memory.

**To verify in slice 1**: that the scan prepares thumbnails for the whole fixture (the scan service has a thumbnail pool), so that "covers not prepared" can be produced by removing `<config>/thumbs` and starting on a loopback port not used before (the webview's cache is keyed by address), and "covers prepared" by a second run on the same port without removing them. If the scan does not prepare them, the first pass of the runner does.

**Read in the code**: the desktop binary takes `--port N` (`musaic-desktop/src/options.rs`; default 0, an ephemeral port). The window is built without a data directory of its own, so the platform keeps the webview's storage under the app identifier `io.get2know.musaic` (`tauri.conf.json`; the folders are listed in `docs/desktop.md`, "Data locations"), outside the config dir and shared with an installed Musaic. It is never deleted. Besides the HTTP cache it holds the page's local storage, where the UI keeps choices such as a fixed tile column count, keyed by address like the cache. Hence the two rules of the contract: a port of its own for every unprepared launch, across versions and views, and a launch that finds stored keys under a supposedly new port is invalid. A run with `--selftest-report` does not register the window-state plugin (`window_state.rs`), so the native window always opens at 1280 × 860.

## R14. What is measured, and how

**Decision**: an in-page probe, `scripts/bench/probe.js`, identical for every version.

| Measure | How |
| --- | --- |
| Collection available → first albums visible | The probe wraps `fetch`; the mark is set when the body of the first `GET /api/albums` has been read. The end is two animation frames after the first `[data-album-id]` element appears (a mutation observer). |
| Largest number of entries drawn | `querySelectorAll("[data-album-id]").length`, sampled every frame during the run; the maximum. |
| Frame times while scrolling | The probe finds the scrolling ancestor of the first entry and moves it by a fixed step per frame from the first album to the last and back; it records every interval between frames. |
| Search-to-paint | 100 edits from a fixed list of queries, applied to the search field the way typing does; the time from the input event to two frames after the list's next change. The 95th percentile is reported. |
| Cover requests | Resource-timing entries for `/api/albums/*/cover`, started and finished, during the scripted scroll. |
| Highest memory | Sampled from outside by the runner: the resident memory of the app's process and its webview processes, every 100 ms, the maximum. On macOS the webview's processes are started by the system and are not children of the app, so they are attributed as the contract says, or the measure is reported as not measured there. In the browser diagnostics, also the browser's own heap figures. |

**Rationale**: every hook the probe uses exists in both versions (`data-album-id` on `main`'s `Tile.tsx` and `AlbumList.tsx`; the search field in `FilterBar.tsx`; the snapshot request). Frame intervals from `requestAnimationFrame` are available in every webview; they are coarse under software rendering, which the report must say when it applies. Memory inside the page is not exposed by WebKit, hence the outside sampling.

**Native and browser**: native means the Tauri shell's own window (WKWebView, WebView2 or WebKitGTK), started as a release build. Browser means a Chromium-family browser against the release `musaic-api` serving the same `dist` (`MUSAIC_FRONTEND_DIR`), with the same probe injected by the automation. The two sets are stored in separate directories and summarised in separate tables. A native run on Linux under a virtual display with software rendering is labelled as such; its frame times say little about a real display.

**CI**: none of this runs there. No test compares a duration with a number.

## R15. What only a Mac can show

**Decision**: `scripts/mac-checks/30-spec-010-virtualized-list.sh`, with:

- auto: the runner against the two release builds on the Mac (WKWebView), writing its samples to the evidence directory;
- manual: VoiceOver reads a focused entry as a link with its position and the size of the results ("9,500 of 10,000"); Option+Tab (or Tab with full keyboard access) travels past the drawn range in both directions; with keyboard navigation off and on, `/`, End then Tab, Home then Shift+Tab and F6 each leave the list from a deep album; Home, End, Page Up and Page Down; focus returns to the album after Escape; the place holds when the panel docks and the window is resized; enlarged text at 720 × 480 and 1280 × 860; fast scrollbar dragging shows no wrong cover.

**Rationale**: WKWebView's focus rules for links, VoiceOver's reading of set size, and the frame times of the Mac's compositor cannot be observed from Linux or from a browser.

## R16. Effects on spec 009's behaviour

**Decision**: 009's contract tests stay as they are and must pass; where this plan changes a mechanism under them (what the scrolling element stores, how an entry is found), the observable result is the same.

- Scroll equal after closing: with a window of the same size and the same results, restoring by id and offset gives the same `scrollTop` as before opening.
- Without a layout (spec 009's tests run in jsdom without the fake layout) the geometry stays unknown: the first batch is drawn, `top` is stored and restored as it is, no marker is re-applied and a reveal sets no scroll offset. The gate checks that those tests render no more albums than the first batch and do not read the stored value's format.
- Restore once the list has content: the list's height is known as soon as the number of results and the entry height are known, which is earlier than "all entries drawn".
- An update that changes nothing moves nothing: the marker is re-applied only when the computed offset differs.
