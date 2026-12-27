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

## Phase 8

| File | Seen failing before the code? |
|---|---|
| `useLibraryEventsStream.test.tsx`, `scanStatus.test.ts`, `coverWords.test.ts`, `settingsCoverRule.test.tsx`, `CoverListDialog.test.tsx`, `ActivityPanel.covers.test.tsx`, `workAnnouncer.test.tsx` (new cases) | Yes: 7 files failed, 30 tests failed and 120 passed before any component, hook or word existed |
| `reviewCovers.test.tsx` and the cover cases added to `ScanStatus.test.tsx` and `activityPanel.test.tsx` | No: written after the code |
| the `free` assertions of `ops_cover_rule.rs` | Yes: no `free` field, did not compile |

One server change was needed: a waiting list's detail says the space free now
(`free`), so that the space needed is shown beside it.

Checkpoint (T097): `npm run lint` 0 errors, 39 warnings (the baseline);
`typecheck` and `typecheck:test` clean; `npm test` 1839 passed in 139 files;
`npm run build` clean.

## The real app (T104)

2026-12-26, Linux as root, headless Chromium, `musaic-api` with the built UI,
`--verification-memory-secrets`, scratch config dirs, copies of generated albums,
`--network replay` with invented image and catalog answers. No live request.
Releases were marked as chosen by writing the scratch database with the server
stopped; no lookup chose them.

| Quickstart | What was seen |
|---|---|
| 1, 4 | One list left out, each with its reason: no chosen release, art in the third track, `Folder.JPG`, no front image, an answer that is no image, a file made immutable (`not_writable`; as root a read-only mode refuses nothing). Before approval no file had changed. After it, the approved albums' tracks and `cover.jpg` were written, their audio bytes unchanged, the other albums' bytes unchanged |
| 2, 3 | Preview and activation by keyboard. A rescan with two new albums said none was ready and both were left out, in the status and in Activity |
| 5 | Restore from Activity: the folder's files equal the originals, no `cover.jpg` |
| 6 | One track edited by another program, then restore: that file left and named, the others equal the originals |
| 7 | 120 albums: paused after 5, none further started. Server killed after 15: interrupted, 15 written, 105 left out, no file changed by the restart, no temporary file left. The kill fell between albums: a partly done album was not produced here (the automated crash tests cover it) |
| 8 | Not run in the app: the seam is for automated tests only |
| 9 | Manual: unavailable, no action; back to Assisted: stopped until turned on again. Single-album cover approval was not driven (existing tests) |
| 10 | By keyboard only at 720 × 480: turn on, prepare, untick, approve, close (focus back to the opening button), restore (focus on the album). Visible focus and in view at each step. The list, preview and Activity card at 1280 × 860, 720 × 480, 640 × 430 and 360 × 240: no horizontal overflow, every dialog button on screen and reachable by Tab. 200% text was approximated by the half-size viewports and a root font-size of 200%, not a browser's text zoom. The status regions said once that the list was ready, that writing began and that it finished |

Found and fixed: at 360 × 240 the section's button ran a pixel or two past its
card (the card is 88 px wide there, beside the sidebar); no test, jsdom does not
lay out. Observed, not changed: after a restart that resumes fingerprinting, a
new list says "Looked at 0 of 120 albums" for about 100 s, while it waits for the
fingerprinting and the checks, without saying why; it then completes.

The desktop boot test (`xvfb-run`, `--ignored`) passed, 2 of 2.

## 10,000 albums (T105, SC-007)

`gen_bench_library.py`, release builds of `musaic-api` of this tree and of
`3513a8b` on the same 4-core Linux machine, `--network replay` (nothing leaves the
machine; an offline run cannot produce a waiting list, as no image could be
fetched). 1,000 albums without art had an invented chosen release. One run each,
15 requests per line. Median (longest), in ms.

| | `3513a8b` | this tree |
|---|---|---|
| `GET /api/review`, no chosen release | 217.8 (283.7) | 218.0 (284.0) |
| `GET /api/review`, rule off | 164.6 (233.0) | 177.1 (205.2) |
| `GET /api/review`, active, 1,000 albums waiting | | 183.4 (254.7) |
| `GET /api/review`, paused | | 180.1 (234.8) |
| `GET /api/review` while the list is prepared (n=113) | | 216.9 (297.9) |
| `GET /api/cover-rule`, off / waiting / paused | | 1.9 (2.5) / 2.6 (3.0) / 2.2 (2.6) |
| preview | | 1.0 (1.2) |
| activation (once) | | 7.4 |

