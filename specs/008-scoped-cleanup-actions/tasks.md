# Tasks: Keep cleanup actions inside the visible selection

**Input**: `specs/008-scoped-cleanup-actions/` (spec.md, plan.md, research.md, data-model.md, contracts/, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phases 2 to 8 are the plan's seven slices, in order. `[US#]` names the user story of spec.md a task serves. `[P]` marks a task that shares no file with, and does not depend on, the other `[P]` tasks beside it.

**Tests**: required. In every slice the failing tests come first: write them, run them, see them fail for the stated reason, then implement. A slice is finished only at its checkpoint.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules are binding:
  1. publish events, and never invoke the fan-out;
  2. findings store references, and dialogs re-derive;
  3. path identity by same-file, never by string;
  4. one accessor per album-field cascade;
  5. SSE-driven cache invalidation: the UI never calls `invalidateQueries` from a mutation handler, and uses `staleTime: Infinity` unless a comment says why;
  6. presence is data: scans observe, users decide, and anything that touches album files skips Missing albums;
  7. every face goes through `musaic_app::ops`: routes only parse, call one operation and render, and every new route gets a row in `docs/operations.md`.
- The security posture holds: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` are clean.
- Never point a development run at `~/.musaic` or a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. This feature needs none. Fixture databases are copied to a temp dir before they are opened.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.
- Keep the workspace clean, because disk is tight. Remove worktrees and their branches once integrated (`git worktree remove -f -f`, never `git fetch --prune`). Delete temp library copies, venvs and screenshots. Stop only the servers you started. Leave the owner's untracked files and existing branches alone.

## Decisions taken while writing the tasks

These choices were made while writing the tasks. The analysis step then amended the spec, plan, research, data model and contracts to state the same, so the documents and the tasks agree.

- **D1. Exact count.** `list_findings` with `limit: None` still stops at 10,000 rows, so a larger check could never match its own `open_count`. As the spec's Assumptions say, the bulk action is withheld when `open_count` is missing or is at least `FINDINGS_LIST_LIMIT` (`frontend/src/hooks/useReview.ts`).
- **D2. Statement table.** All eight checks have a row. `filename-mismatch`, `duplicate-tracks` and `multi-disc-layout` are marked as having their own preview, so FR-018 does not withhold their dialogs. A check with no row is withheld.
- **D3. Table before dialogs.** The bulk offer depends on the statement table, so the table is built in slice 2 and the dialogs use it in slice 3. The `finding` parameter is parsed in slice 2; links to it and focus on it come in slice 5.
- **D4. True statements.** Two statements go beyond `contracts/consequence-statements.md`, because the code does more: a cover or track-number fix can also save the catalog match, and the bulk artist-sort run writes only where one sort name is already in use.
- **D5. Failed source.** A list that failed to load proves nothing. The view is then neither stale nor offered a bulk action, and the existing `SourceNotice` explains it.

## Phase 1: Setup

- [X] T001 Build the UI once (`cd frontend && npm ci && npm run build`). Generate the synthetic library per `CLAUDE.md` if `rust/testdata/synthetic-library/library/` is absent (venv in the scratchpad), then `git checkout rust/testdata/synthetic-library/library.manifest.json`.
- [X] T002 On the untouched branch run `cargo test --workspace` in `rust/` and `npm test` in `frontend/`. Create `specs/008-scoped-cleanup-actions/evidence/checks.md` with the baseline counts, including `ops_boundary`, `ops_all_groups`, `thin_handlers`, `operations_inventory` and `inventory`.

## Phase 2: Slice 1 - Confirmed bulk run (US2 scenario 3; FR-004, FR-007)

**Goal**: a bulk run starts only for the number of findings the collector confirmed, and an unknown scope is refused. Contract: `contracts/bulk-fix-request.md`.

**Independent test**: call the operation and the route with an equal, lower, higher and missing number, and with `album=`. Only the equal number runs; every other call changes nothing.

### Failing tests first

- [X] T003 [P] [US2] In `rust/crates/musaic-app/tests/ops_fixes.rs` add: a run with `confirmed` equal to the open findings is accepted and `Start.total == confirmed`; a lower number, a higher number, and zero against some are each `OpError::Conflict` with `Details::OpenFindings { open }`. On each refusal assert that the sink was never called, no bus event (no `BulkBatchCompleted`), no `delegated_work` or `work_batches` row, library file hashes unchanged and the gate free. Also assert the order guard, unknown check, count: a restore gives `Busy` and an unknown check gives `NotFound` whatever the number. Assert that an open finding of a Missing album counts in `confirmed` and is still reported `not-applicable` (FR-032).
- [X] T004 [P] [US2] In `rust/crates/musaic-api/tests/check_fixes_http.rs` add the refusals with exact statuses and bodies: `album=`, `finding=` and an unknown name are 422 naming the parameter (also beside a valid `confirmed`, and during a restore); `confirmed` missing, `-1`, `1.5` and `x` are 422 naming `confirmed`; a different number is 409 with a plain `detail` and `open`, content type JSON, not a stream. State and events are unchanged after each. The restore's 409 has no `open` key.
- [X] T005 [P] [US2] In `rust/crates/musaic-api/tests/inventory.rs` add `("POST", "/api/checks/{check_id}/quick-fix-all", "confirmed")` to `added_query`, with a comment giving the reason.
- [X] T006 [P] [US2] In `frontend/src/components/BulkQuickFixDialog.test.tsx` change the four exact URLs to include `confirmed=3` (parse the query rather than depend on parameter order), and add: a 409 with `open: 5` shows 5, says the list changed, returns to the confirmation, starts nothing by itself, and the next Start sends `confirmed=5`; a 409 without `open` (a restore) still shows the server's reason.

### Implementation

- [X] T007 [US2] Add `Details::OpenFindings { open: usize }` to `rust/crates/musaic-services/src/error.rs` and to the Details list in `specs/001-operations-without-http/contracts/errors.md`. Keep every `match` on `Details` correct (`rust/crates/musaic-api/src/render/fixes.rs`, `render/jobs.rs`).
- [X] T008 [US2] In `rust/crates/musaic-services/src/check_fixes.rs` give `quick_fix_all` a `confirmed: usize`. Compare it with `ids.len()` of the listing the loop uses, after the unknown-check lookup and before `with_bulk_run`; on a difference return `OpError::Conflict`. No second query. Update the function's doc comment.
- [X] T009 [US2] In `rust/crates/musaic-app/src/ops/fixes.rs` add `BulkRun { research: bool, confirmed: usize }` and make the signature `quick_fix_all(check_id, BulkRun, sink)`. Document the order guard, unknown check, count. A refused run must leave no batch row and no held batch.
- [X] T010 [US2] In `rust/crates/musaic-api/src/lax.rs` add to `Params` a refusal of query names the route did not declare and a required non-negative integer query parameter, in the existing error shape, with unit tests. In `rust/crates/musaic-api/src/lib.rs` declare `.query(&["research", "confirmed"])`.
- [X] T011 [US2] In `rust/crates/musaic-api/src/render/fixes.rs` render the count refusal as 409 `{"detail", "open"}` (as `rename_refusal` does for its keys). In `rust/crates/musaic-api/src/routes/fixes.rs` parse with T010, pass `BulkRun`, and answer a refusal before the first event as a status; `ApiError` carries only `detail`, so the ready channel must carry the rendered answer. The handler stays thin: parse, one operation, render.
- [X] T012 [P] [US2] Pass the confirmed count in the existing operation tests, from a helper that counts the check's open findings: every call in `rust/crates/musaic-app/tests/ops_fixes.rs` (including `mod bulk::run`), `ops_agent.rs`, `ops_agent_events.rs`, `ops_jobs_batches.rs` and `claim_many_scale.rs`. Unknown-check and `Busy` cases may pass 0.
- [X] T013 [P] [US2] Pass the confirmed count in the existing API tests: `rust/crates/musaic-api/tests/check_fixes_http.rs` (the golden replay appends `?confirmed=<open now>` to the recorded path; `fix_routes_take_the_restore_gate`; `quick_fix_all_holds_the_gate_until_its_work_ends`), `wired_golden.rs`, `golden_check_fixes.rs` (every service call), `stream_equivalence.rs` (both runs; frames unchanged), `quick_fix_no_pause.rs`, `genre_hint.rs` and `deliberate.rs` (the unknown-check request). No file under `rust/testdata/golden/` changes.
- [X] T014 [US2] In `frontend/src/hooks/useChecks.ts` make `confirmed` a required option of `streamQuickFixAll`, send it, and report a 409 with a numeric `open` through its own callback, apart from `onError`. In `frontend/src/lib/bulkRuns.ts` pass `total` as `confirmed`; a run refused for its count is removed from the store (nothing ran, so Activity must not list it) and its new number handed to the caller.
- [X] T015 [US2] In `frontend/src/components/BulkQuickFixDialog.tsx` keep the confirmed number in state (seeded from `totalFindings`), replace it on the refusal, say that the list changed, and return to the confirmation.
- [X] T016 [US2] Update the stub in `frontend/src/pages/quickFixSummary.test.tsx` (it matches URLs ending in `/quick-fix-all`) and any other test the new query breaks.
- [X] T017 [P] [US2] `docs/operations.md`: in the quick-fix-all row state the typed request, the refusal of undeclared query parameters, the order (422 parsing, guard, unknown check 404, count 409 with `open`, then the stream) and `Conflict` among the errors; update the `quick_fix_all` note below the table, which lists the stream's refusals as 409 and 404.
- [X] T018 [P] [US2] `docs/agents.md`, "Fix all and batches": a run covers every open finding of the check in the library, starts only for the number confirmed, and asks again when the list has changed.
- [X] T019 [US2] **Checkpoint, slice 1.** From `rust/`: `cargo test -p musaic-app --test ops_fixes --test ops_boundary --test ops_all_groups --test ops_agent --test ops_agent_events --test ops_jobs_batches --test claim_many_scale`; `cargo test -p musaic-api --test check_fixes_http --test golden_check_fixes --test wired_golden --test stream_equivalence --test inventory --test operations_inventory --test thin_handlers --test deliberate --test genre_hint --test quick_fix_no_pause`. From `frontend/`: `npx vitest run src/components/BulkQuickFixDialog.test.tsx src/pages/quickFixSummary.test.tsx`. Then the full gate, which must be green: `cargo test --workspace`, clippy, fmt, `npm run lint`, both typechecks, `npm test`, `npm run build`. `git diff --stat -- rust/testdata` is empty.

## Phase 3: Slice 2 - Scope in Review (US1, US4 scenarios 4 and 5; FR-001 to FR-006, FR-008 to FR-010, FR-027, FR-028)

**Goal**: the bulk action exists only where the list is the action's target, and a stale link says so. Contract: `contracts/review-address.md`.

**Independent test**: open Review narrowed to one of three cover-less albums, use every control, and see no request that covers the check.

### Failing tests first

- [X] T020 [P] [US1] Create `frontend/src/lib/reviewScope.test.ts` covering every row of "What a view offers" and the rules of `data-model.md`:
  - `whole-check` requires `check` and no `album`, `finding` or `job`; `kind=approvals` is a kind list; `show=ignored` offers nothing;
  - `loading` while a needed list has not loaded, never `stale`; a failed list is not stale and gets no offer (D5);
  - `stale` wins over `narrowed` and names each unknown part (a valid album with an unknown check names only the check);
  - a Missing album is in the library, so it is not stale; a finding that is open but not for the named album or check is stale; an absent finding or request is not proven stale when the findings list is capped;
  - the offer: positive exact count, count missing, count 0, count at `FINDINGS_LIST_LIMIT` (D1), no bulk label, no statement, fewer rows shown than the count.
- [X] T021 [P] [US2] Create `frontend/src/lib/fixConsequences.test.ts`: every check id declared in `rust/crates/musaic-checks/src/checks/*.rs` (read with `node:fs`) has a row, so a new check cannot ship without one; each `single` and `bulk` sentence contains the elements of `contracts/consequence-statements.md`, as amended by D4; `canDelegate` is true for exactly the four research-capable checks.
- [X] T022 [US1] In `frontend/src/pages/review.test.tsx` rewrite the two tests that pin the old behaviour, with the reason in a comment: "still states it under a narrower album filter" becomes "offers no bulk action under an album filter" (no button in any state, no `[data-bulk-scope]`, the finding's own fix is present); "states the whole library's count and scope" keeps its intent with the new wording.
- [X] T023 [US1] In the same file add a recorder of every `fetch` URL and method. For each narrowed view (`check+album`, `check+album+finding`, `check+finding`, `album`, `job`, `kind=failed+album`, an empty narrowed list, each stale view) activate every enabled control by click and by keyboard and assert that no `/quick-fix-all` and no `DELETE /api/ai/jobs?status=failed` was sent (FR-002, FR-003). Add: each finding keeps its single action and a Missing album's is disabled with its reason (FR-009, FR-032); "Show all" under an album filter lists only that album's rows; clearing the album filter brings the bulk action back.
- [X] T024 [US1] In the same file add: a check with 60 open findings and 50 rows says in the button's visible label region and in the confirmation that 60 are covered and 10 are not shown (FR-005); an unknown or capped count shows a short notice and no button (FR-006); a Resolve dialog opened from a narrowed view advances only to findings of that view, for artist sort and for filenames (FR-008); a view change closes an unconfirmed bulk confirmation.
- [X] T025 [US4] In the same file add for a removed album, an unknown check, a closed finding and an unknown request: a `role="status"` message naming what no longer exists, no finding rows, no bulk action, one "Reset filters" button that goes to `/review` and removes the message; while lists load there is the loading state and no message; the generic "Nothing open" text is not shown for a stale link (FR-027, FR-028).
- [X] T026 [US1] Extend "Clear failed shows the server's count…" in the same file: the confirmation says that the number can include records not listed here, that text is the dialog's accessible description, cancelling sends nothing and returns focus, and with no count there is no button (FR-010, FR-017).

### Implementation

- [X] T027 [US2] Create `frontend/src/lib/fixConsequences.ts`: the table of `data-model.md` (`check`, `fileEffects`, `canDelegate`, `single`, `bulk`) for the eight checks (D2, D4). `fileEffects` values are `tags`, `sort-tags`, `track-numbers`, `renames`, `embedded-cover`, `cover-sidecar`, `none`. Re-read the dispatch in `rust/crates/musaic-services/src/check_fixes.rs` before writing each sentence. No React import.
- [X] T028 [US1] Create `frontend/src/lib/reviewScope.ts`: the pure scope function and `bulkOffer`, returning the shapes of `data-model.md`. Inputs are the parsed address and, per list, its data and load state. No React import.
- [X] T029 [US1] In `frontend/src/pages/Review.tsx` parse `finding`, compute the scope once from the lists' own query states (not from `data = []` defaults), and render the bulk button only from `bulkOffer`. Remove the old `bulk` and `bulkScope` values. The capped wording is visible text, not only a tooltip. Close an unconfirmed bulk dialog when the view key changes. Resolve chains keep using the filtered items.
- [X] T030 [US4] In `frontend/src/pages/Review.tsx` add the stale banner and "Reset filters". Keep today's behaviour for a `?job=` link to a request in progress or finished: it opens Activity and is not stale.
- [X] T031 [US1] In `frontend/src/components/JobRow.tsx` (`DeleteConfirmDialog`) add the "can include records not listed here" sentence for the bulk case, let the description be announced (today `aria-describedby={undefined}` drops it), and return focus with `useReturnFocus`.
- [X] T032 [US1] **Checkpoint, slice 2.** From `frontend/`: `npx vitest run src/lib/reviewScope.test.ts src/lib/fixConsequences.test.ts src/pages/review.test.tsx src/pages/reviewSources.test.tsx src/pages/quickFixSummary.test.tsx src/pages/libraryFlow.test.tsx src/components/jobRowCancel.test.tsx`. Then the full gate of T019 is green.

## Phase 4: Slice 3 - Consequence statements (US2; FR-011 to FR-019, FR-036, FR-037)

**Goal**: nothing is written or sent before a separate step has said what will happen. Contract: `contracts/consequence-statements.md`.

**Independent test**: open each action, read its confirmation, cancel, and see no request; confirm, and see exactly the request described.

### Failing tests first

- [X] T033 [P] [US2] In `frontend/src/components/BulkQuickFixDialog.test.tsx` add: the dialog's accessible description has the check, "every open finding in your library", the number, the file effects, and "not shown" when capped; the delegation sentence follows the research option (on: sent, with their names; off: nothing is sent; absent for artist sort); with one finding it names that album; while any run is in progress it says so and has no Start, and Start returns when that run ends or is stopped (FR-037); Cancel and Escape send nothing and return focus; the final button says that it applies (FR-016).
- [X] T034 [P] [US2] Create `frontend/src/components/DetailSheet/HintDialog.test.tsx`: step 1 has "Continue" and submits nothing; step 2 for an empty and for a typed hint, for each research-capable check and for the album panel's research request, says what the contract's table requires; a whitespace-only hint counts as empty; "Back" keeps the text; only the second step's button calls `onSubmit`, once; Cancel and Escape on either step call `onCancel` only and return focus; focus moves into step 2 and its statement is announced; prior cover attempts are still shown.
- [X] T035 [P] [US2] In `frontend/src/components/FindingFixButton.test.tsx` and `findingActionLabels.test.tsx` go through both steps; assert no request before the second, the same request bodies as today, no `invalidateQueries` (FR-033), and that a check without a statement shows a short reason and a link to its album in place of a direct fix (FR-018).
- [X] T036 [P] [US2] In `frontend/src/components/DetailSheet/requestResearch.test.tsx` and `corrections.test.tsx` add the review step for metadata and for cover research: the request is sent only after it, and it says that no file is changed.
- [X] T037 [P] [US2] Create `frontend/src/components/DetailSheet/CoverUploadDialog.test.tsx`: the effect sentence is beside "Apply cover" and is that button's description, with "replacing the current cover" when the album has one (FR-019).
- [X] T038 [P] [US2] In `frontend/src/components/ResearchGroup.test.tsx` add: the retry control says that it sends to the assistant and needs its own activation.

### Implementation

- [X] T039 [US2] `frontend/src/components/BulkQuickFixDialog.tsx`: build the confirmation from `fixConsequences.ts`, the number, the rows not shown and the research option; use `Dialog.Description` in place of `aria-describedby={undefined}`; add `useReturnFocus`; read `useBulkRuns()` for a run in progress. Keep the option's default. Keep the pacing copy only where it is true. Pass the rows not shown from `frontend/src/pages/Review.tsx`.
- [X] T040 [US2] `frontend/src/components/DetailSheet/HintDialog.tsx`: two steps in one dialog, a `purpose` (fix or research request), a `pending` prop, statements from the table, "Back". Replace the "Free first" callout, which is wrong for a typed hint. Second-step labels: "Apply corrections", "Find and apply cover", "Send to assistant", and for an unidentified album one that says it saves the match, since no file changes. The submit shortcut goes to step 2 and does nothing there.
- [X] T041 [US2] `frontend/src/components/FindingFixButton.tsx` and `frontend/src/components/DetailSheet/index.tsx`: use the two-step dialog and pass `pending`. Replace the direct `submitFix("")` path for a check without a hint mode with the reason and album link of FR-018.
- [X] T042 [US2] `frontend/src/lib/findingActions.ts`: labels and tooltips that say what is applied ("Check track numbers…" reads as a check, but the action writes). Update `review.test.tsx` and other tests that match the old words.
- [X] T043 [P] [US2] `frontend/src/components/DetailSheet/CoverUploadDialog.tsx`: the effect sentence, tied to the button with `aria-describedby`.
- [X] T044 [P] [US2] `frontend/src/components/ResearchGroup.tsx`: relabel "Retry research" to say that it sends to the assistant. Remove the exported `RequestResearch` form and its test in `ResearchGroup.test.tsx`: nothing mounts it, and its Enter key sends a request with no confirmation (FR-011, FR-020).
- [X] T045 [US2] **Checkpoint, slice 3.** From `frontend/`: `npx vitest run src/lib/fixConsequences.test.ts src/components/BulkQuickFixDialog.test.tsx src/components/FindingFixButton.test.tsx src/components/findingActionLabels.test.tsx src/components/ResearchGroup.test.tsx src/components/activityPanel.test.tsx src/components/DetailSheet src/pages/review.test.tsx`. Then the full gate of T019 is green.

## Phase 5: Slice 4 - Enter (US3; FR-012 for clusters, FR-020 to FR-023)

**Goal**: typing and Enter never write or send.

**Independent test**: press Enter, and the submit shortcut where there is one, in every text field of Library, Review and the album panel; no write and no request follows.

### Failing tests first

- [X] T046 [P] [US3] In `frontend/src/components/resolveDialogCopy.test.tsx` add for the artist-sort dialog: Enter in the field sends nothing and moves focus to "Review change"; the review names the sort name and every distinct album written to, from album and track members; a Missing album is listed as not written; opened from an album view it says how many are outside that album; "Back" keeps the value; only Confirm posts, once; the next finding starts at its field with nothing armed, and Enter there sends nothing; Cancel and Escape send nothing and return focus. Rewrite "sends the same request…" to go through the review.
- [X] T047 [P] [US3] In `frontend/src/components/DetailSheet/HintDialog.test.tsx` add: Enter adds a line and changes no step; Cmd+Enter and Ctrl+Enter go to step 2 only; on step 2 they do nothing; they are ignored with `isComposing` and while pending (FR-021).
- [X] T048 [P] [US3] Create `frontend/src/components/DetailSheet/myTagsSection.test.tsx`: Enter with nothing typed, with only spaces, and while composing adds nothing; a typed match is added; a choice focused by keyboard is added on Enter (FR-022).
- [X] T049 [P] [US3] In `frontend/src/components/DetailSheet/CoverUploadDialog.test.tsx` pin that Enter in the address field sends nothing. In `frontend/src/components/chromeControls.test.tsx` pin that typing and Enter in the Library search field changes only `?q=` and sends no write (FR-023).

### Implementation

- [X] T050 [US3] `frontend/src/components/ArtistSortResolveDialog.tsx`: remove Enter-to-apply; add the review step with the album list, the count outside the view (new optional prop `viewAlbumId`) and Missing albums marked from the snapshot; use `Dialog.Description` and `useReturnFocus`; ignore composition and pending.
- [X] T051 [US3] Thread `viewAlbumId` from `frontend/src/pages/Review.tsx` through `components/FindingRow.tsx` and `components/FindingFixButton.tsx`, and pass the album from `components/DetailSheet/FindingsSection.tsx`.
- [X] T052 [P] [US3] `frontend/src/components/DetailSheet/HintDialog.tsx`: the composition and pending guards.
- [X] T053 [P] [US3] `frontend/src/components/DetailSheet/MyTagsSection.tsx`: return early on Enter with an empty query or while composing.
- [X] T054 [US3] **Checkpoint, slice 4.** From `frontend/`: `npx vitest run src/components/resolveDialogCopy.test.tsx src/components/chromeControls.test.tsx src/components/DetailSheet src/pages/settingsNavigation.test.tsx src/pages/review.test.tsx`. Search `frontend/src` for `"Enter"`, `onSubmit` and `<form` and record in `evidence/checks.md` that every field reachable from Library, Review and the album panel is covered. Then the full gate of T019 is green.

## Phase 6: Slice 5 - Links (US4 scenarios 1 to 3; FR-024 to FR-026)

**Goal**: a link leads to the finding it names.

**Independent test**: with the keyboard only, go from an album's finding to Review and from a Review title to the album and back; focus is on the named item each time.

### Failing tests first

- [X] T055 [P] [US4] Create `frontend/src/lib/reviewLinks.test.ts`: `reviewUrl({ finding })`, `findingUrl(finding)` with check, album and finding, a finding with no album, encoding.
- [X] T056 [P] [US4] Create `frontend/src/components/DetailSheet/findingsSection.test.tsx`: each finding has "Open in Review" with `findingUrl`, named for its finding; check labels keep the album; no "Bulk fix" link, and no Review link without the album (FR-026).
- [X] T057 [P] [US4] In `frontend/src/pages/review.test.tsx` add: a row's title is a link to `/library/<album>?finding=<id>`, in the tab order; a finding with no album has plain text; `finding=` highlights and focuses its row, also beyond row 50, and announces it; following it sends no write; Back returns focus to the same title. Update the "View album detail" query.
- [X] T058 [P] [US4] In `frontend/src/pages/libraryFlow.test.tsx` add: `/library/a2?finding=2` opens a collapsed findings section, scrolls to and focuses that finding; an unknown finding is ignored without a write; closing goes to `/library` without `finding`, and the remembered Library address does not keep it. Update the two "View album detail" queries and the expected address.

### Implementation

- [X] T059 [US4] `frontend/src/lib/reviewLinks.ts`: `finding` in `reviewUrl`, `findingUrl`, and the header comment (which also lacks `kind=approvals`).
- [X] T060 [US4] `frontend/src/components/FindingRow.tsx`: the title is the link; remove the icon link; the title stays readable at narrow widths; visible focus. Check `frontend/src/components/genreHint.test.tsx`.
- [X] T061 [US4] `frontend/src/components/DetailSheet/FindingsSection.tsx`: per-finding links; remove `pickTopCheck` and "Bulk fix ↗"; rows can take focus; accept the finding to focus and open the section for it (an ignored finding opens its sub-list).
- [X] T062 [US4] `frontend/src/pages/Library.tsx` and `frontend/src/components/DetailSheet/index.tsx`: pass `finding` to the panel and drop it from the address on close. `frontend/src/hooks/useRememberedLibraryUrl.ts`: do not remember it.
- [X] T063 [US4] `frontend/src/pages/Review.tsx`: highlight, focus once and announce the finding named by `finding`; lift the row cap for it; point the return focus at the title link. Focus must not be taken again when lists refresh.
- [X] T064 [US4] **Checkpoint, slice 5.** From `frontend/`: `npx vitest run src/lib/reviewLinks.test.ts src/lib/reviewScope.test.ts src/pages/review.test.tsx src/pages/libraryFlow.test.tsx src/pages/albumPanel.test.tsx src/components/genreHint.test.tsx src/components/sidebarActive.test.tsx src/components/DetailSheet`. Then the full gate of T019 is green.

## Phase 7: Slice 6 - Failed-request rows (US5; FR-029 to FR-031)

**Goal**: a failed request can be read and reached.

**Independent test**: list failed requests with long errors and reach every row and action by keyboard; a link to one focuses its row.

### Failing tests first

- [X] T065 [P] [US5] Create `frontend/src/components/jobRow.test.tsx`, for a history record and for a delegated card: the whole error and hint are in the text, with no `truncate` on them; the album name is a link; the row has no pointer-only action (what a click on a completed row did is a link or button); tab order follows reading order; `highlight` reaches the delegated card.
- [X] T066 [P] [US5] In `frontend/src/pages/review.test.tsx` add: `?job=` scrolls to, highlights, focuses and announces its row, once, for both kinds of card; `?kind=failed&job=` does too.

### Implementation

- [X] T067 [US5] `frontend/src/components/JobRow.tsx`: replace the fixed five-column grid with one that wraps by container width; `break-words` for error, hint and transcript; the album name is the link, and the row `div` has no click handler; visible focus; the row can take focus.
- [X] T068 [US5] `frontend/src/components/ResearchGroup.tsx`: accept and show `highlight`; render the card's `job.error` and `job.hint` in full when present; wrap long notes; the card can take focus. The album panel's use of it is unchanged.
- [X] T069 [US5] `frontend/src/pages/Review.tsx`: move focus to the linked request's row and announce it, sharing the code of T063.
- [X] T070 [US5] **Checkpoint, slice 6.** From `frontend/`: `npx vitest run src/components/jobRow.test.tsx src/components/jobRowCancel.test.tsx src/components/ResearchGroup.test.tsx src/components/activityPanel.test.tsx src/pages/review.test.tsx`. Then the full gate of T019 is green.

## Phase 8: Slice 7 - Evidence (SC-001 to SC-008)

**Goal**: show that the feature holds on generated albums and in the running app, and say what was not checked.

- [X] T071 [US1] In `rust/crates/musaic-app/tests/ops_fixes.rs` add the three-missing-covers test. Copy the synthetic library with `checked_after` and give it three real cover-less albums: the library has only one, and `clone_finding_albums` makes empty folders, so copy or strip real FLACs in the scratch copy. Answer offline through the builder's seams (`fix_sources`, and `Network::Live` with an in-memory transport, or `Network::Replay` on a temp dir of synthetic answers), never with recorded third-party data. Snapshot per album the SHA-256 of every file, the sidecar, the stored catalog match and the research requests. Cases:
  - a single fix on one album embeds its cover and writes `cover.jpg`; the other two albums are byte-identical, with the same matches and requests;
  - a typed hint creates one request for that album and changes no file;
  - a refused bulk run changes nothing in any of the three;
  - an accepted run with `confirmed: 3` covers all three.
- [X] T072 [US2] Audit SC-003 against the code: for each check compare the statement in `frontend/src/lib/fixConsequences.ts` with what the operation tests show it writes and sends, and record the table in `specs/008-scoped-cleanup-actions/evidence/checks.md`. Fix any statement that is not true.
- [X] T073 Prepare the running app with the `run` skill: `musaic-api` with a scratch config dir, `--verification-memory-secrets --network offline`, and Vite, on a scratch copy of the synthetic library with three cover-less albums. For a failed request, add a development assistant and let it report a failure. If that cannot be done, list step 8 of `quickstart.md` as not verified.
- [X] T074 Run steps 1 to 8 of `specs/008-scoped-cleanup-actions/quickstart.md` at 720 × 480 and at 1280 × 860, with the keyboard only and with enlarged text. At each step check visible focus, that nothing is cut off or overlaps, and that dialogs fit with their actions reachable. Log every request and confirm that no narrowed view sends a library-wide one. Compare the albums' files, covers, matches and requests before and after steps 1, 2, 4 (cancel), 6 and 7. Record the results in `evidence/checks.md`; fix what fails, with a test.
- [X] T075 Record in `evidence/checks.md` what was **not** verified, by step and platform (for example the packaged desktop shell, macOS and Windows webviews, a screen reader, a real input method, live catalog answers). The pull request repeats this list.
- [X] T076 [P] Documentation check: add an entry under Unreleased in `CHANGELOG.md`; re-read `docs/operations.md` and `docs/agents.md` against the final behaviour. Change `docs/desktop.md` only if something it says is no longer true. Change `CLAUDE.md` only if a crate-map line or a rule changed; none is expected.
- [X] T077 Confirm FR-033 and FR-035: `git diff` adds no `invalidateQueries` in a mutation handler and no `staleTime` other than `Infinity`, and changes no page route, navigation entry or command in `frontend/src/lib/commands.ts`.
- [X] T078 Clean up: stop the servers started here; delete the scratch library, config dirs, venv and screenshots; `git status` shows only this feature's files. File a GitHub issue in `get2knowio/musaic` for anything deferred.
- [X] T079 **Final checkpoint.** `cargo test -p musaic-app --test ops_fixes`, then the full gate of T019, green, with the counts beside the baseline in `evidence/checks.md`. `cargo run -p musaic-cli -- catalog --check` is clean with no regenerated file.

## Dependencies and order

- Setup, then slice 1, then slice 2, then slice 3. Slice 2 needs the refusal of slice 1; slice 3 needs the table of slice 2 (T027).
- Slices 4, 5 and 6 follow slice 3 and serve independent stories, but all three edit `Review.tsx` and `review.test.tsx`, and T069 shares code with T063. In one checkout do them in order.
- Slice 7 is last.
- Inside slice 1: T007, T008, T009, then T010 and T011; T012 and T013 make the workspace compile again; T014, T015, T016 follow the route.

| Story | Tasks | Priority |
| --- | --- | --- |
| US1 | T020, T022 to T024, T026, T028, T029, T031, T032, T071 | P1 |
| US2 | T003 to T019, T021, T027, T033 to T045, T072 | P1 |
| US3 | T046 to T054 | P1 |
| US4 | T025, T030, T055 to T064 | P2 |
| US5 | T065 to T070 | P3 |

### Parallel examples

- Slice 1 tests: T003, T004, T005, T006. Later: T012 with T013; T017 with T018.
- Slice 2 tests: T020 with T021. T022 to T026 share one file and are done in order.
- Slice 3 tests: T033 to T038. Implementation: T043 with T044.
- Slice 4 tests: T046 to T049. Implementation: T052 with T053.
- Slice 5 tests: T055 to T058. Slice 6 tests: T065 with T066.

## Implementation strategy

The smallest useful delivery is slices 1 and 2: a narrowed view can no longer change other albums, and a bulk run covers only what was confirmed. Slices 3 and 4 complete the P1 stories. Slices 5 and 6 can follow. Commit at each checkpoint, never with a red gate.

## Requirement coverage

| Requirement | Tests | Implementation |
| --- | --- | --- |
| FR-001, FR-002, FR-003 | T020, T022, T023, T074 | T028, T029 |
| FR-004 | T003, T004, T005 | T008 to T011 |
| FR-005, FR-006 | T020, T024, T033 | T028, T029, T039 |
| FR-007 | T003, T004, T006 | T007 to T011, T014, T015 |
| FR-008 | T024 | T029 |
| FR-009 | T023 | T029 |
| FR-010 | T026 | T031 |
| FR-011 | T033 to T036, T046 | T039 to T041, T044, T050 |
| FR-012 | T033, T034, T046 | T039, T040, T050, T051 |
| FR-013, FR-014 | T021, T033, T034, T072 | T027, T039, T040 |
| FR-015 | T034 | T040 |
| FR-016 | T033, T035, T038 | T039, T040, T042, T044 |
| FR-017 | T026, T033, T034, T046 | T031, T039, T040, T050 |
| FR-018 | T021, T035 | T027, T041 |
| FR-019 | T037 | T043 |
| FR-020 | T046 to T049 | T044, T050, T052, T053 |
| FR-021 | T047 | T040, T052 |
| FR-022 | T048 | T053 |
| FR-023 | T049 | none (already true, pinned) |
| FR-024 | T057, T058 | T060, T062, T063 |
| FR-025 | T055, T057 | T059, T063 |
| FR-026 | T056 | T061 |
| FR-027, FR-028 | T020, T025 | T028, T030 |
| FR-029, FR-030 | T065, T074 | T067, T068 |
| FR-031 | T066 | T068, T069 |
| FR-032 | T003, T023, T046 | T008, T050 |
| FR-033 | T035, T077 | none (unchanged) |
| FR-034 | T025, T026, T033, T034, T074 | T030, T031, T039, T040, T050 |
| FR-035 | T077 | none (unchanged) |
| FR-036 | T034, T035, T036 | T040, T041 |
| FR-037 | T033 | T039 |
