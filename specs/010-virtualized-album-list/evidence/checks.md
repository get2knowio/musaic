# Evidence: spec 010

## T001: the gate (spec 009 merged)

`origin/main` is at `06fce11` ("Choose a music folder and browse without side
effects (spec 009)"), `specs/009-music-folder-browse/` is there, and the branch
already has `main` merged in (`f7109c8`). Each row of the plan's "Dependency on
spec 009" table against the merged code:

| Anchor | Result |
| --- | --- |
| `Library.tsx` `ScrollPersistedArea` | Present and labelled "Albums". The restore rule moved on since the plan: a saved 0 counts as saved; a complete list that is shorter than the saved position goes as far down as it can (two frames on); an album opened from another page does not save; coming back with an album open does not scroll to its tile (`keepScrollFor`). All four are kept. |
| `useScanStream.ts` | Seeds from `["albums-snapshot"]`, reads `/api/scan/follow`, never starts a scan. The first `GET /api/albums` of a launch may be the Library's own read or the shared snapshot query (Sidebar), whichever answers first; both carry the whole list, so the probe marks the first completed one in both versions. |
| `panelFocus.ts` | `focusAlbumTileOrMain` falls back to `[data-library-list]`, then `<main>`. |
| `library-view-state.md` rules 2, 3, 4, 6 | As the plan says. `libraryFlow.test.tsx` as merged: see below. |
| `ScanStatus.tsx`, no `AcoustidPrompt` | `ScanStatus.tsx` replaced `FirstScanReport.tsx`; no `AcoustidPrompt` is left; the status sits above the scrolling element, outside what becomes inert. |
| `Library.tsx` empty states | `verified-empty` comes from the scan status; `EmptyFilter` unchanged; both are outside the list. |
| `useRememberedLibraryUrl.ts` | An album opened from another page is not saved; also exports `isRememberedLibraryUrl`. |
| `DetailSheet/index.tsx` | `data-panel-heading`, `takePanelFocusRequest`, the Escape handler and the covering-moves-focus effect are there. |
| Request recorder | `albumPanel.test.tsx` has a local recorder with an allow-list (`expectReadsOnly`); it is not a shared helper. T059 records in its own test in the same manner. |

`libraryFlow.test.tsx` as merged:

- At most 4 albums in any test: within the first batch.
- No assertion that the code wrote a bare number. One test presets the stored
  value `"300"` and asserts it is not overwritten while the list is empty, which
  holds with the new record (nothing is written then).
- **One dependency the plan did not list**: "coming back with an album open …"
  spies on `Element.prototype.scrollIntoView` and expects it to be called when an
  album is opened from another page. jsdom has no layout, so this runs on the
  "geometry not known" path. A reveal there computes and sets no offset (N5), but
  asks the browser to bring the drawn entry into view with
  `scrollIntoView({ block: "nearest" })`, so the test passes unchanged.

Neither stop condition holds. "Findings from the code" were re-read: they still
hold (`Row` and `Tile` call the router hooks; four places query the DOM for an
entry; no list semantics; no key handling).

## T002 / T003: the starting point (branch merged, otherwise untouched)

Linux container, run as root. Gate commands, as repeated at every checkpoint:
in `frontend/` `npm run lint`, `typecheck`, `typecheck:test`, `test`, `build`;
in `rust/` `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
and `cargo test` (run per group of crates, `--skip unwritable_config_dir_exits_1`,
which hangs as root).

| Command | Result |
| --- | --- |
| lint | 0 errors, 38 warnings |
| typecheck, typecheck:test, build | clean |
| `npm test` | 936 passed |
| fmt, clippy, `catalog --check` | clean |
| `cargo test`, all 22 crates | 1960 passed, 17 failed, 7 ignored |
| `ops_boundary`, `thin_handlers`, `operations_inventory`, `ops_all_groups` | green |

The 17 failures are the ones that happen only as root (a file made unreadable or
read-only stays writable): `a_failing_rotation_keeps_logging_to_the_file`,
`an_unwritable_config_dir_leaves_the_console_and_never_fails`,
`bpm_all_readonly_still_publishes`, `bpm_readonly_file`,
`cover_sidecar_write_failure_logs`, `failed_rename_batch_logs_error`,
`failed_staging_is_logged`, `failure_after_dir_rename_reports_the_rename`,
`fsutil::tests::source_that_cannot_be_removed_leaves_no_copy`,
`http_bpm_all_readonly`, `http_bpm_readonly_file`, `one_file_fails`,
`one_file_fails_grows`, `read_only_file_and_directory_combinations`,
`rg_readonly_file_counted_once`, `sidecar_write_failure_is_logged`,
`trash_keeps_the_source_when_no_name_can_be_claimed`.

## T016: nothing in CI or the tests runs `scripts/bench`

Searched `.github/`, `frontend/src`, `frontend/package.json`, the Vite/Vitest
configs and `rust/crates` for `scripts/bench`: the only mentions are comments in
`musaic-desktop` naming the harness as the reason for the `bench-sample`
control. No workflow, test or build step runs a file under `scripts/bench`, and
no file there compares a duration with a limit (`summarize.py` flags only counts
and reached ids).

## T017: the baseline

The baseline build is HEAD `f7109c8` (the branch with `main` merged) plus the
harness changes of slice 1, built while `frontend/` was untouched
(`git diff --stat HEAD -- frontend/` and `git diff --stat origin/main...HEAD -- frontend/`
both empty). The implementing run does not commit (the parent session owns git),
so the baseline has no commit of its own: the release binaries and `dist` are
kept under `work/bench/builds/baseline/` until the measurement is written.

Gate at that point: `cargo fmt --all --check`, `cargo clippy --workspace
--all-targets -- -D warnings` and `musaic-cli catalog --check` clean; the tests
of `musaic-desktop`, `musaic-api` and `musaic-app` 760 passed, 9 failed, all nine
in the list of tests that fail as root on untouched code; boundary tests
unchanged and green; frontend unchanged (936 tests).

## Frontend checkpoints (T027, T038, T043, T050, T056, T062)

The gate commands were run once on the finished frontend, not after each slice
(targeted tests were run along the way).

| Command | Result |
| --- | --- |
| lint | 0 errors, 38 warnings (as before the change) |
| typecheck, typecheck:test, build | clean |
| `npm test` | 1131 passed, 86 files (before: 936) |

`pages/libraryFlow.test.tsx` and `pages/albumPanel.test.tsx` pass unchanged.

Seen failing first: the count test (`libraryLarge.test.tsx`, "expected 1000 to
be 26"), the selftest control's tests, the shortcuts dialog test, the two
tests added for defects found in the real UI (below). The tests of
`libraryPlace`, `libraryKeyboard`, `libraryCovers` and `tileHeight` were written
after the implementation; run afterwards against the earlier components,
`libraryPlace` failed 22 of 22, `libraryCovers` 12 of 16, `tileHeight` 6 of 6,
and the two `libraryKeyboard` tests tried failed (the whole file did not finish
there in the time allowed).

## T068: the real UI

Chromium (Playwright) against `musaic-api` with the built UI, a scratch config
directory holding the scanned 10,000-album collection, memory secrets, network
offline; keyboard driven by script, at 1280 × 860 and 720 × 480, rows and tiles.
The scan an app start runs was answered as already done in these runs.

Verified in all four:

- Tab into the list; End is 10,000 of 10,000, Home 1; Page Down and Page Up
  move by a window; 60 × Tab and 60 × Shift+Tab move by one album, always in view.
- Album 9,500: Enter focuses the panel's heading, Escape returns to the entry in
  view; F6 goes to the entry and back where the panel is docked. Where the panel
  covers the list, F6 stays in the panel.
- `/`, End then Tab, Home then Shift+Tab leave the list. With no panel open
  nothing follows the list in the page, so End then Tab leaves the page.
- Switching rows and tiles returns each view to its place; a one-result search
  is at the start, and clearing it goes to the start (or to the open album).
- Root font size 16, 20 and 24 px: one entry height and one row pitch each, with
  and without artwork; no horizontal scroll; last album reachable.
- Tile columns 3, 7 and automatic keep the album in view (1280 wide; the column
  control is hidden at 720).
- No page error. The only requests that were not GETs were the three
  `PUT /api/ui-prefs` of the column changes.
- 0, 1 and 3 albums, both sizes and views: empty state as before; no scroll
  range beyond the window at 1280 × 860; End, Page Down, Enter, Escape work.

Found and fixed here, each with a test: a window made shorter left the held
album below it; a place reached with Home, End, Page Up, Page Down or Tab by the
list itself was not remembered.

Not verified:

- Enlarged text was made with the root font size, not the browser's zoom.
- The position and set size of an entry are in the DOM (`aria-posinset`,
  `aria-setsize`); Chromium's accessibility tree as read through the debugging
  protocol did not list them. No screen reader was run.
- Badges were not produced in the real UI (no research requests); their equal
  height is covered by `albumListLayout.test.tsx` and `tileHeight.test.tsx` only,
  which compare classes, not measured pixels.
- The desktop window itself by hand, WebKit's Tab behaviour on macOS, scrolling
  smoothness: see `scripts/mac-checks/30-spec-010-virtualized-list.sh`.

## T069: on the final diff

No workflow, test or build step runs a file under `scripts/bench` (mentions are
comments). No test requires 10,000 entries to exist at once. The UI adds no
store of covers: only a set of cover addresses that failed to load. 
`docs/operations.md`, `rust/testdata/golden/`, `frontend/package.json` and
`.github/` are unchanged against `main`.

## T070: deferred work filed

- #419 arrow keys in the list
- #420 scan results in batches (with the start-up scan finding)
- #421 windowing for Review and the Activity panel
- #422 native measurements on platforms not measured
- #423 keeping the position after a restart
- #424 search dropping typed characters on a large collection (found while
  checking the real UI; present before this change too)

## The measurement (T018, T066, T067)

Results in `bench/summary.md` and `bench/notes.md`. Candidate: five launches per
view and cover state. Baseline: five per cover state in rows, **one** per cover
state in tiles (26 to 30 minutes each), so T018 and T067 stay open.

## T072: final gates on the whole tree

| Command | Result |
| --- | --- |
| frontend lint | 0 errors, 38 warnings |
| typecheck, typecheck:test, build | clean |
| `npm test` | 1131 passed |
| `cargo fmt --all --check`, clippy `-D warnings`, `catalog --check` | clean |
| `cargo test`, all 22 crates | 1968 passed, 17 failed (the root-only names above, no other), 7 ignored |
| desktop boot test (`--ignored`, `xvfb-run`, under a subreaper) | 2 passed |
| `scripts/bench` unit tests | 7 passed |

Boundary tests unchanged and green; `docs/operations.md`, `rust/testdata/golden/`
and `frontend/package.json` untouched.

## Review of the implementation

Fixes made after the sections above were written; each has a test that failed
first. The measurement was not repeated (see `bench/notes.md`).

| Command | Result |
| --- | --- |
| frontend lint | 0 errors, 38 warnings |
| typecheck, typecheck:test, build | clean |
| `npm test` | 1158 passed |
| `cargo fmt --all --check`, clippy `-D warnings` | clean |
| `cargo test -p musaic-desktop` | passed |
| `cargo test --workspace` (as root) | 1967 passed, 18 failed, 7 ignored: the 17 that need a file root cannot write, and `remove_album_refuses_while_a_scan_runs`, which could cancel its scan before the scan was held; the test now waits for that and passes |
| desktop boot test | unreliable on this machine: failed five runs of five at "child … survived" during the review, then passed three of three in the final run. The test looks for the webview's helper process at once, and it was seen to end about 20 ms after the app; the check is older than this change. With a half-second wait before that line it passed twice in a row; the wait was not kept. |
| `scripts/bench` unit tests | 13 passed |

Seen in Chromium with 10,000 stand-in albums, at 1280 × 860 and 720 × 480, rows
and tiles: one entry height per view with and without artwork, year and the
"Folder missing" marking; a directly linked album under a covering panel is in
view and focused after Escape (720 × 480); an album low in the window stays in
view when the window gets shorter, and on return from Review to a shorter window.
