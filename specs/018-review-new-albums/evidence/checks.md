# Evidence

## Baseline (T001), 2026-12-25, commit d153c49

The branch holds `main` and the spec 017 branch (merged; not yet on `main`), so no
merge was needed. Linux, running as root.

- `cargo test -p <crate> --locked`, one crate at a time: every crate passes, 2398 passed,
  0 failed, 12 ignored.
- Skipped on purpose, because they fail or hang as root before this feature (file modes
  do not stop root): `a_failing_rotation_keeps_logging_to_the_file`,
  `an_unwritable_config_dir_leaves_the_console_and_never_fails`,
  `bpm_all_readonly_still_publishes`, `bpm_readonly_file`,
  `cover_sidecar_write_failure_logs`, `failed_rename_batch_logs_error`,
  `failed_staging_is_logged`, `failure_after_dir_rename_reports_the_rename`,
  `source_that_cannot_be_removed_leaves_no_copy`, `http_bpm_all_readonly`,
  `http_bpm_readonly_file`, `one_file_fails`, `one_file_fails_grows`,
  `read_only_file_and_directory_combinations`, `rg_readonly_file_counted_once`,
  `sidecar_write_failure_is_logged`, `trash_keeps_the_source_when_no_name_can_be_claimed`,
  `unwritable_config_dir_exits_1` (hangs).
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `catalog --check`: clean.
- Frontend: lint, both type checks, 1601 tests in 125 files, build: clean.

## Phase 2 checkpoint (T021), 2026-12-25

- `cargo test -p <crate> --locked`, one crate at a time, same skips: 2432 passed, 0
  failed (34 more than the baseline).
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `cargo run -p musaic-cli -- catalog --check`: clean.
- Goldens: none changed. Frontend: not touched.
- `musaic-store-bench` compares catalogs by content, and a saved scan's record has a
  random id: `canonical.rs` now leaves that id out, as it does the library epoch.

## Phase 3 checkpoint (T035), 2026-12-25

- `cargo test -p <crate> --locked`, one crate at a time, same skips: 2444 passed, 0
  failed (46 more than the baseline).
- Named for this checkpoint, all passing: `ops_boundary`, `ops_all_groups` (musaic-app),
  `thin_handlers`, `operations_inventory`, `stream_equivalence` (musaic-api).
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `cargo run -p musaic-cli -- catalog --check`: clean.
- Golden files: none changed. Three tests that replay recordings (`golden_scan`,
  `golden_cases`, `capture_replay`) check the new `scan_id`, `new_count` and
  `changed_count` and leave them out of the comparison, each saying why.
  `scan_cancel` and `stream_equivalence` needed no change.
- Frontend: not touched. Not run in the desktop app (a later slice has the UI).
