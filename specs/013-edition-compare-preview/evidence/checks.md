# Checks: spec 013

Linux container, 4 CPUs, run as root, 2026-12-23. Rust 1.99.1.

## T002: the gate on the branch before any code

- Frontend: `npm ci`; lint 0 errors, 38 warnings; `typecheck` and `typecheck:test` clean;
  `npm test` 95 files, 1290 tests passed; `npm run build` clean.
- Rust: `cargo fmt --all --check` and `clippy --workspace --all-targets -- -D warnings`
  clean; `cargo test --workspace --no-fail-fast -- --skip unwritable_config_dir_exits_1`:
  1996 passed, 17 failed, 7 ignored. `catalog --check` clean.
- Failures that already exist (each needs a file root cannot write; identical on `main`):
  `a_failing_rotation_keeps_logging_to_the_file`,
  `an_unwritable_config_dir_leaves_the_console_and_never_fails`,
  `bpm_all_readonly_still_publishes`, `bpm_readonly_file`,
  `cover_sidecar_write_failure_logs`, `failed_rename_batch_logs_error`,
  `failed_staging_is_logged`, `failure_after_dir_rename_reports_the_rename`,
  `source_that_cannot_be_removed_leaves_no_copy`, `http_bpm_all_readonly`,
  `http_bpm_readonly_file`, `one_file_fails`, `one_file_fails_grows`,
  `read_only_file_and_directory_combinations`, `rg_readonly_file_counted_once`,
  `sidecar_write_failure_is_logged`,
  `trash_keeps_the_source_when_no_name_can_be_claimed`.
- `unwritable_config_dir_exits_1` hangs as root and is skipped.

## Slice 1 checkpoint (T007)

`cargo test -p musaic-resolve`: all pass, the 16 tests of `tests/compare.rs` among them (seen failing
against a stub first). Workspace fmt and clippy clean.

## Slice 2 checkpoint (T020)

Tests seen red first (the items did not exist). Then: `cargo test -p musaic-net`;
`musaic-services --test editions_lookup` (15); `musaic-app --test ops_editions --test ops_all_groups
--test ops_boundary --test ops_handle`; `musaic-api --test editions_http --test inventory --test
operations_inventory --test thin_handlers --test browse_reads_only --test starlette_routing --test
misc --test deliberate --test cover_preview_http`: all pass. Workspace fmt and clippy clean;
`git diff --stat rust/testdata/golden` empty.

## Slice 3 checkpoint (T036, 2026-12-23)

- T029's five characterization tests passed on the unchanged code before the refactor.
- `musaic-services/tests/change_plan.rs`: 23 tests; 18 of them were seen failing with the
  candidate list stubbed empty.
