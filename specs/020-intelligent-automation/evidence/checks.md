# Checks: spec 020

## Baseline (2026-12-26, commit 8eea454, before any code of this feature)

Frontend: `npm run build`, `lint` (0 errors, 39 warnings), `typecheck`, `typecheck:test`, `npm test`
(129 files, 1697 tests passed).

Rust: `cargo fmt --all --check` and `clippy --workspace --all-targets -- -D warnings` clean;
`catalog --check` clean. `cargo test` run one crate at a time: 2558 passed, 17 failed, 19 ignored.

The 17 failures exist before this feature and come from running the tests as root (file modes
do not stop writes): `a_failing_rotation_keeps_logging_to_the_file`,
`an_unwritable_config_dir_leaves_the_console_and_never_fails`, `bpm_all_readonly_still_publishes`,
`bpm_readonly_file`, `cover_sidecar_write_failure_logs`, `failed_rename_batch_logs_error`,
`failed_staging_is_logged`, `failure_after_dir_rename_reports_the_rename`,
`source_that_cannot_be_removed_leaves_no_copy`, `http_bpm_all_readonly`, `http_bpm_readonly_file`,
`one_file_fails`, `one_file_fails_grows`, `read_only_file_and_directory_combinations`,
`rg_readonly_file_counted_once`, `sidecar_write_failure_is_logged`,
`trash_keeps_the_source_when_no_name_can_be_claimed`. `unwritable_config_dir_exits_1` hangs as
root and was skipped.

## Phase 1

T003: `v29-matches.db` written by `make_v29_automation_fixture` while `SCHEMA_VERSION` was 29.

## Phase 2 (storage and identity)

Failing first, before any code of the slice (`cargo test -p musaic-db --test <file>`):

- `v30_migration`: all six tests failed; the v29 file opened as current (`Opened::Migrated { from: 29 }`
  expected) and had none of the three tables.
- `release_confirmations`, `automation_runs`, `merge_album_rows`: did not compile,
  `musaic_db::automation_runs` and `musaic_db::release_confirmations` not found (so their new tests,
  `two_discs_decided_in_one_run_become_one_decision` and the other four merge tests among them,
  were not seen failing one by one).
- The extended tests of T005 failed after the version was raised and before they were extended
  (13 failures, each naming the added tables or the version).
- `finished_run_now_runs_go_after_ninety_days` failed once after the implementation through a fault
  of its own (a later insert, dated after the cut-off, had already pruned); the test was corrected.

Checkpoint: fmt and clippy clean; musaic-db 263 passed / 0 failed / 7 ignored, musaic-services
289/0/0, musaic-ai 6/0/0, musaic-checks 85/0/0, musaic-app 520 passed / 1 failed / 1 ignored,
musaic-api 465 passed / 9 failed (all baseline) / 6 ignored. The musaic-app failure,
`ops_library` `a_refused_folder_choice_changes_nothing`, compares the database's bytes while
background work may still write; it passed at baseline and three times in a row when run again.
No frontend file changed.

## Phase 3: mode and consent (failing first)

Tests written first and run before any Phase 3 code:

| Tests | Why they failed |
|---|---|
| `musaic-services` `automation_consent` (all 9) | did not compile: no `automation_consent` module |
| `musaic-app` `ops_automation` (all) | did not compile: no `ops::automation`, no `Ops::automation`, no `ops::Details` |
| `musaic-app` `ops_settings::{intelligent_is_stored_and_read_back, assisted_is_the_default}` | did not compile: no `CleanupMode::Intelligent` |
| `musaic-app` `research_needs_approval` | did not compile: no `CleanupMode::Intelligent` |
| `musaic-api` `automation_http::the_rule_is_previewed_activated_paused_and_withdrawn` | the first `GET /api/automation` was not answered 200 (no route) |
| `musaic-api` `cleanup_mode_http::put_accepts_intelligent` | the mode was refused |
| `musaic-api` `inventory::the_extra_route_list_is_exactly_this` | the six routes are not registered |
| `musaic-api` `browse_reads_only::looking_at_every_album_changes_nothing` | `/api/automation` was not answered 200 |

