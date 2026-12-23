# Checks run for spec 011

Linux container, 4 CPUs, run as root. Rust commands from `rust/` with
`CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0`.

## Baseline (T002, untouched branch)

- `npm run lint`: 0 errors, 38 warnings. `typecheck`, `typecheck:test`, `build`: pass.
  `npm test`: 87 files, 1165 tests pass.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: pass.
- `cargo test --workspace --no-fail-fast -- --skip unwritable_config_dir_exits_1`: 1968 passed,
  17 failed, 7 ignored. The 17 need a file that root cannot write:
  `a_failing_rotation_keeps_logging_to_the_file`,
  `an_unwritable_config_dir_leaves_the_console_and_never_fails`,
  `bpm_all_readonly_still_publishes`, `bpm_readonly_file`, `cover_sidecar_write_failure_logs`,
  `failed_rename_batch_logs_error`, `failed_staging_is_logged`,
  `failure_after_dir_rename_reports_the_rename`, `source_that_cannot_be_removed_leaves_no_copy`,
  `http_bpm_all_readonly`, `http_bpm_readonly_file`, `one_file_fails`, `one_file_fails_grows`,
  `read_only_file_and_directory_combinations`, `rg_readonly_file_counted_once`,
  `sidecar_write_failure_is_logged`, `trash_keeps_the_source_when_no_name_can_be_claimed`.
  `unwritable_config_dir_exits_1` hangs as root and is skipped.

## Slice 1: snapshot operation (T003 to T010)

- `ops_review.rs` written first; it failed to compile (no `ops::review`).
- `cargo test -p musaic-app --test ops_review` 19 pass; `ops_all_groups`, `ops_boundary`,
  `ops_handle` pass; `cargo test -p musaic-app --lib` 29 pass; `musaic-db` and `musaic-checks`
  230 pass, 0 fail. fmt and clippy clean.

## Slice 2: route (T011 to T015)

- `review_http.rs` written first; its three tests failed on the missing route.
- `cargo test -p musaic-api --test review_http --test inventory --test operations_inventory
  --test thin_handlers --test starlette_routing --test browse_reads_only --test deliberate`
  and `-p musaic-app --test ops_boundary --test ops_all_groups`: all pass. fmt, clippy clean.
- `git diff --stat rust/testdata/golden`: empty.

## Slice 3 - Hook and counts (T016-T029)

- The new tests were run first and failed for the missing modules, the old counts and the missing `["review"]` refreshes.
- After: `npx vitest run` 91 files, 1196 tests pass; lint 0 errors, 38 warnings (the baseline); both typechecks and the build pass.
- Assertions that changed meaning (none weakened):
  - `pages/review.test.tsx`, badge only: the number is albums, not items (3 to 1, 5 to 1, 6 to 2, 60 to 1); its name is "1 album". The capped-list case: the navigation's number is now exact, without "+", because the snapshot has no list limit.
  - `pages/reviewSources.test.tsx`: the badge's cases now answer `/api/review`; a pending permission request is named "1 request".
  - `pages/firstRun.test.tsx`: "Checks found 2 items to review." is now "1 album needs a look.".
  - `pages/albumPanel.test.tsx`: `GET /api/review` added to the reads opening an album may make.
  - `hooks/useLibraryEventsStream.test.tsx`: the old cases compare the keys without `["review"]`, which has its own cases.
  - `components/chromeControls.test.tsx` and `sidebarActive.test.tsx` seed the snapshot; no assertion changed.

## Slice 4 - Review page and Activity (T030 to T046)

