# Tasks: Research all unresolved albums without applying fixes

**Input**: `specs/015-research-all-unresolved/` (spec.md, plan.md, research.md, data-model.md, contracts/research.md, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phase 1 is the starting point; Phases 2 to 6 are the plan's slices 1 to 5, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, an unfinished task beside it.

**Tests**: required. In every slice the failing tests come first: write them, run them, SEE them fail for the stated reason (an assertion, not only a missing item: add a stub where the item does not exist), then implement. A slice is finished only at its checkpoint, which leaves the workspace green.

**Order with spec 014**: this feature is implemented only after spec 014 has merged into `main` and `main` has been merged into this branch (T001). The notes and paths below were read before that merge: read each file again after it.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules 1–7 are binding: 1. publish events, and never invoke the fan-out; 2. findings store references, and dialogs re-derive; 3. path identity by same-file, never by string; 4. one accessor per album-field cascade; 5. SSE-driven cache invalidation: the UI never calls `invalidateQueries` from a mutation handler, and uses `staleTime: Infinity` unless a comment says why; 6. presence is data: scans observe, users decide, and anything that touches album files skips Missing albums; 7. every face goes through `musaic_app::ops`: routes only parse, call one operation and render, and every new route gets a row in `docs/operations.md`. The security posture holds too: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, and keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` must be clean.
- Never point a development run at `~/.musaic` or at a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. Fixture databases are copied to a temp dir before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.
- Never commit the synthetic-library manifest or link, `rust/target`, temp libraries, private data, or `rust/crates/musaic-desktop/gen/schemas/linux-schema.json`.

For this feature also:

- Preview and confirmation apply no fix, write no file, store no match, decide nothing and contact nothing (FR-004). A call to `resolve`, `resolve_checked`, `compute_diffs`, `find_release*` or `with_fix_env` from either is a mistake.
- The agent tool catalog does not change (FR-029): `cargo run -p musaic-cli -- catalog --check` stays clean, and `--write` is never run.
- Tests compare relative paths with `/` separators (normalise both sides; Windows CI is required). A test that waits for background work polls until its condition holds, and never assumes that the work gate stays free after one look.

"See N#" refers to **Notes for the implementer** at the end of this file.

## Phase 1: Starting point

- [X] T001 Merge `main` (with spec 014) into `015-research-all-unresolved` and confirm the schema version to step from: read `SCHEMA_VERSION` in `rust/crates/musaic-db/src/lib.rs` (expected 25, so this feature's step is expected to be v25 → v26). Below, **vP** is the version found and **vN** the one after it. If spec 014 is not in `main`, stop. Also record what spec 014 left for this feature: the function that now fills `ScanService::set_held` in `rust/crates/musaic-app/src/app.rs` (conversions and unfinished saves), the per-album slot in `rust/crates/musaic-services/src/gate.rs`, any table with an album id, and its changes to `frontend/src/pages/Review.tsx` and `frontend/src/components/ReviewAlbumRow.tsx`.
- [X] T002 Amend `plan.md`, `research.md`, `data-model.md`, `contracts/research.md` and `quickstart.md` in `specs/015-research-all-unresolved/` where N1 to N25 say otherwise, and replace expected version numbers by those of T001. If the owner answered a note marked (owner) differently, change the note here too.
- [X] T003 Before any code run the **full gate**: `cd frontend && npm ci && npm run lint && npm run typecheck && npm run typecheck:test && npm test && npm run build`; `cd rust && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo run -p musaic-cli -- catalog --check` (generate the synthetic library per `CLAUDE.md` if absent, then restore its manifest). Record the counts and every failure that already exists in `specs/015-research-all-unresolved/evidence/checks.md` (new).

## Phase 2: Slice 1 - Attempts (FR-011, FR-016)

**Goal**: every lookup the app makes for an album leaves a record of what it was made against and how it ended.

**Independent test**: `cargo test -p musaic-db --test local_attempts --test research_all_migration && cargo test -p musaic-services --test local_attempts`.

### Failing tests first

- [X] T004 Fixture of the previous version: extend the ignored generator `rust/crates/musaic-db/tests/make_job_fixtures.rs` (its `upgrade_to` seam) to write `rust/testdata/db/v<P>-research.db`: the nine synthetic albums, requests in every state, one finished and one unfinished Fix all batch with their items, a revoked and an active pairing, and rows in whatever spec 014 added. Describe it in `rust/testdata/db/README.md`. Commit the file; existing fixtures stay byte-identical.
- [X] T005 [P] `rust/crates/musaic-db/tests/research_all_migration.rs` (new), modelled on `v24_migration.rs`, on a copy of T004's file and of `v20-jobs.db`, `v22-jobs.db`, `v23-jobs.db`: vN is reached; every earlier row is unchanged; every old batch has origin `fix_all`, its check id and its items; `local_attempts` exists and is empty; `PRAGMA foreign_key_check` is empty; a second open changes nothing; an interrupted step commits nothing and the next open completes it; a newer file is refused. Add restoring a vP snapshot (it migrates and keeps its batches), and a vN backup restored with its attempts.
- [X] T006 [P] `rust/crates/musaic-db/tests/local_attempts.rs` (new): insert, latest, completed-for-digest; a `failed` outcome never replaces a completed one for the same digest (N3); at most three rows per album, the completed row for the present digest never pruned; `outcome` outside `matched`, `no_match`, `ambiguous`, `failed` and `reason` outside `offline`, `service`, `audio_incomplete` refused by the table, `reason` only with `failed`.
- [X] T007 The tests that classify every table with an album id: `rust/crates/musaic-db/tests/remove_album_records.rs` (`local_attempts` in `GONE`), `rust/crates/musaic-db/tests/merge_album_rows.rs` (`every_table_with_an_album_id_is_a_listed_holder`, `full_library`, `folds_every_table_and_deletes_the_emptied_rows`; attempts of all members and of the survivor go, N4; a rename carries them), and an adoption case in `rust/crates/musaic-api/tests/scan_adopt.rs`.
- [X] T008 [P] `rust/crates/musaic-services/tests/local_attempts.rs` (new), with a stub `Transport` as in `sources_resolve.rs` and invented answers, through `ResolveParts::resolve_checked`: (1) a match, no match, and two plausible releases (Night Drive, N5) are `matched`, `no_match`, `ambiguous`; (2) offline is `failed`/`offline`, a 503 is `failed`/`service`, a failed AcoustID request with no match is `failed`/`audio_incomplete`; (3) a cancelled lookup records nothing; (4) the match this very lookup stores does not make its own record out of date (N1); (5) a second, memoized answer adds no row and never turns a failed attempt into a completed one (N3); (6) title, track count, length or a rejected release changed makes it out of date, a cover, a genre or a new `mb_last_checked_at` does not; (7) a renamed album keeps a completed attempt; (8) whether a cover was found and how many tracks stayed unmatched are recorded (N6); (9) a failing attempt write is logged and the lookup still answers; (10) an album not in the cache records nothing.
- [X] T009 [P] `rust/crates/musaic-app/tests/ops_library.rs`, `ops_fixes.rs` and `rust/crates/musaic-services/tests/check_sweep.rs`: the collector's lookup, a single Fix, Fix all with research, a check run and a sweep pass each leave an attempt; writing one does not make a check stale again (`local_attempts` is not folded into `album_digests`). Add the guard for N2: an offline Fix all with research still makes the same requests as before.

### Implementation

- [X] T010 `rust/crates/musaic-db/src/research_v<N>.sql` (new) and the vP → vN step in `rust/crates/musaic-db/src/migrate.rs` (`steps`, the literal version, as `v23_to_v24` does), `SCHEMA_VERSION` in `rust/crates/musaic-db/src/lib.rs`: `local_attempts` with the columns of `data-model.md` plus N6's, primary key `(album_id, inputs_digest)`, foreign key to `albums(id)` with `ON DELETE CASCADE ON UPDATE CASCADE`; `work_batches.origin TEXT NOT NULL DEFAULT 'fix_all' CHECK (origin IN ('fix_all','research_all'))` without rebuilding the table (N7); `delegated_work.attempt_digest TEXT` (nullable, N8). Do not edit the earlier `.sql` files.
- [X] T011 `rust/crates/musaic-db/src/local_attempts.rs` (new, exported from `lib.rs`): `record`, `latest`, and the bulk read slice 2 needs.
- [X] T012 `rust/crates/musaic-db/src/renames.rs` (`ALBUM_ID_HOLDERS` and the inventory table in the doc comment of `rename_album_directory`), `rust/crates/musaic-db/src/merge.rs` (N4) and its "Per table" documentation. `save_snapshot_adopting` and `delete_album` in `rust/crates/musaic-db/src/albums.rs` follow through the cascade; confirm by T007.
- [X] T013 Update the tests that state the schema or enumerate tables: `rust/crates/musaic-db/tests/fresh_db.rs`, `old_schemas.rs` (its list of this build's deltas), `support/delegation_schema.rs`, `python_written_db.rs`, `delegated_work.rs`, `delegation_events.rs`, `backup_restore.rs`; `rust/crates/musaic-api/tests/schema_upgrade_copy.rs` (a vP file is copied before its upgrade); `rust/crates/musaic-store-bench/tests/fixture.rs`; `scripts/bench/store/inventory.py` if it lists tables. No golden changes.
- [X] T014 `rust/crates/musaic-services/src/attempt.rs` (new): `attempt_digest`, computed from the database alone over what a lookup reads (N1), for one album and for all albums of a library in one query, with a test that both give the same value.
- [X] T015 `rust/crates/musaic-resolve/src/resolver.rs`, `resolution.rs`, `find_release.rs`: the facts of N5 and N6 on the resolution as `#[serde(skip)]` fields, so `to_dict`, the goldens and what the resolver stores stay the same. Unit tests beside the code: two releases that fit equally with different tracklists are plausible; the same tracklist pressed twice is not; a tie of release groups in the vote is.
- [X] T016 `rust/crates/musaic-services/src/sources.rs`: `NetMusicBrainz` keeps why it failed (offline, service, cancelled) beside `failed`; `resolve_checked` takes the digest before the lookup and records the attempt after it, on the same connection. Leave the callers in `rust/crates/musaic-app/src/ai.rs` and `rust/crates/musaic-services/src/production.rs` as they are (N2).
- [X] T017 Checkpoint: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`: green but for T003's list; `git diff --stat rust/testdata/golden` is empty. Record in `specs/015-research-all-unresolved/evidence/checks.md`, naming how each new test was seen to fail.

## Phase 3: Slice 2 - Classifier (FR-012 to FR-015)

**Goal**: one pure function says, for every album, what may be asked and what is left out and why.

**Independent test**: `cargo test -p musaic-services --test research_classify`.

### Failing tests first

- [X] T018 [US1] `rust/crates/musaic-services/tests/research_classify.rs` (new), table-driven over plain facts, one named row per case: Night Drive (`ambiguous`) is one identification question with `edition` set (SC-002); `no_match`; a stored match with a work and no release; tags the match cannot settle; a missing genre alone, with and without one the app can offer (N9); track gaps, settled and not (N6); a missing cover the lookup found, did not find, and could not look for; two independent questions are one album and two requests (US1-3, SC-006); identification open makes artwork, and metadata, wait (US1-4, N10); a finding with both a settled and an unsettled part is one metadata question. Assert request kind and `edition` for each.
- [X] T019 [US1] The same file, one row per exclusion of `data-model.md`: `awaiting_approval` (a local suggestion, US1-5; an assistant's proposal; an assistant's finished no match not yet decided), `ignored`, `rejected_release`, `missing`, `attempt_failed`, `no_attempt` (none, or one against an earlier state), `duplicates`, `layout_only`, `held`, `settled` (N8), `waiting_for_identification`; `already_requested` for queued, claimed and running of the same request kind, not for another kind; an earlier failed or cancelled request is eligible again; which reason wins when several hold (N11); an album with nothing open is in neither list. A property test over all combinations of facts: no question is both asked and excluded, and Missing or held never asks.
- [X] T020 [P] [US1] `rust/crates/musaic-db/tests/research_scope.rs` (new): the read is one transaction (a write from a second connection after its first read is not seen); it returns rows, open and ignored findings with their detail, blocked release groups, matches, latest attempts and requests of the current epoch and configured library only; reading the whole library costs a fixed number of statements, whatever the album count.
- [X] T021 [P] [US4] `rust/testdata/review-filter-cases.json` (new, invented rows) with a Rust test in `rust/crates/musaic-app/tests/ops_review.rs`: for each filter (all, a check, suggestions, failed research; each with and without an album) the album ids it matches (N12). T053 runs the same file in the UI.

### Implementation

- [X] T022 [US1] `rust/crates/musaic-db/src/research_scope.rs` (new): the one consistent read, in the manner of `rust/crates/musaic-db/src/review.rs` (`begin`, `read`), for a whole library or a list of ids passed as one JSON value.
- [X] T023 [US1] `rust/crates/musaic-checks/src/checks/tags_out_of_sync.rs`: one function that reads "settled, unsettled" from a stored finding's detail, beside `finding_for`, with a unit test that it agrees with `compute_diffs` on the cases of `needs_research` (`rust/crates/musaic-services/src/check_fixes.rs`), N9 aside. The detail itself does not change.
- [X] T024 [US1] `rust/crates/musaic-services/src/research_classify.rs` (new): `Question`, `Exclusion`, `Reason`, `classify(facts)`, pure, and the mapping to request kinds. No connection, clock, file or network in its signature.
- [X] T025 [US4] `rust/crates/musaic-app/src/ops/review.rs`: `matching_albums(snapshot, filter)` with the typed filter, over the snapshot's own fold (N12).
- [X] T026 Checkpoint: as T017.

## Phase 4: Slice 3 - Preview and confirm (US1, US2, US3, US5)

**Goal**: over HTTP a preview says what would be asked, and a confirmation queues at most that and nothing else.

**Independent test**: `cargo test -p musaic-app --test ops_research && cargo test -p musaic-api --test research_http --test research_writes_only_requests`.

### Failing tests first

- [X] T027 [P] [US3] `rust/crates/musaic-db/tests/delegated_work.rs`: the insert-only enqueue returns queued, already requested, or refused; two connections started together with different hints leave one unresolved request per album and request kind (FR-021, SC-004); a reused request keeps its batch, hint and group; the batch row is made by the first insert only, with origin `research_all` and no check; another epoch is refused and writes nothing; audit, outbox and event-history rows are written with it. Batch reads return the origin, and cancel leaves finished and reused items alone (FR-019, FR-026, US5-2, US5-3).
- [X] T028 [US1] `rust/crates/musaic-app/tests/ops_research.rs` (new; it must call `.research()` in a `#[test]` for `ops_all_groups`), preview: counts by kind, albums, exclusions grouped with counts and samples; each scope (`all`, `matching`, `selected`, `album`); a window by `offset` and `limit` with totals of the whole; the same data gives the same `preview_id`; `not_confirmable_reason` for no assistant and for nothing eligible; an unknown album or scope is `InvalidInput`; no library is `NoLibrary`; it answers while other work runs.
- [X] T029 [US2] The same file, assistants (N13): two pairings with their permissions; `ask` or `refuse` for `library.read` or `proposal.submit`, or a scope left out, means not able to take work; revoked ones absent; `listening` apart from both; pairing one queues nothing (FR-027, US2-5). What is `shared` equals the fields of the `WorkContext` actually stored, and neither the preview nor the stored input contains the library folder or any absolute path.
- [X] T030 [US3] The same file, confirm: a new eligible album is not queued (US3-1); a listed one gone Missing is `blocked`, a held one `blocked`, a settled one `settled` (US3-2, US3-3); a revoked pairing, a changed policy or an added one that may take work refuses with `assistants_changed` and queues nothing (US3-4, SC-005); a library switch and a snapshot restore refuse with `library_changed`; an unknown, evicted or expired id is `Gone` (move the fake clock); `removed` albums are not sent; a renamed album is queued under its new id, also when it was in `removed` (N14); a restore running is `Busy`; a hint of 1000 characters, multi-byte ones included, is stored whole and 1001 is refused with the limit (N15). After every case: queued ⊆ previewed (SC-003).
- [X] T031 [US3] The same file, repeated and concurrent: two threads confirming one preview at a barrier leave one request per album and kind and results that add up; a sink that goes away after three keeps three, the batch says it is unfinished, and confirming again queues the rest and reports three as already requested (US3-6, FR-024); the totals of preview and result agree when nothing changed (SC-007's second half); events are published at every 128th request and at the end, not per request; adding, revoking or changing the policy of an assistant during a run stops it before the next request (N13).
- [X] T032 [P] [US5] `rust/crates/musaic-app/tests/ops_jobs_batches.rs`: a research-all batch is listed with its origin and no check, is not "unfinished" while it runs, and cancelling it with three finished of ten stops seven and keeps three results for review.
- [X] T033 [P] [US1] `rust/crates/musaic-api/tests/research_writes_only_requests.rs` (new), subscribers on, transport counting requests: with unapplied local suggestions, Night Drive, a pending approval, a waiting proposal and a stored key, call preview and confirm in every scope. Before and after, every library file (relative path with `/`, bytes, time), every table row by row except the request tables (`delegated_work`, `work_batches`, `delegation_audit`, `delegation_outbox`, `delegation_events`), and the keyring store are equal; preview alone changes nothing at all; no transport call; exactly one request in SC-002's library (SC-001, SC-002). End with one real apply, to show the comparison would have caught a write.
- [X] T034 [P] [US3] `rust/crates/musaic-api/tests/research_http.rs` (new): the JSON names, statuses and refusal bodies of `contracts/research.md`, unknown fields refused, the streamed confirmation of N16 (a refusal is a status before the first event), and the launch, Host and Origin gates on both routes. `rust/crates/musaic-api/tests/inventory.rs`: the two routes in `the_extra_route_list_is_exactly_this`. `rust/crates/musaic-api/tests/stream_equivalence.rs`: the confirmation's frames are the rendered events.

### Implementation

- [X] T035 [US3] `rust/crates/musaic-db/src/delegated_work.rs`: `NewBatch` with an origin and an optional check, `BatchRow` likewise, and the insert-only enqueue whose check for an unresolved request of the same epoch, album and request kind is inside the immediate transaction that inserts. The paths Fix all and the single request use keep their behaviour (FR-028).
- [X] T036 [US3] `rust/crates/musaic-app/src/desktop_research.rs`: `enqueue_only` beside `enqueue` (explicit request kind, no resolver, no local result), context from `rust/crates/musaic-app/src/research.rs`; both entries fill `attempt_digest` (N8). `BatchRef` carries the origin; adapt `rust/crates/musaic-app/src/ops/fixes.rs`.
- [X] T037 [US2] `rust/crates/musaic-app/src/agent/mod.rs` or `rust/crates/musaic-app/src/agent/hosts.rs`: the assistants that may take work, from `kinds::decide` over `RESEARCH_SCOPE` of `rust/crates/musaic-app/src/agent/delegation.rs` (make that constant `pub(crate)`; do not repeat the rule) and the records Settings shows.
- [X] T038 [US3] `rust/crates/musaic-services/src/error.rs` and the renderers in `rust/crates/musaic-api/src/render/`: `Details` variants for `library_changed` and `assistants_changed` (N17).
- [X] T039 [US1] `rust/crates/musaic-app/src/ops/research.rs` (new) and `pub fn research(&self) -> research::Research<'_> {` on one line in `rust/crates/musaic-app/src/ops/mod.rs`: `preview`, the kept previews (the last eight, fifteen minutes, the app's clock; field on `AppInner` in `rust/crates/musaic-app/src/app.rs`), and the subscriber that moves kept ids on `AlbumRenamed` (N14). No guard and no write in `preview`.
- [X] T040 [US3] The same file, `confirm(request, sink)`: work guard; preview, epoch, assistants, hint, in that order, before the first event; classify again from the present facts and the hold list of T001; intersect; one transaction per request; deferred publishing as in `ops/fixes.rs`; `finish_batch` at the end. Move `HeldBatch` from `ops/fixes.rs` to `rust/crates/musaic-app/src/ops/record.rs` or a module of its own and use it in both.
- [X] T041 [US5] `rust/crates/musaic-app/src/ops/jobs.rs` and `rust/crates/musaic-api/src/render/jobs.rs`: `BatchSummary` with `origin`, and `checkId` null for a research-all batch.
- [X] T042 [US1] `rust/crates/musaic-api/src/routes/research.rs`, `rust/crates/musaic-api/src/render/research.rs` (new), their `mod.rs` files, and `EXTRA_ROUTES` with the route table in `rust/crates/musaic-api/src/lib.rs`: the two routes, thin.
- [X] T043 `docs/operations.md`: two rows in registration order, the counts in "The inventory" (each up by two from what T001's merge left; the streamed count up by one, N16), the `origin` of batches in the batch rows, and a paragraph on the group: preview takes no guard, confirm does, neither resolves.
- [X] T044 `cargo run -p musaic-cli -- catalog --check` is clean and `git status --short docs/agent-tools.json docs/agent-tools.md docs/agent-events.json docs/agent-events.md rust/crates/musaic-commands` is empty: no regenerated file (FR-029).
- [X] T045 Checkpoint: as T017, with `ops_boundary`, `ops_all_groups`, `thin_handlers`, `operations_inventory`, `stream_equivalence` and `inventory` named in the record.

## Phase 5: Slice 4 - Review UI (US1 to US5)

**Goal**: the collector asks about everything, a filter, a selection or one album from one dialog.

**Independent test**: `cd frontend && npx vitest run src/components/ResearchAllDialog src/lib/reviewSelection.test.ts src/pages/reviewResearch.test.tsx`.

### Failing tests first

- [X] T046 [P] [US4] `frontend/src/lib/reviewSelection.test.ts` (new): toggle, select all of a list, clear; a rename and a merge followed (two into one counts once); an album no longer matching is dropped; clearing on another filter; the count from data only.
- [X] T047 [P] [US5] `frontend/src/lib/researchBatches.test.ts` (new): the title by origin, "12 research requests from Research all" and the Fix all title unchanged; a null check. A case in `frontend/src/components/activityPanel.test.tsx`: the batch, its progress and its cancel, whose confirmation says finished answers stay.
- [X] T048 [US1] `frontend/src/components/ResearchAllDialog/preview.test.tsx` (new): counts by kind and albums, "1 album, 2 requests" (SC-006); exclusions by reason with counts and what each means, how a lookup is started when all are `no_attempt`; the sentence that nothing is changed; the list draws a window for thousands; unticking an album changes the counts; nothing eligible cannot be confirmed; opening sends one preview and nothing else.
- [X] T049 [US2] `frontend/src/components/ResearchAllDialog/shared.test.tsx` (new): what is shared and that no folder location is; each assistant with its permissions, that any of them may take the work and may consult outside services, that an answer may be "none found"; no assistant: confirm unavailable, a link to Settings, Assistants, and for one album "Compare editions"; Enter in the hint, blur, and Enter while composing send nothing; 1001 characters refused with the limit shown, counted as code points (N15).
- [X] T050 [US3] `frontend/src/components/ResearchAllDialog/confirm.test.tsx` (new): one press sends one confirmation, a double press too; progress and Stop; the result's five totals and the blocked and failed albums with reasons; a refusal says nothing was sent, shows the present preview and asks again; a dropped connection offers to continue; closing during a run leaves it running and says so; preview ready, refused, finished and stopped are each announced once in one always-mounted status; focus returns to the opener or to the row's place.
- [X] T051 [US4] `frontend/src/pages/reviewResearch.test.tsx` (new): the four entries with their numbers (FR-001, FR-002); one album says "album"; the matching number equals the filter's albums, drawn or not; none for an empty set, a stale link, the ignored view and the assistant-requests filter; Space and a click select, Tab order, a selected row scrolled away stays selected; "Select all" takes the filter's albums; a group row has no checkbox; the fix-all action unchanged beside it. `frontend/src/pages/reviewLarge.test.tsx`: closed rows keep one height with the checkbox, and one number of drawn rows.
- [X] T052 [US4] `frontend/src/components/DetailSheet/panelActions.test.tsx`: the album panel offers the same preview for its album, not for a Missing one; "Request research…" is unchanged (FR-031). `frontend/src/hooks/useLibraryEventsStream.test.tsx`: a rename reaches the selection; no event refetches an open preview; still one `EventSource`.
- [X] T053 [P] [US4] `frontend/src/lib/reviewScope.test.ts`: the cases of `rust/testdata/review-filter-cases.json` give the same album ids as the server (N12).

### Implementation

- [X] T054 [P] [US1] `frontend/src/lib/api.ts` and `frontend/src/lib/types.ts`: the two calls and their types; `origin` and a nullable `checkId` on `BatchSummary`.
- [X] T055 [P] [US4] `frontend/src/lib/reviewSelection.ts` (new): the store, in the manner of `lib/reviewPass.ts`; `frontend/src/hooks/useLibraryEventsStream.ts` passes it renames.
- [X] T056 [US4] `frontend/src/lib/reviewScope.ts`: move `matches` and the album filter out of `frontend/src/pages/Review.tsx` into a pure `matchingAlbums`, and a `researchOffer` beside `bulkOffer` (scope, number, label).
- [X] T057 [US1] `frontend/src/hooks/useResearchPreview.ts` (new): the preview kept for the open dialog only, `staleTime: Infinity` with a comment on why it is outside the invalidation map (what is shown is what is confirmed); the run in a store of its own like `frontend/src/lib/bulkRuns.ts`, so closing the dialog does not end it. No `invalidateQueries`: the `work` events refresh Review and Activity.
- [X] T058 [US1] `frontend/src/components/ResearchAllDialog/index.tsx`, `Preview.tsx`, `Shared.tsx`, `Result.tsx` and `frontend/src/lib/researchWords.ts` (new), a sentence for every kind and reason where a missing one is a compile error: Radix dialog as `BulkQuickFixDialog.tsx`, `useReturnFocus`, body scrolls, the actions stay in view. The hint is no form that Enter submits. Nothing waits for `requestAnimationFrame`.
- [X] T059 [US4] `frontend/src/pages/Review.tsx`, `frontend/src/components/ReviewAlbumRow.tsx`, `frontend/src/lib/reviewRows.ts`: the header action, the selection bar, the checkbox in the row, "Research this album" in the opened row beside "Compare editions"; the page owns the dialog, since a row leaves the DOM (N18). (`reviewRows.ts` needed no change.)
- [X] T060 [US4] `frontend/src/components/DetailSheet/index.tsx`: the panel's entry.
- [X] T061 [US5] `frontend/src/lib/researchBatches.ts`, `frontend/src/components/ResearchBatch.tsx`, `frontend/src/lib/actionEffects.ts` with its test: title by origin, no check label without a check, and what the action does and does not do.
- [X] T062 Checkpoint: `cd frontend && npm run lint && npm run typecheck && npm run typecheck:test && npm test && npm run build`; then T017's Rust commands. Record in `specs/015-research-all-unresolved/evidence/checks.md`.

## Phase 6: Slice 5 - Docs and verification

**Goal**: the documents say what the code does, and the promises hold in the real app and at size.

- [X] T063 [P] `CLAUDE.md`: schema vN and what it adds; crate map (`musaic-db`: `local_attempts.rs`, `research_scope.rs`; `musaic-services`: `attempt.rs`, `research_classify.rs`; `musaic-app`: `research` in the ops list; `ResearchAllDialog`); rule 1: what publishes for a research-all batch, and that a lookup records its attempt (so the sweep's writes include it); rule 5: the preview and the selection are outside the invalidation map and why; `v<P>-research.db` under Tests; rule 6: a merge drops the attempts.
- [X] T064 [P] `docs/agents.md`, "Fix all and batches": work is also queued by "Research all", what an assistant sees of it (the same request and `batchId`), that a request may ask which edition an album is, and that pairing sends nothing. `docs/operations.md`: read once more against the code.
- [X] T065 [P] `CHANGELOG.md`, Unreleased, Added: the action in a collector's words, that nothing changes and nothing is sent before confirmation, and that albums must have been looked up once with this version.
- [X] T066 [P] `scripts/mac-checks/70-spec-015-research-all.sh` (new), in the style of `50-spec-013-edition-preview.sh` (skipped without this spec's `quickstart.md`; `USE_APP=1`; `manual` checks; `stop_app`): VoiceOver reads the counts, a row's checkbox with its album, and each status once; Tab and Option+Tab reach every control; an input method's Enter in the hint sends nothing; enlarged text at 720 × 480 and 1280 × 860; Escape closes only the dialog. `scripts/validate_on_mac.sh --list` shows them.
- [X] T067 [P] `rust/crates/musaic-api/tests/research_fixture.rs` (new, `#[ignore]`): in `$MUSAIC_FIXTURE_DIR` (the system temp dir or a directory named `work`, else refused) a config dir and a copy of generated albums with attempts of every outcome, Night Drive, local suggestions, and requests in several states; it prints the paths. `quickstart.md` uses it, since offline no lookup can complete (N19), and says how an assistant is paired on that run.
- [X] T068 Real app, `quickstart.md` steps 1 to 4 on T067's data, offline, at 1280 × 860: files and tables equal their copies apart from the request tables; revoke after the preview; two selected rows; follow and cancel in Activity. Stop the server you started. Record in `specs/015-research-all-unresolved/evidence/checks.md`.
- [X] T069 Real app, step 5, keyboard only, at 720 × 480 and at 1280 × 860, text at 200%: preview, untick, hint, confirm, stop, result, cancel (SC-008). Focus is always visible, each status is announced once (read the live region), nothing is cut off or out of reach, no sideways page scroll. Screenshots of generated data only, in `specs/015-research-all-unresolved/evidence/`.
- [X] T070 SC-007: generate the 10,000-album collection (`scripts/bench/README.md`, step 1, under `work/`), scan it with a release build of `musaic-api` on a scratch config dir, and give its albums attempts and findings of every kind. Time the request and the press to the shown preview 20 times each, with the median, the slowest and the machine in `specs/015-research-all-unresolved/evidence/checks.md`: within two seconds, and the counts equal the result's totals. If not, find the cause before the final gate. Time one confirmation of all of them, and note it. No timing threshold goes into a test. Remove the collection afterwards.
- [X] T071 [P] Search for an existing issue, then `gh issue create --repo get2knowio/musaic` for "Look up all albums that were never looked up": Research all leaves them out and nothing looks them up in bulk without fixing. The text obeys the public-text rule. The other two deferred items already have issues, #434 (why an attempt failed, in Review) and #433 (edition conflicts as their own level): nothing to file and no comment to write. Filed as #464.
- [X] T072 Final gate: the full gate of T003 again; the desktop boot test (`cargo test -p musaic-desktop --test boot -- --ignored --nocapture`) where a display is available; failures equal T003's list; `catalog --check` clean with no regenerated file. `git status` shows none of the files the invariants name; the diff obeys the public-text rule; `specs/015-research-all-unresolved/evidence/checks.md` names the evidence of every FR and SC in the tables below, the issue number of T071, and what was not run.

## Dependencies

- Phase 1 before everything, T001 first. Phases run in order.
- T004 before T005. T010 before T011 to T013; T014 and T015 before T016. A test task that needs a missing item adds a stub.
- T022 to T024 need T011 and T014. T025 needs T021.
- T035 before T036; T036 to T038 before T039; T039 before T040; T041 and T042 after T040. T043 with T042, or `operations_inventory` fails. T028 to T031 share a file, as do T039 and T040: in order.
- T054 to T056 before T057; T057 before T058; T058 before T059 and T060.
- T067 before T068 and T069. T071 at any time after T002.

| Story | Tests | Implementation | Usable after |
|---|---|---|---|
| US1 Ask, change nothing (P1) | T018 to T020, T028, T033, T048 | T022 to T024, T039, T042, T054, T057, T058 | T062 |
| US2 What is shared (P1) | T029, T049 | T037, T058 | T062 |
| US3 Sent is shown (P1) | T027, T030, T031, T034, T050 | T035, T036, T038, T040 | T062 |
| US4 Scopes (P2) | T021, T046, T051 to T053 | T025, T055, T056, T059, T060 | T062 |
| US5 Follow and cancel (P2) | T032, T047 | T041, T061 | T062 |

Slice 1 serves all stories: without attempts everything is `no_attempt`.

## Parallel examples

- Slice 1: T005, T006, T008 and T009 together after T004.
- Slice 2: T020 and T021 beside T018.
- Slice 3: T027, T032, T033 and T034 beside the `ops_research.rs` tests.
- Slice 4: T046, T047 and T053 together; T054 beside T055.
- Slice 5: T063 to T067 and T071 together.

## Implementation strategy

The smallest useful cut is slices 1 to 3 with the whole-library entry of slice 4 (T048 to T050, T054, T057, T058, the header action of T059, T061). Selection and filters are the second cut. Slice 1 can merge alone: it starts recording attempts early, so fewer albums read "not looked up yet" when the action arrives. Merge no confirmation without T033. Commit at each checkpoint, never between a failing test and its implementation.

## Requirement coverage

| Requirement | Tests | Implementation |
|---|---|---|
| FR-001 | T051 | T056, T059 |
| FR-002 | T028, T051, T052 | T039, T056, T059, T060 |
| FR-003 | T046, T051 | T055, T059 |
| FR-004 | T033 | T024, T036, T039, T040 |
| FR-005 | T028, T048 | T039, T058 |
| FR-006 | T029, T049 | T039, T058 |
| FR-007 | T029, T049 | T037, T058 |
| FR-008 | T030, T049 | T040, T058 |
| FR-009 | T028, T049 | T039, T058 |
| FR-010 | T030, T048 | T040, T058 |
| FR-011 | T006, T008, T019 | T014, T016, T024 |
| FR-012 | T018 | T022 to T024 |
| FR-013 | T018 | T024 |
| FR-014 | T019, T030 | T024 |
| FR-015 | T019, T030, T031 | T024, T040 |
| FR-016 | T005 to T009 | T010, T011, T016 |
| FR-017 | T030, T050 | T040, T058 |
| FR-018 | T030 | T040 |
| FR-019 | T027, T031 | T035 |
| FR-020 | T018, T027 | T024, T035 |
| FR-021 | T027, T031 | T035 |
| FR-022 | T030, T031, T034 | T038, T040 |
| FR-023 | T030, T031, T050 | T040, T058 |
| FR-024 | T031 | T035, T040 |
| FR-025 | T027, T032, T047 | T010, T035, T041, T061 |
| FR-026 | T027, T032, T047 | T035, T061 |
| FR-027 | T029 | none: a test holds it |
| FR-028 | T009, T033, T051 | T035, T036, T039 |
| FR-029 | T044, T072 | none: a check holds it |
| FR-030 | T027, T032, T033 | T035, T036 |
| FR-031 | T052 | none: a test holds it |
| FR-032 | T029, T044 | none: nothing starts research but a confirmation |

| Criterion | Evidence |
|---|---|
| SC-001 | T033, T068 |
| SC-002 | T018, T033 |
| SC-003 | T030, T031 |
| SC-004 | T027, T031 |
| SC-005 | T030, T031 |
| SC-006 | T018, T028, T048 |
| SC-007 | T031 (the totals), T070 (the time) |
| SC-008 | T050, T051, T069 |

## Notes for the implementer

Gaps in the plan, and places where the code (read on `352ddb7`) contradicts it, each with a recommended resolution. T002 amends the documents. Notes marked **(owner)** choose a default the owner may want to change.

**Attempts**

- **N1. The digest of D1 cannot work.** `base_revision` (`agent_read::revision_of`) covers the path, the stored match, `mb_last_checked_at` and the "Reviewed" stamp. The match a lookup stores would make its own attempt out of date, and a rename always would, although the record is meant to move with the album. It also lists every folder and reads cover files: far too slow for 10,000 albums (SC-007). Use a digest of its own from the database only, over what a lookup reads: title, artist, album artist, the artist and album parsed from the folder name (`dir_artist`, `dir_album`), track count, total length, track and disc numbers, and the rejected release groups. Leave out id, path, `dir_name`, match columns, cover, genre, sort names, `dir_mtime` and stamps. A change on disk counts once a scan has seen it. After a rename and the next scan a different parsed name rightly asks for a new lookup.
- **N2. "The two callers pass the incomplete flag" contradicts FR-028.** `AppEnv::resolve` and `AppFixSources::resolve_anchor` drop it, and because of that an offline Fix all makes research requests today; `ops_jobs_batches.rs` and others rely on it in offline apps. Refusing there would change Fix all. The attempt is recorded inside `resolve_checked`, which has the flags, so no caller needs to change. Leave both as they are, and hold the behaviour with T009.
- **N3. One row per digest, and the memo.** With the key `(album_id, inputs_digest)` and "the latest row is read", a failed refresh would erase a completed answer. A `failed` outcome never replaces a completed one for the same digest. `resolve_checked` also answers from the resolver's memo, which keeps an answer whose audio matching did not finish (only a MusicBrainz failure invalidates it). Keep the facts of the attempt on the memoized resolution (T015): a memo hit writes only when there is no row for the present digest, with the original outcome.
- **N4. Merge.** `data-model.md` says attempts move with a merge. An attempt for one disc says nothing about the set, and several members collide on the key. Drop those of every member and of the survivor, as `check_inputs` does.
- **N5. Nothing in the code says "several plausible releases". (owner)** `best_fit_release` always picks one, and `AlbumResolution` has no such field; `Winner::tied_candidates` exists for the audio vote only. Default: `ambiguous` when (a) the vote's best release groups tie and none is accepted, or (b) two or more usable releases of the matched work share the smallest `count_gap` and `unpaired` and their tracklists differ (count or normalised titles). Pressings with the same tracklist are not a question: most well-known albums would be one otherwise. The resolver stores what it stores today, so an ambiguous album may have a stored release and is still asked about.
- **N6. `outcome` is not enough for artwork and track gaps.** Whether a cover or a track order could be settled is found out over the network today (`cover_quick`, `gaps_quick`), by `find_release_for_fix`, which does not go through `resolve_checked`: research.md's "the one function every lookup goes through" is wrong. Add to the row `cover` (`found`, `none`, null for not known) and `unmatched_tracks` (null for not known), which the resolution has (`cover_url`, `unresolved_track_count`). Artwork is asked with `none`, is `awaiting_approval` with `found`, and `no_attempt` with null. Track gaps are a metadata question when tracks stayed unmatched or the album spans several discs (as `spans_multiple_discs` makes the fix decline; decide it from `track_discs_json`). The name searches of the fixes record nothing: "Try MusicBrainz on all" alone does not complete an attempt. `record_mb_lookup_failure` stays unused.
- **N7. `work_batches`.** Making `check_id` nullable needs a table rebuild while `delegated_work.batch_id` refers to it with foreign keys on. Instead add only `origin`, write an empty `check_id` for `research_all`, and give it to Rust and the wire as none.
- **N8. "Settled until the album changes" cannot be read today.** A finished no match is a `discarded` or `applied` request, and its `base_revision` differs at once, because deciding it stamps the album (`mark_reviewed`). Store the digest of N1 with each request (`delegated_work.attempt_digest`); settled means a decided request of that request kind, and the same digest. Requests from before the upgrade have none and are not counted as settled: they may be asked about once more. Moving or merging an album leaves the column alone.

**Classifier**

- **N9. A missing genre. (owner)** `tags-out-of-sync` lists `genre` in `ai_fallback_fields` even when MusicBrainz offers one (`genre_available`). By `needs_research` every album without a genre is a question. Default: with `genre_available` it is a suggestion awaiting approval, without one it is a question. A missing album artist cannot be told from the detail when nothing is offered: treat it as unsettled only when no album difference names it.
- **N10. Metadata while identification is open. (owner)** FR-013 names artwork only, but without a match "metadata the match cannot settle" has no meaning, and a proposal made for the wrong edition would be wasted. Default: metadata waits too, with the same reason. US1-3's two questions are an identified album's.
- **N11. Which reason is shown.** The spec gives no order. Album level first, one reason for the whole album: `missing`, `held`, `rejected_release` (only while the album has no accepted match), `attempt_failed`, `no_attempt`; then per question: `ignored`, `awaiting_approval`, `settled`, `waiting_for_identification`. `duplicates` (`duplicate-tracks`) and `layout_only` (`filename-mismatch`, `multi-disc-layout`, `inconsistent-artist-sort`) only when nothing else is open. Albums with no open finding, request or edition question are not listed at all, or a healthy library would read as thousands of exclusions. `audio_incomplete` is set for a failed AcoustID request and for a file that cannot be fingerprinted; the second never passes, so count only the first as `failed` (T016 tells them apart).
- **N12. The Review filter lives in the UI only** (`matches` and `listRows` in `Review.tsx`), so "the filter as the snapshot understands it" does not exist on the server. Build it there (T025), typed as `{kind: all|check|suggestions|failed, check?, album?}`, and hold the two together with one file of cases. Matching albums are the album rows and the member albums of matching group rows, each once; rows skipped for now still match, since skipping is a matter of the page. The "assistant requests" filter lists no albums: no action. Scope `all` is the whole library, not only Review's rows: an ambiguous album may have no finding.

**Preview and confirm**

- **N13. Assistants.** The set in the digest is the ids that may take work; a change of another permission does not refuse. FR-022 speaks of the start of a confirmation, but a long run can outlive a revocation: check the set again before each request (one small query) and stop when it differs; the remaining questions are reported as `blocked` with that reason.
- **N14. Renames.** A preview keeps album ids, and an id changes with a rename. Move the kept ids (and accept old ids in `removed`) on `AlbumRenamed`, as a bus subscriber registered beside `subscribe_rename_rederive` in `app.rs`, before the relay's priority 400. It runs only with `.subscribers(true)`, which most test harnesses turn off. `preview_id` stays the one given out.
- **N15. The hint.** `enqueue` refuses over 2000 bytes, and `research::context` cuts at 1000 characters. 1000 characters may be 4000 bytes: the new entry checks characters (Rust `chars()`, `[...hint].length` in the UI), not bytes. `contracts/research.md` has no hint in the preview request, D3 has one: follow the contract. The older path keeps its behaviour.
- **N16. Progress and stopping. (owner)** The spec's edge cases want both for a confirmation of thousands; the contract is one answer at the end. Each request reads its album's folder for the context, so a large confirmation takes a while. Default: stream it like quick-fix-all: refusals are statuses before the first event, then `start` (with the batch id), `progress`, `done` with the confirmation result; a client that goes away stops the run, what was queued stays, and confirming again completes it. A hidden dialog keeps its run (T057). Cancelling the batch cancels what was queued.
- **N17. Errors.** `Gone` carries only a message and `Conflict` only typed `Details`: `library_changed` and `assistants_changed` need variants, and every exhaustive match in `render/` an arm. The words `serde_json`, `Json`, `http::` and `StatusCode` may not appear in `ops/research.rs`. The contract's `snake_case` holds for the new routes; the batch routes stay `camelCase`.

**UI and verification**

- **N18. Rows.** Closed rows have one height and are drawn in a window: the checkbox must fit the present height at every width and text size, and nothing about the selection may be read from the DOM. Groups are not selectable: they are several albums.
- **N19. Nothing can complete offline.** On an offline run every lookup is `failed`, so `quickstart.md` as written shows an empty preview. T067's fixture writes the attempts.
- **N20. After the upgrade** no album has an attempt, the sweep reruns nothing because of it, and `tags-out-of-sync` never looks up an album without a match. So most libraries start with "not looked up yet" for nearly all albums, and only the album panel, "Identify all" (the bulk action of the unidentified-album check) or a refresh changes that. The preview says so plainly and names "Identify all", saying that it also stores matches. This is what T071's issue is about.
- **N21. One request, one group.** Give each request a group id of its own; `enqueue_items` joins older requests into one card only for the same call.
- **N22. The hold list.** Read what `ScanService::set_held` gives after spec 014 through one shared function, not `multi_disc_convert::held_albums` alone, or an unfinished save would be asked about.
- **N23. The write slot of spec 014** is for album files. Queueing writes none and does not take it.
- **N24. Fix all's own race stays.** Its check for an existing request is outside its transaction, so a Fix all and a confirmation at the same moment can still both insert, with different hints. FR-021 is about two confirmations, and FR-028 keeps Fix all as it is.
- **N25. The preview is a `POST` that writes nothing**: no guard, so it answers during other work. During a restore it fails like any read; the confirmation is what says `Busy`.
