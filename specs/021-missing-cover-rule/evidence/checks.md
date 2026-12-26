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

## Phase 6

| File | Seen failing before the code? |
|---|---|
| `musaic-app/tests/cover_after_scan.rs`, `cover_run.rs`, the list and approval tests of `ops_cover_rule.rs`, the added tests of `ops_album_saves.rs` and `ops_batches.rs` | No: written after the preparing pass, the run and the operations. Three faults of the code showed when they first ran (below) |
| `musaic-app/tests/ops_scan_records.rs` | No: written with `coverRule` |
| `musaic-api/tests/cover_rule_http.rs` (new tests), `cover_rule_acceptance.rs` | No: written after the routes |

Found by the tests: a check left stale by a research lookup, with the sweeper
idle, left an album out as `checks_unfinished` (the preparing pass now wakes the
sweeper once before it decides); a Missing album would have been recorded as
`gone`.

Because they were written afterwards, a mutation check: with the gate's hook and
the consent recheck under the lock both removed, `a_lapsed_consent`,
`a_partly_done_album_refuses_every_other_writer` and
`an_external_edit_after_the_first_track_leaves_the_album_partly_done` failed
(33 of 36 passed); both were put back.

What is narrower than its task:
- T064: `a_partly_done_album_refuses_every_other_writer` calls the gate's slot, a
  tag change, a tag edit and analysis. A save, a batch member, Fix all and an
  assistant's rename and undo are not driven; each takes its album from
  `WorkGate::album_slot` (`ops/album_saves.rs`, `musaic-services/src/batch_run.rs`,
  `check_fixes.rs`, `vocabulary.rs`, `multi_disc_convert.rs`, `agent/run.rs`,
  `agent/undo.rs`), which is what the test asserts.
- T060: `an_album_a_save_took` holds the album with an unfinished conversion, not
  with a save record.
- T066: the two "same in every state" tests are in `ops_album_saves.rs` and
  `ops_batches.rs`, where their worlds are.
- T068: that no answer carries a library path is asserted by every successful
  request of `cover_rule_acceptance.rs`, not by a test of that name.

Checkpoint (T076): fmt clean; clippy `-D warnings` clean for -db, -services,
-app, -api, -tags; catalog check clean. Tests: db 285 (8 ignored), services 417,
app 728 (1 ignored), api 473 (7 ignored) with the 9 baseline failures of the
crate. Spec 019's and 020's tests are unchanged; the shared helper
`tests/common/dispatch_world.rs` gained image answers and a builder hook.
`Cargo.lock` gained one line: `image` as a dev-dependency of `musaic-app`.

## Phase 7

| File | Seen failing before the code? |
|---|---|
| `musaic-app/tests/cover_restore.rs` | No: restore and discard were written with Phase 6. All but one test passed when first run; that one used an album tag, which changes no file |
| `a_discard_that_was_cut_short_is_finished_at_the_next_start` | Yes: kept files were still there after the start |
| `musaic-api/tests/cover_rule_http.rs` and `cover_rule_acceptance.rs`, restore and discard | No: written with the routes |

Mutation check: with the other-holder check and the discarded check removed from
`covers/restore.rs`, `a_held_album_is_refused` and
`a_discarded_album_cannot_be_restored` failed; put back. Removing the Missing
check there alone changes nothing: the row read that follows leaves Missing
albums out, so the refusal holds either way.

Added beyond the tasks: a discard cut short between recording it and removing
the files is finished at the next start. A test of the temporary files a stopped
write leaves (`a_crash_leaves_no_temporary_file_after_the_next_start`, written
after the code) was added after the count below, which it raises by one.

Checkpoint (T084): fmt clean; clippy `-D warnings` clean for -db, -services,
-app, -api, -tags; catalog check clean. Every crate, one at a time: 3033 passed,
17 failed, 22 ignored. The 17 are the starting point's (running as root): 9 in
`musaic-api`, 5 in `musaic-fsops`, 3 in `musaic-tags`;
`unwritable_config_dir_exits_1` was skipped, as there. Frontend sources were not
touched. `cargo-about`, Windows and macOS were not run.

The demonstrations: `an_untouched_album_is_restored_to_its_prior_hashes_sidecar_and_catalog_record`
(approved and restored through the operations, the same bytes, no `cover.jpg`,
the row as before) and step 5 of `cover_rule_acceptance.rs` over HTTP;
`a_crash_after_a_track`, `a_crash_after_all_tracks`, `a_crash_after_the_sidecar`
and `a_crash_during_a_restore` (nothing written again after the restart) and the
pause test of `cover_run.rs`.
