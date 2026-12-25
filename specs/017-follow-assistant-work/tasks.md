# Tasks: Connect once and follow assistant work back to Review

**Input**: `specs/017-follow-assistant-work/` (spec.md, plan.md, research.md, data-model.md, contracts/readiness.md, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phase 1 is the starting point; Phases 2 to 7 are the plan's slices 1 to 6, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, an unfinished task beside it, and that does not build Rust while another task does (one `target` directory, one build at a time).

**Tests**: required. In every slice the failing tests come first: write them, run them, SEE them fail for the stated reason (an assertion, not only a missing item: add a stub where the item does not exist), then implement. A slice is finished only at its checkpoint, which leaves the workspace green.

**Order with spec 016**: spec 016 (branch `016-approve-reviewed-batch`, not merged when this was written) also edits `frontend/src/pages/Review.tsx`, `frontend/src/components/ActivityPanel.tsx`, `frontend/src/hooks/useLibraryEventsStream.ts`, `frontend/src/lib/api.ts`, `rust/crates/musaic-app/src/ops/research.rs`, `rust/crates/musaic-api/src/lib.rs`, `docs/operations.md`, `CHANGELOG.md` and `CLAUDE.md`. If it has landed on `main`, merge it first (T001). Line numbers below were read at `6c31ac1`: find the named item again after any merge.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules 1–7 are binding: 1. publish events, and never invoke the fan-out; 2. findings store references, and dialogs re-derive; 3. path identity by same-file, never by string; 4. one accessor per album-field cascade; 5. SSE-driven cache invalidation: the UI never calls `invalidateQueries` from a mutation handler, and uses `staleTime: Infinity` unless a comment says why; 6. presence is data: scans observe, users decide, and anything that touches album files skips Missing albums; 7. every face goes through `musaic_app::ops`: routes only parse, call one operation and render, and every new route gets a row in `docs/operations.md`. The security posture holds too: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, and keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` must be clean.
- Never point a development run at `~/.musaic` or at a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. Fixture databases are copied to a temp dir before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.
- This feature's own: no new agent runtime, no new right, no automatic launch of a host, no change to what a pairing may do through its own tools; setup writes only a pairing and the two research rights; nothing is queued before the confirmation that follows setup; no research result is applied without the collector's approval in the desktop app; events carry references only; the claim cap stays 25; a late reply is never kept.

Also:

- The agent tool catalog (`docs/agent-tools.{json,md}`) does not change. Only the skill, its lock and, if its text changes, the generated event reference do (Phase 6).
- Never commit the synthetic-library manifest or link, `rust/target`, temp libraries, private data, or `rust/crates/musaic-desktop/gen/schemas/linux-schema.json`.
- A test that waits for background work polls until its condition holds. Time in agent tests is the test clock (`AgentWorld.clock`), never a sleep. Relative paths are compared with `/`.

"See N#" refers to **Notes for the implementer** at the end of this file.

**The full gate** (named by the checkpoints): `cd frontend && npm ci && npm run lint && npm run typecheck && npm run typecheck:test && npm test && npm run build`; then `cd rust && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo run -p musaic-cli -- catalog --check`. Generate the synthetic library per `CLAUDE.md` if absent, then restore its manifest.

## Phase 1: Starting point

- [X] T001 Merge `main` into `017-follow-assistant-work` (with spec 016 if it has landed) and record in `specs/017-follow-assistant-work/evidence/checks.md` (new): the commit merged, whether spec 016 is in it, and `SCHEMA_VERSION` in `rust/crates/musaic-db/src/lib.rs` (expected 26, so this feature's step is v26 → v27). Below, **vP** is the version found and **vN** the next.
- [X] T002 Settle N1 to N27 and amend `plan.md`, `research.md`, `data-model.md`, `contracts/readiness.md` and `quickstart.md` in `specs/017-follow-assistant-work/` where they say otherwise. In particular: the two kind names (N1), scope widening (N2), the audit claim (N3), the work summary's additions (N5), end reasons (N6, N7, N8), `compare_with` on the preview (N11), and what `research_readiness` no longer returns (N14). If the owner answered a note marked **(owner)** differently, change the note here too.
- [X] T003 Before any code run the **full gate** and record the counts and every failure that already exists in `specs/017-follow-assistant-work/evidence/checks.md`.

**Checkpoint**: the design documents and the notes agree; the baseline is recorded.

## Phase 2: Slice 1 - One rule and truthful states (backend)

**Goal**: one answer to "can an assistant take this, and is it listening"; a last-listened time that survives a restart; request and batch reads that say what is true (FR-009 to FR-012, FR-015, FR-018, FR-020).

**Independent test**: `cargo test -p musaic-db --test v27_migration && cargo test -p musaic-app --test ops_agent_readiness --test ops_jobs_delegated_work --test research_needs_approval`.

### Failing tests first

- [X] T004 Fixture of the previous version: an ignored generator `make_v26_pairings_fixture` in `rust/crates/musaic-db/tests/make_job_fixtures.rs` (its `upgrade_to` seam) writes `rust/testdata/db/v26-pairings.db`: invented albums, three pairings (both research rights; only `library.read`; revoked), requests in every state, one batch of each origin. Run it before the schema changes. Describe it in `rust/testdata/db/README.md`. Existing fixtures stay byte-identical.
- [X] T005 `rust/crates/musaic-db/tests/v27_migration.rs` (new), modelled on `v25_migration.rs`, on a copy of T004's file: vN is reached; every earlier row is unchanged; `last_listened_at` is NULL on every pairing; a second open changes nothing; an interrupted step commits nothing and the next open completes it; a newer file is refused; a restored vP snapshot migrates. Exclude the new column where the older migration tests dump `agent_pairings`.
- [X] T006 [US2] `rust/crates/musaic-app/tests/ops_agent_readiness.rs` (new), over `common::agent_world`: (1) each unrevoked pairing is exactly one of `added` (never exchanged a token) or `authenticated`, and `listening` is `now`, `last` with a time, or `never`; a revoked one is absent; (2) `missingRights` for a scope that lacks a kind, a policy that refuses one, and neither; `eligible` is true only when it is empty; (3) one that listens without a right is listening and not eligible; (4) two eligible, one listening; (5) the answer carries no path, token, secret or fingerprint; (6) reading it takes no work guard and writes nothing.
- [X] T007 [US2] The same file, last listened (N15): written when a poll arrives and when a parked poll returns; at most once a minute per pairing under a steady listener; at shutdown for one listening then; kept after the app is rebuilt on the same config dir, where the state is `last`, not `never`, and not `now`; skipped, without failing the poll, while a restore holds the gate; `agent.diagnostics` gives the same time after the restart; the write publishes no event, wakes no check sweep and starts no rerun.
- [X] T008 [US2] `rust/crates/musaic-app/tests/ops_jobs_delegated_work.rs`: `waitingForAgent` is true for queued work when nobody listens, when only an ineligible assistant listens, and after the 90 s window; false when one of two eligible listens; `holder` is absent while queued, even with one assistant (FR-011); `claimedAt` while held; `outcome` for `proposal`, `no_match`, `needs_input` only while awaiting review; `endReason` per N6; `batchOrigin` for both origins and null alone. Reading 2,000 items evaluates eligibility once (count the statements).
- [X] T009 [US4] `rust/crates/musaic-app/tests/ops_jobs_batches.rs`: a batch of ten with three awaiting review, two claimed and five queued has those counts and `waiting` 5 with no listener, 0 with one; cancelling cancels seven, leaves the three, and a completion sent afterwards by a former holder is refused and stores nothing.
- [X] T010 [US2] `rust/crates/musaic-app/tests/delegation.rs`: revoking a pairing that holds work (N7): its claimed and running requests return to queued with no holder, or fail when attempts are spent, in the revoke's transaction, with end reason `revoked`, an audit row, an outbox row and one event-history row each; a result sent with the old lease is refused and stored nowhere; another assistant can claim at once; other holders' work is untouched. Add the database half to `rust/crates/musaic-db/tests/delegated_work.rs`.
- [X] T011 [US2] `rust/crates/musaic-app/tests/delegation.rs` and `rust/crates/musaic-db/tests/delegated_work.rs`: stale context (N8): a claim, a claim-many and a completion refused because the album's facts changed leave the request `cancelled` with `stale_context` and one event; the agent's answer is the same `STALE_CONTEXT` as today; an album that is Missing or cannot be read leaves it queued; answers already awaiting review are untouched.
- [X] T012 [US3] `rust/crates/musaic-app/tests/research_needs_approval.rs` (new): for every cleanup mode, listed by a `match` over `CleanupMode` with no wildcard so that a new mode does not compile until it is added: complete a metadata, a cover and a no-match request; digest every file and dump the album, track, tag and match rows; nothing differs until `research_decide(apply)`. Also: one request with several changes is applied or discarded whole, there is no partial decision, and a pending permission request keeps its own card and decision (FR-018, FR-019). This pins present behaviour: see it fail once by calling the decision early in the test.
- [X] T013 [P] `rust/crates/musaic-api/tests/research_readiness_http.rs` (new) and `research_jobs_http.rs`: the readiness JSON, the added fields of `/api/research/work` and `/api/research/batches`, and that every existing field is unchanged.

### Implementation

- [X] T014 `last_listened_at TEXT` (nullable) on `agent_pairings`: the vP → vN step in `rust/crates/musaic-db/src/migrate.rs` (`steps`; the one-column pattern of `v24_to_v25`, literal version; do not edit the v21 `CREATE`), `SCHEMA_VERSION`, and `PairingRow`, `PAIRING_COLS` and a `note_listened` beside `touch_pairing` in `rust/crates/musaic-db/src/agent.rs`.
- [X] T015 Update the tests that state the schema: `rust/crates/musaic-db/tests/{fresh_db,old_schemas,python_written_db,v24_migration,v25_migration,research_all_migration,delegated_work,delegation_events,backup_restore}.rs` and `support/`; `rust/crates/musaic-api/tests/schema_upgrade_copy.rs`; `rust/crates/musaic-store-bench/tests/fixture.rs`. No golden changes.
- [X] T016 [US2] The listening record in `rust/crates/musaic-app/src/agent/mod.rs` (a per-pairing "last written" beside `waiting`; `WaiterGuard::drop` also sets the time), `agent/events.rs` (`events_poll`: on arrival and on return, throttled, `begin_work` or skip), the shutdown path in `app.rs`, and the fallback to the stored time in `agent/hosts.rs` `diagnostics` (N15).
- [X] T017 [US2] Extend `Assistant` and `assistants()` in `rust/crates/musaic-app/src/agent/mod.rs` with the missing research rights, the setup state and the last-listened time, and add `any_listening_for_work` over it. Replace `db_listening` in `rust/crates/musaic-app/src/desktop_research.rs`. No second rule is written (N4).
- [X] T018 [US2] `agent.research_readiness` in `rust/crates/musaic-app/src/ops/agent.rs`, over `assistants()`; the thin route `GET /api/agent/research-readiness` in `rust/crates/musaic-api/src/routes/agent.rs` (that file renders its own JSON), its constant and `EXTRA_ROUTES` entry in `rust/crates/musaic-api/src/lib.rs`, its cases in `rust/crates/musaic-api/tests/inventory.rs`, and its row and the route count in `docs/operations.md`.
- [X] T019 [US2] The work list's additions: `claimedAt` and the latest attempt's `terminal_reason` read in the one query of `desktop_items` and `batch_items` (`rust/crates/musaic-db/src/delegated_work.rs`), `outcome` from the stored result as `rust/crates/musaic-app/src/ops/review.rs` already derives it, `batchOrigin`, all on `DelegatedItem` in `desktop_research.rs`. The agent's `WorkSummary` is not touched (N5).
- [X] T020 [US4] `waiting` on `BatchSummary` in `rust/crates/musaic-app/src/ops/jobs.rs` and `batch_map` in `rust/crates/musaic-api/src/render/jobs.rs`.
- [X] T021 [US2] `release_held_by(tx, pairing, now)` in `rust/crates/musaic-db/src/delegated_work.rs` through `close_lease` with reason `revoked` (generation raised, as `expired` does, so an old lease is fenced), called inside the transaction of `revoke_pairing` in `ops/agent.rs`, which already publishes the outbox (N7).
- [X] T022 [US2] Stale context ends the request (N8): the `context_current` callback of the claim and completion functions in `rust/crates/musaic-db/src/delegated_work.rs` answers current, changed or cannot tell; "changed" cancels that one row as `invalidate` does. Callers in `rust/crates/musaic-app/src/agent/delegation.rs`.
- [X] T023 [US2] Ops tests exist for both the new and the changed operations and `ops_boundary`, `ops_all_groups`, `thin_handlers` and `operations_inventory` pass; mirror the added wire fields in `frontend/src/lib/api.ts` (types only) and in the frontend fixtures that build a `DelegatedWorkItem` or `BatchSummary`.
- [X] T024 Checkpoint: the **full gate** is green but for T003's list; `git diff --stat rust/testdata/golden docs/agent-tools.json` is empty. Record in `specs/017-follow-assistant-work/evidence/checks.md`, naming how each new test was seen to fail.

## Phase 3: Slice 2 - Setup in the preview (US1)

**Goal**: from a preview nobody can take, to a confirmed send of the same ticks without leaving the dialog (FR-001 to FR-008).

**Independent test**: `cargo test -p musaic-app --test ops_agent_readiness --test ops_research` and `npx vitest run src/components/ResearchAllDialog src/components/ConnectAssistant src/pages/settingsAgents.test.tsx`.

### Failing tests first

- [X] T025 [US1] `rust/crates/musaic-app/tests/ops_agent_readiness.rs`, granting (N2): a pairing whose scope lacks `proposal.submit`, one whose policy refuses it, and one that lacks both can claim after the grant, with a session that was open before it; every other scope and policy entry is unchanged, compared whole; a second grant changes and publishes nothing; an unknown or revoked pairing is `NotFound`; busy during a restore; one `AgentStateChanged(pairings)`; a fault between the scope and the policy write changes neither. Transaction half in the unit tests of `rust/crates/musaic-db/src/agent.rs`.
- [X] T026 [US1] `rust/crates/musaic-app/tests/ops_research.rs`, comparing (N11): `compare_with` an earlier preview names the albums no longer listed and newly listed, with counts and at most 100 names each; a renamed album is neither; a `selected` scope never gains an album; a selected album that has since been removed is reported and not an error, only when comparing; an expired but kept preview can be compared and not confirmed; an evicted one answers that no comparison is possible; a preview made before setup is still refused by `confirm`; nothing is queued by any preview, grant or pairing creation (SC-002).
- [X] T027 [P] [US1] `rust/crates/musaic-api/tests/research_readiness_http.rs` and `research_http.rs`: `POST /api/agent/pairings/{id}/research-rights` (empty body, 404, idempotent) and the optional `compare_with` with its answer; a request without it is byte-for-byte what it was.
- [X] T028 [P] [US1] `frontend/src/components/ConnectAssistant/connectAssistant.test.tsx` (new): an eligible pairing is offered first and no form is open; one that lacks a right names exactly that right and offers to grant it; creating is a separate choice that sends only the two research rights; the rights text is apart from "no other right is given"; the Claude Desktop step shows in the desktop shell only, else the command and manual steps with "not verified"; no text says the host will start or that work will begin, unless that assistant is listening now (FR-008).
- [X] T029 [US1] `frontend/src/components/ResearchAllDialog/setup.test.tsx` (new, on `harness.tsx`): no assistant → "Connect an assistant" in the dialog and Compare editions for one album; three selected, one unticked, a hint typed → setup → grant → a new preview with the same scope, ticks and hint, and a notice of what changed; Send is the only call that queues; Cancel at each step returns to the first preview and says a created assistant stays in Settings; Escape in setup goes back one step and does not close the dialog; focus goes to the step's heading and back to the button that opened it; an assistant revoked before Send is refused in words with setup offered again; a preview refused because another window changed the assistants offers a new one with the ticks kept.
- [X] T030 [P] [US1] `frontend/src/hooks/useLibraryEventsStream.test.tsx`: `pairings` and `hosts` refresh the readiness key, the work list and the batches; neither refreshes `["review"]` or `["research-preview"]` (N9).

### Implementation

- [X] T031 [US1] `grant_kinds` in `rust/crates/musaic-db/src/agent.rs` (one transaction: the kinds added to `scopes`, their policy set to `allow`, nothing else read back differently) and `agent.grant_research_rights` in `rust/crates/musaic-app/src/ops/agent.rs`, over `RESEARCH_SCOPE`: guard, log line, drop the pairing's tokens when its scope grew (the CLI exchanges again on 401), publish `AgentStateChanged(pairings)` only on a change.
- [X] T032 [US1] Its thin route in `rust/crates/musaic-api/src/routes/agent.rs`, `EXTRA_ROUTES`, `tests/inventory.rs`, and its row in `docs/operations.md`.
- [X] T033 [US1] `compare_with` in `rust/crates/musaic-app/src/ops/research.rs` (from `Kept`, following `Kept.renamed`; expiry blocks confirmation only, the limit of 8 evicts), the parse and render in the research route and renderer, and the changed row in `docs/operations.md` (N11).
- [X] T034 [US1] Extract without a change of behaviour: `PairForm`, `ConnectInfo` and the Claude actions of `frontend/src/pages/SettingsAgents.tsx` into `frontend/src/components/ConnectAssistant/`, and the body of `frontend/src/components/ConnectClaudeDesktop.tsx` apart from its dialog frame (N13). `frontend/src/pages/settingsAgents.test.tsx` and `frontend/src/components/ConnectClaudeDesktop.test.tsx` pass unedited before T035 begins; commit there.
- [X] T035 [US1] `frontend/src/hooks/useResearchReadiness.ts` (key `["agent","research-readiness"]`, `staleTime: Infinity`), the calls in `frontend/src/lib/api.ts`, the invalidations and doc comment in `frontend/src/hooks/useLibraryEventsStream.ts` (N9), and `ConnectAssistant/index.tsx`: reuse, grant, create with the two rights only, connect the host.
- [X] T036 [US1] The `setup` phase in `frontend/src/components/ResearchAllDialog/index.tsx` and `Shared.tsx`: `removed` kept by album id across the preview that follows setup (today `:103-111` clears it, N10), the difference notice in `Preview.tsx`, cancel and Escape per T029, and the existing refusals leading back to setup or to a new preview.
- [X] T037 [US1] `frontend/src/components/BulkQuickFixDialog.tsx` (`:84-87`) uses the readiness rule for its default and says when an assistant is added but may not take the work; the failing case first, in `BulkQuickFixDialog.test.tsx`.
- [X] T038 Checkpoint: the **full gate** is green; the diff of `settingsAgents.test.tsx` is empty; record in `specs/017-follow-assistant-work/evidence/checks.md`.

## Phase 4: Slice 3 - Waiting, holder, copy, announcements (US2, US4)

**Goal**: every place that shows a request says the same true thing about it, with the instructions to copy where it waits (FR-010 to FR-015, FR-020).

**Independent test**: `npx vitest run src/lib/workWords.test.ts src/components/copyInstructions.test.tsx src/components/activityPanel.test.tsx src/pages/review.test.tsx src/components/ResearchAllDialog`.

### Failing tests first

- [X] T039 [P] [US2] `frontend/src/lib/workWords.test.ts` (new): a table over every state, `waitingForAgent`, holder, attempt, outcome and end reason → state words, detail and next step; all states differ by text alone; "in progress", "running" and a holder never appear for a queued request (SC-003); waiting names the assistant to ask when exactly one is eligible, "an assistant" when several are, and says none can take it, with setup, when none is (N17); claimed at, last renewed, runs out at and "attempt 2 of 3" are the only progress (FR-012).
- [X] T040 [P] [US2] `frontend/src/components/copyInstructions.test.tsx` (new): the text goes to the clipboard and the result is announced; when the clipboard is absent or refuses, the failure is said and the text is shown selected in a labelled read-only field; the text asks to process what is pending and then keep listening, and starts with the words `settingsAgents.test.tsx` checks.
- [X] T041 [US2] Waiting work with Copy instructions in the preview's result (`frontend/src/components/ResearchAllDialog/confirm.test.tsx`), Review (`frontend/src/pages/review.test.tsx`), the album (`frontend/src/components/DetailSheet/requestResearch.test.tsx`), and Activity, for a request alone and in a batch (`frontend/src/components/activityPanel.test.tsx`). In each: a listener arriving removes it; the claim shows the holder. In Activity a batch says how many are queued, waiting for a prompt, claimed, running, awaiting review, finished, failed and cancelled, and Cancel says how many were cancelled and that returned answers stay.
- [X] T042 [US2] The same files, announcements (FR-014): a change of state while focus is on a control elsewhere is said once in a polite status region, a batch of changes is said as one sentence with counts, a refetch without a change says nothing, and `document.activeElement` is unchanged, also when the row that changed held a button that goes away (focus then moves to that row, never to the page's top).

### Implementation

- [X] T043 [US2] `frontend/src/lib/workWords.ts` (new): the one place for the words of T039. The maps in `components/ResearchGroup.tsx` (`:19`), `lib/researchBatches.ts`, `components/WorkStatus.tsx`, the job badge and the album banner read it (N16).
- [X] T044 [P] [US2] `frontend/src/components/CopyInstructions.tsx` (new) over `PROCESS_PENDING_INSTRUCTIONS` in `frontend/src/lib/agentCopy.ts`, reworded (N25); Settings' own copy button in `frontend/src/pages/SettingsAgents.tsx` uses it, so a failed copy is no longer silent there.
- [X] T045 [US2] Waiting, holder and progress in `frontend/src/components/WorkStatus.tsx`, `ReviewAlbumRow.tsx` (`:88`, `:251` say "in progress" for queued work), `DetailSheet/index.tsx` (the banner's spinner while only queued, `:1126`), `ActivityPanel.tsx` and `ResearchAllDialog/Result.tsx`. Review reads `waiting` from the work list it already loads, not from the snapshot (N9). One Copy instructions per place, not per row, where many requests wait.
- [X] T046 [US4] `frontend/src/components/ResearchBatch.tsx` and `lib/researchBatches.ts`: the "waiting for a prompt" count, Copy instructions beside it, "Cancel unfinished research" and its result.
- [X] T047 [US2] A polite announcer, `frontend/src/hooks/useWorkAnnouncements.ts` (new): compares two reads of the work list by id and says the difference; mounted once at App level, silent for what an open dialog already announces.
- [X] T048 Checkpoint: the **full gate** is green; record in `specs/017-follow-assistant-work/evidence/checks.md`.

## Phase 5: Slice 4 - The answer on the album (US3)

**Goal**: from any album to its answer in one activation, with who wrote it and what approving would do (FR-015 to FR-019).

**Independent test**: `cargo test -p musaic-app --test research_review` and `npx vitest run src/components/DetailSheet src/components/ResearchGroup.test.tsx`.

### Failing tests first

- [X] T049 [US3] `rust/crates/musaic-app/tests/research_review.rs`: `contributor` on a review child: the name while the pairing is active; the same name marked removed after a revoke; absent for a result Musaic's own resolver made; absent before a result. No id of a pairing's secret, and no path.
- [X] T050 [US3] `frontend/src/components/DetailSheet/requestResearch.test.tsx`: an album with a batched answer links to `reviewUrl({ kind: "proposed", album })`, never `/review` alone; the words name Research all or Fix all by the batch's origin; opened from the Library, from a finding and from Activity the answer is one activation away (SC-005); "no match" offers Compare editions and "needs input" shows the question and a link to answer it, not an empty suggestion.
- [X] T051 [P] [US3] `frontend/src/components/ResearchGroup.test.tsx`: contributor, evidence and uncertainties; before "Preview changes" nothing is claimed about conflicts; after it, a line counts the values that differ from what is stored or on disk and the exact changes follow (N20); a stale request says "The album changed after this was asked" with Ask again, which opens a new preview for that album and does not retry (N21); undo is still offered after an apply that supports it.
- [X] T052 [P] [US3] `frontend/src/pages/review.test.tsx`: following the album's link shows that album's row only, opens it, and "all open" is one step away; an album renamed or removed since says so instead of showing an empty list.

### Implementation

- [X] T053 [US3] `contributor` on `ReviewChild` in `rust/crates/musaic-app/src/desktop_research.rs`, joined from the principal the row keeps after completion (N19), rendered where the group's items are, and typed in `frontend/src/lib/api.ts`.
- [X] T054 [US3] `BatchedRequestBanner` in `frontend/src/components/DetailSheet/index.tsx` (`:1108-1152`): link through `frontend/src/lib/reviewLinks.ts`, words from `batchOrigin` and `outcome` (N18).
- [X] T055 [US3] `frontend/src/components/ResearchGroup.tsx`: contributor, the conflict line from the preview's diff, no match, needs input, stale context with Ask again through the research dialog's album scope.
- [X] T056 Checkpoint: the **full gate** is green; record in `specs/017-follow-assistant-work/evidence/checks.md`.

## Phase 6: Slice 5 - Listening hosts (US5)

**Goal**: a host that follows the skill takes every request once (FR-021 to FR-024).

**Independent test**: `cargo test -p musaic-app --test listener_cycle && cargo test -p musaic-commands --test skill_assets && cargo run -p musaic-cli -- catalog --check`.

### Failing tests first

- [X] T057 [US5] A simulated listener in `rust/crates/musaic-app/tests/common/listener.rs` (new): follows the steps of the new skill over the real tool and event operations (cursor, list, poll, claim, renew, complete), with a hook between any two steps, and remembers the event ids it handled. Its doc comment says that it is test code and no verified host.
- [X] T058 [US5] `rust/crates/musaic-app/tests/listener_cycle.rs` (new), one named test each: `a_request_between_listing_and_the_first_cursor_is_taken_once` (the old order, list then cursor, is shown to miss it; the new order takes it with no further event); `a_duplicate_delivery_claims_once`; `two_claimants_one_holder`; `twenty_six_items_take_two_claims_and_complete_one_by_one` (25, then 1); `an_expired_lease_is_offered_again_with_the_next_attempt_and_fails_when_spent`; `a_cancelled_request_refuses_the_late_reply_and_keeps_nothing`; `mixed_outcomes_in_one_batch` (proposal applied, dismissed, no match, needs input, failed, cancelled: each its own state and count); `a_reconnect_and_a_truncated_cursor_list_again`; `a_restart_while_claimed_keeps_the_claim`; `a_retryable_failure_is_found_again_without_an_event` (N24).
- [X] T059 [US5] The same file, two full cycles from the desktop's side, asserting what the work list, batches, review snapshot and readiness say at each step: `full_cycle_with_a_listener` (no pairing → grant → preview → confirm → claimed → running → awaiting review → approved, with no other collector action) and `full_cycle_with_a_manual_host` (nobody listens: every read says waiting for a prompt until a one-shot session, standing in for a person who pasted the instructions, processes what is pending and stops; then "last listened", if it polled, and never "now" after the window).
- [X] T060 [P] [US5] `rust/crates/musaic-commands/tests/skill_assets.rs`: `SKILL.md` puts the first cursor before the list and the list before listening; names reconnect, `truncated`, handled event ids and `availableAt`; still says 25 per call and one completion per item; its version is not 1.1.0. The banned-word test there still holds (it refuses "subscription" and "account"). Also assert that an event's data has the keys it has today and no others (FR-023).

### Implementation

- [X] T061 [US5] `skills/musaic-work-delegation/SKILL.md` step 2 and `metadata.version` 1.2.0, and the same order in `references/work-lifecycle.md` and `references/recovery.md`; the polling text in `events_catalog_markdown` (`rust/crates/musaic-commands/src/events.rs`) if it contradicts it ("since skill 1.1.0" about `batchId` stays: it is history). The skill lives at the repository root, not in the crate (N23).
- [X] T062 [US5] Rebuild, then `cargo run -p musaic-cli -- catalog --write` and commit `skill.lock.json`, `references/events.md` and `docs/agent-events.{json,md}` as they change; `docs/agent-tools.{json,md}` must not. Fix tests that compare the text or version (`musaic-cli/tests/{catalog_check,skill_install,doctor}.rs`, `musaic-mcp/tests/conformance.rs`, `musaic-app/tests/ops_agent_claude.rs`, `musaic-api/tests/claude_desktop_http.rs`); they read the version from the bundle, so most need nothing.
- [X] T063 [US5] `PROCESS_PENDING_INSTRUCTIONS` in `frontend/src/lib/agentCopy.ts` and the prompt in `rust/crates/musaic-mcp/src/prompts.rs` agree with the new order.
- [X] T064 Checkpoint: the **full gate** is green; `git diff --stat docs/agent-tools.json docs/agent-tools.md` is empty; record in `specs/017-follow-assistant-work/evidence/checks.md`.

## Phase 7: Slice 6 - Docs and verification

- [X] T065 [P] `docs/agents.md`: setup from the preview and the two rights; the assistant's states and the kept time; waiting for a prompt and Copy instructions; what a revoke and a changed album do to a held request; that cancelling refuses a late reply; and the table "Hosts observed working unattended" (host, version, platform, observed on, by whom), which starts empty, with every known host and platform (Claude Desktop and Claude Code on macOS, Windows, Linux; any other MCP host) under **unverified** (FR-027). The recorded connections there show a connection, not unattended pickup: say so.
- [X] T066 [P] `docs/mcp.md`: cursor, then list, then listen; what skill 1.2.0 teaches; the facts that now survive a restart ("In-memory facts reset" is no longer true of listening); `STALE_CONTEXT` ends the request.
- [X] T067 [P] `docs/operations.md`: check the rows and counts of T018, T032 and T033, and amend the rows whose behaviour changed: `/api/research/work`, `/api/research/batches`, `DELETE /api/agent/pairings/{id}`, `/api/agent/diagnostics`, `events/poll`, the tool route.
- [X] T068 [P] `CLAUDE.md`: schema vN in the crate map; the new fixture; rule 1 (a revoke requeues held work; stale context); rule 5 (the readiness key and what `hosts` and `pairings` refresh); the one eligibility rule `agent::assistants()`. `CHANGELOG.md`: entries under Unreleased. Check `rust/testdata/db/README.md` against T004.
- [X] T069 [P] `scripts/mac-checks/90-spec-017-follow-work.sh` (new; 80 is taken by spec 016), in the form of `70-spec-015-research-all.sh`: VoiceOver reads each state and announcement once; Tab and Option+Tab through setup; the Claude Desktop step in the packaged window; Copy instructions in the packaged webview; Escape in setup; text at 200%. `bash scripts/validate_on_mac.sh --list` lists them.
- [X] T070 [P] `specs/017-follow-assistant-work/study/script.md` and `record.md` (new): the tasks of SC-008 (apply the sample batch while withholding Sunday's cover; browse West while research proceeds; find the returned suggestion), neutral prompts, the questions about writes and sharing asked before each action, the targets (four of five unaided, five accurate predictions), and an empty record sheet headed **Not run**. It needs spec 016 as well; say so.
- [X] T071 Run the real app: scratch config dir, memory secrets, `--network offline`, generated library with the invented fixture of `rust/crates/musaic-api/tests/research_fixture.rs`. By keyboard only, at 720 × 480 and 1280 × 860, at 100% and 200% text: quickstart 1 to 7, with a scripted client as the assistant. Check that nothing is cut off or scrolls sideways, that focus never moves on a background change, and the clipboard refusal. Record steps, results and screenshots of the invented library in `specs/017-follow-assistant-work/evidence/real-app.md`, and state what could not be verified: a real host unprompted, a screen reader, the packaged window, macOS and Windows beyond CI, the study.
- [X] T072 File GitHub issues in `get2knowio/musaic` for what is deferred, searching for an existing one first: observing each host unattended; running the study; telling a collector's cancel from an assistant's (N6); anything T071 could not check that has no Mac check. Link them in `evidence/checks.md`. No TODO is left in the code. Filed: #472 (study), #473 (who cancelled, N6), #474 (second assistant and the MCP entry), #475 (enlarged text); observing hosts is #367.
- [X] T073 Final gate: the **full gate**, the desktop boot test (`cargo test -p musaic-desktop --test boot -- --ignored --nocapture`) where a display exists, `git status` clean of the files the invariants name, a search of the diff for text the public-text rule forbids, and the coverage tables below re-read against the tests. Record in `specs/017-follow-assistant-work/evidence/checks.md`.
- [ ] T074 Pull request (done by the parent session): what changed, the notes the owner may overrule, what is unverified and the issues of T072.

## Dependencies

Phase 1 → 2 → 3 → 4 → 5 → 7. Phase 6 needs Phase 2 only for T059's reads and T058's revoke and stale rules; its skill text (T061) must agree with T044, and T063 comes after T044.

| Story | Needs | Tasks |
|---|---|---|
| US1 (P1) connect from the preview | Phase 2 (readiness) | T025 to T037 |
| US2 (P1) know who will do it | Phase 2 | T006 to T008, T010, T011, T016 to T019, T021 to T023, T039 to T045, T047 |
| US3 (P1) the answer on the album | Phase 2 (`batchOrigin`, `outcome`) | T012, T049 to T055 |
| US4 (P2) follow and cancel a batch | T020, T043, T044 | T009, T020, T046 |
| US5 (P2) misses nothing | Phase 2; T059 also Phase 3 | T057 to T063 |

Within a slice: tests, then database, then operations, then routes, then UI, then the checkpoint.

## Parallel examples

- Phase 3: T028 and T030 (frontend) beside T025 and T026 (Rust, one at a time).
- Phase 4: T039 and T040 together; then T044 beside T043.
- Phase 7: T065 to T070 are six separate files or folders; T071 waits for all.
- Never two tasks that run `cargo` at once.

## Implementation strategy

The smallest useful delivery is Phases 1 to 3: setup without losing the selection, over reads that are already true. Phase 4 is what stops "queued" from misleading and should not be left for later than that. Phases 5 and 6 are independent of each other. Commit at least once per checkpoint; T034 is a commit of its own, so that the extraction can be reviewed as a move.

## Requirement coverage

| Requirement | Tests | Implementation |
|---|---|---|
| FR-001, FR-002 | T028, T029 | T035, T036 |
| FR-003 | T025, T028 | T031, T032, T035 |
| FR-004 | T028 | T034, T035, T065 |
| FR-005, FR-006 | T026, T029 | T033, T036 |
| FR-007, FR-008 | T026, T028, T029 | T035, T036 |
| FR-009 | T005 to T007 | T014, T016 to T018 |
| FR-010, FR-011 | T008, T039, T041 | T017, T019, T043, T045 |
| FR-012 | T008, T039 | T019, T043 |
| FR-013 | T040, T041 | T044 to T046 |
| FR-014 | T042 | T047 |
| FR-015 | T008, T010, T011, T039, T050, T051, T058 | T019, T021, T022, T043, T055 |
| FR-016 | T050, T052 | T054 |
| FR-017 | T049, T051 | T053, T055 |
| FR-018, FR-019 | T012, T051 | none (pinned) |
| FR-020 | T009, T041 | T020, T046 |
| FR-021 | T058, T060 | T061, T063, T066 |
| FR-022, FR-023 | T058, T060 | none (pinned) |
| FR-024 | T060, T062 | T061, T062 |
| FR-025 | T025, T062, T073 | (absence) |
| FR-026 | T023 and the four boundary tests, T030 | T018, T032, T035 |
| FR-027 | review of T065 | T065 |

| Criterion | Evidence |
|---|---|
| SC-001, SC-002 | T026, T029, T059, T071 |
| SC-003 | T039, T041 |
| SC-004 | T058 |
| SC-005 | T050 |
| SC-006 | T012 |
| SC-007 | T039, T042, T071; VoiceOver only through T069 |
| SC-008 | T070 (script only; not run) |

| Edge case of the spec | Test |
|---|---|
| Restart during setup or while claimed | T026 (a preview does not outlive the app: the dialog asks for a new one), T058 |
| Assistant revoked before confirmation; second window or preview | T026, T029 |
| Library change, restore, rename, merge, removal, Missing | existing (`delegation.rs`, `rename_rederive.rs`), T011, T052 |
| Authenticated and never listens; listens without a right; two eligible | T006, T008 |
| No clipboard | T040 |
| Mixed batch | T058 |
| 200% text at 720 × 480 | T071 |

## Notes for the implementer

What the code does where the design documents say something else or nothing. Paths are under `rust/crates/` or `frontend/src/`. **(owner)** marks a choice the owner may overrule; the recommendation holds until then.

- **N1. The kinds are `library.read` and `proposal.submit`** (`musaic-commands/src/kinds.rs`), not `proposal` (D4). Listing and reading work need only the first; claiming, renewing and completing need both (`RESEARCH_SCOPE`, `musaic-app/src/agent/delegation.rs:428`). Cancelling needs `work.cancel`, which setup never gives.
- **N2. Setting the policy to Allow is not enough.** `decide()` refuses a kind outside the pairing's `scopes`, `set_policy` refuses to set one (`InvalidInput`), and nothing in the code ever changes `agent_pairings.scopes`. A pairing created without a research right cannot be given it today. The grant must widen `scopes` and set the policy in one transaction. A live token carries the scopes it was issued with (`run::authorize` reads the policy from the database but the scopes from the `Principal`), so drop the pairing's tokens when its scope grew; the CLI exchanges again on 401. This gives an existing right to an existing pairing at the collector's request; it is not a new right. **(owner)**
- **N3. There is no audit table for pairings.** `delegation_audit` covers work and operations; `agent_activity` records the agent's own calls in a transaction of its own. Drop "Audit entry in the same transaction" from the contract; write a process-log line, as creating and revoking do, and publish `AgentStateChanged(pairings)`.
- **N4. The one rule exists.** `agent::assistants()` (`musaic-app/src/agent/mod.rs:666`, since spec 015) is what the preview and the confirmation use. The rules that differ are `db_listening` (`desktop_research.rs:860`, ignores rights) and `BulkQuickFixDialog.tsx:84-87` (any unrevoked pairing). `events::check` asks only for `library.read`; that is right for polling and stays.
- **N5. The wire already has most of D6.** `DelegatedItem` (`desktop_research.rs:790`) has `holder` (claimed or running only), `attempts`, `maxAttempts`, `lastHeartbeatAt`, `leaseExpiresAt`, `lastError` and `waitingForAgent`. Do not add `waiting`, `attempt`, `renewedAt` or `leaseEndsAt` to it: correct the rule behind `waitingForAgent`, and add only `claimedAt` (`work_attempts.started_at`), `outcome`, `endReason` and `batchOrigin`. `delegation::WorkSummary` is the agent tool's type; a field there changes the tool catalog.
- **N6. End reasons.** `last_error` holds the agent's own text after a release or a failure, so derive `endReason` from the latest attempt's `terminal_reason` (`expired`, `released`, `attempt_failed`, and now `revoked`) and, for a cancelled row, from `last_error = 'stale_context'`, which only `invalidate` writes. Who cancelled is not stored: `cancelled_by_collector` cannot be told from an assistant's cancel, so say `cancelled` **(owner)**; T072 files the rest. Show the agent's text as the agent's, never as Musaic's reason.
- **N7. Revoking leaves held work held.** `revoke_pairing` (`ops/agent.rs:591`) denies cards and drops tokens but does not touch claimed work: it stays under the revoked name until the lease runs out (up to five minutes, then the 30 s tick), and ends as `lease_expired`. No existing rule "decides", as US2-5 has it. Release it in the revoke's transaction, by the rule an expiry uses. **(owner)**
- **N8. A changed album leaves a request that nobody can ever take.** `invalidate_album` has no caller outside tests; only a library change or a restore cancels with `stale_context`, and the work list shows the current epoch only, so D11's wording is unreachable there. After an edit (or after the first of an album's two answers is applied) a queued request stays queued, every claim is refused with `STALE_CONTEXT`, and it would say "waiting for you to ask" for ever. A rename is the exception (`rederive_after_rename`). Recommended: when a claim or a completion is refused because the album's facts changed, cancel that one row there with `stale_context`, and only when the album could be read (a Missing album keeps its request). Do not call `invalidate_album` from an event subscriber: it also cancels answers awaiting review, and applying one answer would cancel its sibling. `claim_many_skips_stale_items_and_honours_the_filters` (`musaic-db/tests/delegated_work.rs:766`) states the old behaviour and changes with this. Re-deriving the context instead, as a rename does, would also work, but the spec says such a request is cancelled. **(owner)**
- **N9. What the events refresh.** `hosts` refreshes diagnostics and `["research","work"]` only, `pairings` its own key and diagnostics (`hooks/useLibraryEventsStream.ts:334-354`). Once `waiting` depends on rights and is counted per batch, both families must also refresh the work list, `["research","batches"]` and the readiness key. Do not put `waiting` in the Review snapshot: `["review"]` is not refreshed on `hosts`, and Review already reads the work list (`pages/Review.tsx:253`). A lapse of the 90 s window is announced by the ticker (`due_announces`), so "listening now" ends without a poll, up to 30 s late.
- **N10. The ticks do not survive a new preview as written.** The dialog clears `removed` and returns to the first page whenever `preview_id` changes (`ResearchAllDialog/index.tsx:103-111`). Staying mounted (D1) is necessary and not sufficient.
- **N11. The UI cannot compute the difference (D2).** A preview returns a window (100 rows, at most 500) of what may be thousands. The server keeps both lists: add an optional `compare_with` preview id and answer with counts and a bounded list of names. Setup can outlast the 15 minutes a preview is kept, so let the age block confirmation only and keep the list until the limit of 8 evicts it; then say that no comparison is possible. FR-006 cannot be met in that last case.
- **N12. A selected album that went away during setup** makes a new preview `InvalidInput` (`ops/research.rs:302-310`). When comparing, report it as no longer listed.
- **N13. What Settings can share.** `ConnectClaudeDesktop` is itself a Radix dialog: split its body from its frame, or two focus traps stack. `PairForm` offers all eight rights: setup needs a variant that sends exactly two. Installing the extension does not create the pairing: both steps are needed. The one-click route exists only in the desktop shell (`canConnectClaude`).
- **N14. Leave the Claude Desktop report out of `research_readiness`.** It reads files that no event reports (`useClaudeDesktopStatus` has `staleTime: 0` for that reason), so an event-refreshed answer would go stale. Setup reads the existing `GET /api/agent/claude-desktop`. `supportedHosts` is a constant that the connect text already states: leave it out too.
- **N15. Writing the last-listened time.** No audited transaction fits: use one throttled `UPDATE`, like `touch_pairing`. `events_poll` takes no work guard, so take `gate().begin_work()` for the write or skip it (a restore replaces the database file). The in-memory time is the poll's start, and `WaiterGuard::drop` does not move it, so a 25 s wait would be recorded as older than it is. A restored snapshot brings back an older time; that is acceptable. "Authenticated" is `last_used_at`, which only an exchange writes.
- **N16. Queued work is called "in progress" today** in `ReviewAlbumRow.tsx:88,251` and by the album banner's spinner, and the state words live in five places. SC-003 needs one module.
- **N17. Naming an assistant before the claim.** "Waiting for you to ask <assistant> to start" names whom to ask, not a holder, and does not break FR-011. Name one only when exactly one is eligible.
- **N18. Review takes the link.** `album=` with `kind=proposed` works (`pages/Review.tsx:279-292`, `lib/reviewLinks.ts` `reviewUrl`). The item does not say which kind of batch made it: hence `batchOrigin`. Requests that only wait make no row in Review, so the link is for answers; waiting work is followed in Activity and on the album.
- **N19. Contributor.** The row keeps `principal_id` after completion, and a revoked pairing keeps its row and name: show "<name> (removed)" rather than D9's "an assistant that was removed". A result of Musaic's own resolver has no principal: say so, never an assistant.
- **N20. "Conflict" is not a thing the preview returns.** It returns a before → after diff, and only when asked (a cover needs the network). Count the changed values whose "before" is not empty, and claim nothing before the preview has been read.
- **N21. "Ask again" is not Retry.** `retry` refuses when the album changed. Open the research preview for that album.
- **N22. "Indivisible proposal" is behaviour, not a concept in the code.** Each request is previewed and decided whole, by digest; an album's metadata and cover are separate requests of one card, each with its own decision. T012 pins it; there is nothing to build.
- **N23. The skill is at `skills/musaic-work-delegation/`** in the repository root and is embedded at build time: rebuild before `catalog --write`. The lock is refused while bytes changed and the version did not. The skill's own test forbids several ordinary words, "subscription" among them.
- **N24. A retry has no later event.** After a retryable failure the request is queued at once with a later `availableAt`; a claim before then is `RATE_LIMITED`, and nothing is published when the time comes. A host driven only by events would miss it: the skill must say to list again after `availableAt`.
- **N25. The text to copy** says nothing about listening today, and Settings ignores a failed copy. Keep its first words: `pages/settingsAgents.test.tsx:260` checks them.
- **N26. Most of US4 exists** (`components/ResearchBatch.tsx`: counts, items, Cancel). What is missing is the waiting count and the instructions. Listening is a fact about assistants, not requests, so a batch's `waiting` is either 0 or all of its queued requests.
- **N27. What stays unmet here by design**: an observed unattended host (FR-027's table starts empty) and the study (SC-008). A test's listener is evidence for neither.