Preparing the list of 10,000 albums took 138 s (1,000 eligible, 9,000 left out);
one run's detail is 2.3 MB and took 54 ms (68.7).

## Requirements

| Requirement | How it was verified |
|---|---|
| FR-001, FR-004, FR-005 | `ops_cover_rule.rs` (status, lapses, pause, resume, the release rule untouched), `cover_consent.rs`, the pause and stop tests of `cover_run.rs`; real app steps 7 and 9 |
| FR-002, FR-003 | preview and activation tests of `ops_cover_rule.rs`, `settingsCoverRule.test.tsx` |
| FR-006, SC-006 | `activating_writes_no_library_file_and_no_catalog_row`, `preparing_changes_no_file_folder_or_match`, `a_waiting_list_changes_nothing_however_many_passes`; real app: hashes and times unchanged before approval |
| FR-007 to FR-010 | `cover_eligibility.rs`, `cover_image.rs`, `cover_sidecar.rs` |
| FR-011, FR-012 | `cover_after_scan.rs`, `a_list_shows_release_image_tracks_and_space_and_each_reason`, `CoverListDialog.test.tsx` |
| FR-013, FR-014 | the approval tests of `ops_cover_rule.rs`, `a_list_being_prepared_at_a_restart_is_interrupted`, the crash tests of `cover_run.rs` |
| FR-015 to FR-018 | `cover_recovery.rs`, `cover_write.rs`, `add_picture.rs`, the at-its-turn tests of `cover_run.rs` |
| FR-019 to FR-021, SC-005 | `cover_run.rs` (events, waits, the four crash points, holds) |
| FR-022 to FR-024, SC-003, SC-004 | `cover_restore.rs`, `cover_write.rs`; real app steps 5 and 6 |
| FR-025 | `no_text_claims_every_change_can_be_undone`, `coverWords.test.ts` |
| FR-026 to FR-028, SC-001, SC-002 | `six_albums_one_qualifies_and_only_it_changes`, `an_album_left_out_stays_in_review_as_before`, the gate tests of `cover_run.rs` |
| FR-029 | `nothing_expires_by_itself`, the discard tests of `cover_restore.rs` |
| FR-030 | `operations_inventory.rs`, `thin_handlers.rs`, `ops_boundary.rs`, `useLibraryEventsStream.test.tsx` |
| FR-031 | the existing album save and batch tests, unchanged in what they assert |
| SC-007 | the measurements above |

## Not verified

macOS and Windows: no test run, window or volume (the manual checks are
`scripts/mac-checks/98-spec-021-missing-cover-rule.sh`). VoiceOver or any other
screen reader. A browser's own 200% text zoom. Live MusicBrainz or Cover Art
Archive answers. A real power loss. A kill between two tracks of one album in the
running app. A volume that runs out of space in fact. `cargo-about`.

## Follow-ups

#496 in-place unsynced FLAC metadata saves; #497 hard links cannot be detected
by cover writes on Windows (N3); #498 offline, confirmed albums never qualify;
#499 a lookup can leave check results stale with no sweep wake; #500 exercise
every writer against a partly done cover album. Not filed here (number: none):
whether writes without an approval at that time should ever be allowed; the
catalog's embedded-art flag looks at the first track only; a list waiting on
fingerprinting or checks does not say so.

## Final gate (T108)

2026-12-26, one crate at a time: 3034 passed, 17 failed, 22 ignored; the 17 are
the starting point's, by name; `unwritable_config_dir_exits_1` skipped. One test
of phase 6, `research_does_not_wait_for_the_list`, failed once by a race (the
list was still `owed` when it asserted `evaluating`); it now accepts either, and
passed 8 runs in a row. `cargo fmt --check` clean; clippy `-D warnings` clean for
`musaic-app` and `musaic-api` (the crates touched since T084); catalog check
clean. Frontend as at T097. The tree held this change uncommitted, not a clean
checkout; `git status` shows nothing of the never-commit list besides the
untracked synthetic-library link.

## Follow-up issues

#496 to #503 are filed: #496 in-place metadata saves, #497 hard links on Windows, #498 offline albums, #499 stale checks after a lookup, #500 writers against a partly done album, #501 the question of writes without an approval at that time, #502 the first-track art flag, #503 saying why a list is waiting.

## Review

2026-12-26, by hand, against `origin/main...976b740`. Each defect below was
found by reading. Those with a test were seen failing on the reviewed code and
pass now.

