# Spec 014: checks

## Baseline (T002)

2026-12-24, commit 924fb68, Linux container, tests run as root. `cargo test --workspace`
(`--skip unwritable_config_dir_exits_1`, which hangs as root): 2104 passed, 17 failed,
8 ignored. Frontend: 104 files, 1361 tests passed; lint 0 errors, 38 warnings.

The 17 failures exist before this feature and need a file that root cannot write:
`a_failing_rotation_keeps_logging_to_the_file`,
`an_unwritable_config_dir_leaves_the_console_and_never_fails`,
`bpm_all_readonly_still_publishes`, `bpm_readonly_file`, `cover_sidecar_write_failure_logs`,
`failed_rename_batch_logs_error`, `failed_staging_is_logged`,
`failure_after_dir_rename_reports_the_rename`, `source_that_cannot_be_removed_leaves_no_copy`,
`http_bpm_all_readonly`, `http_bpm_readonly_file`, `one_file_fails`, `one_file_fails_grows`,
`read_only_file_and_directory_combinations`, `rg_readonly_file_counted_once`,
`sidecar_write_failure_is_logged`, `trash_keeps_the_source_when_no_name_can_be_claimed`.

## Slice 1, the mode (T015)

Rust `cargo test --workspace`: 2114 passed, 17 failed (the baseline list), 8 ignored.
`cargo fmt --all --check`, clippy `-D warnings` and `catalog --check` clean. Frontend: lint
0 errors (38 warnings), both type checks, 1365 tests, build.

## Slice 2 (collector's choice, schema v25)

- Full workspace run: the 17 baseline failures, plus this slice's own failures
  while the version and column assertions were being updated; after the
  updates `cargo test -p musaic-db` and `schema_upgrade_copy` pass. fmt,
  clippy `-D warnings`, catalog check clean.
- Order: much of T024 to T027 was written before the tests of T020 to T023,
  so those tests were not seen failing first.
- Not tested on its own: the tracklist backfill in
  `musaic-services/src/production.rs` (it relies on the SQL guard of the
  setters, which `mb_anchor.rs` tests); `track_gaps_multi_disc.rs` and
  `sources_resolve.rs` gained no case. The pre-upgrade copy is tested in
  `schema_upgrade_copy.rs` only.

## Gate after slices 1 and 2

- Rust, whole workspace: 2127 passed, 17 failed (the baseline list, all from
  running as root), 9 ignored; `unwritable_config_dir_exits_1` skipped.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked
  -- -D warnings`, `musaic-cli catalog --check`: clean.
- Frontend: lint 0 errors 38 warnings; both typechecks clean; 105 files, 1365
  tests passed; build ok.
- Desktop boot test: fails without a display, 2 passed under `xvfb-run`.

## Real app, slice 1 only

Server on a scratch config, a copy of the synthetic library, offline; headless
Chromium at 720 x 480 and 1280 x 860 with a 20px root font
(`mode-settings-small.png`, `mode-settings-wide.png`).

- Verified: the mode's radios are reached with Tab and changed with an arrow
  key; Automatic is disabled; Manual survives a reload; no horizontal page
  scroll.
- Not verified: hiding of Fix all (no Fix all button showed in either mode on
  this library, so the run proves nothing); Manual in the preview dialog and
  the artist-sort dialog; screen readers; a Mac.

## Gate after slice 3

- Rust, whole workspace, per crate: 2181 passed, 17 failed (the baseline list,
  all from running as root), 9 ignored; `unwritable_config_dir_exits_1`
  skipped.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked
  -- -D warnings`, `musaic-cli catalog --check`: clean.
- `musaic-services --test album_save`: 13 passed. A file that cannot be
  written is made with a directory at the temporary name, since permissions do
  not stop root.
- Failing first: the service and ops tests, against stubs or missing writers.
  The HTTP tests (`album_saves_http.rs`, the additions to `editions_http.rs`)
  were written beside their routes and not seen failing.
- Frontend not touched and not rerun.

## Gate after slice 4

- Rust, whole workspace: 2200 passed, 17 failed (the baseline list, all from
  running as root), 9 ignored; `unwritable_config_dir_exits_1` skipped.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked
  -- -D warnings`, `musaic-cli catalog --check`: clean. The boundary tests ran
  with the workspace.
- SC-004: `musaic-services --test album_save_reconcile` (7). SC-005 and the
  rest of T055 to T057: `musaic-app --test ops_album_saves`. The scan's hold
  (T057) is tested there, not in `ops_scan.rs`.
- Failing first: the reconcile tests (against a stub), the swap of two names
  with the collector's own tags (a real fault in the save's row moves), the
  HTTP reconcile and dismiss test. The app tests failed only for the missing
  stop seam; the retention tests were written with their code.
- A stop is made by the `StopAt` seam and a reopened record store, or a second
  app on the same config folder; no process was killed.
- Frontend not touched and not rerun; desktop boot test not rerun.
