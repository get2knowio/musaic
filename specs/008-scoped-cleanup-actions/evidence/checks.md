# Checks: scoped cleanup actions

## Baseline (untouched branch)

Linux cloud container, 4 CPUs, running as root. Cargo built with
`CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` (as CI does).

| Command | Result |
| --- | --- |
| `cargo test --workspace --no-fail-fast` | 1934 passed, 18 failed, 7 ignored |
| `npm test` | 59 files, 588 tests passed |

The boundary tests in that run: `ops_boundary` 5 passed, `ops_all_groups` 2, `thin_handlers`
2, `operations_inventory` 4, `inventory` 10.

All 18 failures come from running as root: they make a file or folder read-only and expect a
write to fail. One of them, `unwritable_config_dir_exits_1`, does not fail by itself: the
server it spawns starts and runs until it is stopped. Later full runs skip it by name.

- `a_failing_rotation_keeps_logging_to_the_file`
- `an_unwritable_config_dir_leaves_the_console_and_never_fails`
- `bpm_all_readonly_still_publishes`
- `bpm_readonly_file`
- `cover_sidecar_write_failure_logs`
- `failed_rename_batch_logs_error`
- `failed_staging_is_logged`
- `failure_after_dir_rename_reports_the_rename`
- `fsutil::tests::source_that_cannot_be_removed_leaves_no_copy`
- `http_bpm_all_readonly`
- `http_bpm_readonly_file`
- `one_file_fails`
- `one_file_fails_grows`
- `read_only_file_and_directory_combinations`
- `rg_readonly_file_counted_once`
- `sidecar_write_failure_is_logged`
- `trash_keeps_the_source_when_no_name_can_be_claimed`
- `unwritable_config_dir_exits_1`

## Slice 4: Enter in every text field (T054)

Searched `frontend/src` (non-test files) for `"Enter"`, `onSubmit` and `<form`. Text fields reachable from Library,
Review and the album panel, and what Enter or the submit shortcut does:

| Field | Enter / shortcut | Covered by |
| --- | --- | --- |
| Library search | filters only (`?q=`), no write | `chromeControls.test.tsx` |
| Fix / research hint | Enter adds a line; Cmd/Ctrl+Enter only reaches the review step | `HintDialog.test.tsx` |
| Artist sort name | moves focus to "Review change" | `resolveDialogCopy.test.tsx` |
| Cover image address | nothing | `CoverUploadDialog.test.tsx` |
| Personal-tags picker | adds only a typed (or focused) choice, never while composing | `myTagsSection.test.tsx` |
| Ignore reason | Enter adds a line; Cmd/Ctrl+Enter ignores the finding: a database mark that can be undone, no file written and nothing sent (unchanged) | `ignoreFindingControl.test.tsx` |
| Library folder path (no folder set, or choosing one) | saves the setting, which starts a scan that reads; no file written, nothing sent (unchanged) | not changed by this feature |

The other hits are Settings pages, not reachable without leaving these views, and keyboard handling on non-fields
(panel resize, shortcuts list, the cover drop zone, which only opens the file picker). The unused request form that
submitted on Enter (`RequestResearch`) is removed.

## Statements against behaviour (SC-003, T072)

Read from `musaic-services/src/check_fixes.rs` (and the apply pipeline) against `frontend/src/lib/fixConsequences.ts`.

| Check | Statement says | The code does | Shown by |
| --- | --- | --- | --- |
| tags-out-of-sync | album, sort and track tags written where the catalog settles them; can send | `apply_resolver_diffs` writes album fields, sort proposals and track `artist`; the rest becomes a research request | `ops_fixes.rs` (`bulk_research_writes_what_is_settled_and_requests_the_rest_once`) |
| track-gaps | track numbers written, numbered file names follow; match can be saved; can send | `apply_renumbering` writes `tracknumber` only, the apply renames files that carry the number; `find_tracklist` can save the anchor | code reading; renames: apply-pipeline tests |
| no-cover-art | cover embedded and written as `cover.jpg`; match can be saved; can send | `cover_try_mb` applies the found cover; else a research request | `ops_fixes.rs` (three-albums test) |
| unidentified-album | no file changed; match saved when found; can send | fingerprints and resolves (database only); else a request | `ops_fixes.rs` bulk tests |
| inconsistent-artist-sort | single: the chosen name to every album listed; bulk: only artists with exactly one sort name | `apply_cluster_sort` / `propagate_plan`. A Missing album is not written; the Resolve dialog's review says so album by album | `resolveDialogCopy.test.tsx`, operation tests |
| filename-mismatch | own preview shows every new file and folder name | the plan preview holds file renames and the folder rename. The first draft said "file name" only: corrected | code reading |
| duplicate-tracks | own preview shows which copies move to the trash | `apply_cluster_action` as previewed | code reading |
| multi-disc-layout | own preview shows every file move and tag change | `conversion-preview` / `convert` | code reading |

