# Checks: Research all unresolved albums

## Starting point (T001, T003)

`main` with spec 014 is merged into the branch. Schema version found: **25**; this feature
steps to **26**. What spec 014 left: the hold list is the closure given to
`ScanService::set_held` in `musaic-app/src/app.rs` (conversions and unfinished saves); the
per-album write slot is `WorkGate::album_slot` (not taken by queueing); it added no table
with an album id (only `albums.mb_anchor_chosen`; save records are JSON files).

Gate before any code, per crate, as root in a container: `cargo fmt --all --check` and
`cargo clippy --workspace --all-targets -- -D warnings` clean; `catalog --check` clean;
`cargo test` 2170 passed, 17 failed; frontend lint, both type checks and 1387 tests pass.

The 17 failures exist on untouched code (they need a file the process cannot write, and
root can write everything): `a_failing_rotation_keeps_logging_to_the_file`,
`an_unwritable_config_dir_leaves_the_console_and_never_fails`,
`bpm_all_readonly_still_publishes`, `bpm_readonly_file`, `cover_sidecar_write_failure_logs`,
`failed_rename_batch_logs_error`, `failed_staging_is_logged`,
`failure_after_dir_rename_reports_the_rename`,
`source_that_cannot_be_removed_leaves_no_copy`, `http_bpm_all_readonly`,
`http_bpm_readonly_file`, `one_file_fails`, `one_file_fails_grows`,
`read_only_file_and_directory_combinations`, `rg_readonly_file_counted_once`,
`sidecar_write_failure_is_logged`, `trash_keeps_the_source_when_no_name_can_be_claimed`.
`unwritable_config_dir_exits_1` hangs as root and is skipped.

## Slice 1, attempts (T017)

`fmt`, `clippy -D warnings` and `catalog --check` clean; no golden changed. Per crate:
db 163, resolve 158, services 235, app 367, api 433 passed (9 baseline failures),
checks 84, ai 6, store-bench 24.

How the new tests were seen to fail (stubs in place of the missing items):
`musaic-db` `local_attempts` (4) on empty answers from the stub; `research_all_migration`
and `merge_album_rows` on the missing table; `musaic-services` `local_attempts` 8 of 10 on
no rows or no digest (the cancelled and not-in-cache cases pass against a stub that records
nothing); the sweep case timed out waiting for rows; `ops_library` and `ops_fixes` cases on
the missing table. The offline Fix all guard passed before and after, as intended.
`scan_adopt`, the unit tests of `musaic-resolve` and `attempt.rs`, and the v25 copy test were
written with or after the code and not seen to fail.

## Slice 2, classifier (T026)

Seen to fail first: `musaic-db/tests/research_scope.rs` (3, on a stub read),
`musaic-services/tests/research_classify.rs` (the two tables, on a stub; the property test
passes on a stub, having nothing to check), `tags_out_of_sync::settled_tests` (stub),
`ops_review` filter cases (stub).

Per crate: db 166, checks 85, services 238, app 368, resolve 158, all passing. `fmt`,
`clippy -D warnings` and `catalog --check` clean.

## Slice 3, preview and confirm (T045)

Seen to fail first: `musaic-db/tests/delegated_work.rs` (3 of the 4 new cases, on a stub; the
epoch refusal passes on a stub that writes nothing), `musaic-app/tests/ops_research.rs` (all 15,
on a stub preview), `musaic-api/tests/research_http.rs` (5 of 6, with the routes not registered;
the guard case passes, since the guards answer for any path) and
`research_writes_only_requests.rs` (same). The `ops_jobs_batches` research-all case and the
`stream_equivalence` case were written after the code and not seen to fail.

Per crate: db 170, checks 85, services 238, app 384, resolve 158, core 14, events 88,
commands 76, ai 6, store-bench 24, bpm 15, cli 61, desktop 54, dsp 30, log 2, mcp 27, net 134,
scan 18, secrets 39, testdata 4, all passing; api 441, fsops 99 and tags 121 passed, with the
17 baseline failures between them (9, 5, 3). `fmt`, `clippy -D warnings` (whole workspace) and
`catalog --check` clean; no catalog file or `musaic-commands` file changed. The boundary tests
`ops_boundary`, `ops_all_groups`, `thin_handlers`, `operations_inventory`,
`stream_equivalence` and `inventory` pass. One existing expectation changed on purpose:
`research_jobs_http` now expects the batch's `origin`.
