# Tasks: Add missing covers only with verified recovery

**Input**: `specs/021-missing-cover-rule/` (spec.md, plan.md, research.md, data-model.md, contracts/cover-rule.md, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phase 1 is the starting point; Phases 2 to 9 are the plan's slices 1 to 8, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, an unfinished task beside it. Only one task at a time builds Rust. Paths starting with a crate name are under `rust/crates/`; paths starting with `components/`, `hooks/`, `lib/`, `pages/` or `test/` are under `frontend/src/`. `N#` points to "Notes for the implementer" at the end; a note there overrides the plan, the research, the data model and the contract where they differ.

**Tests**: required. In every slice the failing tests come first: write them, run them, see them fail for the stated reason, then implement. Record the failing run in `specs/021-missing-cover-rule/evidence/checks.md`. A slice is finished only at its checkpoint, which leaves every crate green.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules 1–7 and the security posture are binding. `unsafe` is forbidden; clippy `-D warnings` and `cargo fmt` clean.
- Never point a development run at `~/.musaic` or at a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens change only deliberately, saying why. Fixture databases are copied to a temp dir before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue, never an inline TODO.
- Never commit `rust/testdata/synthetic-library/library` (an untracked symlink in this worktree), the synthetic-library manifest, `rust/target`, temp libraries, private data, or `rust/crates/musaic-desktop/gen/schemas/linux-schema.json`.
- A suspected security weakness is reported only in the final message to the launching session, clearly marked; never in a file, a comment or an issue.

From this feature:

- **No library file is written, created, removed or touched before an approval of a shown list**, not even a probe file (N8).
- **Add only.** Nothing the rule runs can replace or remove art, or alter another metadata block (N1).
- **Recovery first.** No track is written until the recovery information of every track of its album is stored, synced, read back and compared.
- **Unknown is never agreement.** What cannot be read, fetched or measured leaves the album out.
- **What was done is read from the files**, never assumed from the record, and no recorded write is carried out again.
- **Spec 020's rule is unchanged**: its suites pass without an edit, except where a test names the newest schema version or lists every table, event or route.

Tests must hold on Windows and macOS (Windows is required in CI): compare paths with `/`; never open a database's own files while a connection is open, compare tables through a connection; never assume the work gate stays free (retry a `Busy` answer up to a deadline); wait for a condition by polling up to a deadline, never by a fixed sleep; never rely on file modes, which do not stop root (N9). The 30-second background tick (`musaic-app/src/agent/delegation.rs`) can publish at any moment, so never assert an exact number, split or order of events it can change. A test that changes an album's identity publishes `AlbumRenamed` through the existing helpers. Compare the bytes of stored state only once background work is quiet. "Nothing written" compares every library file's bytes and modification time, and each album folder's modification time, before and after.

**Gate** (used by every checkpoint; the frontend line may be skipped only in a slice that changed no file under `frontend/`). One crate at a time, never the workspace at once:

```bash
(cd frontend && npm run lint && npm run typecheck && npm run typecheck:test && npm test && npm run build)
cd rust
cargo fmt --all --check
for c in $(ls crates); do
  cargo clippy -p "$c" --all-targets -- -D warnings || break
  cargo test -p "$c" || break
done
cargo run -p musaic-cli -- catalog --check
```

The Gate includes the boundary tests, which keep passing in every slice: `musaic-app/tests/{ops_boundary,ops_all_groups}.rs` and `musaic-api/tests/{thin_handlers,operations_inventory,inventory}.rs`.

## Phase 1: Starting point

- [X] T001 Build the UI (`npm ci` first), generate the synthetic library if absent (restore `rust/testdata/synthetic-library/library.manifest.json` afterwards), run the Gate, and start `specs/021-missing-cover-rule/evidence/checks.md`: date, commit, test counts per crate, frontend test count, and every failure that exists before this feature.
- [X] T002 Settle the notes at the end of this file, taking each resolution unless the code shows otherwise, and amend `plan.md`, `research.md`, `data-model.md`, `contracts/cover-rule.md`, `quickstart.md` and, where a note says a statement needs rewording, `spec.md`, all in `specs/021-missing-cover-rule/`, before any code. If a note is settled otherwise, amend the tasks that cite it. Write the outcome under "Settled" below. N14, N18, N21 and N8 change the design most: settle them first.
- [X] T003 **Before `SCHEMA_VERSION` is raised**, add an ignored generator `make_v30_cover_fixture` to `musaic-db/tests/make_job_fixtures.rs` (shaped like `make_v29_automation_fixture`), run it with the current (v30) build and commit `rust/testdata/db/v30-rules.db`: invented albums with no match, a chosen release with a collector's and with a rule's confirmation, a Missing album; scan records with dispatches; one automation run in every state of both kinds, with a decision of every outcome; one research request per state. Add its paragraph to `rust/testdata/db/README.md`.

### Settled (T002)

Every note is taken as written, with these points made precise while settling
them against the code. `plan.md`, `data-model.md`, `contracts/cover-rule.md`
and `research.md` say the same; `spec.md` already carried the rewording of N26.

- **N14 (tables)**: `cover_runs` and `cover_run_albums` as in `data-model.md`.
  `kind` is `scan` (owed by a scan) or `asked` ("Prepare now"). Outcomes are
  `eligible`, `left_out`, `written`, `partly_done`, `restored`,
  `partly_restored`, `gone`: what spec 020's `changed`, `excluded` and
  `could_not_evaluate` would say is a reason here. Finished runs are dropped
  from the database 90 days after they ended (the record files keep the
  history of what was approved).
- **N15 (owed)**: as for the release rule, only a scan the collector started
  owes a list. The storage and the scan service's hook are Phase 2; the app
  sets the hook together with the preparing pass (T070), so that no run is
  owed while nothing can work it.
- **N18, N21, N8**: taken as written.
- **N20**: taken as written (Phase 6).
- **N3, N5 (reasons)**: a symlinked track, two tracks that are one file and a
  track with another hard link are all `same_file`; an ID3v2 prefix, audio
  without a frame sync and the like are `layout_unsupported`.
- **N11**: `fs4` 1.1 (`fs4::available_space`), MIT OR Apache-2.0. A short
  library volume is `insufficient_library_capacity`, a short config volume
  `insufficient_recovery_capacity`.
- **N23**: the cover consent reuses `automation_consent`'s types and rules with
  its own file name; "the mode allows it" is "the mode is not Manual". The
  change of cleanup mode lapses this consent before the mode is stored and
  again after it, so the two rules' locks are never held together.
- **N24**: sixteen routes; an unknown run is 404.

## Phase 2: Slice 1 - Storage and plumbing (FR-001, FR-011, FR-027)

**Goal**: cover runs and their albums can be stored, a scan can owe one, and `CoverRuleChanged` exists. Nothing uses them yet, and spec 020 behaves as before.

**Independent test**: `cargo test -p musaic-db --test v31_migration --test cover_runs && cargo test -p musaic-events --test cover_rule_changed`.

### Failing tests first

- [X] T004 `musaic-db/tests/v31_migration.rs` (new, shaped like `v30_migration.rs`), on a temp copy of T003's file: `a_v30_library_gains_the_cover_tables`, `nothing_else_changes_row_for_row` (every automation run and decision included), `running_twice_changes_nothing`, `a_new_database_has_the_same_schema`; `PRAGMA foreign_key_check` is empty (N14).
- [X] T005 Extend for v31 wherever they name the newest version or list tables: `musaic-db/tests/{v29_migration,v30_migration,old_schemas,fresh_db,python_written_db,delegated_work,research_all_migration,v27_migration,scan_commits_migration,backup_restore}.rs`, `musaic-db/tests/support/delegation_schema.rs`, `musaic-api/tests/schema_upgrade_copy.rs`, and (found when run) `musaic-db/tests/{v25_migration,remove_album_records}.rs`. `v30_migration.rs:90` asserts `SCHEMA_VERSION == 30`: pin the literal it upgrades to instead.
- [X] T006 `musaic-db/tests/cover_runs.rs` (new): `a_scan_has_at_most_one_cover_run`, `a_scan_can_have_a_run_of_each_rule`, `nothing_leaves_a_finished_state`, `owed_runs_come_back_in_commit_order`, `an_album_is_listed_once_per_run`, `a_waiting_list_outlives_its_trimmed_scan_record`, `an_owed_run_keeps_its_scan_record`, `several_scans_can_each_have_a_waiting_list`, `only_one_asked_for_list_is_open`, `evaluating_and_running_become_interrupted_at_start`, `runs_of_another_library_or_epoch_end_as_scan_gone`, `rows_hold_no_path` (N14, N16).
- [X] T007 In `musaic-db/tests/cover_runs.rs`: `the_release_rules_reads_never_see_a_cover_run`: with a cover run in every state, `automation_runs::{owed,open_run_now,for_scan,list,any_unfinished}` answer as without them.
- [X] T008 `musaic-db/tests/cover_runs.rs`: `a_rename_moves_the_listed_album`, `an_adopted_folder_keeps_it`, `a_removed_album_ends_as_gone_and_keeps_its_name`; `musaic-db/tests/merge_album_rows.rs`: `a_merged_album_on_a_waiting_list_ends_as_gone`. The test over `ALBUM_ID_HOLDERS` covers the new table (N14).
- [X] T009 `musaic-services/tests/scan_owed.rs`: `an_active_cover_rule_owes_one_run_for_a_scan_with_new_albums`, `a_scan_without_new_albums_owes_none`, `a_paused_cover_rule_records_the_run_as_skipped`, `an_interrupted_scan_owes_nothing`, `both_rules_owe_their_own_run`; the owed row is written in the snapshot save's transaction (N15).
- [X] T010 [P] `musaic-events/tests/cover_rule_changed.rs` (new, shaped like `automation_changed.rs`): `a_run_report_starts_nothing_and_reaches_the_relay` (no rerun, no sweep wake, no findings notify), `the_report_is_not_album_scoped_and_round_trips`; add the kind to `ADDED_KINDS` in `musaic-events/tests/golden_events.rs`.

### Implementation

- [X] T011 `musaic-db/src/cover_v31.sql` and the step in `musaic-db/src/migrate.rs` (after `v29_to_v30`: immediate transaction, version re-read, literal version write), `SCHEMA_VERSION = 31` in `musaic-db/src/lib.rs`. Tables `cover_runs` and `cover_run_albums` as N14 says; no existing table is rebuilt.
- [X] T012 `musaic-db/src/cover_runs.rs`: runs, their albums, states, outcomes and reasons as closed enums, counts, reads newest first, retention, `interrupt_unfinished`, `skip_gone`; `scan_commits::trim` in `musaic-db/src/scan_commits.rs` keeps a record with an `owed` or `evaluating` cover run (N14).
- [X] T013 `musaic-db/src/renames.rs` (`ALBUM_ID_HOLDERS`, its length and the inventory in the doc) and `musaic-db/src/merge.rs` (undecided rows end as `gone`).
- [X] T014 `musaic-db/src/albums.rs`: a `covers` field beside `Keeping.automation`, written in `save_snapshot_keeping`; `musaic-services/src/scan.rs`: the hook that supplies it, beside the one for the automation rule (N15).
- [X] T015 `CoverRuleChanged { run_id }` in `musaic-events/src/event.rs` (doc, enum, kinds, names, fields, parse) and in the report list of `musaic-events/src/catalog.rs` (`is_rerun_finished`).
- [X] T016 Checkpoint: run the Gate; record it in `evidence/checks.md`. `git diff --stat` shows no edit of a spec 020 test beyond those of T005.

## Phase 3: Slice 2 - Consent (US1; FR-001 to FR-006, FR-030)

**Goal**: the rule can be previewed, activated, paused, resumed and turned off over HTTP. Nothing is prepared yet.

**Independent test**: `cargo test -p musaic-services --test cover_consent && cargo test -p musaic-app --test ops_cover_rule && cargo test -p musaic-api --test cover_rule_http`.

### Failing tests first

- [X] T017 [US1] `musaic-services/tests/cover_consent.rs` (new): `no_file_is_off`, `written_and_read_back`, `an_unreadable_file_is_reported_and_not_overwritten`, `an_unknown_version_is_unreadable`, `a_pause_survives_a_restart`, `resume_never_lifts_a_lapse`, `the_first_lapse_reason_is_kept`, `assisted_to_intelligent_is_no_lapse`, `manual_is_a_lapse`, `another_rule_digest_is_a_lapse`, `the_two_rules_files_never_touch_each_other`. `musaic-services/tests/automation_consent.rs` passes unedited (N23).
- [X] T018 [US1] `musaic-app/tests/ops_cover_rule.rs` (new), one per state: `status_off`, `status_active`, `status_paused`, `status_lapsed_restored`, `status_lapsed_library_changed`, `status_lapsed_mode_changed`, `status_lapsed_rule_changed`, `status_unavailable_in_manual_with_the_reason`, `status_unreadable`; `status_and_preview_write_nothing`.
- [X] T019 [US1] Same file: `preview_names_eligibility_evidence_embedding_sidecar_recovery_timing_and_every_left_out_reason` (the reasons are compared with the enum, so a new one cannot be forgotten), `preview_says_nothing_is_written_before_an_approval`, `no_text_claims_every_change_can_be_undone` (FR-002, FR-025).
- [X] T020 [US1] Same file: `activate_needs_the_previewed_digest` (`rule_changed`), `activate_is_refused_in_manual` (`mode_manual`), `activate_needs_a_library`, `activate_is_refused_during_a_restore`, `activating_writes_no_library_file_and_no_catalog_row`, `activating_one_rule_leaves_the_other_as_it_is`, `pause_needs_active`, `resume_needs_paused`, `deactivate_removes_consent`, `each_change_publishes_settings_changed_cover_rule`.
- [X] T021 [US1] Same file: `a_restore_lapses_the_cover_consent`, `another_library_folder_lapses_it`, `the_same_folder_respelled_does_not`, `changing_to_manual_lapses_it_before_the_mode_is_stored`, `returning_from_manual_does_not_revive_it`, `leaving_intelligent_for_assisted_lapses_only_the_release_rule` (FR-004; N23).
- [X] T022 [US1] `musaic-api/tests/cover_rule_http.rs` (new): bodies and status codes of the six routes of this slice as the contract says; `musaic-api/tests/browse_reads_only.rs` lists the two reads; `musaic-api/tests/inventory.rs` lists the routes.
- [X] T023 `musaic-app/tests/ops_cover_rule.rs`: `no_assistant_tool_reaches_the_rule`: the tool registry's names and count are as before and none names the rule (FR-030).

### Implementation

- [X] T024 [US1] `musaic-services/src/automation_consent.rs`: the file name and the "mode allows" fact become parameters of inner functions, the public API stays as wrappers for `automation.json`; `musaic-services/src/cover_consent.rs` for `cover-rule.json` (N23).
- [X] T025 [US1] `musaic-services/src/cover_rule.rs`: rule id `add-missing-front-cover`, version 1, its digest, the preview's lists as closed enums (N23).
- [X] T026 [US1] `musaic-app/src/covers.rs`: the consent lock, `effective`, `check`; the lapse calls beside the automation rule's in `musaic-app/src/ops/{database,library,settings}.rs` and `musaic-app/src/app.rs` (N23).
- [X] T027 [US1] `musaic-app/src/ops/cover_rule.rs` (`status`, `preview`, `activate`, `pause`, `resume`, `deactivate`), the group in `musaic-app/src/ops/mod.rs`, and `musaic-app/tests/ops_all_groups.rs`.
- [X] T028 [US1] `musaic-api/src/routes/cover_rule.rs`, `musaic-api/src/render/cover_rule.rs`, the routes and `EXTRA_ROUTES` in `musaic-api/src/lib.rs`, six rows and the totals in `docs/operations.md`.
- [X] T029 Checkpoint: run the Gate; record it.

## Phase 4: Slice 3 - Evidence and eligibility (US2; FR-007 to FR-010)

**Goal**: for one album, from its files, the catalog and a verified image: qualifies, or the reason it does not. Reads only.

**Independent test**: `cargo test -p musaic-services --test cover_image --test cover_eligibility && cargo test -p musaic-tags --test flac_layout`.

### Failing tests first

- [X] T030 `musaic-services/tests/common/flac_audio.rs` (new helper, included with `#[path]` by other crates): FLACs with invented audio bytes that start with a frame sync, a non-zero MD5, and options for padding, several padding blocks, an odd SEEKTABLE, an unknown APPLICATION block, a comment that is not UTF-8, an ID3v2 prefix and a picture of any type. The existing helpers write headers only and cannot be used here (N13).
- [X] T031 [US2] `musaic-tags/tests/flac_layout.rs` (new): `the_lead_is_everything_before_the_first_frame`, `an_id3_prefix_is_unsupported`, `no_audio_is_unsupported`, `audio_without_a_frame_sync_is_unsupported`, `an_invalid_block_type_is_unsupported`, `a_lead_over_the_cap_is_unsupported`, `a_picture_of_any_type_is_seen`, `a_picture_kept_in_a_comment_is_seen` (N3).
- [X] T032 [US2] `musaic-tags/tests/cover_inputs.rs`: `strict_conversion_returns_an_error_where_the_usual_one_returns_the_input`, `a_jpeg_too_large_for_a_picture_block_is_refused` (FR-010; N10).
- [X] T033 [US2] `musaic-services/tests/cover_image.rs` (new), stub transport: `the_front_of_the_exact_release_is_asked_for_never_the_groups`, `a_404_is_image_unavailable`, `a_body_that_is_no_image_is_image_invalid`, `a_failed_conversion_keeps_nothing`, `a_failed_request_is_not_an_answer`, `the_kept_file_is_named_by_its_digest_and_read_back`, `a_damaged_kept_image_is_refused`, `an_image_nothing_names_is_removed`, `one_a_list_or_unfinished_record_names_is_kept` (N10).
- [X] T034 [US2] `musaic-services/tests/cover_eligibility.rs` (new), one test per reason, each also asserting that nothing in the folder changed: `a_confirmed_album_without_art_qualifies`, `not_confirmed`, `a_chosen_mark_without_a_release_id`, `one_track_with_embedded_art` (the third track only), `embedded_art_of_another_type`, `an_existing_sidecar` (`cover.jpg`, `Folder.JPG`, `front.png`, `COVER.jpeg`), `an_unreadable_track`, `a_read_only_target` (N9), `two_tracks_are_one_file`, `a_track_with_another_hard_link` (Unix), `a_track_that_is_a_symlink` (Unix), `an_unsupported_layout`, `a_missing_album`, `an_absent_folder` (N3, N8).
- [X] T035 [US2] Same file: `exhausted_recovery_storage`, `exhausted_library_space`, `space_that_cannot_be_read_is_unknown_and_refuses`, `the_space_needed_is_the_sum_the_list_shows` (FR-008; N11).
- [X] T036 [US2] `musaic-app/tests/ops_cover_rule.rs`: `held_by_a_save`, `held_by_a_conversion`, `held_by_a_running_batch`, `checks_unfinished`, `a_check_that_could_not_look_at_it` (N12, N20).

### Implementation

- [X] T037 [US2] `musaic-tags/src/lead.rs`: `read_lead(path) -> Result<Lead, LayoutError>`: raw blocks, offsets, pictures and comment art keys (N3).
- [X] T038 [US2] `musaic-tags/src/cover.rs`: a public strict conversion over the existing private `encode`; `normalize_to_jpeg` is unchanged (N10).
- [X] T039 [US2] `musaic-services/src/free_space.rs`: one function and a test seam in the services' environment; the dependency N11 names, in `musaic-services/Cargo.toml`, and its licence accepted by `scripts/desktop_notices.py`.
- [X] T040 [US2] `musaic-services/src/cover_images.rs`: fetch over the existing `FullCovers` path, verify, convert, keep, read back, clean up (N10).
- [X] T041 [US2] `musaic-services/src/cover_eligibility.rs`: the one derivation of an album's facts and its reason, used by the preparation and by the turn; whole-file SHA-256, length, lead length and STREAMINFO MD5 per track (N4).
- [X] T042 Checkpoint: run the Gate; record it.

## Phase 5: Slice 4 - Recovery and the add-only write (US3, US4; FR-009, FR-015, FR-016, FR-018, FR-022, FR-023)

**Goal**: one album can be written and put back byte for byte, by functions no operation calls yet.

**Independent test**: `cargo test -p musaic-tags --test add_picture && cargo test -p musaic-services --test cover_recovery --test cover_write`.

### Failing tests first

- [X] T043 [US2] `musaic-tags/tests/add_picture.rs` (new): `every_other_block_is_byte_identical` (each odd layout of T030), `the_audio_is_bit_identical`, `paddings_stay`, `the_file_is_replaced_even_when_the_picture_fits_the_padding`, `a_file_with_any_picture_is_refused`, `attributes_are_carried_over`, `the_result_opens_and_carries_exactly_the_image`, `the_staged_digest_is_the_written_files` (N1, N2).
- [X] T044 [US2] `musaic-services/tests/cover_sidecar.rs` (the sidecar is in the services crate, which has the no-replace rename; `musaic-tags` does not depend on `musaic-fsops`): `the_sidecar_is_created_only_where_none_is`, `a_sidecar_in_any_letter_case_is_refused`, `one_created_at_the_last_moment_is_not_replaced`, `the_name_recorded_is_the_one_listed` (N5).
- [X] T045 [US3] `musaic-services/tests/cover_recovery.rs` (new): `every_lead_is_kept_synced_and_read_back_before_the_first_write`, `a_failed_store_writes_nothing_to_the_album`, `exhausted_storage_during_the_store_writes_nothing`, `a_lead_damaged_afterwards_is_found`, `a_record_that_cannot_be_read_is_kept_and_said`, `file_names_from_a_record_must_be_bare_names`, `an_album_renamed_since_finds_its_recovery` (N7).
- [X] T046 [US4] `musaic-services/tests/cover_write.rs` (new): `a_restored_album_has_the_prior_hashes_and_no_sidecar` (every layout of T030), `a_later_tag_edit_survives_and_is_named`, `a_replaced_sidecar_survives_and_is_named`, `damaged_recovery_restores_nothing`, `a_renamed_track_is_left_missing`, `a_restore_stopped_between_two_files_can_be_read_back` (N6).
- [X] T047 [US3] Same file: `a_replaced_file_is_refused`, `an_edit_before_the_write_is_refused`, `an_edit_while_the_copy_is_staged_is_refused`, `a_change_only_in_the_audio_is_refused`, `a_write_that_fails_leaves_the_file_whole` (a directory at the temporary name, N9), `the_temporary_file_is_gone_after_a_refusal` (N4).
- [X] T048 [US3] Same file: `each_file_is_written_not_written_or_different`, stopped at each point: after the recovery store, after staging, after the state is recorded, after the rename, after all tracks, after the sidecar.

### Implementation

- [X] T049 [US2] `musaic-tags/src/add_picture.rs`: the two steps `stage` and `commit` over raw blocks, `carry_over` from `preserve.rs`; the create-only sidecar in `musaic-services/src/cover_sidecar.rs` (N1, N2, N5).
- [X] T050 [US3] `musaic-services/src/cover_record.rs`: the store of `<config dir>/cover-runs/`, modelled on `SaveStore` in `album_save_record.rs`: an index in memory, `write_atomic`, the leads, their sizes, `held(root)`, `album_renamed`, `give_up` (N7).
- [X] T051 [US3] `musaic-services/src/cover_write.rs`: write one album (store, then per file check, stage, record, re-check, commit, read back; the sidecar last), read back what was done, and restore (N2, N6). A hook at every recorded point.
- [X] T052 [US2] A row refresh both can use, taken out of `refresh_row` in `musaic-services/src/album_save.rs` with a narrower signature; then `AlbumTagsChanged` with no fields and `AlbumCoverChanged`, after a write and after a restore (N22).
- [X] T053 Checkpoint: run the Gate; record it.

## Phase 6: Slice 5 - Lists and runs (US2, US3, US6; FR-005 to FR-007, FR-011 to FR-021, FR-026 to FR-028, FR-031)

**Goal**: a list is prepared after a scan or on request, approved, and written one album at a time; pause, lapse, crash and restart are accounted for.

**Independent test**: `cargo test -p musaic-app --test cover_after_scan --test cover_run && cargo test -p musaic-api --test cover_rule_http --test cover_rule_acceptance`.

### Failing tests first

- [X] T054 [US2] `musaic-app/tests/common/cover_world.rs` (new helper over `dispatch_world.rs` and `rule_world.rs`): albums from T030 with a chosen release, image answers by URL, the free-space seam, hashes and modification times of the library, a hook at each recorded point, `prepared()`, `approved()`, `finished()` with deadlines.
- [X] T055 [US2] `musaic-app/tests/cover_after_scan.rs` (new): `a_scan_prepares_one_list_of_its_new_albums`, `an_album_the_release_rule_confirms_is_on_the_same_scans_list`, `a_paused_or_lapsed_release_rule_holds_no_list_back`, `research_does_not_wait_for_the_list`, `a_scan_with_nothing_eligible_ends_without_a_list_to_approve`, `two_scans_give_two_waiting_lists`, `offline_the_list_waits_and_spends_no_try`, `a_running_scan_and_an_absent_folder_are_waited_for`, `a_list_being_prepared_at_a_restart_is_interrupted` (N19, N16).
- [X] T056 [US2] Same file: `preparing_changes_no_file_folder_or_match`, `a_waiting_list_changes_nothing_however_many_passes`, `nothing_is_prepared_with_the_rule_off_paused_lapsed_or_in_manual` over the three modes (FR-006, SC-006).
- [X] T057 [US2] `musaic-app/tests/ops_cover_rule.rs`: `prepare_takes_the_library_a_scan_or_chosen_albums`, `prepare_needs_an_active_rule`, `prepare_with_no_albums_chosen_is_refused`, `a_second_asked_for_list_is_refused` (`list_open`), `a_gone_scan_is_refused` (`scan_gone`), `a_list_shows_release_image_tracks_and_space_and_each_reason`, `cancel_changes_nothing_in_the_library`, `the_image_of_a_listed_album_is_served_and_of_no_other` (FR-012; N24).
- [X] T058 [US2] Same file: `an_approval_names_the_digest`, `a_changed_list_is_refused_and_stays` (`list_changed`), `a_digest_from_before_a_restart_is_refused`, `a_subset_writes_only_those`, `an_album_not_on_the_list_or_an_empty_subset_is_refused`, `a_paused_or_lapsed_rule_refuses`, `manual_refuses` (`mode_manual`), `a_second_approval_of_one_list_is_refused` (FR-013, FR-014; N17).
- [X] T059 [US2] `musaic-app/tests/cover_run.rs` (new): `six_albums_one_qualifies_and_only_it_changes` (every other file's bytes and modification time; tags, audio and catalog rows compared), `the_written_album_is_no_longer_without_a_cover`, `an_album_left_out_stays_in_review_as_before`, `an_earlier_album_of_another_waiting_list_is_left_out_at_its_turn` (SC-001, FR-026, FR-028).
- [X] T060 [US2] Same file, each changing one thing between the list and the turn and expecting zero files written for that album and the reason: `embedded_art_on_one_track`, `an_existing_sidecar`, `a_stale_image`, `a_read_only_target`, `exhausted_recovery_storage`, `a_replaced_file`, `another_release_chosen`, `a_missing_album`, `a_merged_or_removed_album_is_gone`, `a_renamed_album_with_the_same_content_is_written`, `an_album_a_save_took`, `a_lapsed_consent` (SC-002, FR-017).
- [X] T061 [US3] Same file: `an_external_edit_after_the_first_track_leaves_the_album_partly_done`: the edited file keeps its edit, the first is `written`, the album is held (FR-016).
- [X] T062 [US3] Same file: `a_pause_starts_no_later_album_and_resume_goes_on`, `a_lapse_stops_before_the_next_album`, `stop_ends_the_run_and_names_the_rest`, `turning_the_rule_off_stops_it`, `a_scan_or_restore_between_two_albums_is_let_in`, `an_absent_library_folder_is_waited_for_and_marks_nothing`, `quitting_finishes_the_album_in_hand_and_starts_no_other` (FR-005, FR-020; N18).
- [X] T063 [US3] Same file: `a_crash_after_a_track`, `a_crash_after_all_tracks`, `a_crash_after_the_sidecar`, `a_crash_during_a_restore`: after the restart each file's state is what the files say, the run is `interrupted`, no file is written, and the old digest is refused (SC-005, FR-021).
- [X] T064 [US3] Same file: `a_partly_done_album_refuses_every_other_writer` (a save, a batch member, Fix all, tag edit, analysis, an assistant's rename and undo), `a_scan_keeps_its_row`, `keeping_it_as_it_is_ends_the_hold`, `restoring_ends_the_hold`, `removing_the_album_ends_the_hold`, `a_partly_done_album_cannot_qualify_until_it_is_restored` (N20, N21).
- [X] T065 Same file: `each_written_album_publishes_its_cover_and_tags_change`, `a_finished_run_owes_no_refresh`: at least one `BulkBatchCompleted` after the last write, and none owed once the run is idle, also after a pause and after a restart (FR-020; N22).
- [X] T066 [US6] `musaic-app/tests/ops_cover_rule.rs`: `one_albums_cover_approval_is_the_same_in_every_state_of_the_rule` and `a_reviewed_batch_is_the_same_in_every_state` (files compared byte for byte with a run where the rule was never on), `manual_with_nothing_selected_prepares_and_writes_nothing` (FR-031).
- [X] T067 [US2] `musaic-app/tests/ops_scan_records.rs`: `a_scan_says_how_many_are_ready_and_left_out`; `musaic-api/tests/scan_records_http.rs`: the `coverRule` field, null without a run.
- [X] T068 [US2] `musaic-api/tests/cover_rule_http.rs`: the routes `runs`, `runs/{id}`, `prepare`, `approve`, `cancel`, `stop`, the image and `keep`; `an_id_that_is_a_path_is_not_found`, `no_answer_carries_a_library_path`. `musaic-api/tests/cover_rule_acceptance.rs` (new): quickstart steps 1 to 4 and 8 over HTTP with replayed answers.

### Implementation

- [X] T069 [US3] The cover store as a third source of `held` in `musaic-app/src/app.rs`, and of the two callers in `musaic-app/src/ops/{automation,research}.rs`; the gate refuses slots for held ids, `musaic-services/src/gate.rs` (N20).
- [X] T070 [US2] `musaic-app/src/covers/prepare.rs` (and the app sets the scan service's cover hook, `set_covers_owed`): the preparing pass, one album at a time, called from `look()` in `musaic-app/src/research_after_scan/dispatch.rs` after the release rule's; the early return and the first wake also ask for unfinished cover runs (N19).
- [X] T071 [US3] `musaic-app/src/covers/run.rs`: the approved run on a thread of its own: gate, slot, consent lock, the derivation again, the write, the record, the events; pause, stop, lapse, waits; `musaic-app/src/app.rs`: shutdown stops it as it stops a batch (N18, N22).
- [X] T072 [US3] `musaic-app/src/covers/reconcile.rs`: at start, under a guard and the slots, read back what an interrupted run or restore did; the `AlbumRenamed` subscriber of the store; the removal hooks in `musaic-app/src/ops/library.rs` (N7).
- [X] T073 [US2] `musaic-app/src/ops/cover_rule.rs`: `runs`, `run`, `image`, `prepare`, `approve`, `cancel`, `stop`, `keep`; the open lists in `status` (N24, N17, N21).
- [X] T074 [US2] `coverRule` in `musaic-app/src/ops/scan_records.rs` and `musaic-api/src/render/library.rs`.
- [X] T075 [US2] The eight routes in `musaic-api/src/{lib.rs,routes/cover_rule.rs,render/cover_rule.rs}`, their rows and totals in `docs/operations.md`, `musaic-api/tests/{inventory,browse_reads_only}.rs`.
- [X] T076 Checkpoint: run the Gate; record it. Spec 019's and 020's suites pass unedited.

## Phase 7: Slice 6 - Restore and discard (US4, US5; FR-019, FR-022 to FR-025, FR-029)

**Goal**: a written album can be restored, recovery information discarded, and the history read after a restart or a database restore.

**Independent test**: `cargo test -p musaic-app --test cover_restore`.

### Failing tests first

- [X] T077 [US4] `musaic-app/tests/cover_restore.rs` (new): `an_untouched_album_is_restored_to_its_prior_hashes_sidecar_and_catalog_record` (the album row compared but for the folder's modification time and scan times), `it_is_listed_without_a_cover_again`, `a_tag_edit_survives_and_the_other_tracks_are_restored`, `a_replaced_sidecar_survives`, `damaged_recovery_restores_nothing_and_says_so`, `a_missing_album_is_refused_until_it_returns`, `a_held_album_is_refused`, `restoring_twice_changes_nothing`, `an_album_renamed_since_is_restored`, `restore_works_with_the_rule_off` (SC-003, SC-004, FR-024; N6).
- [X] T078 [US5] Same file: `discard_needs_the_confirmation`, `discard_is_refused_while_a_run_or_a_partly_done_album_needs_it`, `a_discarded_album_cannot_be_restored`, `the_size_shown_is_what_is_kept`, `a_fully_restored_album_keeps_no_recovery`, `nothing_expires_by_itself` (FR-029).
- [X] T079 [US5] Same file: `history_and_counts_are_the_same_after_a_restart`, `they_survive_a_database_restore`, `a_run_of_another_library_is_shown_and_not_restorable_here` (FR-019; N14).
- [X] T080 [US4] `musaic-api/tests/cover_rule_http.rs`: `restore` and `discard-recovery`, every refusal of the contract; `cover_rule_acceptance.rs`: quickstart steps 5 and 6.

### Implementation

- [X] T081 [US4] `musaic-app/src/covers/restore.rs` and the operation `restore`: guard, slot, not Missing, verified effects only, row refresh, events.
- [X] T082 [US5] The operation `discard_recovery` and the history merged from the records and the unapproved runs in the database, in `musaic-app/src/ops/cover_rule.rs`.
- [X] T083 [US4] The two routes, their rows and totals, as T075.
- [X] T084 Checkpoint: run the Gate; record it.

## Phase 8: Slice 7 - UI (US1 to US6; FR-002, FR-012, FR-029, FR-030)

**Goal**: everything above can be done and read in the window, by keyboard.

**Independent test**: `npm test`, then quickstart steps 1 to 6 in the browser against the replay server.

### Failing tests first

- [X] T085 `hooks/useLibraryEventsStream.test.tsx`: `CoverRuleChanged`, `SettingsChanged`, `LibraryScanCompleted`, `BulkBatchCompleted` and `open` refresh `["cover-rule"]` and `["cover-runs"]`; renames and removals refresh the runs; `CoverRuleChanged` refreshes the three scan keys; no event touches `["cover-rule-preview"]` or `["cover-list"]` (N25).
- [X] T086 [P] [US1] `pages/settingsCoverRule.test.tsx` (new): each state's words and only its actions; unavailable in Manual with the reason; the preview names every reason; focus goes to the state line when a pressed button goes away; Enter in any field activates nothing.
- [X] T087 [P] [US2] `components/CoverListDialog.test.tsx` (new): each album with release, image, tracks and space; the left out with reasons; a subset is approved by id; `list_changed` reads again and asks again; Enter approves nothing; the list does not move when an event arrives; an approval names the number of albums and that files will be written.
- [X] T088 [P] [US5] `components/ActivityPanel.covers.test.tsx` (new): waiting lists, runs with true counts, each album's reason, the partly done album with each file's state and its two choices, restore and what it left, the size and the discard confirmation naming what can no longer be restored.
- [X] T089 [P] `lib/coverWords.test.ts` (new): every state, outcome, reason and file state has words; none says that every change can be undone. `lib/scanStatus.test.ts`: the scan's sentence with a list ready, with none eligible, and while it is prepared.
- [X] T090 [P] [US3] `components/workAnnouncer.test.tsx`: a finished, paused and interrupted run is said once, and not again after a reload.

### Implementation

- [X] T091 `lib/types.ts`, `lib/api.ts`, `test/covers.ts`, `lib/coverWords.ts` (plurals from `counted`).
- [X] T092 `hooks/useCoverRule.ts` (`staleTime: Infinity`; no `invalidateQueries` in a mutation) and the map, resync list and doc comment in `hooks/useLibraryEventsStream.ts` (N25).
- [X] T093 [US1] `components/CoverRuleSection.tsx`, shown by `pages/SettingsCleanupMode.tsx`, and `components/CoverRuleDialog.tsx`. The words of the Manual, Assisted and automation-rule texts stay true (N25).
- [X] T094 [US2] `components/CoverListDialog.tsx`, opened from Settings, Activity, the scan's sentence and the albums selected in Review (`pages/Review.tsx`).
- [X] T095 [US5] `components/CoverRuns.tsx` in `components/ActivityPanel.tsx`, with restore, keep, discard and stop.
- [X] T096 [US2] The sentence in `lib/scanStatus.ts` and `components/ScanStatus.tsx`; the news in `components/WorkAnnouncer.tsx`.
- [X] T097 Checkpoint: run the Gate with the frontend line; record it.

## Phase 9: Slice 8 - Documentation, verification and close

- [X] T098 [P] `CLAUDE.md`: crate map (schema v31, the new modules, the `cover_rule` group), rule 1 (`CoverRuleChanged` as a report; what a run and a restore publish), rule 5 (the new keys and the two outside the map), rule 6 (the owed run in the snapshot save; what a partly done album holds; what a rename, merge and removal do), and the fixture list.
- [X] T099 [P] `docs/operations.md`: check the sixteen rows and the totals against `operations_inventory.rs`; describe the group; the row of `settings.set_cleanup_mode` says that Manual lapses this rule too.
- [X] T100 [P] `docs/desktop.md`, data locations: `cover-rule.json`, `cover-images/`, `cover-runs/`, that a database restore loses none of them, and that recovery information is kept until discarded. `docs/agents.md`: no assistant reaches the rule.
- [X] T101 [P] `CHANGELOG.md`, Unreleased, Added: what the rule does, that it is off until turned on, that it asks the Cover Art Archive after a scan once on, that no file changes before a list is approved, and what restore can and cannot do.
- [X] T102 [P] `rust/testdata/db/README.md`: check T003's paragraph against the committed file and say it is frozen.
- [X] T103 [P] `scripts/mac-checks/98-spec-021-missing-cover-rule.sh`, shaped like `97-spec-020-intelligent-automation.sh`: a list approved in the packaged window, a quit mid-run, a restore, `cover.jpg` on a case-insensitive volume, VoiceOver and keyboard. `scripts/validate_on_mac.sh --list` names them.
- [X] T104 Real app: the server with the built UI, `--verification-memory-secrets`, a scratch config dir, `--network replay` with invented answers. Walk `quickstart.md` steps 1 to 10, comparing file hashes from outside the app; by keyboard only at 720 × 480 and 1280 × 860, at 100% and 200% text. Fix what is found, each with a test. Done with the gaps `evidence/checks.md` names (no partly done album from a kill, 200% text approximated; the one fix is layout, with no test).
- [X] T105 10,000 albums (`scripts/bench/gen_bench_library.py`, release build, offline): the longest `GET /api/review`, `GET /api/cover-rule`, its preview and activation, with the rule off, active with a waiting list, and paused, against the build of T001 on the same machine (SC-007). Measured by hand; no threshold on a duration enters a test (N26).
- [X] T106 Finish `specs/021-missing-cover-rule/evidence/checks.md`: for each FR and SC what was verified and how, the measurements, and plainly what was not verified (macOS and Windows windows, VoiceOver, live images, a real power loss).
- [X] T107 File follow-up issues in `get2knowio/musaic` under the public-text rule and record their numbers in `evidence/checks.md`: whether writes without an approval at that time should ever be allowed, which needs a constitution amendment (a question for the collector); the catalog's embedded-art flag looks at the first track only (`musaic-scan/src/scan.rs`); hard links of a track cannot be counted on Windows (N3); and anything else deferred on the way. Filed: #496 to #503 (#497 is the hard links, #501 the collector's question, #502 the first-track art flag, #503 why a list is waiting).
- [X] T108 Run the Gate from a clean checkout state, compare `git status` with the never-commit list, and mark every task done or say why not.
- [ ] T109 The pull request, naming what was not verified. Left to the launching session. Not done: the launching session's.

## Dependencies

- Phase 1 first; T003 before T011, or the fixture can no longer be made.
- Phase 2 before everything else. Phases 3 and 4 need it and not each other. Phase 5 needs Phase 4 (T037, T038, T041). Phase 6 needs 3 and 5. Phase 7 needs 6. Phase 8 needs the routes of 3, 6 and 7. Phase 9 last.
- Within a phase the tests come before what they test. T049 follows T037; T051 follows T049 and T050; T071 follows T069, T051 and T070; T072 follows T071.
- User stories: US1 is done after Phases 3 and 8; US2, US3 and US6 after 6 and 8; US4 and US5 after 7 and 8.
- Phase 6 must not be released without Phase 7: principle I accepts the write because it can be recovered.

## Parallel work

- Phase 2: T010 beside the database tests.
- Phase 8: T086, T087, T088, T089 and T090 are in different files.
- Phase 9: the documents, T098 to T103.
- Phases 3 and 4 can be written side by side by two people if only one builds at a time.

## Implementation strategy

Slices in order, one commit or more each, never leaving a checkpoint red. The smallest useful increment is Phases 1 to 7 with T091 to T095: turn on, read a list, approve it, restore an album. There is no smaller one that writes files, because a write without restore is not this feature. Phases 3 and 4 alone change no library file and can be merged behind the unreachable UI.

## Coverage

| Requirement | Tests |
|---|---|
| FR-001 | T006, T007, T017, T020 |
| FR-002 | T019, T086 |
| FR-003 | T020 |
| FR-004 | T017, T021 |
| FR-005 | T062 |
| FR-006 | T020, T056 |
| FR-007 | T031, T034, T036 |
| FR-008 | T033, T034, T035 |
| FR-009 | T043, T044 |
| FR-010 | T032, T033, T043 |
| FR-011 | T009, T055, T057 |
| FR-012 | T057, T087 |
| FR-013 | T058 |
| FR-014 | T058, T063 |
| FR-015 | T045 |
| FR-016 | T047, T061 |
| FR-017 | T060 |
| FR-018 | T043, T059 |
| FR-019 | T079 |
| FR-020 | T062, T065 |
| FR-021 | T048, T063 |
| FR-022 | T046, T077 |
| FR-023 | T046, T077 |
| FR-024 | T077 |
| FR-025 | T019, T089 |
| FR-026 | T059 |
| FR-027 | T009, T056 |
| FR-028 | T059 |
| FR-029 | T078, T088 |
| FR-030 | T023, T022, T068, T085 |
| FR-031 | T066 |

| Criterion | Shown by |
|---|---|
| SC-001 | T059 |
| SC-002 | T034, T035, T060 |
| SC-003 | T046, T077 |
| SC-004 | T046, T077 |
| SC-005 | T048, T063 |
| SC-006 | T056 |
| SC-007 | T105 |

| Acceptance case | Test |
|---|---|
| One track with embedded art | `one_track_with_embedded_art` (T034), `embedded_art_on_one_track` (T060) |
| Existing sidecar | `an_existing_sidecar` (T034, T060) |
| Stale image | `a_damaged_kept_image_is_refused` (T033), `a_stale_image` (T060) |
| Read-only target | `a_read_only_target` (T034, T060), `a_write_that_fails_leaves_the_file_whole` (T047) |
| Exhausted recovery storage | `exhausted_recovery_storage` (T035, T060), `exhausted_storage_during_the_store_writes_nothing` (T045) |
| Replaced file | `a_replaced_file_is_refused` (T047), `a_replaced_file` (T060) |
| Race with an external edit | `an_edit_while_the_copy_is_staged_is_refused` (T047), T061 |
| Crash after a track, after the sidecar; restart | T048, T063 |
| Pause | `a_pause_starts_no_later_album_and_resume_goes_on` (T062) |
| Restoration against prior hashes, sidecar and catalog record | T077 |
| Later edits survive | T046, T077 |
| Zero writes when a gate fails | T060 |
| Assisted unchanged; Manual with nothing selected | T066 |
| 10,000 albums | T105 |

## Notes for the implementer

Found by reading the code at `8fcd600`; nothing was built or run. Line numbers are of that commit. Each gives what to do; where one contradicts the plan, the research, the data model or the contract, the note holds.

### Writing and recovery

- **N1. `FlacFile::save` cannot be used, even wrapped (D5, D6).** When the picture fits the padding, the rendered metadata has the old size and `musaic-tags/src/flac.rs` (`save`, from `:519`) writes it **in place, without a temporary file and without a sync**. A crash there leaves a file that is neither before nor after, which FR-022 can never restore. It also renders the blocks again: STREAMINFO cut to 34 bytes, SEEKTABLE to whole points, comments that are not UTF-8 replaced, every PADDING block folded into one. That breaks FR-018 for odd files. Resolution: a new primitive over raw blocks. Copy `fLaC` and every block as it is, paddings included, insert one PICTURE block (type 3, front cover) after the last block that is not PADDING, change nothing else but the last-block flag where needed, then copy the audio byte for byte. Always a new file beside the old one, synced, then renamed over it. Refuse when any picture exists.
- **N2. The digest after the write must be recorded before the rename.** D10's file states cannot tell, after a crash, a file this run wrote from one somebody else changed. Two steps: `stage` writes the temporary file, carries the attributes over, syncs and returns its whole-file SHA-256; the record then gets that digest and the state `staged`; the original is checked again (N4); `commit` renames and syncs the folder; the file is read back. After any stop a file's digest equals `before` (not written), `after` (written) or neither (different). File states: `pending`, `recovery_kept`, `staged`, `written`, `different`, and for a restore `restoring`, `restored`, `left_edited`, `left_missing`: a restore can be stopped too.
- **N3. When the bytes before the audio can be told with certainty (D5).** `audio_offset` is only the end of the last metadata block; nothing checks that audio begins there. `layout_unsupported` when: an ID3v2 prefix precedes `fLaC` (it can hold a picture the reader does not see); the bytes at the offset are not a frame sync (`0xFF 0xF8` or `0xFF 0xF9`), or there are none; a block has type 127; the lead exceeds a cap (64 MiB with the largest picture block added, so that what is written can be read back and restored). Everything from the offset to the end of the file counts as audio, a trailing ID3v1 tag included. A file that cannot be parsed is `unreadable`. A `METADATA_BLOCK_PICTURE` or `COVERART` comment is existing art (`embedded_art`). Links: a track that is a symlink is refused, because the write would replace its target, perhaps outside the library; two tracks that are one file are found with `same_file`; on Unix a link count above one is refused, because a replacement breaks the link and a restore cannot rebuild it. Stable `std` gives no link count on Windows: say so in the preview's limits and file it (T107).
- **N4. The existing fingerprint does not cover the audio (D7, FR-016).** `content_fingerprint` in `musaic-services/src/approval.rs` covers the bytes before the audio and STREAMINFO's MD5, so a file whose audio alone changed passes. Use a whole-file SHA-256: the list records it, `stage` computes it again while it copies and compares, and just before the rename the same-file identity, length and modification time are compared with those read when the copy began. A window of a few system calls remains and cannot be closed; say so in the docs rather than claim otherwise. An edit that lands in it is overwritten, and nothing can report it afterwards.
- **N5. Create, never rename over.** `write_cover_file` replaces, and `save_cover_to_album_dir` also deletes competitors: use neither. List the folder and refuse any name that is `cover`, `folder` or `front` with `.jpg`, `.jpeg` or `.png` in any letter case; write and sync a temporary file; move it with a no-clobber rename. `musaic-fsops` has one (`fsutil.rs:157`, `pub(crate)`), but `musaic-tags` does not depend on that crate: do the move in `musaic-services`, through `musaic_fsops::rename::move_in_place`. On filesystems without hard links it checks and then renames, which leaves a small window: say so. Record the name the folder then lists. `cover.jpg` is ASCII, so NFC and NFD do not matter for it; they do for track names, which come from the listing (`listed_spelling`).
- **N6. Restore compares content, not same-file identity.** The plan's constitution table says otherwise, but the identity is a device and inode, which the write itself changes and which cannot be stored. A track is rebuilt only when its whole-file SHA-256 equals `after`: then its new lead length is known, and the stored lead followed by the rest gives a file whose SHA-256 must equal `before` before it is renamed into place. `cover.jpg` is removed only when its SHA-256 is the recorded one. What is promised is bytes: not modification times, and the words must say so. Any tag write, ReplayGain or BPM analysis since makes a track "edited"; a renamed track is `left_missing`.
- **N7. The record store.** Model on `SaveStore` (`musaic-services/src/album_save_record.rs`): an index in memory, `write_atomic`, records that cannot be read are kept and logged, `running` read at start as interrupted. Differences: name recovery files by position, `<run id>/<album n>/<track n>.lead`, never by album id, since a rename changes the id (the data model uses the id); keep the sizes in the record so the status walks no folder; follow `AlbumRenamed` with a subscriber like `subscribe_save_renames`; end an entry when its album is removed; show records of another library and refuse to act on them. Ids from a URL are looked up in the index and never joined into a path, and a file name read from a record must be a bare name.
- **N8. Proving that a folder can be written writes to it (D8).** Creating and removing a file changes the folder's modification time before any approval, against FR-006, FR-011 and SC-006, and makes the next scan read the album again. At preparation only open each track for writing without truncating it, and read the folder's metadata. At the approved turn the first `stage` is the probe: if it fails, nothing of the album was written and it is `not_writable`.
- **N9. Tests of a target that cannot be written.** File modes do not stop root, which CI containers run as. At the turn, put a directory at the temporary file's name, as `a_write_that_fails_says_so_and_the_others_are_saved` in `musaic-services/tests/album_save.rs` does. At preparation use a seam that answers for the open.

### Evidence

- **N10. The image.** `CoverArtClient::full_front` (`musaic-net/src/caa.rs:306`) and the `FullCovers` trait exist: use them with the dispatcher's background transport, so the public-HTTPS rule and the 8 MiB limit hold. `encode` in `musaic-tags/src/cover.rs` already returns a `Result` and is private: expose it as the strict variant. A JPEG that does not fit a PICTURE block (2^24 - 1 bytes) is `image_invalid`. A 404 is `image_unavailable`; offline or a failed request is no answer and spends no try. Tests answer the archive's URL with status 200 directly; the shared stub in `dispatch_world.rs` answers 404 for it by default. The source is not asked again at the turn (D4), so the spec's edge case "the image changed at the source" cannot be observed: what is checked is the kept bytes against the list's digest.
- **N11. Free space.** `std` has no such function on 1.99.1. `nix` is a dependency of `musaic-app` for macOS only, and the Windows crates in `Cargo.lock` need `unsafe`. Take `fs4` (`available_space`) in `musaic-services`: one safe call on all platforms. Check its current API, version and licence when adding it. An error is `space_unknown`. Tests set the reading through the seam and never fill a disk.
- **N12. "The checks for it have finished" (FR-007).** `scan_checks::state` answers for a scan's albums only. For the library or chosen albums derive it from the inputs recorded per check, as the sweep decides what is stale. Offline, network checks never complete for most albums, so an offline app leaves them out as `checks_unfinished`.
- **N13. The existing test FLACs have no audio.** `musaic-services/tests/common/flac.rs` and the tests in `musaic-tags/src/apply.rs` write headers only with a zero MD5, which N3 refuses. Without T030 every eligibility test would fail for the wrong reason. In the synthetic library only "Aurora Fields - Second Light" has no cover.

### Storage

- **N14. Tables of their own, not a column on spec 020's (D3).** `automation_runs` already has `rule_id`. A second rule there needs both tables rebuilt, because `UNIQUE` on `scan_id` and the CHECK lists are inline, and dropping `automation_runs` with foreign keys on (the pragma does nothing inside the migration's transaction) deletes every decision by cascade. Every read of the module is also blind to the rule: `Runner::pass` would end a cover run as lapsed or evaluate it, and `for_scan`, `list`, `counts`, `prune`, `skip_gone`, `move_to_survivor` and `scan_commits::trim` would each need a filter. The lifetimes differ as well: a waiting list must outlive its trimmed scan record. Resolution: `cover_runs` (`scan_id` UNIQUE, `ON DELETE SET NULL`; library path, epoch, consent id, kind, state, reason, times, `refreshed`) and `cover_run_albums` (the run, position, `album_id` nullable and `ON UPDATE CASCADE ON DELETE SET NULL`, artist and title, outcome, reason, release id, image digest, and the per-track facts as JSON with bare file names; unique by run and album). The migration only creates. The database holds owed runs and lists not yet approved; from the approval on, the record under `cover-runs/` is the authority for the run, its history and its recovery, because the database's rows are pruned and a restore loses them. If one table is wanted after all, the rebuild is: create both new tables, copy, drop decisions, drop runs, rename both, recreate the index.
- **N15. Owed in the save.** Follow `automation_runs::owe` (called from `albums.rs`, about `:556`). A scan that commits while the rule is paused is recorded `skipped` with the reason `paused` and is not prepared later; "Prepare now" over that scan covers it, as spec 020 settled.
- **N16. Several lists can wait.** Each scan can leave one, so the status returns the waiting lists, not "the open list"; `list_open` refuses only a second asked-for list. An album can be on two: at the second turn it has art and is left out. A database restore, another folder or Manual ends waiting lists.
- **N17. Bound to the process (FR-014).** Mix `approval::process_id()` into the digest when the list is read, and do not store it. The list may then survive a restart, but a digest shown before it is refused as `list_changed` and the list is shown again.

### Running

- **N18. The approved run gets its own thread (plan, Risks).** The dispatcher's thread looks up a whole scan's albums within one pass (`dispatch.rs`, `row`), which takes minutes, so an approved run there would sit behind it, and the release rule would wait behind the writes. Prepare on the dispatcher's thread; run on a thread of its own like a batch (`musaic-services/src/batch_run.rs`). Take the work guard per album, not per run, so that a scan or a restore gets in between two; label it `WorkKind::AlbumSave` so that quitting names it and waits for the album in hand. `App::shutdown` and `begin_shutdown` stop batches before that wait: stop the cover run in both places, or the next album starts. Lock order: gate, album slot, consent lock; never both rules' consent locks at once.
- **N19. After a scan (D12).** `look()` and the dispatcher's first wake return early unless a dispatch is owed or an automation run is unfinished: both must also ask for cover runs. The cover pass for a scan waits for the release rule's run only while that rule is active under the run's consent, the predicate `rule_first` uses; a paused or lapsed rule holds nothing back. One album a pass. Research waits for the release rule's run and not for the list, because preparing changes nothing a question is made from; a request made for an album whose cover is approved later ends as `stale_context`, as with any cover save. The dispatcher must not subscribe to `CoverRuleChanged`.
- **N20. An unfinished save does not hold other writers today, so D11 is new behaviour.** `held()` in `app.rs` keeps scans, research and the rule away, but `WorkGate::album_slot` is only in memory: after a restart, analysis, tag edits, fixes, conversions and an assistant's rename take the slot of an album with an unfinished save. For a partly done cover write US3 asks for more. Resolution: the gate asks a hook for ids held by an open cover write and refuses their slot; the restore, the reconciliation, "keep" and the removal of the album take it through a second function. One place instead of about twelve callers. Do not change what an unfinished save does. A member of a running batch is in no `held()` either: ask `batch_records`, as `writing` in `dispatch.rs` does. Record first, then check that no scan runs, as `album_save::begin` does, so a scan cannot miss the hold.
- **N21. A partly done album can never be "offered again" (US3, scenario 3; D11).** Its written tracks carry a picture, so FR-007 leaves it out for good. Its two ways out are: restore, after which a new list can hold it; or keep it as it is, which ends the hold and leaves the rest to the ordinary single-album preview. "Keep" has no route in the contract: add `POST /runs/{id}/albums/{album}/keep`. It writes no file and discards no recovery information.
- **N22. Rows, events and the refresh.** After a write and after a restore: rescan the folder into its row (as `refresh_row` does), then `AlbumTagsChanged` with no fields and `AlbumCoverChanged`, under `with_bulk_run`. `BulkBatchCompleted` is published outside it, whenever the run stops working with a refresh still owed: at its end, a pause, a lapse, a long wait, and at the next start after a crash. So a run can publish more than one; "one per run" in FR-020 holds for a run that is not interrupted. Decide it from the record, as spec 020 does with `refreshed`.
- **N23. The consent module (D2).** Keep the public functions of `automation_consent.rs` as wrappers, so its tests pass unedited. `Binding.intelligent` becomes, for this rule, "the mode is not Manual": moving between Assisted and Intelligent is no lapse. Lapse in the same four places as the automation rule: after a restore, in `set_library_dir`, at start, and in the mode's write, there before the mode is stored. The rule's digest covers its id, version and every list the preview shows. The activation digest adds the library path and the epoch, not the mode.

### Routes and UI

- **N24. What the contract lacks.** The list must show the image (FR-012), and no route serves it: add `GET /runs/{id}/albums/{album}/image`, which returns the kept JPEG of a listed album and nothing else. With `keep` (N21) the group has sixteen routes: `docs/operations.md` goes from 157 rows, 91 of them `EXTRA_ROUTES` and 148 with an operation, to 173, 107 and 164. An unknown run is 404 `run_gone` in spec 020 and 410 here: use 404. Refuse `discard-recovery` while an album of the run is partly done. Reasons missing from the data model: `stopped`, `interrupted`, `paused`. "Stop" ends the run and names the rest as `stopped`; "pause" is the rule's and keeps it.
- **N25. What the UI touches.** `CoverRuleSection` goes beside the automation rule in `SettingsCleanupMode.tsx` but is not part of a mode. The Manual text ("several albums are never changed at once") stays true because the rule is unavailable there; check the other modes' and the automation rule's texts ("No file is written") still speak only of themselves. The preview and the list are read once and kept outside the map with `gcTime: 0`. The scan keys refresh on `CoverRuleChanged` because the scan's sentence carries `coverRule`. An `AlbumCoverChanged` alone refreshes neither findings nor Review: the `BulkBatchCompleted` and `ChecksRerunFinished` that follow do.

### The specification

- **N26. Statements T002 rewords.** Edge case "the image changed at the source" (N10); FR-007 "every track and the folder can be written" at list time (N8) and its two overlapping clauses on cover files; FR-007 "the checks for it have finished" (N12); FR-016 and the external-edit edge case, for the remaining window (N4); FR-018 "through the existing file services" (N1); FR-020 "one library-wide refresh per run" (N22); FR-011 and FR-014, for several waiting lists and a list that survives a restart (N16, N17); FR-022 and US4 "exactly as it was", which is bytes (N6); US3 scenario 3 "offered again" (N21); the hard-link edge case, for links outside the album and Windows (N3); SC-007, a measurement by hand and not a test.
