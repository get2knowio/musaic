# Checks: spec 020

## Baseline (2026-12-26, commit 8eea454, before any code of this feature)

Frontend: `npm run build`, `lint` (0 errors, 39 warnings), `typecheck`, `typecheck:test`, `npm test`
(129 files, 1697 tests passed).

Rust: `cargo fmt --all --check` and `clippy --workspace --all-targets -- -D warnings` clean;
`catalog --check` clean. `cargo test` run one crate at a time: 2558 passed, 17 failed, 19 ignored.

The 17 failures exist before this feature and come from running the tests as root (file modes
do not stop writes): `a_failing_rotation_keeps_logging_to_the_file`,
`an_unwritable_config_dir_leaves_the_console_and_never_fails`, `bpm_all_readonly_still_publishes`,
`bpm_readonly_file`, `cover_sidecar_write_failure_logs`, `failed_rename_batch_logs_error`,
`failed_staging_is_logged`, `failure_after_dir_rename_reports_the_rename`,
`source_that_cannot_be_removed_leaves_no_copy`, `http_bpm_all_readonly`, `http_bpm_readonly_file`,
`one_file_fails`, `one_file_fails_grows`, `read_only_file_and_directory_combinations`,
`rg_readonly_file_counted_once`, `sidecar_write_failure_is_logged`,
`trash_keeps_the_source_when_no_name_can_be_claimed`. `unwritable_config_dir_exits_1` hangs as
root and was skipped.

## Phase 1

T003: `v29-matches.db` written by `make_v29_automation_fixture` while `SCHEMA_VERSION` was 29.

## Phase 2 (storage and identity)

Failing first, before any code of the slice (`cargo test -p musaic-db --test <file>`):

- `v30_migration`: all six tests failed; the v29 file opened as current (`Opened::Migrated { from: 29 }`
  expected) and had none of the three tables.
- `release_confirmations`, `automation_runs`, `merge_album_rows`: did not compile,
  `musaic_db::automation_runs` and `musaic_db::release_confirmations` not found (so their new tests,
  `two_discs_decided_in_one_run_become_one_decision` and the other four merge tests among them,
  were not seen failing one by one).
- The extended tests of T005 failed after the version was raised and before they were extended
  (13 failures, each naming the added tables or the version).
- `finished_run_now_runs_go_after_ninety_days` failed once after the implementation through a fault
  of its own (a later insert, dated after the cut-off, had already pruned); the test was corrected.

Checkpoint: fmt and clippy clean; musaic-db 263 passed / 0 failed / 7 ignored, musaic-services
289/0/0, musaic-ai 6/0/0, musaic-checks 85/0/0, musaic-app 520 passed / 1 failed / 1 ignored,
musaic-api 465 passed / 9 failed (all baseline) / 6 ignored. The musaic-app failure,
`ops_library` `a_refused_folder_choice_changes_nothing`, compares the database's bytes while
background work may still write; it passed at baseline and three times in a row when run again.
No frontend file changed.

## Phase 3: mode and consent (failing first)

Tests written first and run before any Phase 3 code:

| Tests | Why they failed |
|---|---|
| `musaic-services` `automation_consent` (all 9) | did not compile: no `automation_consent` module |
| `musaic-app` `ops_automation` (all) | did not compile: no `ops::automation`, no `Ops::automation`, no `ops::Details` |
| `musaic-app` `ops_settings::{intelligent_is_stored_and_read_back, assisted_is_the_default}` | did not compile: no `CleanupMode::Intelligent` |
| `musaic-app` `research_needs_approval` | did not compile: no `CleanupMode::Intelligent` |
| `musaic-api` `automation_http::the_rule_is_previewed_activated_paused_and_withdrawn` | the first `GET /api/automation` was not answered 200 (no route) |
| `musaic-api` `cleanup_mode_http::put_accepts_intelligent` | the mode was refused |
| `musaic-api` `inventory::the_extra_route_list_is_exactly_this` | the six routes are not registered |
| `musaic-api` `browse_reads_only::looking_at_every_album_changes_nothing` | `/api/automation` was not answered 200 |

`assisted_is_the_default` states behaviour that already held; it only could not
compile. `no_assistant_tool_reaches_the_rule` states that nothing is added to
the tool registry, so it too can only fail by not compiling.