Rows marked "code reading" were not re-run against a scratch library for this audit.

## Running app (T073, T074)

`musaic-api` on a scratch config dir (`--verification-memory-secrets --network offline`), serving the built UI
(`MUSAIC_FRONTEND_DIR=frontend/dist`, not the Vite dev server), on a scratch copy of the synthetic library with the
cover removed from three albums. Driven with Playwright's Chromium, keyboard only (Tab, Enter, Space, Escape,
Ctrl+Enter), at 720 x 480 and 1280 x 860, each at the default text size and with the root font size at 150%.
Before and after each compared step: a SHA-256 of every file, the three albums' stored catalog match and the research
requests.

Failed requests for step 8 were **seeded in the scratch database** (a delegated request made through a typed hint and
then set to `failed`, and one history record inserted), not produced by an assistant.

| Step | Result at all four sizes |
| --- | --- |
| 1 | Panel link opens Review on that check and album; the finding is highlighted and focused; no bulk action; nothing changed |
| 2 | Tabbing through 60 stops: no bulk action, no write request; nothing changed |
| 3 | Clearing the album filter shows "Try MusicBrainz on all (3)". First run failed: the link's `finding=` stayed and kept the view narrowed. Fixed, with a test in `review.test.tsx` |
| 4 | Confirmation names the check, the library, 3, the cover and cover file; with the research option, the assistant sentence. Escape returns focus to the button; nothing changed |
| 5 | Enter adds a line; Ctrl+Enter shows the review step; "Back" keeps the text; empty hint says corrections are applied. No write request |
| 6 | Stale message and "Reset filters", no bulk action; nothing changed |
| 7 | Enter moves to "Review change"; the review lists the 4 albums; no write request. The dialog overflowed by a few pixels at 720 x 480 with 150% text: fixed, checked again |
| 8 | The row is focused and announced; long errors and hints wrap; next tab stops are the row's own controls |
| Clear failed | Says the number and that unlisted records can be included; Escape returns focus; nothing changed |

At 720 x 480, default size, one focused "Find cover art…" button measured 0.06 px past the bottom edge (rounding).
Every outbound request in the net log was a blocked MusicBrainz lookup.

## Not verified (T075)

- The packaged desktop shell and its webview on Linux, macOS and Windows; only Chromium was used.
- A screen reader: descriptions and live announcements were checked as DOM attributes and text only.
- A real input method: composition is covered by tests with `isComposing`.
- Cmd+Enter on macOS (Ctrl+Enter was used).
- Browser zoom and OS text scaling (only the root font size was raised; pixel-sized text does not grow with it).
- A failed request reported by an assistant, and opening it from its notice (it was opened by its address).
- Live catalog answers: an accepted bulk run or single fix that finds something was not run in the app
  (`ops_fixes.rs` covers it with a synthetic in-memory answer).
- The Vite dev server.
- A list capped at 50 rows, a count that is not exact, and a list that fails to load: tests only.
- The album panel at 720 x 480 with 150% text is cramped (panel header over the list's toolbar); this layout was not
  changed by this feature and was not compared with the base branch.

## Final gate (T079)

| Command | Result | Baseline |
| --- | --- | --- |
| `cargo fmt --all --check` | clean | |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean | |
| `cargo test --workspace --no-fail-fast` (run as two package sets, skipping `unwritable_config_dir_exits_1`) | 1943 passed, 17 failed, 7 ignored | 1934 passed, 18 failed, 7 ignored |
| `cargo run -p musaic-cli -- catalog --check` | exit 0, no file regenerated | |
| `npm run lint` | 0 errors, 34 warnings | |
| `npm run typecheck`, `npm run typecheck:test` | clean | |
| `npm test` | 67 files, 792 passed | 59 files, 588 passed |
| `npm run build` | built | |

The 17 failures are the root-permission failures listed under Baseline; there is no new one. `rust/testdata` is
unchanged. The desktop boot test was not run: `musaic-desktop` is not touched.