`assisted_is_the_default` states behaviour that already held; it only could not
compile. `no_assistant_tool_reaches_the_rule` states that nothing is added to
the tool registry, so it too can only fail by not compiling.

### Phase 3 checkpoint

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test`: `musaic-services` 298 passed; `musaic-app` 556 passed, 1 ignored;
  `musaic-api` 467 passed, 9 failed (the baseline's, run as root), 6 ignored.

## Phase 4: the rule (failing first)

Each set was written and run against types whose functions were `unimplemented!()`:

| Tests | Why they failed |
|---|---|
| `musaic-resolve` `unique_fit` (all 18) | `fit` / `judge` panicked, not implemented |
| `musaic-services` `automation_listing` (all 9) | `list` panicked, not implemented |
| `musaic-services` `automation_rule` (all 28) | `digests` / `evaluate` panicked, not implemented |

`an_album_that_is_gone` was added beyond the task list.
`an_earlier_rule_confirmation` also showed, by reading, that the Phase 3 query
would have called a rule's confirmation the collector's; the query now asks for
a confirmation the rule made first.

## Phase 5: after a scan (failing first)

| Tests | Why they failed |
|---|---|
| `musaic-db` `merge_album_rows::a_merged_albums_undecided_decisions_end_as_gone` | the merge carried the undecided decision to the surviving album |
| `musaic-services` `automation_listing::an_agreeing_group_beyond_the_fifth_is_read` | did not compile: no `listing_search_request` |
| `musaic-services` `scan_owed`: 3 of the 7 new ones (the runs that must be written) | no run was written (the hook was a stub); the 4 that expect no run passed, as they state what already held |
| `musaic-events` `automation_changed` | did not compile: no `AutomationChanged` |
| `musaic-app` `automation_after_scan` (all 31) | no run was made |
| `musaic-app` `research_dispatch`: 6 new | no run was made |
| `musaic-app` `research_dispatch::a_confirmation_does_not_repeat_a_question_already_asked` | run again after the runner: the question was asked twice until T056 |

`without_the_rule_nothing_changes` states behaviour that already held.

One test was corrected for a flaw of its own, found under load:
`a_removed_and_a_merged_album_are_gone` now retries its merge, which is refused
while the fingerprint pool is still writing rows for the merged album.

### Phase 5 checkpoint

- `cargo fmt --all --check`: clean. `cargo clippy -p musaic-db -p musaic-services
  -p musaic-events -p musaic-net -p musaic-app --all-targets -- -D warnings`: clean.
- `cargo test -p <crate>`: `musaic-db` 264 passed, 7 ignored; `musaic-events` 96;
  `musaic-net` 134, 1 ignored; `musaic-services` 343; `musaic-app` 594, 1 ignored.
  No failure.
- `musaic-cli catalog --check`: clean.
- `automation_after_scan` and `research_dispatch` repeated 8 times, and
  `automation_after_scan` 8 more with 8 busy loops on 4 cores: no failure.

## Phase 6: Run now and the history

The Phase 6 code was written before its app tests, not after. They were then run
against bodies that did nothing (`unimplemented!()` in `runs`, `run` and the three
Run now operations; `automation_of` answering none):

| Tests | With the bodies stubbed |
|---|---|
| `musaic-app` `automation_run_now` (all 16) | failed |
| `musaic-app` `ops_automation`: the 6 history tests | failed |

`musaic-api` `automation_http::runs_are_read_and_a_list_is_prepared_approved_and_cancelled`
and `automation_acceptance::from_choosing_the_mode_to_run_now` were written after the
routes and were not seen failing against their absence.

`scan_records_http` changed on purpose: the summary and the records now carry
`automation` (`contracts/automation.md`).

### Phase 6 checkpoint

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`:
  clean. `musaic-cli catalog --check`: clean.
- `cargo test -p <crate>` for all 23 crates, run as root, `unwritable_config_dir_exits_1`
  skipped: 2777 passed, 17 failed, 20 ignored. The 17 are the baseline's (tests that
  need a file they cannot write): 9 in `musaic-api`, 5 in `musaic-fsops`, 3 in
  `musaic-tags`.