- New tests (`reviewRows.test.tsx`, the Activity cases, `ResearchGroup.test.tsx`) were run first and failed for the missing rows and controls.
- After: `npx vitest run` 91 files pass (1219 at the run before the last added cases); lint 0 errors, 38 warnings (the baseline); both typechecks and the build pass.
- `review.test.tsx`: every scenario is kept on album rows. Cases that no longer have a subject:
  - "the order is the same whatever order the items came in": the server orders rows (`ops_review.rs` ranks); `reviewRows.test.tsx` covers duplicate and late snapshots.
  - "countText marks a lower bound" and "a capped result keeps the lower-bound mark": the snapshot has no list limit; lower bounds now come from `incomplete`, covered by "a part that could not be read".
  - "a source failure: the badge is a lower bound": replaced by that same case and by `reviewSources.test.tsx`.
- `useReview.test.ts` went with the hook: its ordering and approval cases are now in `ops_review.rs` and `reviewRows.test.tsx`, its badge cases in `reviewBadge.test.tsx`.
- `DelegatedWork.test.tsx` cases moved to `activityPanel.test.tsx`. "shows nothing when there is no delegated work" and the grouping by state headings have no counterpart (Activity lists requests by card and batch); "Attempt n of m" for a failed request is no longer shown (a failed request is an item in Review, with its own card).
- `ResearchGroup` has no text field, so T035's "Enter in a text field sends nothing" has nothing to drive.
- SC-010, by hand against the diff: fix, Resolve and Ignore are on the finding in the opened row (two steps, or one as the row's next action); Preview, Apply, Discard, Cancel, Send again and Undo are on the request card in the opened row; Approve and Deny are on the request's own row; holder, heartbeat, lease, waiting, cancelled, batch and old records (transcript, Remove) are in Activity; Clear failed and the bulk action are where they were.

## Slice 5 - The pass, focus and scale (T047 to T061)

- Order of work: the `reviewPass`, `virtualRange`, approval-expiry and decision-first tests were run first and failed. `reviewPass.test.tsx` and `reviewLarge.test.tsx` were written after the page code, so they were not seen failing against the old page.
- `review.test.tsx`: "caps the list at 50 rows" is now "draws only a window of rows"; the bulk "not shown" case now skips a row, since a windowed row is no longer unlisted.
- After: `npm test` 94 files, 1261 tests pass; lint 0 errors, 38 warnings (the baseline); both typechecks and the build pass. `src/pages/library` and `virtualAlbums.test.tsx` pass with no change to their files; `commands.test.tsx` and `useGlobalShortcuts.test.tsx` pass.
- Full Rust gate: fmt and clippy clean; 1994 passed, 17 failed (the baseline list above, nothing else), 7 ignored; `catalog --check` ok.

## Slice 6 - Real app (T066)

Linux x86_64 container; Chromium (Playwright's) against `musaic-api` serving the built UI; a
copy of the synthetic library, a scratch config dir, secrets in memory, offline. Not the
packaged app and not WKWebView, WebView2 or WebKitGTK. Actions by keyboard (Tab, Enter,
Escape, End, Home) on focus placed by the script. 1280 × 860 and 720 × 480, each also with
the root font at 20 px.

Seen:

- Sidebar number and Review's heading are equal (15 albums); each album is listed once;
  closed rows have one height at every size, with nothing clipped in the closed row's box.
- Expand, Skip (status "Skipped … for now.", focus on the next row), Show skipped, a check
  filter ("1 of 15 albums · …"), opening an album from a row and Back (focus on the same
  row), `/attention`, `/health/track-gaps`, `/jobs`, Activity opened over Review with focus
  back on its button, an empty filter.
- From Review the inspector shows "To decide" above the tracks, with the finding focused.
  "Open in Review" from the inspector opens the row, focuses it and says which finding.
- Ignore one of two findings: the row stays. Ignore the other: it goes, focus moves to the
  next row and the status says so. Restore brings it back.
- A research request: the row says "Research in progress"; Activity lists it as queued and
  "Waiting for an assistant".

Found and fixed (each with a test that failed first, except the focus ring):

- Ignoring from an opened row dropped focus to the page, because the busy button lost focus
  before the row left.
- The focus ring of a row's title was cut off by its line.

Differences from the quickstart:

- Every synthetic album needs attention, so research was queued on one that did; a clean
  album's waiting-only case is covered by tests.
- Offline the tag check does not run, so the all-clear state could not be produced; Review
  says the list may be incomplete (issue 436).
- An expired permission request was not made (no assistant was paired); covered by
  `approvalRow.test.tsx`.

## Slice 6 - Scale (T067)

10,000 albums from `scripts/bench/gen_bench_library.py`, release server, same machine.
10,400 rows (10,000 albums and 400 group rows), more attention than the 3,000 planned.

- `GET /api/review`: 0.25 to 0.36 s, 3.9 MB.
- Idle: first row in 0.7 to 1.4 s; scrolling to the end and back, at most 23 rows drawn, no
  blank sample, last row reads 10400 of 10400, no requests.
- Found and fixed: each render copied a growing array per finding (about 270 ms of a 310 ms
  Skip); a Skip now takes about 55 ms.
- Found and fixed: while fingerprinting ran, each event cancelled and restarted the snapshot
  read (about 2,700 reads during one scroll run). A running read now finishes and one more
  follows: 3 to 4 reads in 45 s.
- Not fixed: while fingerprinting runs the page still stalls for most of each minute, on
  repeated reads of `/api/checks/findings`. `main`'s frontend stalls the same way on the
  same data (issue 437).

## FR-039, the eight cases

| Case | Test |
|---|---|
| Eight albums, eleven findings on five, five rows | `ops_review` `eleven_findings_on_five_albums_are_five_rows`; `reviewRows.test.tsx` "eleven findings on five of eight albums are five rows…" |
| Duplicate and out-of-order updates | `reviewRows.test.tsx` "duplicate and late snapshots leave the same rows in the same nodes" |
| Filter to three missing covers | `reviewRows.test.tsx` "says how many albums, and M of N under a filter" |
| A failed source gives a lower bound | `reviewRows.test.tsx` "says at least, and what could not be read"; `ops_review` `a_part_that_cannot_be_read_is_named_and_the_rest_is_given` |
| A waiting-only album | `ops_review` `waiting_research_alone_is_not_a_row`; `reviewRows.test.tsx` "leaves out a waiting-only album…" |
| An unrelated finding on that album | the same `reviewRows.test.tsx` case ("…notes research beside another finding") |
| A returned result | `reviewRows.test.tsx` "announces a returned suggestion once…" |
| Requests with zero albums | `reviewRows.test.tsx` "puts a request beside no album", "lists only permission requests" |

## Not verified (FR-040)

The packaged app on any platform, and every screen reader. On a Mac:
`scripts/mac-checks/40-spec-011-one-review-decision.sh` (`spec-011-voiceover`,
`spec-011-badge`, `spec-011-tab`, `spec-011-menu`, `spec-011-text-size`). Windows and Linux
desktop webviews have no script. The Rust tests that need private test data were skipped.

## Deferred (T069)

Issues 432 (agent tool for the snapshot), 433 (edition conflicts), 434 (albums a check could
not evaluate), 435 (skipped rows), 436 (offline all-clear), 437 (stalls on a large library);
a comment on issue 421 (the Activity panel's lists are what is left of it).

## Final gate (T071)

- fmt and clippy clean. Rust (after the review's fixes): 1996 passed, 17 failed (the baseline list above), 7 ignored;
  `unwritable_config_dir_exits_1` skipped. `ops_review` 21, `ops_boundary` 5,
  `ops_all_groups` 2, `thin_handlers` 2, `operations_inventory` 4, `inventory` 10,
  `stream_equivalence` 8, all passed. `catalog --check` ok.
- Frontend: 95 files, 1290 tests; lint 0 errors, 38 warnings; both typechecks; build.
- `rust/testdata/`, `frontend/package.json` and lock, and `rust/Cargo.lock` unchanged.
- `invalidateQueries` is called only from the two stream hooks and from `refreshReview`
  (`useReviewSnapshot.ts`), which only those two hooks call.
