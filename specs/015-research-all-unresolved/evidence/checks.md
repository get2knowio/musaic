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
the guard case passed, and its launch-cookie part accepted any 4xx, so it could not fail: see
"Review after the build") and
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

## Slice 4, the Review UI (T062)

Seen to fail first: the matching and offer cases of `lib/reviewScope.test.ts` (13, on a stub),
`lib/reviewSelection.test.ts` (4), the Research all title in `lib/researchBatches.test.ts`,
`ResearchAllDialog` `preview` (7), `shared` (6) and `confirm` (7, on a stub component),
`pages/reviewResearch.test.tsx` (13 of 14), the checkbox case of `reviewLarge`, the preview case
of `panelActions`, the rename case of `useLibraryEventsStream` and the research-all case of
`activityPanel`. Passed on the stubs, so not seen to fail: "no event touches an open preview",
"not offered for a Missing album", the empty suggestions and failed cases, the Fix all title.
The `actionEffects` row was written after the code.

Settled from the backend run: the long-run publish is `[127, 1, 2]` pages, because setting the
library folder leaves an unsent outbox notice (`epoch_changed`) that the first publish drains.
The exact assertion is back, with that reason.

## Final gate (T072)

`cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and
`catalog --check` clean, no catalog file regenerated. Rust, per crate: 2288 passed, 17 failed
(the list above), 11 ignored; `unwritable_config_dir_exits_1` skipped. Desktop boot test under
`xvfb-run`: 2 passed. Frontend: lint 0 errors (39 warnings), both type checks, 1451 tests in 115
files, and the build.

## Real app (T068, T069)

`musaic-api`, release or debug, offline, memory secrets, on `research_fixture`'s albums, driven
by Playwright's Chromium.

- Preview, confirm and result at 1280 × 860. The library files equalled their copy. Request
  rows differed, and so did the scan's and checks' own tables (the UI starts a scan when it
  opens) and the pairing; the `albums` rows did not. The strict comparison is the test
  `research_writes_only_requests`.
- A pairing revoked (through the API) between preview and Send: nothing queued, no batch, the
  preview asked again.
- A filtered Review: "Research the 10 matching albums", then two rows ticked with Space and
  "Research the 2 selected albums". Escape returned focus to the button.
- Keyboard only at 720 × 480 and 1280 × 860, each at 100% and at 200% text (root font size):
  preview, untick, hint (Enter in it sent nothing), Send, result, Escape, cancel the batch in
  Activity. Focus visible and in view at each stop, no sideways page scroll, the live region
  said "Preview ready" and "Finished" once each.
- One request of the batch set to awaiting review by SQL, standing in for an assistant's
  answer: Cancel stopped the other three and kept it.
- Stop and Continue, at 720 × 480 and 200% text on the 10,000-album data: stopped with 512
  queued, Continue queued the other 3603 and reported the 512 as already requested. The dialog
  had last been told 498, so it now says "after at least".

Found and fixed here: the refusal messages said "Preview again" although the dialog had
already done so; the Activity section was headed "Research from Fix all" over Research all
batches; `matchingAlbums` ran on every render of Review.

## 10,000 albums (SC-007, T070)

Xeon at 2.10 GHz, 4 CPUs, 15 GB, Linux; release `musaic-api`. The generated collection, with
stand-in fingerprints and written attempts of every outcome, Missing albums and ignored
findings. 4115 albums to ask (3950 identification, 165 artwork; no metadata question, since
the tag check cannot complete offline).

| Measure, 20 times | Median | Slowest |
|---|---|---|
| `POST /api/research/preview` | 231 ms | 272 ms |
| Press to the shown preview | 250 ms | 344 ms |

One confirmation of all of them: 6.0 s, 4115 queued, none blocked or failed, equal to the
preview's count.

The presses were timed after the startup scan had finished. During that scan, and for a while
after a restart, Review's page was too busy to answer within 30 s; a build without this
spec's UI changes spent its time in the same places (see #437). This branch changes nothing that
runs then on the server: the scan, the post-scan checks, the event relay and `review.snapshot`
are as on `main`, the classifier runs only for a preview, and offline the sweep skips the one
check that looks albums up, so no attempt is written. In the page it adds one list of matching
albums per new snapshot.

## Review after the build

Found and fixed, each with a test that failed on the code before:

- An unfinished lookup was in the resolver's memo for a moment, and a second lookup of the album
  waiting for it could record it as "no match", so an offline album would have been asked about.
  The resolver no longer keeps such an answer.
- When the list changed while paging, the albums taken out were listed again, and only a screen
  reader was told. It is now said in the dialog, and the new list starts from its top.
- "Previous albums" stepped by the rows on screen: overlapping pages after a short last page, and
  no way back from a page past the end.
- A refused Continue said "Nothing was sent" although the first part had been queued.
- The header said "5 albums, 5 requests" beside "Send 4 requests"; it now says how many of them
  are already requested.

Tests: the guard case now expects the launch gate's exact 403. The classifier's property test now
requires every kind of question and every reason to come up. Seen to fail with the code broken on
purpose: "no event touches an open preview", "not offered for a Missing album", the epoch refusal,
the two confirmations at once, `scan_adopt`, `remove_album_records`, and
`research_writes_only_requests` (a changed album row, and a file written by a preview).

Gate after it: Rust 2289 passed, 17 failed (the list above), 11 ignored; desktop boot test 2
passed; `fmt`, `clippy` and `catalog --check` clean. Frontend 1456 tests in 115 files, lint 0
errors and 38 warnings (the one this spec added is gone), both type checks and the build.
The real-app pass and the timings above were not repeated; its screenshots show the older header.

## Not run

VoiceOver and other screen readers, input methods, the packaged window, macOS and Windows.
`scripts/mac-checks/70-spec-015-research-all.sh` holds the Mac checks.

## Evidence of each requirement

The two tables under "Requirement coverage" in `tasks.md` name the tasks. Their tests passed
in the final gate, and T068 to T070 are the three sections above. Deferred: #464 (look up all
albums never looked up), #434, #433.
