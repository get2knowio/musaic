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
- The tracklist backfill in `musaic-services/src/production.rs`, the track list
  of the track-gaps fix and an album lookup through `sources.rs` had no test
  here; the review below added `musaic-services/tests/chosen_match.rs`. The pre-upgrade copy is tested in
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

## Gate after slice 3

- Rust, whole workspace, per crate: 2181 passed, 17 failed (the baseline list,
  all from running as root), 9 ignored; `unwritable_config_dir_exits_1`
  skipped.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked
  -- -D warnings`, `musaic-cli catalog --check`: clean.
- `musaic-services --test album_save`: 13 passed. A file that cannot be
  written is made with a directory at the temporary name, since permissions do
  not stop root.
- Failing first: the service and ops tests, against stubs or missing writers.
  The HTTP tests (`album_saves_http.rs`, the additions to `editions_http.rs`)
  were written beside their routes and not seen failing.
- Frontend not touched and not rerun.

## Gate after slice 4

- Rust, whole workspace: 2200 passed, 17 failed (the baseline list, all from
  running as root), 9 ignored; `unwritable_config_dir_exits_1` skipped.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked
  -- -D warnings`, `musaic-cli catalog --check`: clean. The boundary tests ran
  with the workspace.
- SC-004: `musaic-services --test album_save_reconcile` (7). SC-005 and the
  rest of T055 to T057: `musaic-app --test ops_album_saves`. The scan's hold
  (T057) is tested there, not in `ops_scan.rs`.
- Failing first: the reconcile tests (against a stub), the swap of two names
  with the collector's own tags (a real fault in the save's row moves), the
  HTTP reconcile and dismiss test. The app tests failed only for the missing
  stop seam; the retention tests were written with their code.
- A stop is made by the `StopAt` seam and a reopened record store, or a second
  app on the same config folder; no process was killed.
- Frontend not touched and not rerun; desktop boot test not rerun.

## Gate after slice 5 (UI)

- Frontend: lint 0 errors (the same warnings as the commit before), both type
  checks clean, 108 files, 1390 tests, build ok. No Rust changed.
- Failing first: `approve.test.tsx`, `outcome.test.tsx`, `albumSave.test.ts`,
  the Activity section's tests and the two stream tests.
- Keyboard, sizes and announcements: checked in the running app (see "Real-app verification").

## Gate after slice 6 (other sources)

- Rust (`musaic-resolve`, `musaic-services`, `musaic-app`, `musaic-api`): 1160
  passed plus the fixed preview test; the other 9 failures are baseline ones
  (running as root). fmt and clippy clean.
- Frontend: lint 0 errors (38 warnings, as before), type checks clean, 107
  files, 1374 tests, build ok.
- Not seen failing first: the slice 6 Rust tests and the source tests of the
  dialog were written with or after their code.
- A save records what rewritten files could not keep (seen failing first).
- The album panel's own corrections are read-only now, and the apply registry
  and its progress display are gone.

## Gate after slice 7 (shortcuts withdrawn, documentation)

- Rust (`musaic-api`, `musaic-app`, `musaic-services`): 1002 passed, 1 ignored;
  the 9 failures are baseline ones (running as root), and
  `unwritable_config_dir_exits_1` was skipped (it hangs as root). fmt and clippy
  clean. Frontend: lint 0 errors, type checks clean, 108 files, 1382 tests,
  build ok.
- Seen failing first: `the_withdrawn_direct_writes_are_refused` (the apply
  stream answered 200). `noDirectWrites.test.ts` was written after the code was
  gone and never failed.
- T084: no new test; the existing tests of those flows pass unchanged except
  where they drove a withdrawn route.
- Goldens: `golden/api/{cases,deliberate,route_order,routes}.json` lost the
  requests of the two removed routes, with the reason in `_meta.removed_routes`.
  `wired.json` is unchanged; the refused track-gaps fix is a listed difference
  in `wired_golden.rs`.

## Review by hand after slice 7

Claims above that did not hold, now corrected in the code, each with a test:

- "No track goes missing" (T053, T054): a chain of renames with one name taken
  could leave a track under its hidden temporary name, in a save that counted
  as ended; a stop between a move's link and its unlink left one track under two
  names. A track that can have neither of its names now gets a visible one,
  recorded before it is used, and the save says so.
- "Nothing is marked Missing because of a save": the row refresh did so when the
  folder could not be read.
- "The scan leaves the album alone" (T057): a scan that was already saving put
  back the row it had read at its start.
- "A repeat answers its save" (T035): not for a stored match, which the save
  itself drops; and other ticks under one key were taken for the same request.
- A supplied cover was held in memory only until the cover step.
- FR-008: approving the edition that a lookup had stored did not mark it.

