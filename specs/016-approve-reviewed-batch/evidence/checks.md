# Checks: spec 016 (backend run: phases 1 to 4)

Date: 2026-12-24. Base commit: 7d1249e. Linux container, run as root.

## Baseline (before this feature)

Known failures when run as root (file modes are not enforced): a_failing_rotation_keeps_logging_to_the_file,
an_unwritable_config_dir_leaves_the_console_and_never_fails, bpm_all_readonly_still_publishes, bpm_readonly_file,
cover_sidecar_write_failure_logs, failed_rename_batch_logs_error, failed_staging_is_logged,
failure_after_dir_rename_reports_the_rename, source_that_cannot_be_removed_leaves_no_copy,
http_bpm_all_readonly, http_bpm_readonly_file, one_file_fails, one_file_fails_grows,
read_only_file_and_directory_combinations, rg_readonly_file_counted_once, sidecar_write_failure_is_logged,
trash_keeps_the_source_when_no_name_can_be_claimed. unwritable_config_dir_exits_1 hangs (skipped).
No separate baseline run of the whole suite was made; the frontend was not touched.

## Notes settled (T002)

N1 to N26 are taken as recommended in tasks.md. Choices within them:
N1 the source is `Others::confirm_match`. N3 albums that hold editions (at most 64) are also read, for the
comparison. N5 `editions_compared` is true only when the stored release is among the held editions.
N9 the category filter is the existing `ops::review::matching_albums` (album rows and the members of
group rows). N21 the saves list also keeps a batch's saves when an album is named.

## Slice 1 (T003 to T012)

Every crate tested on its own: all pass but the baseline root-only failures (musaic-api 9, musaic-fsops 5,
musaic-tags 3). `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`
and `musaic-cli catalog --check` clean.

Failing first: the seven `batch_plan` cases against a stub, the match-only plan test and the match-only save
test. The cover-of-the-stored-release plan test passed at once (the existing kinds filter already does it), as
did the "weak match is not offered" case against the empty stub.

## Slice 2 (T013 to T025)

Every crate touched or depending on a touched crate passes but the baseline root-only failures; fmt, clippy
and the catalog check clean. Failing first: the eight `ops_batches` cases against stub operations ("not built")
and two `batches_http` cases against missing routes (405). The gate test of `batches_http` passed before the
routes existed (the gates cover every `/api` path), and so did the unchanged boundary tests.
Operations inventory: 126 to 131 rows, 60 to 65 extra routes, 122 to 127 naming an operation.


## Slice 3: approve, run, stop (T026–T049)

Gate on Linux, one crate per command, `--skip unwritable_config_dir_exits_1`:
musaic-services 262, app 403, events 90, desktop 54, cli 61, mcp 27, core 14, db 170, log 2,
scan 18, checks 85, ai 6, bpm 15, commands 76, dsp 30, net 134, resolve 158, secrets 39,
testdata 4, store-bench 24, all passing. musaic-api 445 passed / 9 failed, fsops 99 / 5,
tags 121 / 3: the 17 baseline failures of a run as root, no other. `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets --locked -- -D warnings` and `catalog --check` clean.
After the last change (no library path in the batch record) `ops_batches` (19), `batch_run`
(9), the services unit tests (30), `batches_http`, clippy, fmt and the catalog check were run
again.

Failing first: `album_batch_changed` (did not compile), the three `batch_record` unit tests
(against a store that wrote nothing), all nine `batch_run` cases (against a run that did
nothing), the approval cases of `ops_batches` ("not built"), the HTTP approval case (no
route), and the "no path is stored" assertion. The added cases of `golden_events` and
`inventory` were changed together with what they check.

Not covered as written:

- A scan starting during a run is held by a test subscriber; Stop while waiting is tested
  in `batch_run`, not through the app.
- A process that dies between a save's end and its outcome line is simulated by editing the
  record files, not by a seam.