| Found | Fixed | Test |
|---|---|---|
| Unused images are removed when a run ends or a list is cancelled, also while another list is being prepared: an image just fetched and not yet named was deleted, and the album failed at its turn | the preparing pass holds a lock from the fetch until the list names the image; the removal is skipped while it is held | `an_image_just_fetched_is_not_removed_as_unused` |
| An album renamed as its turn began was recorded `gone` | the album's slot is taken first, then the record is read again | `an_album_renamed_as_its_turn_begins_is_written_and_not_gone` |
| An approval that failed in the database after its record was saved answered with an error and was carried out | the record is taken back; a list left waiting beside its record is ended at the next start | `an_approval_that_fails_writes_nothing` |
| A database error after an album was written skipped its events and the re-read of its row | logged, and the rest goes on | `a_written_album_is_announced_when_the_database_cannot_note_it` |
| A partly done album whose folder went and came back stayed Missing for ever: the scan left it alone because it was held, and a Missing album cannot be restored | the scan does not leave out a held album whose row is Missing | `a_partly_done_album_whose_folder_went_and_returned_can_be_restored` |
| After a crash just before `cover.jpg` was created, a later identical one of the collector's would have been removed by a restore | the sidecar is dropped from the record when it is read back as never created | `a_sidecar_never_created_is_not_taken_for_the_runs` |
| A restore that failed before the first file made a wholly written album partly done, and held it | read back as written | `a_restore_that_fails_before_the_first_file_leaves_the_album_written` |
| A track given a hard link, or replaced by a symbolic link, after the write made every restore of the album fail | a hard link is no obstacle (the other name keeps its content); a symbolic link is left as edited and the other tracks are restored | `a_lead_is_put_back_in_a_file_linked_since`, `a_link_put_in_a_tracks_place_is_left_and_the_others_are_restored` |
| Metadata between 48 and 64 MiB could exceed 64 MiB with the picture, and was then refused by the restore | such a track is `layout_unsupported` | `a_lead_that_could_not_be_put_back_is_not_added_to`, `metadata_too_large_to_be_put_back` |
| A track whose name is over 236 bytes had no room for the temporary name, found out only at its turn | such a temporary file is named by a digest | `a_track_with_the_longest_name_is_written` |
| A rename that reports a failure but was done was counted as not written, and what was kept of the file was dropped | the file is read back before that is decided | `a_new_file_in_place_counts_as_written_whatever_the_rename_said` |
| Another writer could take an album between the question whether it is held and the taking of its place | the question is asked with the place taken | `a_held_album_is_asked_about_with_its_place_taken` (not seen failing) |