Seen failing against the code before the change: the rename chain, the track
with neither name, the caught track with neither name, the link and unlink, and
the Missing mark. The other tests were written with their fixes. Flushing the
written files to disk (`sync_file`, `sync_dir`) has no test.

## Real-app verification (T094 to T098)

The debug `musaic-api` serving the built UI, scratch config, keys in memory, the
invented editions fixture (`--network replay`), Chromium driven by Playwright by
keyboard. The fixture's files have tags and no audio frames. Screenshots are
beside this file.

Verified:

- Approve at 1280 x 860 and 720 x 480, at 100% and at 200% text (root font size):
  Look up editions, See the changes, untick, Approve, outcome, Close, Activity.
  Each control was reached by Tab with a visible focus ring, Approve and Close
  were in view, no sideways page scroll, focus returned to Compare editions.
- Files read before and after: the ticked changes were written; the unticked
  year and title were not.
- Stale: a track replaced between preview and Approve: "Nothing was written: a
  file changed.", nothing written, no save record.
- Twice: the same request again answered with the first save and changed no
  file time; the same key with another selection answered 409 `key_reused`.
- Partly saved: one file made immutable (`chattr +i`): 7 of 8 saved, the reason
  shown, Activity listing it, opened from there and dismissed.
- Interrupted: renames delayed with `strace` and the server killed with SIGKILL
  in the middle of the save. The next start marked 14 changes confirmed and the
  rest interrupted and wrote nothing; the preview of what was outstanding held
  only the four unwritten files, the cover file and the match, and approving it
  wrote only those.
- Manual, set and then restarted: the preview opened unticked, Review offered no
  "Fix all", and `quick-fix-all` answered 403. A mode change with a preview open
  cleared the ticks and said so.
- A migrated shortcut ("Fill missing tags…") opened the changes dialog and wrote
  nothing.
- Announcements, read from the live regions: preview ready, saving, saved,
  partly saved, the refusal and the mode change.
- Timing (SC-010): a supplied cover written into twelve 30 MB files: accepted
  after 0.055 s, first change confirmed by 0.081 s, finished in 0.103 s. Four
  Xeon 2.10 GHz cores, 15 GB, ext4 on a virtual disk, debug build, warm page
  cache, padded synthetic files.

Found by the pass and fixed, each with a test seen failing first:

- A save's end was announced again by the announcer each time the dialog or
  Activity closed.
- With no match held the dialog also said it was working out the changes, and a
  lookup that found nothing said nothing.
- The outstanding preview called the earlier approval's values "From your files ·
  not certain" and its artwork unshowable.
- The dialog still said a cover of your own "is not written".

Not verified: a screen reader, an input method, the packaged desktop window,
force quit there, a case-only rename on a case-insensitive volume (all in
`scripts/mac-checks/60-spec-014-album-save.sh`); live MusicBrainz or Cover Art
Archive answers; a browser's own zoom; an out-of-date notice raised by an event
while the dialog was open (covered by `stale.test.tsx`).

## Final gate (T103)

On the final tree, not committed by the session that ran it.

- Rust: 2207 passed, 17 failed, 9 ignored. The 17 are the failures untouched
  code has when the tests run as root; `unwritable_config_dir_exits_1` was
  skipped (it hangs as root). fmt, clippy `-D warnings --locked` and
  `musaic-cli catalog --check` clean.
- Frontend: lint 0 errors (38 warnings), both type checks clean, 109 files,
  1386 tests, build ok.
- Desktop boot test under `xvfb-run`: 2 passed.
- Issues filed: #454 (undo from Activity), #455 (bulk fix to exact writes),
  #456 (whether a lookup stores a match), #457 (several albums at once).
- Only a Mac can confirm: see `scripts/mac-checks/60-spec-014-album-save.sh`.

### Requirements and success criteria

