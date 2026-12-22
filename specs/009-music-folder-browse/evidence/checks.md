# Evidence: spec 009

## Gate (T001)

The owner decided on 2026-12-22 not to wait for spec 008 (PR #405) to reach `main`; it
waits only on a macOS CI runner. Its branch was merged into this branch instead (merge
commit `9253ef6`). `main` was not merged again and nothing was waited for. Every row of
plan.md's "Dependency on spec 008" table was re-checked against the working tree:

| File | Result |
| --- | --- |
| `pages/Library.tsx` | `?finding=`, `closePanel` + `withoutFinding`, `focusFindingId`, `ScrollPersistedArea` (`mm.library.scroll.<view>`), the three page states, `FirstScanReport` and `AcoustidPrompt` above the grid: all present |
| `hooks/useRememberedLibraryUrl.ts`, `lib/libraryLinks.ts`, `lib/reviewLinks.ts` | present as described |
| `lib/fixConsequences.ts`, `lib/reviewScope.ts` | present |
| `components/DetailSheet/index.tsx` | props, section order and `useAlbumResolution(album.id)` on render: as described; no anchor moved |
| `FindingsSection`, `HintDialog`, `CoverUploadDialog`, `MyTagsSection`, `pages/libraryFlow.test.tsx` | present |

No task needed adjusting.

## Baseline (T002, T003), before any change for this spec

Prerequisites were already in place (frontend built, `node_modules` installed, synthetic
library generated).

- Rust, `cargo test --workspace` (run by the parent session on this container, as root):
  1943 passed, 17 failed, 7 ignored. The 17 need a read-only file or directory, which
  root ignores; `unwritable_config_dir_exits_1` hangs and is skipped.
- Frontend, `npm test`: 792 passed in 67 files (re-run here).

## Boundary tests before any change (T004)

`ops_boundary`, `ops_all_groups`, `thin_handlers`, `operations_inventory`, `inventory`,
`stream_equivalence`: all pass.

## The six points (T005), confirmed against the code

1. Confirmed: `resolve_checked` publishes `AlbumMbAnchorSet`; `_resolver_invalidate` is
   album-scoped.
2. Confirmed: `library_ops::album_resolution` calls `resolve`, which drops the flag.
3. Confirmed: `ResolutionBadge.tsx` calls `useAlbumResolution` and retries it on click.
4. Confirmed: `scan_body` skips an unreadable found folder (`None => continue`) and a
   forced scan counts no Present row. The owner decided on 2026-12-22 that T012 is done
   in this spec.
5. Confirmed: `delete_album` checks only that the album is in the library.
6. Confirmed: `scan_body` imports the tag sidecar for rows the save inserts.

## Slice 1 checkpoint (T006 to T014)

Seen failing first: the three folder-goes-away cases of `ops_scan.rs` (after discovery,
rescan with the folder gone, rescan with it emptied) and `scan_start_http.rs`.
The guard case (album folders moved out before an incremental scan) passed before the fix.

fmt, clippy `-D warnings`: clean. Rust workspace (run in three package sets): 1951 passed,
17 failed, 7 ignored; the 17 are the baseline read-only-as-root failures. Frontend: lint
0 errors, both typechecks clean, 792 passed in 67 files, build ok. The six tests of T004
pass.

`GET /api/scan/start` answers the `/api` JSON 404, not the 405 T006 names: every
POST-only route here does (the Python app's catch-all routing).

## Slice 2 checkpoint (T015 to T027)

Seen failing first: the four new or rewritten files (no `lib/scanSession`, no
`useStartupScan`). Frontend: lint 0 errors, both typechecks clean, 825 passed in 70 files,
build ok. `grep -rn "scan/stream" frontend/src` finds only tests asserting its absence, the
test fake that looks for it, and one comment in `lib/sse.ts` saying the UI does not open it.
No Rust file changed in this slice, so the Rust suite was not rerun here (it is rerun at
the end).

## Slice 3 checkpoint (T028 to T035)

Seen failing first: `scanStatus.test.ts` and `ScanStatus.test.tsx` (no module). Frontend:
lint 0 errors, both typechecks clean, 842 passed in 72 files, build ok. No Rust file
changed.

## Slice 4 checkpoint (T036 to T041)

Seen failing first: ten cases of `firstRun.test.tsx` and `libraryPathEntry.test.tsx`.
`ops_library.rs` gained two tests that pin existing behaviour (9 passed). This container
runs as root, so the unreadable-directory case of T037 is skipped by the test's own check
here; a missing path and a file are exercised. Frontend: lint 0 errors, both typechecks
clean, 845 passed in 72 files, build ok. The Rust workspace is rerun with slice 5.

## Slice 5 checkpoint (T055)

- `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace` (three package sets, skipping `unwritable_config_dir_exits_1`):
  1956 passed, 17 failed (the baseline 17, unchanged), 7 ignored.
- `cargo test -p musaic-services --test stored_resolution`: passed. The six tests of T004 passed.
- Frontend: lint 0 errors (36 warnings), `typecheck`, `typecheck:test`, `npm test`
  872 passed in 74 files, `npm run build`.
- Deliberate change declared in two replay harnesses, recorded files untouched: a resolution
  whose MusicBrainz request failed now says `"incomplete": true`
  (`golden_cases.rs`, `capture_replay.rs`).

## Slice 6 checkpoint (T062)

Frontend: `npm test` 884 passed in 75 files, lint 0 errors, both typechecks,
build. No Rust source changed since the slice 5 run, so the Rust commands were not repeated
here; they run again at the slice 7 checkpoint.

## Slice 7 checkpoint (T072)

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: 1958 passed, 17 failed (the baseline 17), 7 ignored.
- Frontend: lint 0 errors, both typechecks, `npm test` 911 passed in 77 files, build.
- Removal, measured: `musaic-db/tests/remove_album_records.rs` and
  `musaic-app/tests/ops_library.rs`. A removed album whose folder returns **keeps its My
  Tags** (from the file in the folder); the contract's first wording was corrected.

## Real app (T076, T077)

How it was run: the desktop shell and the native folder chooser cannot be driven in this
container, so `musaic-api` served the built UI (`--verification-memory-secrets --network
offline`, a scratch config directory, a copy of the synthetic library) and the
pre-installed Chromium drove it. Keys went through the keyboard; several controls were
reached by moving focus to them by script and then pressing Enter, so Tab order is shown
only where a step says Tab. No screen reader was available: the text each live region took
was logged instead. Enlarged text was emulated as browser zoom 200% (CSS viewport halved).

| quickstart step | 1280 × 860 | 720 × 480 |
|---|---|---|
| 1.1 first screen | pass (browser form: path field and Save; no chooser) | pass |
| 1.3 missing path | pass: refusal beside the field, text kept, no scan | pass |
| 1.5 choose library | pass: 13 albums, focus on the list | pass |
| 2.1 one start | pass: one `POST /api/scan/start`, no `/api/scan/stream` | pass |
| 2.3 lost contact | pass: state reads only, no start | pass |
| 2.4 cancel | pass | pass |
| 2.5 verified empty | pass | pass |
| 2.6 skipped name | pass: "1 item was skipped." | pass |
| 2.7 checking, then complete | pass after the fix below; no navigation by itself | pass |
| 3.1/3.2 folder moved, emptied | pass: "stopped without saving", none missing | pass |
| 3.2 moved while scanning | pass | pass |
| 3.3/3.4 restart away, return | pass: no start while away, one on Check again | pass |
| 3.5–3.7 one album missing | pass: notice, Check again, removal cancel by Enter/Cancel/Escape, return keeps My Tags | pass |
| 3.7 refused while scanning | pass | not run at this size |
| 4.1 ten albums | pass: focus to heading and back, only reads | pass |
| 4.2 order, 4.3 lookup offline, kept | pass | pass |
| 4.5 database unchanged | pass (after the fingerprint pool finished) | not run at this size |
| 5.2, 5.3, 5.5 keeping one's place | pass | pass |
| 5.4 panel covering the list | (not applicable) | pass |
| 6 sentences, focus, footer | pass (Backup sentence checked at 1280) | pass |

At 200%: 1280 × 860 passes the panel, lookup, focus and footer steps. 720 × 480 at 200% is
a 360 × 240 CSS viewport: the sidebar does not collapse, so the panel's footer button is
partly off screen to the right. The scan status is now capped in height, so the list keeps
112 px there and the footer is not covered.

Found by these runs and fixed (each with a test unless said):

- "Checks found nothing to review" was shown and announced right after a scan, read from
  findings cached before it. It now needs findings read after the checks reported.
- After removing an album, focus could end on the page body (the tile it returned to was
  removed a moment later). It now goes to the list.
- The empty-folder state said "Musaic looked through"; the contract says "Musaic read".
- At 720 × 480 with 200% text the status left the list no height; its height is capped
  (checked in the browser only; jsdom has no layout).

Announcements: after a scan the complete status changes as check results arrive (running,
16 items, 19 items), so it is announced more than once. Progress numbers are inside an
`aria-live="off"` span.

## Success criteria (T078)

| SC | Shown by |
|---|---|
| 001 | `firstRun.test.tsx`; step 1.5 |
| 002 | `scanSession.test.ts`, `useStartupScan.test.tsx`, `useScanStream.test.tsx`; steps 2.1, 2.3 |
| 003 | `browse_reads_only.rs`, `albumPanel.test.tsx` request trace; steps 4.1, 4.5 (10 albums in the app, not 100) |
| 004 | `ops_scan.rs` (T008); steps 3.1–3.3 |
| 005 | `libraryFlow.test.tsx`; step 5 (grid view; the rows view only in tests) |
| 006 | `scanStatus.test.ts`; steps 2.3–2.7, 3.2 (the failed status only in tests) |
| 007 | component tests; steps above, with the limits under "Not verified" |
| 008 | `actionEffects.test.ts`, `panelActions.test.tsx`; step 6 |
| 009 | `firstRun.test.tsx`, `libraryPathEntry.test.tsx`, `missingAlbum.test.tsx`; steps 1.3, 3.7 |

## Not verified

- The packaged desktop shell, the native folder chooser and its cancel (step 1.2), and
  "Show in file manager": no desktop session here.
- An unreadable folder (step 1.4): the container runs as root, which can read it.
- A screen reader or accessibility inspector: none available.
- macOS and Windows.
- "Match by audio" after a "no match" (step 4.4): needs replayed or live catalog answers.
- Review and back while a scan runs (step 2.2): covered by tests only.
- Text enlarged by a system setting rather than browser zoom.

## Final checkpoint (T080)

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `musaic-cli catalog --check`: clean.
- `cargo test --workspace` (without `unwritable_config_dir_exits_1`, which hangs as root):
  1958 passed, 17 failed, 7 ignored. Baseline: 1943 / 17 / 7, the same 17 names.
- Frontend: lint 0 errors (37 warnings), both typechecks, 913 tests in 77 files (baseline
  792 in 67), build.
- Desktop boot test, under `xvfb-run`: the quit test passes. The boot test fails here with
  "child survived": the survivor is an exited WebKit process that the container's first
  process never reaps. With a parent that reaps orphans, both tests pass.
- No change under `rust/testdata/golden/`, `docs/agent-*` or `skills/`; no TODO added.
- `origin/main` (#405, squashed, and #406) was merged afterwards, at `133da92`.

After the merge and the review that followed it: `cargo fmt` and workspace clippy clean; the
tests of `musaic-services`, `musaic-app`, `musaic-api` and `musaic-checks` pass but for nine
of the 17 above, which need a read-only file; frontend lint 0 errors (38 warnings), both
typechecks, 935 tests in 77 files, build. The other crates' tests were not run again.