- `automation_acceptance` and `automation_http` repeated 10 times; the acceptance,
  `automation_run_now` and `ops_automation` 4 more with 8 busy loops on 4 cores: no
  failure.

## Phase 7: the UI

Failing first: the new tests for the event refreshes, the scan's sentence, the three modes,
the announcements and each settings state failed (24 tests), and the suites of
`AutomationRuns`, `AutomationRuleDialog`, `AutomationRunNowDialog` and `automationWords`
failed to import their module. The two tests of the ticks across modes in
`AlbumChangesDialog` were not seen failing.

`a_waiting_run_says_why` (`musaic-app`) did not compile first: no `Waiting`, no field
`waiting`. It came with the UI, which must say why a run is waiting
(`contracts/automation.md`).

`useCleanupMode.test.tsx` changed on purpose: the disabled "automatic" choice is replaced
by the third mode.

## Phase 8: the real app

`musaic-api` with the built UI in headless Chromium, on copies of generated albums, secrets
in memory, offline, then the replay transport with the invented answers that
`write_replay_folder` (`automation_acceptance.rs`, ignored) writes. Driven by script; no
screenshot or script is kept.

By keyboard in the page: choosing the third mode, the preview, activate, pause, resume,
turn off, the lapses after a folder change, a mode change and a restore (the restore itself
was asked over HTTP), the offline wording, the runs and their albums in Activity, and Run
now from a recent scan and from the albums selected in Review (cancel and approve). Window
sizes 1280 x 860, 720 x 480, 640 x 430 and 360 x 240 (the last two stand for 200% text),
and root font size 200% on settings and Activity. Not every flow ran at every size. Focus
rings and positions were read by the script, and a few screenshots looked at.

Over HTTP, files hashed before and after: pause during a run of 60 albums (nothing decided
while paused; each decided once after resume); the process killed mid-run and started again
(60 decisions, 60 distinct); the six runs of three modes with research after scans off and
on (confirmations only in Intelligent automation, the same with research on and off). With
research on, the research itself stayed owed ("lookups incomplete"): the replay folder has
no answers for its lookups. A completion reported twice is covered by the tests only.

Found and fixed, each with a test: the Run now dialog called the list it had just prepared
"already being worked on"; Pause and Resume in Activity lost the focus.

## Phase 8: 10,000 albums

`gen_bench_library.py`, release `musaic-api`, offline, Linux container. "Before" is
`aad247d`. `GET /api/review`, 15 reads of an idle server:

| | median | longest |
|---|---|---|
| before | 212 ms | 282 ms |
| rule off | 195 ms | 260 ms |
| active, no run | 206 ms | 245 ms |
| active, a scan's run waiting (offline) and an interrupted list of 10,001 | 214 ms | 286 ms |
| paused, the same runs | 220 ms | 246 ms |

`GET /api/automation/preview`: median 40 ms, longest 64 ms (SC-007: under 2 s).
Activation 8 ms; preparing a list of the library 339 ms. Status 5 ms, runs 14 ms, the
10,001-album run's detail 27 ms (medians). Idle CPU over 90 s: 0.03 to 0.05 s in every
state, 0.03 s before. An online run over 10,000 albums was not measured.

## By requirement

| Requirements | How |
|---|---|
| FR-001 to FR-009, SC-003 | `ops_automation`, `automation_consent`, `automation_http`; settings and dialog tests; real app |
| FR-010 to FR-016, SC-001 | `unique_fit`, `automation_rule`, `automation_listing`, `automation_after_scan`, `automation_acceptance` |
| FR-017, FR-018 | `v30_migration`, `release_confirmations`, `automation_runs`, `merge_album_rows` |
| FR-019 to FR-023, SC-004, SC-005 | `automation_after_scan`, `scan_owed`; pause and restart mid-run in the real app |
| FR-024, FR-025 | `automation_run_now`, `AutomationRunNowDialog` tests; real app |
| FR-026 to FR-029, SC-002 | `automation_after_scan` (the matrix), `research_dispatch` |
| FR-030, FR-031, SC-006 | `ops_automation`, Activity, scan-sentence and announcer tests; real app |
| FR-032 | component tests and the real app, with the limits above |
| FR-033 | `release_confirmations`, `ops_automation`, the settings "unavailable" test (not produced in the real app) |
| SC-007 | the table above |

