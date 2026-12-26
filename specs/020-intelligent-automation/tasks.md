# Tasks: Intelligent automation for verified catalog matches

**Input**: `specs/020-intelligent-automation/` (spec.md, plan.md, research.md, data-model.md, contracts/automation.md, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phase 1 is the starting point; Phases 2 to 8 are the plan's slices 1 to 7, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, an unfinished task beside it. Only one task at a time builds Rust. Paths starting with a crate name are under `rust/crates/`; paths starting with `components/`, `hooks/`, `lib/`, `pages/` or `test/` are under `frontend/src/`. `N#` points to "Notes for the implementer" at the end; a note there overrides the plan, the research and the data model where they differ.

**Tests**: required. In every slice the failing tests come first: write them, run them, see them fail for the stated reason, then implement. Record the failing run in `evidence/checks.md`. A slice is finished only at its checkpoint, which leaves the workspace green.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules 1–7 are binding:
  1. publish events, and never invoke the fan-out;
  2. findings store references, and dialogs re-derive;
  3. path identity by same-file, never by string;
  4. one accessor per album-field cascade;
  5. SSE-driven cache invalidation: the UI never calls `invalidateQueries` from a mutation handler, and uses `staleTime: Infinity` unless a comment says why;
  6. presence is data: scans observe, users decide, and anything that touches album files skips Missing albums;
  7. every face goes through `musaic_app::ops`: routes only parse, call one operation and render, and every new route gets a row in `docs/operations.md`.

  The security posture holds too: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, and keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` must be clean.
- Never point a development run at `~/.musaic` or at a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. Fixture databases are copied to a temp dir before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.
- Never commit `rust/testdata/synthetic-library/library` (an untracked symlink in this worktree), the synthetic-library manifest, `rust/target`, temp libraries, private data, or `rust/crates/musaic-desktop/gen/schemas/linux-schema.json`.
- A suspected security weakness is reported only in the final message to the launching session, clearly marked; never in a file, a comment or an issue.

From this feature:

- **The rule's only effect is the album's confirmed release in the catalog.** It never opens a music file for writing.
- **Consent is never inferred**: not from the mode, not from a restored database, not from research after scans.
- **Unknown is never agreement**: whatever cannot be read, listed or compared leaves the album as it is.
- **What the runner does is decided from stored state, never from which event woke it.**
- **The collector's word wins**: a rule never replaces or clears a confirmation or a rejection, its own included.

Tests must hold on Windows and macOS (Windows is required in CI): compare paths with `/`; never open a database's own files while a connection is open, compare tables through a connection; never assume the work gate stays free (retry a `Busy` answer up to a deadline); wait for a background condition by polling up to a deadline, never by a fixed sleep; do not make files unwritable with file modes. The 30-second background tick (`musaic-app/src/agent/delegation.rs`, `tick` → `publish_pending`) can publish at any moment, so never assert the exact number, split or order of events it can change; assert totals and final state. A test that changes an album's identity publishes the event the app publishes (a rename publishes `AlbumRenamed`). "Nothing written" compares every library file's bytes and modification time before and after.

**Gate** (used by every checkpoint; the frontend line may be skipped only in a slice that changed no file under `frontend/`):

```bash
(cd frontend && npm run lint && npm run typecheck && npm run typecheck:test && npm test && npm run build)
cd rust
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p musaic-cli -- catalog --check
```

## Phase 1: Starting point

- [X] T001 Build the UI (`npm ci` first), generate the synthetic library if absent (restore `rust/testdata/synthetic-library/library.manifest.json` afterwards), run the Gate, and start `specs/020-intelligent-automation/evidence/checks.md`: date, commit, test counts, and every failure that exists before this feature.
- [X] T002 Settle the notes at the end of this file (N1 to N33), taking each resolution unless the code shows otherwise, and amend `spec.md` (N1 to N6), `plan.md`, `research.md`, `data-model.md`, `contracts/automation.md` and `quickstart.md` in `specs/020-intelligent-automation/` where a note changes them, before any code. If a note is settled otherwise, amend the tasks that cite it. Write the outcome under "Settled" below.
- [X] T003 **Before `SCHEMA_VERSION` is raised**, add an ignored generator `make_v29_automation_fixture` to `musaic-db/tests/make_job_fixtures.rs` (shaped like `make_v28_dispatch_fixture`), run it with the current (v29) build and commit `rust/testdata/db/v29-matches.db`: invented albums with no match, an observed group, an observed release, a chosen release, a chosen mark with a NULL release, a blocked group, a Missing album; scan records with dispatches; one research request per state. Add its paragraph to `rust/testdata/db/README.md`.

### Settled (T002)

Read against the code at `8eea454`. N1 to N33 are taken as written, with these additions:

- **N13**: a refusal writes a decision only for a run that is `running` and an album not yet decided; a finished or unapproved run, and a made decision, are never changed. The same transaction also re-runs the exclusions (N5) through the caller's closure, so a decision the collector made between evaluation and effect is seen. The database digest is computed by the services layer and handed in the same way (`musaic-db` gains no hash).
- **N24, N25, N28**: v30 already carries what later slices need: `automation_decisions.outcome` is NULL while pending (tries are counted on the pending row, and Phase 5 inserts one per album when a run starts, so a removed album stays visible), and `refreshed` marks the confirmations a library-wide refresh has covered. No v31 is needed for these.
- **N26**: `confirm_by_rule` stores `prior_question_digest` from the same closure.

Found while implementing Slice 2:

- **D14**: the status does not test whether the config directory can be written (a read writes nothing); `unavailable` means only that confirmed identity cannot be told apart. `research.md` D14 amended.
- **T024**: the tool registry is unchanged, so `no_assistant_tool_reaches_the_rule` only states that (23 tools, none naming the rule); "an assistant's proposal waits for approval in the third mode" is `research_needs_approval.rs`, which runs every mode. No file of `musaic-commands` changed.

Found while implementing Slice 3:

- **T037**: `titles_differ` and `title_key` stay private. The strict comparison (N19) is `unique_fit::agrees`, public for the listing; only `duration_diff` (and through it the tolerance) is shared. File numbers that do not correspond to the release's (repeated, absent or out of range) are "cannot be told", not "ruled out". The usual normalisation splits a word at an accented letter, so an accent inside a word on one side only counts as a difference.
- **T038**: `editions.rs` needed no split: its `search` now also returns the search's `count`, read from the body, so `musaic-net` is unchanged. A search answer without a `count` counts as having more when every listed group agrees; a listed release that cannot be read cuts the list short.
- **T039**: an album folder that cannot be listed and is not yet recorded Missing is `could_not_evaluate` (`folder_unreadable`), not excluded: only a scan observes absence. A confirmation the rule made is `earlier_confirmation`, not `collector_choice`, although it sets the mark.

Documents changed: `spec.md` (N1, N3, N19; N1 to N6 were otherwise already in it), `plan.md`, `research.md` (D4, D5, D6, D8, D9, D11, D12), `data-model.md`, `contracts/automation.md`, `quickstart.md`.

## Phase 2: Slice 1 - Storage and identity (FR-014, FR-017, FR-018, FR-021)

**Goal**: the catalog says who confirmed a release; runs and decisions can be stored; nothing uses them yet.

**Independent test**: `cargo test -p musaic-db --test v30_migration --test release_confirmations --test automation_runs`.

### Failing tests first

- [X] T004 `musaic-db/tests/v30_migration.rs` (new, shaped like `v29_migration.rs`): `a_v29_library_gains_the_automation_tables`, `each_chosen_release_becomes_the_collectors`, `a_chosen_mark_without_a_release_is_kept_and_gets_no_row`, `nothing_else_changes_row_for_row`, `running_twice_changes_nothing`, `a_new_database_has_the_same_schema`; `PRAGMA foreign_key_check` is empty. On a temp copy of T003's file (N7, N8).
- [X] T005 Extend for v30, wherever they name the newest version or list tables: `musaic-db/tests/{v29_migration,old_schemas,fresh_db,python_written_db,delegated_work,research_all_migration,v27_migration,scan_commits_migration,backup_restore}.rs`, `musaic-db/tests/support/delegation_schema.rs` (`V30_OBJECTS`) and `musaic-api/tests/schema_upgrade_copy.rs`. `v29_migration.rs:154` asserts `SCHEMA_VERSION == 29`: pin the literal it upgrades to instead (N7).
- [X] T006 [US2] `musaic-db/tests/release_confirmations.rs` (new): `an_approved_match_is_recorded_as_the_collectors`, `a_collector_replaces_a_rules_confirmation`, `rejecting_a_match_removes_its_confirmation_with_the_mark`, `a_failed_write_leaves_neither_mark_nor_row`, `an_ordinary_lookup_changes_neither_whoever_confirmed`, `a_chosen_mark_without_a_row_reads_as_the_collectors`, `a_rule_row_that_disagrees_with_the_mark_is_reported` (N9, N12).
- [X] T007 [US2] In `musaic-db/tests/release_confirmations.rs`: `a_rename_moves_the_confirmation_and_decisions`, `an_adopted_folder_keeps_them`, `removing_an_album_drops_its_confirmation_and_keeps_its_decisions`, `a_removed_albums_decisions_do_not_block_its_id`. In `musaic-db/tests/merge_album_rows.rs`: `a_merge_keeps_the_confirmation_of_the_release_it_keeps`, `the_collectors_row_wins_over_a_rules_for_one_release`, `the_collectors_choice_beats_a_rules_other_release`, `two_releases_the_collector_chose_leave_no_confirmation`, `two_discs_decided_in_one_run_become_one_decision` (N10, N11).
- [X] T008 [US2] In `musaic-db/tests/release_confirmations.rs`, `confirm_by_rule`: `it_writes_mark_release_row_and_decision_together`, `score_and_last_checked_stay`, and one refusal each, writing only a decision: `refuses_a_missing_album`, `refuses_a_chosen_album`, `refuses_any_existing_confirmation`, `refuses_a_blocked_group`, `refuses_an_album_with_an_unresolved_request`, `refuses_changed_inputs`, `refuses_another_epoch`, `refuses_a_run_that_is_not_running`; `a_second_decision_for_the_same_run_and_album_is_refused` (N13).
- [X] T009 [US2] `musaic-db/tests/automation_runs.rs` (new): `a_scan_has_at_most_one_run`, `nothing_leaves_a_finished_state`, `owed_runs_come_back_in_commit_order`, `a_decision_is_written_once_per_album`, `tries_are_counted_across_connections`, `evaluating_runs_become_interrupted_at_start`, `trimming_scan_records_keeps_one_with_an_unfinished_run`, `finished_run_now_runs_go_after_ninety_days`, `decisions_hold_no_path` (N14, N20).

### Implementation

- [X] T010 `musaic-db/src/automation_v30.sql` and the step in `musaic-db/src/migrate.rs` (after `v28_to_v29`: immediate transaction, version re-read, literal version write), `SCHEMA_VERSION = 30` in `musaic-db/src/lib.rs`. No table is rebuilt. `confirmed_by` has `CHECK (confirmed_by IN ('collector','rule'))`; `automation_runs.scan_id` is UNIQUE; `automation_decisions` is UNIQUE (`run_id`, `album_id`); album ids as N10 says.
- [X] T011 [US2] `musaic-db/src/release_confirmations.rs`: `Confirmation`, `get`, `put_collector`, `delete`, `consistent`, `confirm_by_rule` (N9, N12, N13).
- [X] T012 [US2] The writers of the mark: `musaic-db/src/mb_anchor.rs` `set_chosen_mb_anchor` and `clear_album_mb_anchor` write or delete the row in one transaction or savepoint with the mark; `musaic-services/src/library_ops.rs` `clear_mb_anchor` blocks and clears in one transaction (N9).
- [X] T013 [US2] `musaic-db/src/renames.rs` (`ALBUM_ID_HOLDERS`, the inventory in its doc) and `musaic-db/src/merge.rs` (the confirmation beside the anchor choice; decisions to the survivor; the module doc) (N10, N11).
- [X] T014 [US2] `musaic-db/src/automation_runs.rs`: runs and decisions, their states, counts, reads newest first, retention; `scan_commits::trim` in `musaic-db/src/scan_commits.rs` keeps a record with an unfinished run (N14, N20).
- [X] T015 Checkpoint: run the Gate; record it in `evidence/checks.md`.

Found while implementing Slices 4 and 5:

- **Merged and removed albums**: the spec wins over N11 for what is undecided: it ends as `gone` and does not move to the surviving album (`data-model.md`).
- **D4**: the rule's search asks for 25 results, so an agreeing group beyond the fifth is read.
- **N14, N24**: the pending rows are written with the run's row in the snapshot save, not when the run starts.
- **N26**: a cover question does not arise in the test worlds, so T050 shows it with a tag correction.
- **N28**: a lapse ends a list as `skipped(lapsed)`, a restore or folder change as `skipped(scan_gone)`; a cancel keeps what was already confirmed. The counts also carry `wouldConfirm` and `pending` (progress as "n of m"), and the run read carries the list's `digest` while it waits.
- **N30**: the ignored generator of a replay folder is left to T087.

## Phase 3: Slice 2 - Mode and consent (US1, US3; FR-001 to FR-009, FR-033)

**Goal**: the third mode can be chosen, the rule previewed, activated, paused, resumed and deactivated over HTTP. Nothing evaluates yet.

**Independent test**: `cargo test -p musaic-services --test automation_consent && cargo test -p musaic-app --test ops_automation && cargo test -p musaic-api --test automation_http`.

### Failing tests first

- [X] T016 [US1] `musaic-app/tests/ops_settings.rs`: `intelligent_is_stored_and_read_back`, `assisted_is_the_default`; keep `other_modes_are_refused_and_a_stored_unknown_value_reads_as_assisted` (`"automatic"` stays refused). `musaic-api/tests/cleanup_mode_http.rs`: `put_accepts_intelligent`. `musaic-app/tests/research_needs_approval.rs`: its `match` covers the third mode (N15).
- [X] T017 [US1] `musaic-app/tests/ops_automation.rs` (new): `intelligent_alone_behaves_as_assisted`: editions, a prepared batch, Fix all, an album save and a scan give the same answers and rows in both modes, no request is sent and nothing is confirmed (FR-002, SC-003).
- [X] T018 [P] [US3] `musaic-services/tests/automation_consent.rs` (new): `no_file_is_not_activated`, `written_and_read_back`, `an_unreadable_file_is_reported_and_not_overwritten`, `an_unknown_version_is_unreadable`, `a_stopped_write_leaves_the_earlier_file`, `a_pause_survives_a_restart`, `resume_never_lifts_a_lapse`, `the_first_lapse_reason_is_kept`, `another_rule_version_is_a_lapse`.
- [X] T019 [US1] `musaic-app/tests/ops_automation.rs`, one test per state: `status_off`, `status_not_activated`, `status_active`, `status_paused`, `status_lapsed_restored`, `status_lapsed_library_changed`, `status_lapsed_mode_changed`, `status_lapsed_rule_changed`, `status_unreadable`, `status_unavailable_when_identity_cannot_be_told_apart`; `status_writes_nothing` compares the config dir and the tables (FR-008, FR-033; N12).
- [X] T020 [US1] Same file: `preview_counts_the_library_without_a_lookup`, `each_exclusion_is_counted_once`, `activate_needs_the_previewed_digest` (`preview_changed`), `activate_needs_the_mode` (`not_intelligent_mode`), `activate_needs_a_library` (`no_library`), `activate_is_refused_during_a_restore` (`restore_running`), `a_library_change_that_moves_only_counts_does_not_refuse_activation`, `activating_changes_no_album_and_looks_nothing_up` (FR-003 to FR-005; N16).
- [X] T021 [US3] Same file: `pause_needs_active` (`not_active`), `resume_needs_paused` (`not_paused`), `resume_after_a_lapse_is_refused`, `deactivate_removes_consent`, `each_change_publishes_settings_changed_automation`.
- [X] T022 [US3] Same file: `a_restore_lapses_consent`, `a_restored_database_with_the_mode_on_does_not_bring_consent_back`, `another_library_folder_lapses_consent`, `the_same_folder_respelled_does_not`, `leaving_the_mode_lapses_and_returning_does_not_revive`, `a_crash_between_the_lapse_and_the_mode_leaves_consent_lapsed` (FR-006; N17).
- [X] T023 [US1] `musaic-api/tests/automation_http.rs` (new): bodies and status codes of the six routes of this slice as `contracts/automation.md` says; `musaic-api/tests/browse_reads_only.rs` lists the two reads; `musaic-api/tests/inventory.rs` lists the routes.
- [X] T024 [US1] `musaic-commands` catalog and `musaic-app/tests/ops_automation.rs`: `no_assistant_tool_reaches_the_rule`: the tool list is unchanged and an assistant's proposal waits for approval in the third mode (FR-009).

### Implementation

- [X] T025 [US1] `musaic-services/src/settings_patch.rs`: `CleanupMode::Intelligent`, code `intelligent`; every exhaustive match answers it as Assisted; `musaic-app/src/ops/settings.rs` `set_cleanup_mode` accepts it, names the three in its refusal, and lapses consent before it stores another mode (N15, N17); the doc comment in `musaic-api/src/routes/settings.rs`.
- [X] T026 [US3] `musaic-services/src/automation_consent.rs`: the file, its states, the effective status computed on read, and the lock a confirmation is made under (N17, N18).
- [X] T027 [US1] `musaic-services/src/automation_rule.rs`: the rule's id, version and digest, and the exclusions as one function used by the preview's counts and by the evaluation (N5, N16).
- [X] T028 [US1] `musaic-app/src/automation.rs` and `musaic-app/src/ops/automation.rs` with the accessor in `musaic-app/src/ops/mod.rs`: `status`, `preview`, `activate`, `pause`, `resume`, `deactivate`; the lapse checks beside research's in `ops/database.rs` (`after_restore`), `ops/library.rs` (`set_library_dir`) and at start (N17). `ops_boundary.rs` and `ops_all_groups.rs` pass.
- [X] T029 [US1] `musaic-api/src/routes/automation.rs`, its renderer in `musaic-api/src/render/`, `EXTRA_ROUTES` in `musaic-api/src/lib.rs`, and six rows and the totals in `docs/operations.md` (N31). `thin_handlers.rs` and `operations_inventory.rs` pass.
- [X] T030 Checkpoint: run the Gate; record it in `evidence/checks.md`.

## Phase 4: Slice 3 - The rule (US2; FR-010 to FR-013, FR-019)

**Goal**: given one album and a transport, the rule says what it would do and why. Nothing runs it yet.

**Independent test**: `cargo test -p musaic-resolve unique_fit && cargo test -p musaic-services --test automation_listing --test automation_rule`.

### Failing tests first

- [X] T031 [P] [US2] `musaic-resolve/src/unique_fit.rs`, table-driven unit tests over invented releases: `the_same_tracklist_in_order_fits`, `another_artist_is_ruled_out`, `another_title_is_ruled_out`, `a_track_more_or_less_is_ruled_out`, `counts_are_compared_disc_by_disc`, `swapped_tracks_are_ruled_out`, `a_duration_beyond_the_tolerance_is_ruled_out`, `an_unknown_duration_cannot_be_told`, `a_repeated_or_missing_number_cannot_be_told`, `a_missing_disc_on_a_multi_disc_release_cannot_be_told`, `an_unreadable_file_cannot_be_told`, `titles_that_differ_only_in_letters_outside_latin_differ`, `known_facts_rule_out_before_an_unknown_counts` (N19).
- [X] T032 [US2] Same file, over several releases: `one_fit_and_the_rest_ruled_out_is_unique`, `two_fits_are_not_unique`, `one_fit_beside_an_undecidable_release_is_incomplete`, `none_fits`, `one_release_through_two_groups_is_one_release` (N2, N19).
- [X] T033 [US2] `musaic-services/tests/automation_listing.rs` (new, synthetic answers from the `Stub` of `tests/common/editions.rs`, extended): `the_stored_group_and_every_agreeing_group_are_read_whole`, `a_release_in_a_second_group_is_seen_although_a_group_is_stored`, `more_agreeing_groups_than_listed_is_cut_short`, `a_group_longer_than_the_limit_is_cut_short`, `an_unread_group_is_cut_short`, `a_page_without_a_total_is_cut_short`, `a_failed_page_is_a_failed_lookup`, `one_release_in_two_groups_is_not_cut_short`, `no_artwork_is_asked_for`. `editions_lookup.rs` stays green unchanged (N1, N21).
- [X] T034 [US2] `musaic-services/tests/automation_rule.rs` (new), the six-case acceptance library from generated files with synthetic answers: `the_unique_release_would_be_confirmed`, `two_plausible_editions_are_not_unique`, `missing_durations_are_incomplete`, `a_rejected_release_is_excluded`, `a_group_anchor_alone_is_not_confirmation`, `a_missing_folder_is_excluded`; also `a_high_score_and_a_stored_release_count_for_nothing`, `files_that_disagree_on_the_album_are_incomplete`, `the_folder_name_does_not_stand_in_for_a_tag`, `one_disc_folder_of_a_set_does_not_fit`, `evaluating_writes_nothing` (FR-011, FR-012, FR-015; N22).
- [X] T035 [US2] Same file, one test per exclusion, each sending no request: `collector_choice`, `rejected`, `discarded_identity_suggestion`, `declined_proposal`, `ignored_match_finding`, `unresolved_request`, `suggestion_awaiting_approval`, `missing`, `held_by_a_save`, `held_by_a_conversion`, `an_earlier_rule_confirmation` (FR-013, FR-014; N5).
- [X] T036 [US2] Same file: `a_tag_edited_on_disk_changes_the_digest`, `a_replaced_file_changes_it`, `a_new_block_changes_it`, `a_changed_match_changes_it`, `an_unrelated_album_does_not` (FR-019; N23).

### Implementation

- [X] T037 [US2] `musaic-resolve/src/unique_fit.rs` and `lib.rs`; `titles_differ`, `title_key`, `duration_diff` and `DURATION_TOLERANCE` in `musaic-resolve/src/compare.rs` become `pub(crate)`; `pair_files` is not used (N19).
- [X] T038 [US2] The listing: split reading of groups and pages from ranking and artwork in `musaic-services/src/editions.rs`, and add the complete listing the rule needs (own file `musaic-services/src/automation_listing.rs`); `musaic-net/src/clients.rs` returns the search's total if it does not (N1, N21).
- [X] T039 [US2] `musaic-services/src/automation_rule.rs`: read the files' own tags, tracks and digest; exclusions; listing; fit; an `Evaluation` with outcome, reason, release and evidence facts (no path, no secret) (N5, N22, N23).
- [X] T040 Checkpoint: run the Gate; record it in `evidence/checks.md`.

## Phase 5: Slice 4 - After a scan (US2, US3, US6; FR-015, FR-016, FR-019 to FR-023, FR-025 to FR-029)

**Goal**: an activated rule handles each later scan once, before research, and stops when told.

**Independent test**: `cargo test -p musaic-app --test automation_after_scan --test research_dispatch`.

### Failing tests first

- [X] T041 [US2] `musaic-services/tests/scan_owed.rs`: `an_active_rule_is_owed_a_run_in_the_snapshot_save`, `a_scan_without_new_albums_owes_none`, `an_aborted_scan_owes_none`, `an_assistants_scan_owes_none`, `an_inactive_or_lapsed_rule_owes_none`, `a_scan_during_a_pause_is_recorded_as_skipped`, `the_run_is_owed_whatever_research_says` (FR-004, FR-026; N3, N14).
- [X] T042 [US2] `musaic-app/tests/automation_after_scan.rs` (new; the `World`, `Steps` and stub service of `research_dispatch.rs`, moved to `tests/common/` where shared): `six_albums_one_confirmed`: exactly the unique album's catalog entry changes, five decisions carry their reasons, every library file has the same bytes and modification time (SC-001); `unconfirmed_albums_are_in_review_as_without_the_rule` compares the Review snapshot's rows with a run without the rule (FR-016).
- [X] T043 [US3] Same file: `a_completion_reported_twice_decides_once`, `a_restart_mid_run_goes_on_with_the_rest`, `a_crash_after_the_confirmation_does_not_repeat_it`, `a_crash_before_any_decision_loses_nothing`, `a_failing_lookup_is_tried_three_times_across_restarts_then_recorded` (FR-021, SC-005).
- [X] T044 [US3] Same file: `a_pause_mid_run_confirms_no_later_album`, `a_pause_during_a_lookup_abandons_that_album`, `resume_does_the_rest_once`, `a_mode_change_mid_run_stops_it`, `a_restore_mid_run_stops_it`, `a_folder_change_mid_run_stops_it`, `none_goes_on_before_a_new_activation`, `a_run_owed_when_the_consent_lapses_is_skipped` (FR-020, SC-004; N18).
- [X] T045 [US2] Same file, a change made at the hook between evaluation and effect: `a_tag_edited_meanwhile_is_recorded_as_changed`, `a_collectors_choice_meanwhile_is_kept`, `a_rejection_meanwhile_is_kept`, `a_request_queued_meanwhile_excludes`, `a_renamed_album_is_decided_under_its_new_id` (publishes `AlbumRenamed`), `a_removed_and_a_merged_album_are_gone` (FR-019).
- [X] T046 [US2] Same file: `offline_waits_and_decides_nothing`, `an_absent_folder_waits`, `it_waits_for_a_running_scan`, `an_album_held_by_a_save_is_excluded_as_held`, `one_album_at_a_time` (the stub never sees two albums' requests interleaved) (FR-022, FR-023; N4).
- [X] T047 [US2] Same file: `a_run_causes_one_library_wide_refresh`: many confirmations, one `BulkBatchCompleted` published by the run; `a_paused_run_refreshes_what_it_confirmed`; `a_run_that_confirmed_nothing_publishes_none`; `a_run_finished_after_a_crash_still_refreshes`. Count only `BulkBatchCompleted` and check runs, not other events (FR-025; N24).
- [X] T048 [US6] Same file: `modes_and_research_matrix`: Assisted, Manual and Intelligent activated, each with research off and on (six worlds): the catalog changes only in the last pair, identically (SC-002, FR-026).
- [X] T049 [US6] `musaic-app/tests/research_dispatch.rs`: `research_waits_for_the_rules_run`, `no_request_asks_to_identify_a_confirmed_album`, `a_paused_or_lapsed_rule_does_not_hold_research`, `without_the_rule_nothing_changes`, `with_research_off_the_rule_runs_and_nothing_is_queued` (FR-027, FR-029; N25).
- [X] T050 [US6] Same file: `a_confirmation_does_not_repeat_a_question_already_asked`: a tag correction asked and answered before the album was confirmed is not asked again after it, by the dispatcher or by Research all (a cover question does not arise in these worlds, so it could not show the difference; a single request by the collector is not deduplicated against answered ones); `a_confirmation_leaves_every_queued_request_claimable` (FR-028; N26).
- [X] T051 [P] [US4] `musaic-events/tests/automation_changed.rs` (new, like `scan_research_changed.rs`): `AutomationChanged` reaches the relay and starts no rerun, sweep wake or findings notify; extend `golden_events.rs` (`ADDED_KINDS`) and `rerun_guard.rs`. In the same file: `AlbumMbAnchorSet` with source `rule` drops the resolver's memo like any other (N27).

### Implementation

- [X] T052 [US4] `AutomationChanged { run_id }` in `musaic-events/src/event.rs`, a report in `catalog.rs` beside `ScanResearchChanged` (N27).
- [X] T053 [US2] `musaic-db/src/albums.rs` (`Keeping`), `musaic-services/src/scan.rs` (a hook beside `ResearchHook`) and `musaic-app/src/automation.rs`: the run's row in the snapshot save's transaction (N14).
- [X] T054 [US2] `musaic-app/src/automation/run.rs`: one album at a time: eligible, evaluate, recheck, `confirm_by_rule` under the work gate, the album's slot and the consent lock; then publish. States, tries, waits, stops and the refresh as N18, N23 and N24 say; test hook points for "before lookup", "before effect" and "after commit".
- [X] T055 [US6] `musaic-app/src/research_after_scan/dispatch.rs`: the runner's pass in `look()`, owed runs in the early return and the first wake, the wait in `step()`; suspended with the dispatcher by a restore and at shutdown (N25).
- [X] T056 [US6] `prior_question_digest` read by `asked()` in `musaic-services/src/research_classify.rs` and by `enqueue_once` in `musaic-db/src/delegated_work.rs` (N26).
- [X] T057 Checkpoint: run the Gate; record it in `evidence/checks.md`.

## Phase 6: Slice 5 - Run now and the history (US4, US5; FR-024, FR-030, FR-031)

**Goal**: runs can be read, and an approved scope evaluated and confirmed.

**Independent test**: `cargo test -p musaic-app --test ops_automation --test automation_run_now && cargo test -p musaic-api --test automation_http --test automation_acceptance`.

### Failing tests first

- [X] T058 [US4] `musaic-app/tests/ops_automation.rs`: `runs_are_listed_newest_first_with_true_counts`, `a_run_names_each_album_reason_and_evidence`, `the_history_survives_a_restart`, `a_removed_album_keeps_its_title_in_the_history`, `an_unknown_run_is_gone` (`run_gone`), `the_scan_summary_and_records_name_their_run` (FR-030, SC-006; N10).
- [X] T059 [US5] `musaic-app/tests/automation_run_now.rs` (new): `needs_an_active_rule` (`not_active`), `one_at_a_time` (`run_now_open`), `each_scope_names_its_albums` (library, scan, album ids; a gone scan is `scan_gone`), `preparing_changes_nothing`, `cancelling_the_list_changes_nothing`, `cancelling_while_evaluating_stops`, `an_old_digest_is_refused` (`list_changed`), `approving_twice_is_refused` (`not_awaiting_approval`), `approving_confirms_only_listed_albums`, `an_album_that_no_longer_qualifies_is_recorded_and_left`, `another_release_fitting_at_its_turn_is_not_confirmed`, `an_album_added_after_the_list_is_not_touched`, `a_pause_keeps_the_rest_for_resume`, `a_lapse_ends_it`, `a_restart_while_evaluating_is_interrupted`, `an_owed_scan_goes_first` (FR-024; N28).
- [X] T060 [US5] `musaic-api/tests/automation_http.rs`: the five routes `runs`, `runs/{id}`, `run-now`, `approve` and `cancel`: bodies, codes and conflicts as the contract says; the two reads in `browse_reads_only.rs`; the list in `inventory.rs`.

### Implementation

- [X] T061 [US5] `runs`, `run`, `run_now_prepare`, `run_now_approve` and `run_now_cancel` in `musaic-app/src/ops/automation.rs`, over the runner in `musaic-app/src/automation/run.rs` (N28).
- [X] T062 [US4] The run beside `research` in `musaic-app/src/ops/scan_records.rs` and its renderer (`automation`: `runId`, `state`, `confirmed`, `notConfirmed`, or null).
- [X] T063 [US5] The five routes, their renderers, `EXTRA_ROUTES`, their rows and the totals in `docs/operations.md` (N31).
- [X] T064 `musaic-api/tests/automation_acceptance.rs` (new, shaped like `scan_acceptance.rs`), `from_choosing_the_mode_to_run_now`: quickstart steps 1 to 8 over HTTP with the synthetic answers, hashing every file before and after.
- [X] T065 Checkpoint: run the Gate; record it in `evidence/checks.md`.

## Phase 7: Slice 6 - The UI (US1, US3, US4, US5; FR-001, FR-003, FR-007, FR-024, FR-030 to FR-033)

**Goal**: everything above can be seen and done by keyboard.

**Independent test**: `npm test -- useCleanupMode automation Activity scanStatus workAnnouncer useLibraryEventsStream`.

### Failing tests first

- [X] T066 [US1] `hooks/useCleanupMode.test.tsx`: replace "shows both modes and an automatic one that cannot be chosen" with "shows three modes and stores the third"; "an unknown value reads as Assisted". `components/AlbumChangesDialog/preview.test.tsx`: "Assisted to Intelligent automation keeps the ticks and says nothing"; "to Manual still clears them" (N15).
- [X] T067 [P] [US1] `pages/settingsAutomation.test.tsx` (new), one test per state: off, not activated, active, paused, lapsed for each of the four reasons, unreadable, unavailable; each with its words and only the actions that apply; "focus stays in the section after each action".
- [X] T068 [P] [US1] `components/AutomationRuleDialog.test.tsx` (new): shows eligible, exclusions with counts, timing, effects, never, lookups and stops; "opening it activates nothing"; "Enter in a text field never activates"; "only the Activate button does"; "a changed preview is shown again and not activated"; "the text can be scrolled by keyboard"; "focus returns to the button that opened it".
- [X] T069 [P] [US4] `components/ActivityPanel.automation.test.tsx` (new): a run with rule, time, state and counts; its albums with outcome, reason and evidence in plain words; a row opens the album; an album no longer in the library is named and has no link; pause and resume; "1 album" and "2 albums".
- [X] T070 [P] [US5] `components/AutomationRunNowDialog.test.tsx` (new): offered only while active; the three scopes; progress; the list with what would and would not be confirmed; cancel; approve; "Enter in a text field never approves"; "events do not move the open list"; "a refused digest asks to prepare again".
- [X] T071 [P] [US4] `lib/automationWords.test.ts` (new), `lib/scanStatus.test.ts` and `components/workAnnouncer.test.tsx`: one sentence with true counts and plurals for 0, 1 and many; waiting, paused and lapsed runs; "a finished run is announced once"; "a refetch or a reload announces nothing again" (FR-031).
- [X] T072 [P] `hooks/useLibraryEventsStream.test.tsx`: `AutomationChanged`, `SettingsChanged`, `LibraryScanCompleted`, `BulkBatchCompleted` and a resync refresh `["automation"]` and `["automation-runs"]`; `AutomationChanged` refreshes the three scan-record keys (N29).

### Implementation

- [X] T073 `lib/types.ts` (`CleanupMode` with `"intelligent"`, the contract's shapes), `lib/api.ts`, `hooks/useCleanupMode.ts` (N15).
- [X] T074 `hooks/useAutomation.ts` (`staleTime: Infinity`; no `invalidateQueries` in a mutation) and the map, resync list and doc comment in `hooks/useLibraryEventsStream.ts` (N29).
- [X] T075 `lib/automationWords.ts`: every state, reason, outcome, evidence fact and preview key in plain words, with plurals from `counted`.
- [X] T076 [US1] `pages/SettingsCleanupMode.tsx` (the third radio replaces the disabled one; status and actions) and `components/AutomationRuleDialog.tsx`; the mode comparison in `components/AlbumChangesDialog/index.tsx` (N15).
- [X] T077 [US4] `components/ActivityPanel.tsx` (runs, details, pause and resume) in a component of its own, `components/AutomationRuns.tsx`; the run in each recent scan.
- [X] T078 [US4] The sentence in `lib/scanStatus.ts` and `components/ScanStatus.tsx`; the news in `components/WorkAnnouncer.tsx`, remembered as `useAfterScanNews` does.
- [X] T079 [US5] `components/AutomationRunNowDialog.tsx`, opened from settings (library), a recent scan and the albums selected in Review (`pages/Review.tsx`).
- [X] T080 Checkpoint: run the Gate (with the frontend line); record it in `evidence/checks.md`.

## Phase 8: Slice 7 - Documentation, verification and close

- [X] T081 [P] `CLAUDE.md`: crate map (schema v30 and what it adds, the new modules, the `automation` ops group), rule 1 (the event list, `AutomationChanged` as a report, what a run publishes), rule 5 (the new keys), rule 6 (the run's row in the snapshot save, what a merge does to confirmations and decisions).
- [X] T082 [P] `docs/operations.md`: check the eleven rows and the totals against `operations_inventory.rs`; describe the group.
- [X] T083 [P] `docs/agents.md` line 135: "in either cleanup mode" becomes "in any cleanup mode"; say that no assistant can activate, pause or run the rule.
- [X] T084 [P] `CHANGELOG.md`, Unreleased, Added: what the third mode does, that it is off until activated, that it asks MusicBrainz without a button press once activated, and that it never writes a file. `README.md` where it names the modes, if it does.
- [X] T085 [P] `rust/testdata/db/README.md`: check T003's paragraph against the committed file.
- [X] T086 [P] `scripts/mac-checks/97-spec-020-intelligent-automation.sh`, shaped like `96-spec-019-research-after-scans.sh`: activation and one run in the packaged window, a quit mid-run, VoiceOver says a finished run once, keyboard and enlarged text. `scripts/validate_on_mac.sh --list` names them.
- [X] T087 Real app: the server with the built UI, `--verification-memory-secrets`, a scratch config dir, `--network offline`, then `--network replay --replay-dir` with the synthetic answers for the evaluating steps (N30). Walk quickstart steps 1 to 10 by keyboard only at 720 × 480 and 1280 × 860, at 100% and 200% text: focus visible, nothing cut off, each state's words. Fix what is found, each with a test.
- [X] T088 10,000 albums (`scripts/bench/gen_bench_library.py`, release build, offline): the time of `GET /api/automation/preview` (under 2 s), and the longest `GET /api/review` idle with the rule off, active and paused, before and after this feature (SC-007).
- [X] T089 Finish `specs/020-intelligent-automation/evidence/checks.md`: for each FR and SC what was verified and how, the measurements, and plainly what was not verified (macOS and Windows windows, VoiceOver, live catalog answers).
- [X] T090 File follow-up issues with `gh api repos/get2knowio/musaic/issues`, under the public-text rule, and record their numbers in `evidence/checks.md` and `spec.md`'s out-of-scope text: withdrawing a rule's confirmation in one step without a rejection; telling pressings with the same tracklist apart; and anything else deferred on the way.
  Filed: #490 (withdraw a rule's confirmation in one step), #491 (tell pressings apart). Also filed during the run: #488 (flaky folder-choice test), #489 (research waiting behind an offline rule).
- [X] T091 Run the Gate from a clean checkout state, compare `git status` with the never-commit list, and mark every task done or say why not.
- [ ] T092 The pull request (left to the parent session).

## Dependencies

- Phase 1 first; T003 before T010, or the fixture can no longer be made.
- Phase 2 before everything else. Phases 3 and 4 both need it and not each other, except that T039 uses T027. Phase 5 needs 3 and 4. Phase 6 needs 5. Phase 7 needs the routes of 3 and 6. Phase 8 last.
- Within a phase the tests come before what they test; T012 and T013 follow T011; T054 follows T053, T052 and T039; T055 follows T054.
- User stories: US1 and part of US3 are done after Phases 3 and 7; US2, the rest of US3 and US6 after Phase 5; US5 and US4 after Phases 6 and 7.

## Parallel work

- Phase 3: T018 beside T016.
- Phase 4: T031 and T032 share a file, so one person writes both, beside T033.
- Phase 5: T051 beside the runner's tests.
- Phase 7: T067, T068, T069, T070, T071 and T072 are in different files.
- Phase 8: the documents, T081 to T086.

## Implementation strategy

Slices in order, one commit or more each, never leaving a checkpoint red. The smallest useful increment is Phases 1 to 5, the reads of T058 and T061 to T063 (runs and their details, without Run now), and T073, T074, T075, T076 and T077: choose, activate, see one case confirmed, pause. Until Phase 5 an activation does nothing, so Phases 3 and 4 must not be released without it.

## Coverage

| Requirement | Tests |
|---|---|
| FR-001 | T016, T066 |
| FR-002 | T017 |
| FR-003 | T020, T068 |
| FR-004 | T020, T041 |
| FR-005 | T020 |
| FR-006 | T018, T022 |
| FR-007 | T018, T021, T067, T069 |
| FR-008 | T019, T023 |
| FR-009 | T024 |
| FR-010 | T031, T032, T034 |
| FR-011 | T032, T033, T034 |
| FR-012 | T034 |
| FR-013 | T035, T046 |
| FR-014 | T008, T035, T045 |
| FR-015 | T034, T042, T064 |
| FR-016 | T042 |
| FR-017 | T004, T006, T007, T008 |
| FR-018 | T006 |
| FR-019 | T008, T036, T045 |
| FR-020 | T044 |
| FR-021 | T009, T041, T043 |
| FR-022 | T046 |
| FR-023 | T046 |
| FR-024 | T059, T060, T070 |
| FR-025 | T047 |
| FR-026 | T041, T048 |
| FR-027 | T049 |
| FR-028 | T050 |
| FR-029 | T049 |
| FR-030 | T058, T069 |
| FR-031 | T058, T071 |
| FR-032 | T068, T067, T070, T087 |
| FR-033 | T006, T019, T067 |

| Criterion | Shown by |
|---|---|
| SC-001 | T042, T064 |
| SC-002 | T048 |
| SC-003 | T017, T020 |
| SC-004 | T044, T022 |
| SC-005 | T043 |
| SC-006 | T058 |
| SC-007 | T088 |

## Notes for the implementer

Found by reading the code at `6cc6b69`. Line numbers are of that commit. Each gives what to do; where one contradicts the plan, the research or the data model, the note holds.

### What the specification cannot mean as written

- **N1. "Every release of every candidate release group" (D4) is not what the editions lookup returns.** `musaic-services/src/editions.rs` `groups()` browses only the stored group when there is one, otherwise the first three (`SEARCHED_GROUPS`) of a search limited to five (`musaic-net/src/clients.rs:155-159`), and says nothing of the rest. The same tracklist in another group is therefore missed and one release could look unique. "Any other group the lookup's outcome names" is not stored either: `local_attempts` holds outcome, reason and digest only (`musaic-db/src/local_attempts.rs`). Resolution: a listing of the rule's own. Candidate groups are the album's observed group plus every group of the name search whose artist and title agree by the strict comparison of N19, blocked ones excepted; when every listed group agrees and the search counts more than it lists, the evidence is `incomplete` (`list_cut_short`). The rule needs no ordinary lookup first, no fingerprint and no AcoustID request, so the preview names MusicBrainz alone. Reword the clarification and the edge case: "every release of the album's observed group and of every group the catalog's name search finds whose artist and title agree; if the search has more such groups than it lists, the evidence is incomplete". What the search does not find cannot be excluded, and the preview should not claim otherwise.
- **N2. "Incomplete: a release's tracklist or a duration is unknown" would stop almost every album**, since most groups hold some release without durations. Resolution: each release is ruled out, fits, or cannot be told. One already ruled out by known facts (another number of tracks, another title) does not make the evidence incomplete by lacking a duration. Confirm only when exactly one fits and none cannot be told. Reword the clarification accordingly.
- **N3. A scan that commits while the rule is paused.** D7 owes a run only when consent is active; D8 says a paused run stays owed. Resolution: a run already owed or running waits through a pause and goes on after Resume; a scan that commits during a pause is recorded `skipped` with the reason `paused` (add it to the reasons), and Run now over that scan covers it. This is what research after scans does and keeps Resume from starting work the collector did not see. Say so in spec.md (US3) and in the pause's words.
- **N4. "Held: skipped until the hold ends"** against FR-013 ("records the exclusion"). Waiting for a hold could hold research back without end. Resolution: a held album is looked at last in its run; if it is still held then, it is recorded `excluded` (`held`) and Run now covers it later. Reword the edge case.
- **N5. Prior decisions as they are stored.** (a) A rejection is a row of `album_blocked_mb_release_groups` for the album; exclude the album when it has any, not only when the group of the release found is blocked, because the preview must count without a lookup. (b) A discarded suggestion is a `delegated_work` row in state `discarded` of kind `metadata.identify` or `metadata.correct`; clearing finished research deletes it, and then it no longer excludes. (c) A declined one is a denied `agent_approvals` row of one of the album's `agent_proposals`; a pending proposal is "awaiting approval". (d) An ignored finding counts for `unidentified-album` and `tags-out-of-sync`. (e) Unresolved requests of every kind: `delegated_work::unresolved_for_albums` (`delegated_work.rs:346`), which includes `awaiting_review`. An album with several reasons is counted once, in the order collector's match, rejected, prior decision, open request, missing, held. Reword (a) and (b) in the clarification.
- **N6. "Activity after a restart" (SC-006) holds within a retention.** Runs of scans go with their scan record (20 kept) and run-now runs after 90 days. The confirmation row must be complete by itself (rule, release, time, digest), since `decision_id` may point to a decision that is gone; no foreign key on it. Say the retention in spec.md.

### Storage

- **N7. Migration.** `musaic-db/src/migrate.rs:332` (step list) and `:615` (`v28_to_v29`) are the pattern; `SCHEMA_VERSION` is `lib.rs:57`. New tables only; do not rebuild `albums`. `tests/v29_migration.rs:154` will fail on the raise. Generate the fixture first (T003).
- **N8. Rows for old chosen matches.** Insert a `collector` row for each album with `mb_anchor_chosen = 1` and a release; `confirmed_at` from `mb_last_checked_at`, nullable when unknown (the data model has no word on it). A chosen mark with a NULL release gets no row and still reads as the collector's.
- **N9. Exactly these functions touch the mark.** Written: `mb_anchor.rs:112` `set_chosen_mb_anchor`, called only from `album_save.rs:1198`; a batch's "confirm match" goes through that same save, so the plan's separate batch path does not exist. Cleared: `mb_anchor.rs:127` `clear_album_mb_anchor`, called only by `library_ops.rs:282-309`, where the block and the clear are two autocommits today. Merged: the raw `UPDATE` at `merge.rs:695`. Moved: `renames.rs:90` `move_album_rows`. Deleted: `albums.rs:608` by cascade. The first two take a plain `&Connection`; use a savepoint, or a transaction when none is open. Ordinary writers (`mb_anchor.rs:59-106`, `production.rs:470-485`) already require `mb_anchor_chosen = 0`, so FR-018 needs a test and no change.
- **N10. `automation_decisions.album_id` cannot be a plain column.** A leftover id would make `renames.rs:197` `album_key_in_use` refuse a later rename or adoption onto it. Resolution: nullable, `REFERENCES albums(id) ON UPDATE CASCADE ON DELETE SET NULL`, with the album's title and artist kept on the decision so that the history can name a removed album. `release_confirmations.album_id` is `ON UPDATE CASCADE ON DELETE CASCADE`, like `local_attempts`. Add both to `ALBUM_ID_HOLDERS` (`renames.rs:180`, its length too), the inventory in the doc (`:39-55`); `merge_album_rows.rs:287,1004` check the list.
- **N11. Merges.** Two discs decided in one run collide on UNIQUE (`run_id`, `album_id`): move to the survivor with one row per run, as `scan_commits.rs:205` `move_to_survivor` does, keeping `confirmed` over anything else. The confirmation follows the anchor choice at `merge.rs:600-697`: keep the row of the release kept (the collector's when both name it), delete it when two chosen releases cancel each other. A rule's confirmation of one disc must not outrank another disc's collector's choice: where they differ, the collector's wins and is not cancelled.
- **N12. The invariant "a row exactly when chosen" is not strict.** Many tests, and any database touched by an older build, set the mark without a row. The read rule is: mark without a row = the collector's. `consistent()` is false, and the rule `unavailable`, only when a `rule` row exists on an album whose mark is not set or whose release differs, or when the tables cannot be read.
- **N13. `confirm_by_rule` is one immediate transaction** (`musaic-db/src/lib.rs:208`) that compares and then writes: album present and `missing_since` NULL; mark 0; no confirmation row; no blocked group; no unresolved request; database part of the inputs digest unchanged (N23); library epoch equal to the run's; run `running`; no decision yet for (run, album). It then writes group, release and mark, the confirmation row and the decision. A refusal writes a decision (`changed`, `excluded` or `gone`) instead. Do not use `set_chosen_mb_anchor` for it: that sets score and last-checked (N32).
- **N20. Trimming would lose an owed run.** `scan_commits.rs:187` `trim` keeps 20 listing records and rows that reference them cascade. During a long wait that would forget an owed scan (FR-021): keep every record with an unfinished run.

### Mode and consent

- **N14. The owed row.** `musaic-services/src/scan.rs:1539-1558` asks a hook (`:563-568`) just before the save and hands the answer to `albums.rs:383` `save_snapshot_keeping`, which inserts the research dispatch at about `:549`. Add a sibling field and hook for automation and insert beside it, in the same transaction and independent of it: with research off the dispatch is `skipped(off)` and the run still `owed`. An assistant's scan (origin) owes none. Take the consent once, in the hook; the runner checks it again.
- **N15. The third mode.** `settings_patch.rs:262-307` (enum, code, `from_code`, `allow_several_albums`). The branches on Manual are `ops/editions.rs:360`, `ops/batches.rs:404,699`, `ops/fixes.rs:173,327`, `ops/album_saves.rs:145` and `ops/settings.rs:71-91`; each must stay a comparison with Manual, so the third mode behaves as Assisted. `tests/research_needs_approval.rs:19-27` matches without a wildcard and stops compiling: intended. In the UI, `hooks/useCleanupMode.ts:15` turns every value but `manual` into Assisted, `pages/SettingsCleanupMode.tsx:22-34,182-230` has a disabled `automatic` radio, and `components/AlbumChangesDialog/index.tsx:161-167,411` clears the ticks on any change of the value and names only two modes: compare "is Manual", not the value. The stored code is `intelligent`; `automatic` stays refused, as spec 014's test wants. Spec 014's FR-034 is superseded; say so in spec.md, not in the old spec.
- **N16. What activation agrees to.** The preview's counts move with fingerprinting and lookups, so a digest over them would refuse at random. The digest covers the rule's id, version and text, the library's path, the epoch and the mode; not the counts. Counting is one SQL read for 10,000 albums (SC-007), with no file opened; held albums come from `App::holds`.
- **N17. Where consent lapses.** Beside the research checks: `ops/database.rs:65` (`after_restore`, after the epoch is rotated), `ops/library.rs:147` (`set_library_dir`), start-up in the wiring, and `ops/settings.rs:71` for the mode, where the lapse is written before the mode so that a crash between them cannot leave consent that revives. The mode is a row of the database, so a restore can change it both ways; the epoch, which a restore rotates, decides. The effective status is computed on read (epoch, same-file folder comparison, mode, rule version) and never written by a `GET`. Copy the file handling of `musaic-services/src/research_consent.rs`.
- **N18. Pause against an effect in hand.** Reading the consent and then committing leaves a gap in which a pause can land. Hold one lock over "read consent and mode, `confirm_by_rule`", and take the same lock in pause, deactivate, the mode change and every lapse. Then, when Pause has answered, nothing more is confirmed. Never hold it over a lookup. Order: work gate, album slot, consent lock; the same everywhere. An album whose evaluation was abandoned gets no decision and is evaluated anew after Resume.

### The rule

- **N19. The existing pairing is not strict.** `musaic-resolve/src/compare.rs` `pair_files` (about `:272`) falls back to title and duration when numbers repeat or are missing, and to position without a disc; `norm_title` in `similarity.rs` drops everything outside `[a-z0-9]`, so "夜 1" equals "朝 1". Write a pairing of its own: files and tracks sorted by (disc, number), numbers present and unique, equal counts per disc; a file without a disc counts as disc 1 only when the release has one disc, otherwise it cannot be told. For titles, artist and album: when normalisation dropped a letter or digit, compare the case-folded text with whitespace collapsed instead. Durations use `DURATION_TOLERANCE`, both sides known.
- **N21. The listing's traps in `editions.rs`.** `browse()` with no room left returns nothing and reports nothing, so `truncated` stays empty although a group was not read; a page without `release-count` ends the browse and looks complete; duplicates make the total exceed what is shown and look truncated. The listing must know, per group, the total and that it read as many, and remove duplicates by release id after counting. Artwork is asked for up to 12 editions (`MAX_ART`): never for the rule. All requests go through the background transport (`app.rs:1037-1056`), so a user's lookup goes first. Keep a limit (100 releases over all groups); reaching it is `list_cut_short`.
- **N22. "The files' own tags" are not the album row.** `albums.title` prefers the name parsed from the folder (`musaic-scan/src/scan.rs:227-231`) and `LookupRequest` prefers it too. Read ALBUM, ALBUMARTIST and ARTIST from every file; all must agree, else `incomplete`; take the artist through the one accessor (`musaic-core` `display_artist` with `include_dir_artist = false`, rule 4). The row's names may be used for the search, never for the fit.
- **N23. The inputs digest has two parts.** `attempt.rs:13` `attempt_digest` reads the database only, so an edit on disk goes unseen. File part: names, sizes and content that matter, recomputed from disk under the album's slot just before the transaction (reuse the pieces of `musaic-services/src/approval.rs`). Database part: path, `missing_since`, group, release, mark, blocked groups; compared inside the transaction.

### After a scan

- **N24. One refresh per run, also when it ends early (contradicts D8).** D8 publishes `BulkBatchCompleted` "at the end with at least one confirmation". `AlbumMbAnchorSet` under `in_bulk_run` suppresses the per-album rerun, so a run that is paused, lapses or crashes after some confirmations would leave stale findings. Publish once whenever the runner stops working on a run that has confirmations not yet refreshed: at its end, pause, lapse, wait, and after a restart (decide from the stored decisions, not from memory). FR-025 is about "a run", so a pause and resume may give two. Hold `in_bulk_run` around each publish, never across a wait. Publish after the commit. Pattern: `musaic-services/src/batch_run.rs:348`.
- **N25. The dispatcher as host.** `look()` returns early on `!scan_dispatches::any_owed`, and `Dispatcher::start` decides its first wake by the same: both must also ask for unfinished runs, or the rule never runs with research off. Run the rule's pass before the loop over owed dispatches. `skip_gone` ends dispatches of another library or epoch; runs need the same (`scan_gone`), since a restored database can hold owed or approved runs. In `step()`, right after `consented` and the record: if this scan's run is unfinished and the rule is active, wait and look again; paused, lapsed or unreadable does not wait. The runner waits while a scan runs, while the checks for the scan are running, while a restore holds the gate, offline and without the folder; it does not wait for checks that ended incomplete. After it, the ordinary steps wait for the refreshed checks by themselves. A run with a lookup that fails counts tries in the decision row (three, as research does). Offline is not a try.
- **N26. A confirmation does change what a question is made from (contradicts D12's expectation).** `attempt.rs:45-62` `question_of` includes group, release and mark, and `asked()` (`research_classify.rs`, about `:285`) and `enqueue_once` (`delegated_work.rs:641-674`) compare that digest; so after a confirmation a cover question already answered would be asked again. Resolution: `release_confirmations.prior_question_digest`, set by `confirm_by_rule` to the digest before the write and NULL for the collector; a request made from either digest counts as asked in both places. No queued request can become unusable, because an album with any unresolved request is excluded and checked again in the transaction. T050 proves both.
- **N27. Events.** Adding `ScanResearchChanged` is the pattern: `event.rs`, `catalog.rs:294`, `golden_events.rs:176-187`, `rerun_guard.rs`. The relay carries every bus event; there is no "family" to add, and the assistants' event catalog does not change (the contract's "UI family `automation`" is the event's name only). A confirmation publishes `AlbumMbAnchorSet` with source `rule` and nothing about tags. The dispatcher must not subscribe to `AutomationChanged`.
- **N32. Score and last-checked stay as they were (D6); what that means.** The UI shows neither. `production.rs:449` and `resolver.rs` (`browse_release`, about `:750`) call a match confident by its score, so an album confirmed by the rule with a low score still gets no "confident" track-gaps fix; `batch_plan.rs:390-394` skips the match row of a marked album. Both are acceptable: the rule vouches for the release, not for the fixes. T008 pins it; do not raise the score.
- **N33. Other readers of the mark.** `resolver.rs:779`, `db_store.rs:53,83`, `rename.rs:1396`, `change_plan.rs:394`, `research_classify.rs:327` and `batch_plan.rs:430` treat a marked release as settled, whoever marked it. That is intended (FR-018), and what follows from it, for example a cover offered in a batch, still waits for the collector's approval. Look for sentences near them that say "you chose" or "you approved" of the match and reword those a rule's confirmation makes untrue.

### Run now, UI, verification

- **N28. Run now.** (a) FR-012 forbids old evidence and the list may wait for hours: at its turn each approved album is evaluated anew and confirmed only if the same release is still the one that fits; otherwise it is `changed`. (b) The list's digest covers album ids, outcomes and releases; approval compares it with the stored one. (c) An `awaiting_approval` list survives a restart and lapses with the consent; `evaluating` becomes `interrupted` at start. (d) It runs on the same thread as the after-scan run, one album per pass, so an owed scan goes between two albums and research is not held back by it. (e) A whole library is at least two paced requests an album, hours for 10,000: show progress as "n of m", never a promised time, and keep Cancel at hand. (f) `would_confirm` rows become the final outcome in place; a decision is still made once.
- **N29. The UI's keys.** `["automation"]` (status) and `["automation-runs"]` with the run's details under it; the preview dialog and the run-now list being approved are held outside the event map, like a batch's preview: no event may move what is about to be approved. The list of listeners is `hooks/useLibraryEventsStream.ts:432`, with the resync list and the doc comment. `components/WorkAnnouncer.tsx` `useAfterScanNews` shows how the first read is only remembered. Every mutation answers with the new state or waits for the event; none calls `invalidateQueries`.
- **N30. The real-app pass offline.** `--network offline` answers no lookup, so the evaluating steps need `--network replay --replay-dir` (`musaic-api/src/main.rs`) with synthetic answers in the replay transport's layout; let an ignored test write that folder from the same table the acceptance test uses, under a temp dir, never committed. `musaic-api` with `--network replay` counts as online.
- **N31. Inventory.** `docs/operations.md:65-68` says 146 rows and 80 `EXTRA_ROUTES`; the eleven routes make 157 and 91, in two steps (152 and 86 after Phase 3). `EXTRA_ROUTES` is at `musaic-api/src/lib.rs:75`; `musaic-api/tests/inventory.rs:210,229-232` lists routes. No new stream, so `stream_equivalence.rs` is unchanged. Rename the contract's stray "`manual_mode` never applies" away.
