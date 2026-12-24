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

## Not built

Slices 3 to 7 and the polish phase (T029 to T104).