Fixed without a test of its own: an error reading the consent just before the
write left the album `writing`; turning the rule on could end a list prepared
under the new consent; a run carried out from a copy of its record did not look
at the state again; a sidecar was forgotten when the folder could not be listed
after creating it; a restore did not look again whether the recovery was
discarded meanwhile, nor at a held folder; a list's detail and its approval read
every image in full (now the size only: whether the bytes are still the image is
checked at the album's turn).

Tests that proved too little: with the check removed, nothing failed for a scan
that starts during a turn, a restore during a scan, or a start with the album's
folder away. Added: `a_scan_that_starts_during_the_turn_is_waited_for`,
`a_restore_during_a_scan_is_refused_and_changes_nothing`,
`an_interrupted_album_whose_folder_is_away_at_the_start_is_read_back_later`
(each fails without its check),
`an_edit_of_the_last_track_before_the_write_leaves_the_album_whole`,
`a_file_that_would_not_be_the_recorded_one_is_left`,
`a_rename_that_fails_over_the_old_file_writes_nothing`. A fixed sleep in
`an_absent_library_folder_is_waited_for_and_marks_nothing` now waits for turns.
Still without a test that fails when it alone is removed, because another check
covers it: the Missing check of a restore, the comparison of the tracks at the
turn (repeated before the first write), and the library and consent comparison of
an approval.

After the fixes: tags 146 passed with the 3 baseline failures, services 424, app
759 (1 ignored), api 474 (7 ignored) with the 9 baseline failures and
`unwritable_config_dir_exits_1` skipped. fmt, clippy `-D warnings` (tags,
services, app, api) and the catalog check clean. `cover_run`, `cover_restore` and
`cover_after_scan` passed 5 more runs in a row. No frontend source changed, so its
checks were not run again; nothing was run on Windows or macOS.

## Follow-ups 504 and 505

#504, confirmed. After a multi-disc conversion a restore reached only the first of
the run's discs that are now one album, and following a merged disc's entry to the
surviving folder by name removed the survivor's own identical `cover.jpg`. A restore
now covers every disc, decides damage for all of them before the first write, and
leaves the cover file of a merged entry alone; the check that a file is exactly what
the run left is unchanged. `cover_merged_discs.rs` (8 tests): 7 seen failing first;
`a_disc_left_in_between_refuses_the_conversion` passed before the fix, so a
conversion was already refused while a disc is partly done. The rows
(`two_written_albums_of_one_run_keep_their_history`) behaved as intended before too.
Activity keyed its rows by album id; its new test was seen failing (duplicate keys).

#505, confirmed. The consent file did change at once, but turning the rule off opened
and wrote the database while a restore was replacing it, a run ended by it did the
same, and a list whose consent was withdrawn just before a crash waited for ever. Now
the consent file changes first, the database part waits until the file is there
again, and every later check of the consent ends what is owed. Seen failing first:
`turning_the_rule_off_during_a_restore_holds_at_once_and_ends_the_lists_after`,
`pausing_during_a_restore_holds_at_once`,
`a_list_whose_consent_was_withdrawn_is_ended_at_the_next_start`,
`a_run_ends_only_once_the_restore_is_over`. Right already, and kept as tests:
`a_refused_restore_leaves_no_list_of_a_rule_turned_off_meanwhile`,
`a_paused_or_unreadable_consent_ends_no_list_at_the_next_start`, and
`a_list_from_before_a_restore_is_never_written` (its last assertion, on the row's
state after a pass, was wrong and was removed: such a list is neither shown nor
approvable, but its row is not ended).

Tests: db 286 (8 ignored), services 424, app 774 (1 ignored); fsops 99 with the 5
baseline failures, api 474 (7 ignored) with the 9 baseline failures and
`unwritable_config_dir_exits_1` skipped. `cover_run`, `cover_after_scan` and
`cover_merged_discs` passed 5 runs in a row. fmt, clippy `-D warnings` (db, fsops,
services, app) and the catalog check clean. Frontend: 1840 tests, lint, both type
checks and the build. Nothing was run on Windows or macOS.

## Follow-ups 507, 508 and 509

#507, confirmed. A track renamed after the run was reported missing and never restored.
A restore now finds it by the exact recorded digest among the plain files of the album's
own folder, which is read only when a recorded name is gone; the new name is recorded
before the file is replaced. Several files with the content are all left
(`left_copies`), and so is a renamed cover file (`left_renamed`). With the new behaviour
disabled 7 of the 30 tests in `cover_write.rs` failed. The two tests through the app
(`cover_restore.rs`, `cover_merged_discs.rs`) were written after the fix and not seen
failing.

#508, confirmed. A stop between the commit of a rename or merge and its event left the
record naming an album the library no longer had, and the album could not be restored.
At start each record now follows its albums from stored state. With that step disabled 5
of the 7 tests in `cover_moved_unheard.rs` failed; the two that passed show what must
stay untouched. A record whose database rows were pruned, and that no conversion record
explains, is not repaired: the restore says so.

#509, confirmed. The work gate keeps writers out of a restore, but reads take neither it
nor the file's lock, and opening a connection could create the file. Between the two
renames an open made an empty database, or met an I/O error. Every open now waits for
the replacement alone and never creates a file (`musaic-db/src/file.rs`); pausing the
automation rule during a restore goes by its consent file. Seen failing first:
`opening_a_database_that_is_not_there_creates_no_file`,
`readers_during_a_restore_never_meet_a_missing_or_empty_file` (2 of 3 runs),
`reads_repeated_through_restores_are_all_answered` (2 of 3 runs),
`pausing_during_a_restore_goes_by_the_consent_alone`. The three tests of the wait itself
were written with it.

Two tests failed once on macOS, both by a race in the test. In
`a_scan_that_starts_during_the_turn_is_waited_for` the scan could ask what is held just
when the turn had recorded its write: it then left the album alone, as it should, had
nothing to wait at and ended, and the run wrote the album. The turn now goes on once the
scan is at the album. In `unfinished_checks_hold_it_back_until_a_retry_makes_them_final`
the rerun the fingerprints ask for could complete after the test had marked the newest
run failed, and so replaced it; the test now waits until no check run is to come. The
cover rule is not active there and runs no check. Both failures were reproduced with
delays put in for it (removed), and both tests then passed 20 of 20 runs, and 20 of 20
more with every core busy.

Tests: db 291 (8 ignored), services 434, app 785 (1 ignored), checks 85, secrets 39 (2
ignored), ai 6, cli 61, resolve 176 (1 ignored), store-bench 24, log 2, desktop 54 (2
ignored); fsops 99 with the 5 baseline failures, api 474 (7 ignored) with the 9 baseline
failures and `unwritable_config_dir_exits_1` skipped. `cover_moved_unheard`,
`cover_restore`, `cover_merged_discs`, `cover_run`, `research_dispatch`,
`reads_during_restore` and the db tests of the wait passed 5 runs in a row. fmt, clippy
`-D warnings` (db, fsops, services, checks, app, api) and the catalog check clean.
Frontend: 1840 tests, lint, both type checks and the build. Nothing was run on Windows
or macOS.

## Follow-up 510

Confirmed: two tracks of a run that exchanged names were both reported `left_edited` and
neither was restored, as every recorded name was still there and the folder was not read.
A name that holds another track of the run now counts as lost too, and the lost tracks are
matched to the folder's files together, one file to one track. Each file is read at most
once for this, and only the recorded names when none is lost. The read-back of a stopped
restore uses the same search, so a stop before the new names were recorded no longer calls
the tracks edited. A track whose name another took and that is nowhere is `left_missing`.
What stays: a track renamed and edited is not found, and one whose name holds content the
run did not record is `left_edited` without a search.

Seen failing first in `cover_write.rs` (8 of the 10 new tests):
`tracks_that_exchanged_names_are_each_restored`,
`a_restore_of_exchanged_names_stopped_at_any_file_is_finished_by_another`,
`an_edited_track_beside_exchanged_names_is_left`,
`one_of_two_exchanged_tracks_that_was_edited_is_left`,
`a_track_whose_name_another_took_is_missing_not_edited`,
`a_copy_of_one_of_two_exchanged_tracks_leaves_that_one`,
`identical_tracks_are_restored_under_whatever_names_they_have`,
`tracks_alike_only_as_written_are_left_once_one_is_renamed`. The other two,
`names_exchanged_again_after_a_stopped_restore_are_followed` and
`more_files_than_identical_tracks_are_all_left`, passed before as well. The five new tests
through the app (three in `cover_restore.rs`, two in `cover_merged_discs.rs`) were written
after the fix and failed with the old sources put back. The unit test of what is read
(`the_folder_is_read_only_when_a_name_is_lost_and_each_file_once`) was written with it.

Tests: services 445, app 790 (1 ignored), api 474 (7 ignored) with the 9 baseline failures
and `unwritable_config_dir_exits_1` skipped. fmt, clippy `-D warnings` (services, app) and
the catalog check clean. No frontend source changed. Nothing was run on Windows or macOS.

## The hang in reads during a restore

`reads_repeated_through_restores_are_all_answered` hung on Linux and Windows in CI. Its
readers read until the restores are done, and a restore that failed panicked without
telling them, so they went on for good and the message was never shown. No lock was held in
a circle. What made a restore fail was in the product:

- Elsewhere than on Windows, a connection opened before the restore could close while the
  files were moved. The last one to close removes the WAL, which was there when asked for
  and gone when moved: "Couldn't replace live DB: No such file or directory". Reproduced
  with every core busy, once in 60 runs.
- On Windows a file in use is not moved. A read that had a connection and asked for another
  (the automation rule's status does) waited for the replacement, which waited for the
  first connection, for 10 seconds, and was then refused. Not run on Windows: shown with a
  rename made to refuse a file the process has open, 6 of 6 runs. Which of the two the
  Windows job met is not known, as its message was lost.

The replacement now first waits, at most 10 seconds and with the file still whole, for the
connections of other threads to close, and a thread that has one may open another
meanwhile. A WAL that is gone when it is to be moved is no error. The app never froze for
good; a restore could be refused, with the database put back.

Found on the way: when the live file itself could not be moved, putting things back removed
it. Only the restored file is removed now, and only once it is there.

Both tests of reads through restores now end their readers whatever happens and fail by a
deadline of their own. Seen failing on the old code:
`a_restore_waits_for_a_thread_that_opens_a_second_connection`,
`a_restore_that_cannot_move_the_live_file_leaves_it_and_lets_opens_in` (db) and
`a_restore_does_not_wait_for_a_read_that_waits_for_it` (app).
`a_connection_that_stays_open_is_waited_for_only_so_long` was written with the wait.

`reads_during_restore` and `open_during_restore` each passed 200 of 200 runs with every core
busy, and the first 25 of 25 with the refusing rename. Tests: db 294 (8 ignored), services
445, app 791 (1 ignored), api 474 (7 ignored) with the 9 baseline failures and
`unwritable_config_dir_exits_1` skipped. fmt, clippy `-D warnings` (db, app) and the catalog
check clean. Nothing was run on Windows or macOS.
