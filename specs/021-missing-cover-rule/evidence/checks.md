# Checks: spec 021

## Starting point (T001)

2026-12-26, commit `3513a8b`, Linux, as root. `frontend/dist` and
`frontend/node_modules` were present; no frontend source changes in Phases 1-5.
The synthetic library was present, so its manifest was not touched. Tests were
run one crate at a time with `unwritable_config_dir_exits_1` skipped (it hangs
as root).

| Crate | Passed | Failed | Ignored |
|---|---|---|---|
| musaic-ai | 6 | 0 | 0 |
| musaic-api | 469 | 9 | 7 |
| musaic-app | 622 | 0 | 1 |
| musaic-bpm | 15 | 0 | 0 |
| musaic-checks | 85 | 0 | 0 |
| musaic-cli | 61 | 0 | 0 |
| musaic-commands | 80 | 0 | 0 |
| musaic-core | 14 | 0 | 0 |
| musaic-db | 264 | 0 | 7 |
| musaic-desktop | 54 | 0 | 2 |
| musaic-dsp | 30 | 0 | 0 |
| musaic-events | 96 | 0 | 0 |
| musaic-fsops | 99 | 5 | 0 |
| musaic-log | 2 | 0 | 0 |
| musaic-mcp | 27 | 0 | 0 |
| musaic-net | 134 | 0 | 1 |
| musaic-resolve | 176 | 0 | 1 |
| musaic-scan | 18 | 0 | 0 |
| musaic-secrets | 39 | 0 | 2 |
| musaic-services | 345 | 0 | 0 |
| musaic-store-bench | 24 | 0 | 0 |
| musaic-tags | 121 | 3 | 0 |
| musaic-testdata | 4 | 0 | 0 |
| **Total** | **2785** | **17** | **21** |

Frontend: 1768 tests in 134 files passed (`npm test`).

The 17 failures exist before this feature; each needs a file or folder that
refuses root: `a_failing_rotation_keeps_logging_to_the_file`,
`an_unwritable_config_dir_leaves_the_console_and_never_fails`,
`bpm_all_readonly_still_publishes`, `bpm_readonly_file`,
`cover_sidecar_write_failure_logs`, `failed_rename_batch_logs_error`,
`failed_staging_is_logged`, `failure_after_dir_rename_reports_the_rename`,
`source_that_cannot_be_removed_leaves_no_copy`, `http_bpm_all_readonly`,
`http_bpm_readonly_file`, `one_file_fails`, `one_file_fails_grows`,
`read_only_file_and_directory_combinations`, `rg_readonly_file_counted_once`,
`sidecar_write_failure_is_logged`,
`trash_keeps_the_source_when_no_name_can_be_claimed`.

## Fixture (T003)

`rust/testdata/db/v30-rules.db` was written by `make_v30_cover_fixture` while
`SCHEMA_VERSION` was 30 (`schema_version` in the file reads 30).

## New test files: seen failing first?

| File | Seen failing before the code? |
|---|---|
| `musaic-db/tests/v31_migration.rs` | No: written first, but not run before the code; it could not have passed (no v31 step) |
| `musaic-db/tests/cover_runs.rs` | No: written first, not run before the code (would not have compiled) |
| `musaic-events/tests/cover_rule_changed.rs` | No: written first, not run before the code (would not have compiled) |
| added tests in `scan_owed.rs`, `merge_album_rows.rs` | No, for the same reason |

## Phase 2 checkpoint (T016)

fmt clean; clippy `-D warnings` clean for musaic-events, -db, -services, -app,
-api; catalog check clean. Tests: events 98, db 285 (8 ignored), services 351,
app 622 (1 ignored), api 469 with the 9 baseline failures. No spec 020 test was
edited beyond the version and table lists of T005.

## Phase 3

| File | Seen failing before the code? |
|---|---|
| `musaic-services/tests/cover_consent.rs` | Only by not compiling (no `cover_consent` module) |
| `musaic-app/tests/ops_cover_rule.rs` | Only by not compiling (no `cover_rule` operations) |
| `musaic-api/tests/cover_rule_http.rs` | Yes: run before the routes existed, 404 instead of 200 |

Checkpoint (T029): fmt clean; clippy `-D warnings` clean for -services, -app,
-api; catalog check clean. Tests: services 362, app 652 (1 ignored), api 470
with the 9 baseline failures.

## Phase 4

| File | Seen failing before the code? |
|---|---|
| `musaic-tags/tests/flac_layout.rs`, added tests in `cover_inputs.rs` | Only by not compiling (no `lead` module, no strict conversion) |
| `musaic-services/tests/cover_image.rs` | No: it first failed on a mistake of its own (a wrong error variant), with the module already written |
| `musaic-services/tests/cover_eligibility.rs` | No: run first after the module was written |
| the hold and check tests in `ops_cover_rule.rs` | No: written after `assess`; two needed their own setup corrected |

Checkpoint (T042): fmt clean; clippy `-D warnings` clean for -tags, -services,
-app, -api; catalog check clean. Tests: tags 132 with the 3 baseline failures,
services 391, app 657 (1 ignored).

Dependency (T039): `fs4` 1.1.1, MIT OR Apache-2.0, `rust-version` 1.75; new in
`Cargo.lock` with it: `windows-sys` and `windows-link` 0.101.0 (MIT OR
Apache-2.0), Windows only. Both licences are on the accepted list of
`musaic-desktop/notices/about.toml`. `cargo-about` is not installed here, so
`scripts/desktop_notices.py` was not run.


## Phase 5

| File | Seen failing before the code? |
|---|---|
| `musaic-tags/tests/add_picture.rs` | Only by not compiling (no `add_picture` module) |
| `musaic-services/tests/cover_sidecar.rs` | Only by not compiling (no `cover_sidecar` module) |
| `musaic-services/tests/cover_recovery.rs` | Only by not compiling (no `cover_record`, `cover_write`) |
| `musaic-services/tests/cover_write.rs` | Only by not compiling; one test then failed on a wrong column name of its own |

Checkpoint (T053): fmt clean; clippy `-D warnings` clean for -tags, -services,
-app, -api; catalog check clean. No operation calls the write or the restore.

Byte for byte: `a_restored_album_has_the_prior_hashes_and_no_sidecar` writes and
restores one album holding every layout of T030 (plain, no padding, large
padding, several paddings, an odd seektable, unknown blocks, a comment that is
not UTF-8) and compares every file of the folder. Refused instead: an ID3v2
prefix, a block of the invalid type, metadata over 64 MiB, no audio frame where
the metadata ends, any picture (block or comment), a symbolic link, and on Unix
a file with other hard links.

## Every crate once, after Phase 5

2938 passed, 17 failed, 22 ignored. The 17 failures are the starting point's
(running as root); `unwritable_config_dir_exits_1` was skipped, as there. The one
more ignored test is the `v30-rules.db` fixture generator. Frontend sources were
not touched.