## Final gate

- `cargo fmt --all --check` clean; `clippy -p musaic-app -p musaic-api --all-targets
  -- -D warnings` clean (the other crates are unchanged since Phase 6); `catalog --check`
  clean.
- `cargo test --no-fail-fast` per crate, all 23, as root, `unwritable_config_dir_exits_1`
  skipped: 2778 passed, 17 failed (exactly the baseline's), 21 ignored.
- Desktop boot test (`--ignored`, under xvfb): 2 passed.
- Frontend: `lint` 0 errors, 39 warnings (the baseline's count); `typecheck`,
  `typecheck:test` clean; `npm test` 134 files, 1763 passed; `build` clean.
- `scripts/validate_on_mac.sh --list` names the four `spec-020-*` checks.

## Review by hand, after the final gate

Defects found by reading, each shown by a failing test before its fix:

| Defect | Test |
|---|---|
| A name search with more hits than it listed counted as complete once a listed one did not agree | `automation_listing::more_agreeing_groups_than_listed_is_cut_short` (it stated the old rule and was changed on purpose) |
| A search hit without a name, or without a usable id, was passed over in silence | `automation_listing::a_hit_that_cannot_be_read_is_cut_short` |
| One disc folder of a set was confirmed as the release that holds that disc alone | `automation_rule::a_disc_of_a_set_is_not_the_release_with_that_disc_alone` |
| A library folder that went away between lookup and write decided the album `changed` for good | `automation_after_scan::a_folder_that_goes_away_before_the_effect_is_waited_for` |
| A confirmation could be written while a scan that began after the lookup was running | `automation_after_scan::a_scan_that_starts_before_the_effect_goes_first` |
| An album named twice in a Run now request was answered with an internal error | `automation_run_now::an_album_named_twice_is_listed_once` |
| Failed lookups while the list was made used up the tries of an approved album | `automation_run_now::an_approved_album_has_its_own_tries` |

In the UI, corrected with a test each but not run against the old code: the progress bar of
an approved list was always full; a run that had ended said albums were "still to look at";
a stopped confirmation said its list was discarded, whatever it had confirmed.

Tests that proved less than they said:

- `automation_acceptance`, step 5, parked a check's request, not the rule's, so its pause came
  before any lookup of the rule. It passed with both consent checks of the runner removed; now
  it fails without them.
- Nothing failed when the consent check under the write's lock was removed:
  `automation_after_scan::a_consent_that_ends_before_the_effect_stops_it` is new.
- The retry of the merge in `a_removed_and_a_merged_album_are_gone` accepted any refusal; now
  only the one for rows still being written.
- `an_absent_folder_waits` failed about once in 25 runs under load: the folder could go away
  before the checks had finished, which then run again only at the sweep's next wake. It now
  waits for the checks first; 60 runs under load passed.
- The two tests of the ticks across modes in `AlbumChangesDialog` do fail when ticks are cleared
  on every change of mode, or on none.

After it: `cargo fmt --all --check`, clippy for `musaic-db`, `-scan`, `-services`, `-app` and
`-api`, and `catalog --check` clean. `cargo test`: `musaic-db` 264 passed, 7 ignored;
`musaic-scan` 18; `musaic-services` 345; `musaic-app` 622, 1 ignored; `musaic-api` 469 passed,
9 failed (the baseline's), 7 ignored. The other crates were not run again. Frontend: 134 files,
1768 passed; lint, both type checks and build as before. `automation_after_scan`,
`automation_run_now` and `research_dispatch` repeated 6 times, and 4 more under load.

## Not verified

- Anything in a macOS or Windows window; VoiceOver or another screen reader
  (`scripts/mac-checks/97-spec-020-intelligent-automation.sh`).
- Live MusicBrainz answers: every evaluation used invented ones.
- The "unavailable" state in the real app.

## Follow-ups

To be filed by the parent: withdrawing a rule's confirmation in one step without a
rejection; telling pressings with the same tracklist apart.
