# Checks (spec 019)

## Baseline (T001), 2026-12-25, commit db94be7, Linux, as root

`cargo test` run per crate with `--locked` and `--skip unwritable_config_dir_exits_1` (it
hangs as root).

| Gate | Result |
|---|---|
| Frontend lint, both typechecks, build | clean |
| `npm test` | 126 files, 1663 passed |
| `cargo fmt --all --check` | clean |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | clean |
| `catalog --check` | clean |
| `cargo test`, all crates | 2456 passed, 17 failed |

The 17 failures exist before this feature and come from running as root (read-only files
are writable): `a_failing_rotation_keeps_logging_to_the_file`,
`an_unwritable_config_dir_leaves_the_console_and_never_fails`,
`bpm_all_readonly_still_publishes`, `bpm_readonly_file`, `cover_sidecar_write_failure_logs`,
`failed_rename_batch_logs_error`, `failed_staging_is_logged`,
`failure_after_dir_rename_reports_the_rename`,
`source_that_cannot_be_removed_leaves_no_copy`, `http_bpm_all_readonly`,
`http_bpm_readonly_file`, `one_file_fails`, `one_file_fails_grows`,
`read_only_file_and_directory_combinations`, `rg_readonly_file_counted_once`,
`sidecar_write_failure_is_logged`, `trash_keeps_the_source_when_no_name_can_be_claimed`.

The v28 fixture (T003) was written before the schema bump.

## Slice 1: storage (T004 to T016)

Seen failing before the code:

- `v29_migration`: all 4 tests failed (no `scan_dispatches`, no new columns or index; the
  version stayed 28).
- `scan_dispatches` and `research_consent`: did not compile (no `scan_dispatches` module,
  `enqueue_once`, `cancel_waiting_after_scan`, `BatchOrigin::AfterScan`, `scan_id`, no
  `research_consent` module). They were not seen failing on an assertion first.
- The older migration and schema tests failed after the bump until they were told of the
  v29 objects (T005).

Checkpoint: 2482 passed, 17 failed (the baseline 17); clippy, fmt and catalog clean. No
file under `frontend/` changed.

## Slice 2: owed at commit (T017 to T026)

Seen failing before the code: `scan_owed` did not compile (no `Origin`,
`set_research_owed`, `ScanDeps.origin`, `ScanRecord.origin`). The `ops_scan` and
`ops_agent` tests of T022 were written before the code and never run against it, so they
were not seen failing. T022's assistant case is in `ops_agent.rs`, which has the fixtures
for a scan by an assistant, not in `delegation.rs`.

Checkpoint: 2490 passed, 17 failed (the baseline 17); clippy, fmt and catalog clean.

## Slice 3: consent operations (T027 to T038)

Seen failing before the code:

- `ops_research_after_scan`: did not compile (no operations, types or
  `Details::NoAssistant`).
- `research_after_scan_http` and `inventory`: the routes answered 404 and the extra route
  list differed. The `browse_reads_only` addition failed for the same 404.
- T033's two tests (no tool schema, description or answer names the preference) guard what
  was already true, so they passed from the start.

Checkpoint: 2511 passed, 17 failed (the baseline 17); clippy, fmt and catalog clean. No
file under `frontend/` changed, so its gate was not run again.

## Slice 4: the dispatcher (T039 to T066)

Seen failing on an assertion before the code:

- `research_dispatch`: the first 18 tests, with the dispatcher built but never started
  (each timed out on a dispatch that did not happen). Four tests added afterwards (held or
  removed albums, absent library folder, the drop of a sleeping dispatcher, commit order)
  were not run against a stub.
- `ops_scan_records`, `ops_research_after_scan`: the new test of each, with the record
  lookup and the cancel stubbed out.
- `scan_records_http`, `research_after_scan_http`, `research_jobs_http`: the new cases,
  with the rendering and the route stubbed out.

Not seen failing: `scan_research_changed` (written after the event), the new cases in
`research_classify` and `ops_research` (they state behaviour that must not change; the
`ops_research` one was not run before the read was factored out of the confirmation).

Where the tests differ from the list:

- "A newer scan is sent while an older one waits" holds the older one with a running
  writer, not with unfinished checks: the newer scan's library-wide check runs also cover
  the older albums, so a failed check is healed by them.
- "Every classifier reason lands in exactly one count" is held by a match without a
  catch-all arm in the dispatcher, not by a test.
- A merge between commit and dispatch is not exercised; a rename is.

`research_dispatch`: 22 tests, twenty runs in a row, no failure.

Checkpoint: 2541 passed, 17 failed (the baseline 17; `unwritable_config_dir_exits_1`
skipped); clippy, fmt and catalog clean. No file under `frontend/` changed.

The build folder shared between worktrees once served `musaic-testdata` as built from
another worktree (its data path then pointed there); touching this worktree's sources
before the gate fixed it.
