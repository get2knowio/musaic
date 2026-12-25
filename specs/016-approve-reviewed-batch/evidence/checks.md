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

## Slice 4: the UI (T050 to T064)

Failing first, against stubs: `lib/albumBatch.test.ts` (8 cases), `allWithheld` saying why (the "offered
when everything is read" case passed against the stub), all 24 `BatchDialog.test.tsx` cases, 13 of 14
`pages/reviewBatch.test.tsx` cases (the "not offered in Manual" case passed with no entry to offer), the 5
batch cases of `activityPanel.test.tsx` and the 2 of `useLibraryEventsStream.test.tsx`. Later, each failing
before its fix: the steady-refresh cases (`useLibraryEventsStream.test.tsx`, `useChecksStream.steady.test.tsx`)
and the running counts of the dialog. The run-time additions of the backend (`not_listed`, `other_library`,
the folder identity) failed before or with the code stubbed back.

Deviations: Review's ticks are the ones of spec 015 and stay in Manual (they serve "Research all"); a
preview page is 50 rows with lazy images, not a second virtual window; `review.test.tsx` answers the batch
routes now that its crawl presses the new buttons.

## Real app (T069 to T071)

Linux container, 4 cores, 15 GiB, release server for timings. Invented data only, replayed or offline; no
live request.

Acceptance albums (`batch_fixture`, replay), keyboard only, at 1280 × 860 and 720 × 480, each also with the
root font at 200%: entry reached by Tab (18 presses); focus starts on the dialog; totals 4 albums, 5
changes, 16 music files, 2 cover files; leaving Sunday out gives 3, 4, 8, 1 and is kept across a sort; a
double Enter on Approve sent one request; 4 saved; the files changed are Sunday's and Tides' only (tags
and `cover.jpg`); Activity lists each album. Approve, Cancel and Close stayed in view, nothing scrolled
sideways, focus returned to the entry. At 720 × 480 with 200% text the titlebar's Activity button is partly
outside the window while focused (the titlebar, not changed here). Review still lists these albums for
"Album not yet identified", since the header-only files cannot be fingerprinted; without that check it
would list the three of SC-003.

10,000 one-track albums, matches stored directly: first page of "all" 0.65 s from the server, under 0.9 s in
the page; 50 rows drawn per page; no cover to ask for (images are bounded in `BatchDialog.test.tsx`); an
album made eligible afterwards stayed out; a run saves about 100 to 200 albums a second; Stop from the dialog
4 s after pressing (2,348 saved, 7,652 not reached); killed with `kill -9` mid-run, shown as interrupted
(1,520 saved, 6,132 not reached) with nothing carried on; 10,000 save records take 40 MB, batch records
4.6 MB; the server listens 0.2 s after a start with them. Manual with the dialog open closes it, removes the
entry, and a prepare answers 403.

Found and fixed by this pass: during a large run the page asked again for the same lists on every event
until the browser refused further requests (`ERR_INSUFFICIENT_RESOURCES`), so Stop could not be sent. Event
refreshes now let a running read finish and rest after a slow one (`lib/refreshSteadily.ts`), and an
unchanged checks state is not taken again.

Not solved: with 10,000 albums Review takes many seconds to respond while events arrive (at a first load
after a server start, 13 to 15 s for one tick, the same on `main`; during a batch, up to about 30 s). The
run and its record are not affected. This is #437's subject.

Not verified in the real app: "All matching" refused and offered again is seen only as the dialog's "Try
again" (a press while the sweep still works is refused by the app before the page knows of it); a cover
approval with the network off (held editions do not survive a restart, so it is covered by
`musaic-services/tests/batch_run.rs` with the stub); a stop during a cover download; a screen reader; the
packaged window; macOS; Windows. `scripts/mac-checks/80-spec-016-batch.sh` holds the Mac checks.

## Requirements

| Requirement | Test or check |
|---|---|
| FR-001 to FR-004 | `musaic-services/tests/batch_plan.rs` |
| FR-005, FR-006 | `ops_batches.rs`, `pages/reviewBatch.test.tsx`, `lib/reviewEmpty.test.ts` |
| FR-007, FR-008 | `ops_batches.rs`, `components/BatchDialog.test.tsx` |
| FR-009 | `batch_plan.rs`, `batch_run.rs` (also a folder swapped during a run) |
| FR-010 | `pages/reviewBatch.test.tsx` (ticks) |
| FR-011 to FR-013 | `ops_batches.rs`, `BatchDialog.test.tsx` |
| FR-014, FR-015 | `ops_batches.rs`, `BatchDialog.test.tsx` |
| FR-016, FR-017 | `batch_run.rs` |
| FR-018, FR-019 | `ops_batches.rs`, `BatchDialog.test.tsx` |
| FR-020, FR-021 | `ops_batches.rs`, `pages/reviewBatch.test.tsx`, real app (Manual) |
| FR-022 | `batch_run.rs`, `ops_batches.rs`, `BatchDialog.test.tsx`, real app (Stop) |
| FR-023, FR-024 | `batch_record.rs` unit tests, `ops_batches.rs`, real app (kill) |
| FR-025, FR-026 | `ops_batches.rs`, `activityPanel.test.tsx`, `useLibraryEventsStream.test.tsx` |
| FR-027 | `lib/albumBatch.test.ts`, `BatchDialog.test.tsx`, real app (live region) |
| FR-028, FR-029 | `batches_http.rs`, `operations_inventory.rs`, `ops_batches.rs` |
| FR-030 | `BatchDialog.test.tsx`, real app (keyboard) |
| SC-001 to SC-003 | `pages/reviewBatch.test.tsx`, `batch_plan.rs`, `ops_batches.rs`, real app |
| SC-004 | `batch_run.rs` |
| SC-005 | `ops_batches.rs`, 10,000 albums |
| SC-006 | `batch_run.rs`, `ops_batches.rs`, real app |
| SC-007 | `ops_batches.rs`, `BatchDialog.test.tsx`, real app |
| SC-008 | `BatchDialog.test.tsx`, 10,000 albums |
| SC-009 | `ops_batches.rs`, `pages/reviewBatch.test.tsx`, real app |

Follow-ups: #446 (lookup evidence across restarts, commented), #469 (tag corrections in a batch), #470 (undo
of a batch).

## Final gate

Rust, one crate per command: 2,340 passed, 17 failed (exactly the root-only baseline above), 15 ignored;
`unwritable_config_dir_exits_1` skipped. `cargo fmt --all --check`, clippy with `-D warnings` and
`catalog --check` clean. The desktop boot test under `xvfb-run`: 2 passed. Frontend: lint (no error, 40
warnings), both typechecks, 119 files and 1,517 tests, build.
