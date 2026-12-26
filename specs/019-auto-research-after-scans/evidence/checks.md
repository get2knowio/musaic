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

## After `main` was merged in (offline network checks, `needsNetwork`)

Every crate and the frontend were run before anything changed: only the 17 root failures
above; `npm test` 127 files, 1670 passed. The merge broke no test. One interplay was
changed: offline, the dispatcher's look for stale checks now asks the network checks about
the albums they can judge without the network, as the sweep does, instead of skipping them
all. No test of its own covers that line.

## Loose ends from slice 4

- **Tries were held in memory**, so a restart granted three more. They are now counted on
  the scan's row (`scan_dispatches.lookup_failures`, per album and its inputs).
- **Offline** told by configuration: no lookup is tried and no request made; the row waits
  as `lookups_incomplete` and the thread sleeps its tick. A service found unreachable is
  left alone for one pause, one request per pause, not counted as a try.
- **`leftOut.missing`** also counts removed and merged albums. The wire key stays; screen
  and contract say "missing, removed or merged".
- **Only albums with no completed lookup** of their present inputs are looked up.
- **`leftOut.alreadyAsked`** counted a suggestion awaiting approval too (seen in the real
  app, where nothing had been asked before). Changed in review: that is a count of its own,
  `leftOut.awaitingApproval`.

Seen failing before the fix: `told_to_stay_offline_it_waits_without_trying`,
`a_failing_service_is_not_given_new_tries_by_a_restart`. Passed from the start:
`told_to_stay_offline_it_sends_what_was_already_looked_up`,
`an_album_already_looked_up_as_it_is_is_not_looked_up_again`; the
`lookup_failures` database test was written after its code. Three waits in
`research_dispatch` that did not make the dispatcher pass were replaced.

The tests slice 4 had not seen failing were each made to fail on an assertion by breaking
the behaviour, then restored: held or removed albums, commit order, the drop of a sleeping
dispatcher, the absent library folder (failed only when the rows were ended as gone:
other layers also hold the row when the guard alone is removed),
`a_scan_research_report_starts_nothing_and_reaches_the_relay` (the file's round-trip test
was not broken on purpose), `an_answer_counts_by_the_rule_asked_for`,
`requests_made_after_a_scan_change_nothing_about_research_all`.

## Slice 5: the interface (T067 to T078)

The 22 new frontend tests all failed before the code. Added after the real-app pass, and
seen passing only: the focus test in `SettingsCleanupMode.test.tsx` (jsdom does not lose
the focus the way the browser did; the browser run showed the loss and the fix).

The offer in the preview is in `ResearchAllDialog/index.tsx`, not in `Preview.tsx` and
`Result.tsx`.

## Acceptance and timing (T079, T080)

`scan_acceptance.rs`, `research_after_scans_from_off_to_cancelled`: quickstart steps 1 to 9
over HTTP with a stub catalog service (`AppStateBuilder` gained `dispatch_hook`). Written
after the feature, so it was not seen failing for a missing behaviour.

SC-006, release build, offline, Linux, 4 threads; the 10,000-album collection
(`scripts/bench/gen_bench_library.py`), 9,900 scanned first and 100 added. The first
scan's fingerprints were inserted as stubs (the pool pauses between files and would have
taken over an hour), and the 100 albums' lookups were seeded with the ignored test
`seed_recorded_lookups`.

| Measure | Result |
|---|---|
| From the wake with checks final and lookups recorded to `done`, 100 requests | 0.52 s |
| Longest `GET /api/review` during it (2 reads fit) | 303 ms |
| Longest `GET /api/review` idle, before (5 reads) | 295 ms |
| What a wake with nothing owed reads (open a connection, one query) | 0.54 ms |

The wake was a settings write. Without one the dispatcher finds seeded rows at its next
tick (30 s).

## Real app (T086, T087)

Release server with the built UI, scratch config dir, memory secrets, `--network offline`,
copies of the synthetic library, Chromium driven by Playwright, keyboard only for turning
on, agreeing again, cancelling and turning off. Lookups were seeded as above, so no live or
replayed catalog answer was involved. The assistant of step 8 was the bundled
`musaic-cli` with `--dev-credentials`; memory secrets do not survive a restart, so it was
paired after the restarts.

| Step | Outcome |
|---|---|
| 1 off by default | scan: `skipped` `off`, no request |
| 2 no assistant, then one | no button; offered without reload; turning on queued nothing |
| 3 three new albums | 3 requests, one group "sent after a scan", announced once; second scan none |
| 4 killed with the scan owed | 2 requests after restart, none more after another |
| 5 second assistant | paused and announced; that scan sent nothing, also after agreeing again; the next did |
| 6 restore, folder change | `restored`, `library_changed` |
| 7 off, cancel waiting | from Activity by group, then from Settings; 6 to 0 |
| 8 assistant's scan | `skipped` `assistant_scan` |
| 9 files and approvals | 38 files byte-identical; no proposal, result or chosen match |

Sizes 720 × 480 and 1280 × 860 at 100% and 200% root font size: every on, off and agree
again took under a second for the script (a person's Tab presses take longer, well under a
minute), focus was visible and in view, nothing of this feature was cut off. Root font
size enlarges what is sized in `rem`; text sized in pixels does not grow, as in spec 017's
pass. Screenshots (invented library) are beside this file.

Found and fixed: after turning on, focus fell to the page body; the confirmation's text
could not be scrolled by keyboard everywhere (now focusable); "1 albums added".

**Not verified:** live catalog lookups; a real assistant host picking up the work; a screen
reader; the packaged desktop window; macOS and Windows (checks in
`scripts/mac-checks/96-spec-019-research-after-scans.sh`).

## Issues filed (T088)

- #483 questions that open after a scan's dispatch are not sent
- #484 clearing finished research forgets that an album was asked about
- #485 a database file replaced outside the app does not pause consent

## Final gate (T089), 2026-12-25, Linux, as root

| Gate | Result |
|---|---|
| Frontend lint (39 warnings, no errors), both typechecks, build | clean |
| `npm test` | 129 files, 1695 passed |
| `cargo fmt --all --check`, clippy `-D warnings` | clean |
| `catalog --check` | clean |
| `cargo test`, per crate | 2552 passed, 17 failed (the baseline 17), 19 ignored |
| Desktop boot test (`xvfb-run`) | 2 passed |

The build was incremental in the target folder shared between worktrees, not from a clean
one.
