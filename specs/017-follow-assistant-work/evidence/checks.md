# Checks

## Starting point (T001)

- Base: `bc1285e` on `017-follow-assistant-work`, a merge of the spec 016 branch. `main`
  (`9622bc3`) is already an ancestor: nothing to merge.
- Spec 016 is in it.
- `SCHEMA_VERSION` = 26, so this feature's step is v26 → v27 (vP = 26, vN = 27).

## Baseline before any code (T003)

Run on Linux as root, per crate.

- Frontend: lint 0 errors (40 warnings), `typecheck` and `typecheck:test` clean, vitest
  120 files / 1523 tests passed, build ok.
- `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets --locked
  -D warnings` clean; `musaic-cli catalog --check` clean.
- Rust tests: 2343 passed, 17 failed, `unwritable_config_dir_exits_1` skipped (it hangs).
- The 17 failures and the hang come from running as root (a read-only file or folder is
  still writable): `a_failing_rotation_keeps_logging_to_the_file`,
  `an_unwritable_config_dir_leaves_the_console_and_never_fails`,
  `bpm_all_readonly_still_publishes`, `bpm_readonly_file`,
  `cover_sidecar_write_failure_logs`, `failed_rename_batch_logs_error`,
  `failed_staging_is_logged`, `failure_after_dir_rename_reports_the_rename`,
  `source_that_cannot_be_removed_leaves_no_copy`, `http_bpm_all_readonly`,
  `http_bpm_readonly_file`, `one_file_fails`, `one_file_fails_grows`,
  `read_only_file_and_directory_combinations`, `rg_readonly_file_counted_once`,
  `sidecar_write_failure_is_logged`, `trash_keeps_the_source_when_no_name_can_be_claimed`.

## Phase 2 checkpoint (T024)

Full gate, green but for the 17 tests of the baseline (run as root): Rust 2369 passed,
17 failed (fsops 5, tags 3, api 9: the baseline list), `unwritable_config_dir_exits_1`
skipped; `cargo fmt --all --check`, clippy `-D warnings` and `catalog --check` clean;
frontend lint (0 errors), both typechecks, vitest and build green.
`git diff --stat rust/testdata/golden docs/agent-tools.json` is empty.

How each new test was seen to fail before its implementation:

- `v27_migration` (3 of 4): "no such column: last_listened_at", the upgrade reporting
  nothing to do, and `Db::open` not erring on the interrupted step. The newer-file case
  passed already (28 is newer than 26 too).
- `musaic-db/tests/delegated_work.rs`: a changed album left `queued`, not `cancelled`;
  `release_held_by` released 0 of 2; the reworked claim-many test.
- `delegation.rs`: the request of a changed album stayed `queued` / `claimed`; work of a
  revoked pairing stayed `claimed`. The "cannot be looked at" and "awaiting review"
  cases pin behaviour that already held.
- `ops_agent_readiness` (all 7): the stub listed nobody, and nothing was recorded.
- `ops_jobs_delegated_work`: an ineligible listener counted; `outcome`, `batchOrigin` null.
- `ops_jobs_batches`: `waiting` 0 for 5.
- `research_readiness_http`: 404, and `batchOrigin` null.
- `research_needs_approval` (pins present behaviour): failed once with the apply called
  before the comparison. A decision (apply or discard) stamps the album's
  `metadata_ai_acted_on_at`; that column is left out of the after-discard comparison.
- The statement count in `desktop_research.rs` was written after the change and not seen
  to fail.

## Phase 3 checkpoint (T038)

Seen to fail first, on assertions, against stubs:

- T025: the grant tests in `ops_agent_readiness.rs` and the `write_grant` unit test.
- T026: the five comparison tests in `ops_research.rs`.
- T027: the two route tests (405 and 422).
- T028: all seven `connectAssistant.test.tsx` cases. T029: the `setup.test.tsx` cases and the
  changed `shared.test.tsx` case. T030: the event cases. T037: the added-but-not-eligible case.
- Written after the code, so not seen to fail: "says the ticks are gone when they cannot
  be carried over", and the focus assertion after setup.

Changed beyond the task text: `changes.no_longer_listed.ids` (the dialog cannot drop a held
tick from names alone); the shared preview line now offers "Connect an assistant" instead of
a link to Settings; the event tests expect the three added keys.

T034: `settingsAgents.test.tsx` and `ConnectClaudeDesktop.test.tsx` passed unedited after
the extraction, and neither file has a diff. Not committed separately (the agent doing
the work does not commit).

Gates: Rust 2379 passed, 17 failed (the baseline list), `unwritable_config_dir_exits_1`
skipped; `fmt --check`, clippy `-D warnings` and `catalog --check` clean; goldens and the
tool catalog unchanged. Frontend: lint 0 errors and 40 warnings, both type checks clean,
1542 tests passed, build ok. Not run: anything in a browser or the desktop window.