- FR-001: `AlbumChangesDialog/approve.test.tsx`, `musaic-app/tests/ops_album_saves.rs`
- FR-002: `AlbumChangesDialog/approve.test.tsx`
- FR-003: `AlbumChangesDialog/approve.test.tsx`
- FR-004: `AlbumChangesDialog/approve.test.tsx`
- FR-005: `musaic-services/tests/album_write.rs`, `musaic-app/tests/ops_album_saves.rs`
- FR-006: `musaic-services/tests/album_write.rs`, `musaic-app/tests/ops_album_saves.rs`
- FR-007: `musaic-services/tests/album_save.rs`
- FR-008: `musaic-db/tests/mb_anchor.rs`, `musaic-services/tests/chosen_match.rs`, `musaic-services/tests/change_plan.rs`, `musaic-app/tests/ops_album_saves.rs`
- FR-009: `musaic-services/tests/change_plan.rs`, `musaic-app/tests/ops_album_saves.rs`
- FR-010: `musaic-app/tests/ops_album_saves.rs`
- FR-011: `musaic-app/tests/ops_album_saves.rs`; real-app pass (stale)
- FR-012: `musaic-app/tests/ops_album_saves.rs`
- FR-013: `musaic-app/tests/ops_album_saves.rs`
- FR-014: `musaic-services/tests/album_save.rs`
- FR-015: `musaic-app/tests/ops_album_saves.rs`
- FR-016: `musaic-app/tests/ops_album_saves.rs`, `AlbumChangesDialog/approve.test.tsx`; real-app pass (twice)
- FR-017: `musaic-app/tests/ops_album_saves.rs`, `musaic-api/tests/album_saves_http.rs`
- FR-018: `musaic-services/tests/album_save.rs`, `musaic-services/tests/album_save_reconcile.rs`
- FR-019: `musaic-services/tests/album_save.rs`, `musaic-services/tests/album_save_reconcile.rs`
- FR-020: `musaic-services/tests/album_save.rs`, `AlbumChangesDialog/outcome.test.tsx`
- FR-021: `musaic-services/tests/album_save_reconcile.rs`
- FR-022: `musaic-services/tests/album_save_reconcile.rs`; real-app pass (killed)
- FR-023: `musaic-app/tests/ops_album_saves.rs`
- FR-024: `musaic-app/tests/ops_album_saves.rs`; real-app pass (killed)
- FR-025: `musaic-app/tests/ops_album_saves.rs` (the scan holds the album)
- FR-026: `musaic-api/tests/deliberate.rs`, `frontend/src/test/noDirectWrites.test.ts`
- FR-027: `musaic-services/tests/change_plan.rs`, `musaic-app/tests/ops_editions.rs`, `AlbumChangesDialog/sources.test.tsx`
- FR-028: `musaic-api/tests/deliberate.rs`, `musaic-app/tests/ops_fixes.rs`
- FR-029: `musaic-db/tests/mb_anchor.rs`, `musaic-resolve/tests/anchor_compare_and_set.rs`
- FR-030: `musaic-app/tests/ops_settings.rs`
- FR-031: `AlbumChangesDialog/approve.test.tsx`; real-app pass (Assisted)
- FR-032: `musaic-app/tests/ops_fixes.rs`, `musaic-api/tests/cleanup_mode_http.rs`; real-app pass (Manual)
- FR-033: `frontend/src/hooks/useCleanupMode.test.tsx`; real-app pass
- FR-034: `musaic-app/tests/ops_settings.rs`, `musaic-api/tests/cleanup_mode_http.rs`
- FR-035: `musaic-app/tests/ops_agent.rs`
- FR-036: `components/activityPanel.test.tsx`
- FR-037: `AlbumChangesDialog/outcome.test.tsx`
- FR-038: `AlbumChangesDialog/outcome.test.tsx`, `components/albumSaveAnnouncer.test.tsx`; real-app pass
- FR-039: `musaic-services/src/album_save_record.rs` (retention)
- FR-040: `musaic-app/tests/ops_boundary.rs`, `musaic-api/tests/thin_handlers.rs`, `musaic-api/tests/operations_inventory.rs`
- FR-041: `musaic-services/tests/album_save.rs` (the listed name in the record and the rows), `musaic-services/tests/album_save_reconcile.rs` (one file under two names); a volume that stores names in another form, or ignores case, is a Mac check
- FR-042: the routes take one album; `musaic-api/tests/deliberate.rs` (the direct writes are gone)
- FR-043: `musaic-db/tests/v25_migration.rs`, `musaic-api/tests/schema_upgrade_copy.rs`, `musaic-db/tests/backup_restore.rs`
- FR-044: `musaic-services/tests/album_save.rs`
- SC-001: `musaic-app/tests/ops_album_saves.rs`; real-app pass
- SC-002: `musaic-app/tests/ops_album_saves.rs`; real-app pass (stale)
- SC-003: `musaic-app/tests/ops_album_saves.rs`, `musaic-api/tests/album_saves_http.rs`; real-app pass (twice)
- SC-004: `musaic-services/tests/album_save_reconcile.rs`
- SC-005: `musaic-app/tests/ops_album_saves.rs`; real-app pass (killed)
- SC-006: `ops_settings.rs`, `ops_fixes.rs`, `ops_editions.rs`, `useCleanupMode.test.tsx`
- SC-007: `components/activityPanel.test.tsx`
- SC-008: `musaic-api/tests/deliberate.rs`, `noDirectWrites.test.ts`
- SC-009: the dialog tests; real-app pass; a screen reader only on a Mac
- SC-010: real-app pass (timing)