- `cargo test -p musaic-services`: 159 passed, 0 failed. `-p musaic-app`: 321 passed, 0
  failed. `-p musaic-api --no-fail-fast`: 428 passed, 10 failed, all from the root-only list
  of T002 (`unwritable_config_dir_exits_1` hung; its server was stopped by process id).
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check` and
  `musaic-cli catalog --check`: clean.

## Slice 4 checkpoint (T054, 2026-12-23)

- Red first: the `lib/edition*` tests and the four dialog test files on their missing
  modules (that is, not case by case); the ten entry cases in Review and the album panel
  by their own assertions, before the entries existed.
- `npm run lint`: 0 errors, 38 warnings (baseline). `npm run typecheck`,
  `npm run typecheck:test`, `npm run build`: clean.
- `npm test`: 103 files, 1356 tests, all pass (baseline 95 files, 1290 tests).
- Test files that existed before and were changed only by adding cases or a row:
  `useLibraryEventsStream.test.tsx`, `reviewRows.test.tsx`, `LookupSection.test.tsx`,
  `actionEffects.test.ts` (the row of the new action, T051).

## The real app on replayed answers (T060, T061, 2026-12-23)

The debug `musaic-api` with the built UI, the fixture of `tests/editions_fixture.rs`,
`--network replay --net-log`, driven by Chromium (Playwright) on Linux.

At 1280 × 860:

- Opening Night Drive's comparison from Review: 0 network log lines. After a hint, Enter and
  leaving the field: 0. After one press of "Look up editions": 6.
- Two editions; the reissue lists 9. Slip Lane and 10. Tail Lights as not on disk and reads
  as a different edition, the original as matching. After switching from the reissue to the
  original no value of the reissue is in the preview.
- Tides: unticking the match removed the artwork with "Removed the artwork: it needs the
  catalog match."; ticking it again brought the artwork back unticked.
- Compared with copies taken before the comparison was opened: 49 entries (every table's
  rows; every library file's bytes and time), none differs.
- A tag written by another route (the apply stream): the preview was marked out of date
  41 ms after the request was sent (SC-007), its rows unchanged; "Refresh" derived it again.
- No page or console error.

By keyboard only, from the Review row to "Done", at 720 × 480 with normal text, and at
720 × 480 and 1280 × 860 with root text at 200%. For the two enlarged runs the held
editions were stretched in the browser to 60 tracks, very long titles and an unbroken long
label (layout only; the server's data were the two fixture albums). In all three: every
focused control on screen with a visible focus ring, no sideways scroll of the page or the
dialog, the dialog inside the window, and focus back on "Compare editions" after closing.
Screenshots beside this file. After the screenshots, one empty cell of the stacked (narrow)
comparison was hidden.

Not verified: the packaged desktop window, a screen reader, an input method, drop and
paste, browser zoom (text was enlarged through the root font size), live catalog answers.
The mac checks are `scripts/mac-checks/50-spec-013-edition-preview.sh`.

## SC-009, one album among 10,002 (T062, 2026-12-23)

Linux container, 4 × Intel Xeon 2.10 GHz, 15 GiB. Release `musaic-api`, the collection of
`scripts/bench/gen_bench_library.py` plus one album of 12 and one of 60 tracks, each with
two editions in replayed answers and no art. Chromium (Playwright). The server was still
running its background work over the collection (one core busy) throughout.

20 runs each; "press" is from the click on "See the changes" to the frame after the changes
are in the page, "request" is the preview POST alone.

| Album | Changes with a tick | Press to shown, median / slowest | Request, median / slowest |
|---|---|---|---|
| 12 tracks | 13 | 63.9 ms / 259.1 ms | 4.5 ms / 9.9 ms |
| 60 tracks | 61 | 181.5 ms / 362.4 ms | 6.0 ms / 19.9 ms |

All under one second. The collection was removed afterwards. No threshold is in any test.

## Evidence by requirement and criterion (T067)

"compare" = `musaic-resolve/tests/compare.rs`; "lookup" = `musaic-services/tests/editions_lookup.rs`
and `musaic-app/tests/ops_editions.rs`; "plan" = `musaic-services/tests/change_plan.rs`;
"http" = `musaic-api/tests/editions_http.rs`; "reads" = `musaic-api/tests/editions_reads_only.rs`;
dialog files are under `frontend/src/components/EditionsDialog/`; "app" = the run above.

| Requirement | Evidence |
|---|---|
| FR-001, FR-002 | compare; `comparison.test.tsx`; app |
| FR-003, FR-004 | compare; `comparison.test.tsx`, `editionWords.test.ts` |
| FR-005 | lookup; `comparison.test.tsx` (no edition marked owned) |
| FR-006 | `comparison.test.tsx`, `evidence.test.tsx`, `entry.test.tsx` |
| FR-007 | lookup; `comparison.test.tsx`; reads; app (0 network lines on opening) |
| FR-008 to FR-011 | lookup; http; `evidence.test.tsx`; reads |
| FR-012 | `evidence.test.tsx`; reads |
| FR-013 to FR-019 | plan; `preview.test.tsx`; http |
| FR-020 | reads; `ops_editions` |
| FR-021 | `preview.test.tsx` (no Apply, Save or Fix), `entry.test.tsx`, the existing tests unchanged |
| FR-022 to FR-026 | plan; `preview.test.tsx`, `editionPlan.test.ts` |
| FR-027 to FR-029 | plan (digest), `editionStale.test.ts`, `stale.test.tsx`, app |
| FR-030 | plan; lookup; `comparison.test.tsx` |
| FR-031 | `stale.test.tsx`, `entry.test.tsx`, app (keyboard runs) |

| Criterion | Evidence |
|---|---|
| SC-001 | compare, `comparison.test.tsx`, app |
| SC-002 | reads; app (49 entries, none differs) |
| SC-003 | `preview.test.tsx` (another edition while loading) |
| SC-004 | plan, `editionPlan.test.ts`, `preview.test.tsx`, app |
| SC-005 | plan, `preview.test.tsx` |
| SC-006 | lookup, `comparison.test.tsx`, `evidence.test.tsx`, app |
| SC-007 | `editionStale.test.ts`, `stale.test.tsx`, app (41 ms) |
| SC-008 | `entry.test.tsx`, app |
| SC-009 | the table above |

Deferred work: #445 (remember the chosen edition), #446 (keep editions after a restart),
#447 (the corrections panel's guessed file names), #448 (a dry run downloads the cover).

Not done: the case-only and accent-form-only rename cases of T022 (FR-018 is otherwise covered). The
combinations of ticks in "reads" are those of the first eight suggested changes of each edition.

Not run: macOS and Windows; the packaged desktop window; a screen reader; an input method;
drop and paste by hand; live catalog or art requests.

## Final gate (T067, 2026-12-24)

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `musaic-cli catalog --check`: clean.
- `cargo test --workspace --no-fail-fast -- --skip unwritable_config_dir_exits_1`: 2076 passed,
  17 failed (exactly the root-only list of T002), 8 ignored (baseline 1996 / 17 / 7).
- Desktop boot test under `xvfb-run`: 2 passed.
- Frontend: lint 0 errors 38 warnings; both typechecks and the build clean; 103 files, 1356 tests.
- `git status` shows no manifest, library, `work/` or `target` file.