### Phase 3 checkpoint

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test`: `musaic-services` 298 passed; `musaic-app` 556 passed, 1 ignored;
  `musaic-api` 467 passed, 9 failed (the baseline's, run as root), 6 ignored.

## Phase 4: the rule (failing first)

Each set was written and run against types whose functions were `unimplemented!()`:

| Tests | Why they failed |
|---|---|
| `musaic-resolve` `unique_fit` (all 18) | `fit` / `judge` panicked, not implemented |
| `musaic-services` `automation_listing` (all 9) | `list` panicked, not implemented |
| `musaic-services` `automation_rule` (all 28) | `digests` / `evaluate` panicked, not implemented |

`an_album_that_is_gone` was added beyond the task list.
`an_earlier_rule_confirmation` also showed, by reading, that the Phase 3 query
would have called a rule's confirmation the collector's; the query now asks for
a confirmation the rule made first.

## Phase 5: after a scan (failing first)

| Tests | Why they failed |
|---|---|
| `musaic-db` `merge_album_rows::a_merged_albums_undecided_decisions_end_as_gone` | the merge carried the undecided decision to the surviving album |
| `musaic-services` `automation_listing::an_agreeing_group_beyond_the_fifth_is_read` | did not compile: no `listing_search_request` |
| `musaic-services` `scan_owed`: 3 of the 7 new ones (the runs that must be written) | no run was written (the hook was a stub); the 4 that expect no run passed, as they state what already held |
| `musaic-events` `automation_changed` | did not compile: no `AutomationChanged` |
| `musaic-app` `automation_after_scan` (all 31) | no run was made |
| `musaic-app` `research_dispatch`: 6 new | no run was made |
| `musaic-app` `research_dispatch::a_confirmation_does_not_repeat_a_question_already_asked` | run again after the runner: the question was asked twice until T056 |

`without_the_rule_nothing_changes` states behaviour that already held.

One test was corrected for a flaw of its own, found under load:
`a_removed_and_a_merged_album_are_gone` now retries its merge, which is refused
while the fingerprint pool is still writing rows for the merged album.

### Phase 5 checkpoint

- `cargo fmt --all --check`: clean. `cargo clippy -p musaic-db -p musaic-services
  -p musaic-events -p musaic-net -p musaic-app --all-targets -- -D warnings`: clean.
- `cargo test -p <crate>`: `musaic-db` 264 passed, 7 ignored; `musaic-events` 96;
  `musaic-net` 134, 1 ignored; `musaic-services` 343; `musaic-app` 594, 1 ignored.
  No failure.
- `musaic-cli catalog --check`: clean.
- `automation_after_scan` and `research_dispatch` repeated 8 times, and
  `automation_after_scan` 8 more with 8 busy loops on 4 cores: no failure.

## Phase 6: Run now and the history

The Phase 6 code was written before its app tests, not after. They were then run
against bodies that did nothing (`unimplemented!()` in `runs`, `run` and the three
Run now operations; `automation_of` answering none):

| Tests | With the bodies stubbed |
|---|---|
| `musaic-app` `automation_run_now` (all 16) | failed |
| `musaic-app` `ops_automation`: the 6 history tests | failed |

`musaic-api` `automation_http::runs_are_read_and_a_list_is_prepared_approved_and_cancelled`
and `automation_acceptance::from_choosing_the_mode_to_run_now` were written after the
routes and were not seen failing against their absence.

`scan_records_http` changed on purpose: the summary and the records now carry
`automation` (`contracts/automation.md`).

### Phase 6 checkpoint

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`:
  clean. `musaic-cli catalog --check`: clean.
- `cargo test -p <crate>` for all 23 crates, run as root, `unwritable_config_dir_exits_1`
  skipped: 2777 passed, 17 failed, 20 ignored. The 17 are the baseline's (tests that
  need a file they cannot write): 9 in `musaic-api`, 5 in `musaic-fsops`, 3 in
  `musaic-tags`.
- `automation_acceptance` and `automation_http` repeated 10 times; the acceptance,
  `automation_run_now` and `ops_automation` 4 more with 8 busy loops on 4 cores: no
  failure.
