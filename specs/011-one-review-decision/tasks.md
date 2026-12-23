# Tasks: One Review decision per album

**Input**: `specs/011-one-review-decision/` (spec.md, plan.md, research.md, data-model.md, contracts/, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phase 1 is the starting point; Phases 2 to 7 are the plan's slices 1 to 6, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, an unfinished task beside it.

**Tests**: required. In every slice the failing tests come first: write them, run them, see them fail for the stated reason, then implement. A slice is finished only at its checkpoint.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules 1–7 are binding: (1) publish events, and never invoke the fan-out; (2) findings store references, and dialogs re-derive; (3) path identity by same-file, never by string; (4) one accessor per album-field cascade; (5) SSE-driven cache invalidation: the UI never calls `invalidateQueries` from a mutation handler, and uses `staleTime: Infinity` unless a comment says why; (6) presence is data: scans observe, users decide, and anything that touches album files skips Missing albums; (7) every face goes through `musaic_app::ops`: routes only parse, call one operation and render, and every new route gets a row in `docs/operations.md`. The security posture holds too: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, and keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` must be clean.
- Never point a development run at `~/.musaic` or at a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. This feature needs none (N1). Fixture databases are copied to a temp dir before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.
- Keep workspaces clean: remove the scratch dirs you made; stop only the programs you started.

## Notes for the implementer

Found in the code while writing the tasks. Where a note differs from `plan.md`, `data-model.md` or a contract, T001 amends that document first.

- **N1. The route goldens do not change.** `rust/testdata/golden/api/routes.json` is the Python app's inventory (`rust/crates/musaic-api/tests/inventory.rs` asserts 66 rows) and `route_order.json` its recorded routing. A new route goes in `EXTRA_ROUTES` (`rust/crates/musaic-api/src/lib.rs`) and in the pinned list of `the_extra_route_list_is_exactly_this` (`tests/inventory.rs`).
- **N2. What is a group.** Not every `multi-disc-layout` finding concerns several albums: its stored detail has `kind` `one_folder` or `interrupted` for a single album, and `folders` or `incomplete` for a set. FR-006 speaks of findings about several albums, so: `inconsistent-artist-sort` is always a group; `multi-disc-layout` is a group when its stored `members` name more than one distinct album, otherwise an item of its album; a finding with no album is a group. This reads detail to place a row, never to decide what is applied (rule 2).
- **N3. A group whose anchor album is gone.** The spec's edge case keeps the group while the finding is open. A group is listed when its anchor or any member has a row in the current library, or it has no album at all; members without a row are not listed.
- **N4. "Current library"** is `albums.library_path` equal to the configured folder. Rows of earlier folders stay in the table, and `list_findings` and `open_counts` do not filter by folder. Research is scoped by `library_epoch`, check runs by `check_runs.library_path`. The bulk action keeps the check summary's `open_count` (FR-016), which may therefore differ from `counts.by_check`; do not replace one by the other.
- **N5. Severities** are stored as `error`, `warn`, `info`.
- **N6. Results without a proposal.** `WorkOutcome` is `Proposal`, `NoMatch` or `NeedsInput`. `NeedsInput` is the question; the other two, and an `awaiting_review` row with no stored result (an unconverted old one), rank as a returned suggestion.
- **N7. `revision` must follow the data.** Two overlapping reads could take their number in one order and their data in the other. Take the number and open the read transaction, first read included, under one lock. The number restarts with the app, so the UI forgets the held number when the event stream (re)opens.
- **N8. Do not reuse a read in flight for `["review"]`.** `cancelRefetch: false` drops an event that arrives while an older read runs, because many different events refresh this key. Use the default for this key everywhere; the reuse stays for the keys that have it.
  - Amended in T067: the default cancels the running read, and on a 10,000-album library under fingerprinting that meant thousands of reads. `refreshReview` (`useReviewSnapshot.ts`) lets the running read finish and follows it with one more, which keeps what this note is for.
- **N9. More events than research D4 lists.** Titles and artists are in the snapshot, so every `AlbumTagsChanged` refreshes it, as do `BulkBatchCompleted`, `SettingsChanged` (the folder), `AgentStateChanged` of an unknown family and the stream's `open` (reconnect resync).
- **N10. Controls need the whole finding.** `FindingFixButton` and `FindingRow` take a full `Finding` (detail, times). The page holds the existing `useFindings()` list once and looks items up by id; it is used for controls only, never for rows or counts. An item missing from it (the list stops at 10,000) has its album's findings read when its row is expanded.
- **N11. Next action of a request.** Preview and "Send to assistant again" need the item's digest and revision, which only the group read gives, and that read must wait for the collector (FR-035). So for `failed_request`, `question` and `suggestion` the collapsed control expands the row at that request, where today's controls are. For `finding` it is today's `FindingFixButton`; a finding with no fix gets "Open the album". `open_album` is a link.
- **N12. Batched requests** (from a bulk Fix all) have no job card, are listed only in `<DelegatedWork/>`, and link by work id. They are ordinary items of the snapshot. `ResearchGroup` takes a `Job` today and must accept a group id with its album.
- **N13. What leaves Review with `<DelegatedWork/>`.** Only that component shows the holder, last heartbeat, lease, "Waiting for an assistant", cancelled requests with "Send to assistant again", and a batch opened to its items. Activity has none of these, and shows a cancelled card as failed (the job card of a cancelled group has status `failed`). They move to Activity in the same slice, or FR-017, FR-019 and SC-010 fail.
- **N14. Old failed records** that no request names (`research_history`, history only) are listed in Review today as failed cards with a Remove. They are not requests, so the snapshot leaves them out; Activity's history already lists them and gains the Remove and the transcript.
- **N15. `useReview`** is used by `Sidebar.tsx`, `ScanStatus.tsx` and `Review.tsx` only; neither Activity nor the fix buttons use it. Its helpers have other users: `SourceStatus` (`SourceNotice.tsx`), `SourceState` and `FINDINGS_LIST_LIMIT` (`lib/reviewScope.ts`), `itemsText` (`lib/scanStatus.ts`), `buildReviewItems` (`hooks/useJobs.test.tsx`).
- **N16. Empty is not always clear.** The contract's four states miss two cases: no album but a permission request waits ("No albums need you" beside "1 request"; never all clear), and every matching row skipped (offer "Show skipped"). The first read still loading, and the stale link, are separate and come first.
- **N17. The Missing album.** The inspector hides the findings of a Missing album, so "decision first" there is its Missing notice. In Review its items are listed without fix, Preview, Apply or Send again; Ignore, Discard and Cancel touch no file and stay.
- **N18. `lib/virtualRange.ts`** knows one height for all rows. One expanded row needs an extension that leaves the Library's results unchanged.

## Phase 1: Starting point

- [X] T001 Amend the design documents per N1 to N18 where they say otherwise: `specs/011-one-review-decision/plan.md`, `specs/011-one-review-decision/research.md`, `specs/011-one-review-decision/data-model.md`, `specs/011-one-review-decision/contracts/review-snapshot.md`, `specs/011-one-review-decision/contracts/review-page.md`. In `data-model.md` state the unit of each count: `albums` rows, `suggestions`, `failures` and `waiting` albums, `requests` permission requests, `by_check` findings.
- [X] T002 On the untouched branch run the **full gate**: `cd frontend && npm ci && npm run lint && npm run typecheck && npm run typecheck:test && npm test && npm run build`; `cd rust && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (generate the synthetic library per `CLAUDE.md` if absent, then restore `rust/testdata/synthetic-library/library.manifest.json`). Record counts and any failure that already exists in `specs/011-one-review-decision/evidence/checks.md` (new).

## Phase 2: Slice 1 - Snapshot operation (US1, US2; P1)

**Goal**: one read answers which albums need the collector, with one next action each. Contract: `contracts/review-snapshot.md`.

**Independent test**: `cargo test -p musaic-app --test ops_review`.

### Failing tests first

- [X] T003 [US1] `rust/crates/musaic-app/tests/ops_review.rs` (new; helpers in `rust/crates/musaic-app/tests/common/mod.rs`, seeding as in `ops_jobs_delegated_work.rs`): contract guarantees 1 to 6: (1) eight albums, eleven findings on five → five album rows, `counts.albums` 5; (2) a failed request, a suggestion and two findings → `next.kind` `failed_request`, four items in order; (3) only queued research → absent, `counts.waiting` 1; (4) the same plus one finding → present, `in_progress` 1; (5) only a cancelled request → absent; (6) a cluster finding → one group, in no album's items.
- [X] T004 [US2] `rust/crates/musaic-app/tests/ops_review.rs`: guarantees 7 to 12: (7) a Missing album with a finding → present, `missing`, `next.kind` always `open_album`; (8) an ignored finding → absent, and the album leaves with its last item; (9) a finding whose album has no row, one of another library folder (N4), and a request of another library epoch → absent; (10) one pending approval, no album → `counts.albums` 0, `counts.requests` 1; (11) a check whose last run failed, never completed, or ran on another folder → in `checks_failed`; (12) the same data read twice → identical rows in identical order.
- [X] T005 [US1] `rust/crates/musaic-app/tests/ops_review.rs`: what the contract implies: `counts.albums == albums.len() + groups.len()`; `counts.by_check` counts findings; an album has at most one row; N2 (a one-folder multi-disc finding is an item, a set in several folders a group) and N3; a claimed or running request beside a returned one of the same album; batched requests are items like any other (N12); a question ranks above a suggestion (N6); an approval past `expires_at` is not counted; more than 10,000 findings are all counted; the read takes no work guard (works under `hold_restore`), publishes no event and writes no row; an unreadable part (drop one table in the scratch database) puts its name in `incomplete` and the rest is given; `revision` rises with each read and, with concurrent readers and a writer, never orders older data after newer (N7).

### Implementation

- [X] T006 [US1] `rust/crates/musaic-db/src/review.rs` (new) and `pub mod review;` in `rust/crates/musaic-db/src/lib.rs`: `read(conn, library_path, now)` in one read transaction: open, not ignored findings joined to their album row; the requests of the current epoch in the states of `desktop_items` with `group_id`, `batch_id` and the stored result's outcome; pending approvals with `expires_at > now`; the last run per check. Joins, no query per album. Each part returns its own result, so one failure does not lose the others. Unit tests in the file for the joins and the folder filter.
- [X] T007 [P] [US1] `rust/crates/musaic-checks/src/base.rs`, `rust/crates/musaic-checks/src/checks/inconsistent_artist_sort.rs`, `rust/crates/musaic-checks/src/checks/multi_disc_layout.rs`: failing unit tests, then a `Check` method with a default that says whether a finding, given its stored detail, concerns several albums, and lists its members for labels (N2). A test in `rust/crates/musaic-checks/src/registry.rs` walks every registered check so a new one is classified deliberately.
- [X] T008 [US1] `rust/crates/musaic-app/src/ops/review.rs` (new): types of `data-model.md` and the pure `fold` with unit tests written first: the order failure, question, suggestion, finding by `error`, `warn`, `info`, then registry order, then id; equal input in any order gives equal output; album rows by urgency, then `sort_key`, then id. Titles and artists through `rust/crates/musaic-core/src/album_fields.rs` only (rule 4). No path in any field, no wire word (`ops_boundary`: no `serde_json`, no `Json`; parse the outcome and members below `ops`).
- [X] T009 [US1] `rust/crates/musaic-app/src/ops/review.rs` `snapshot()`, `rust/crates/musaic-app/src/ops/mod.rs` (`pub mod review;`, accessor `review()` in the one-line form `ops_all_groups` parses), `rust/crates/musaic-app/src/app.rs` (the revision behind its lock, N7), `rust/crates/musaic-app/tests/ops_handle.rs` (the group is reached). No guard, no event.
- [X] T010 Checkpoint: `cargo test -p musaic-app --test ops_review --test ops_all_groups --test ops_boundary --test ops_handle`, `cargo test -p musaic-db`, `cargo test -p musaic-checks`, `cargo test -p musaic-app --lib`, then fmt and clippy for the workspace. Record in `specs/011-one-review-decision/evidence/checks.md`.

## Phase 3: Slice 2 - Route (US2; P1)

**Goal**: `GET /api/review` renders the snapshot.

**Independent test**: `cargo test -p musaic-api --test review_http`.

### Failing tests first

- [X] T011 [P] [US2] `rust/crates/musaic-api/tests/review_http.rs` (new; `tests/common/mod.rs`, `tests/http_world/mod.rs`): 200 with camelCase keys for every field of the snapshot; five albums from eleven findings over HTTP; no field holds a filesystem path; a foreign `Host` or `Origin` is refused, and with a launch gate a request without the cookie is too; two reads change nothing in the database.
- [X] T012 [P] [US2] `rust/crates/musaic-api/tests/inventory.rs`: add `GET /api/review` to `the_extra_route_list_is_exactly_this` with a "Deliberate addition (spec 011)" comment. The goldens stay untouched (N1).

### Implementation

- [X] T013 [US2] `rust/crates/musaic-api/src/render/review.rs` (new, registered in `render/mod.rs`), `rust/crates/musaic-api/src/routes/review.rs` (new, registered in `routes/mod.rs`; parses nothing, one operation, renders), and in `rust/crates/musaic-api/src/lib.rs` the `EXTRA_ROUTES` entry (same position as in T012) and the registration in `routes()` before the SPA fallback.
- [X] T014 [US2] `docs/operations.md`: `review` in the group list; one row for `GET /api/review` (`review.snapshot`, thin adapter, not streamed, default order) at its place in registration order; the totals: 113 → 114 rows, 45 → 46 `EXTRA_ROUTES`, 109 → 110 operation-bearing.
- [X] T015 Checkpoint: `cargo test -p musaic-api --test review_http --test inventory --test operations_inventory --test thin_handlers --test starlette_routing --test browse_reads_only --test deliberate`, `cargo test -p musaic-app --test ops_boundary --test ops_all_groups`, fmt, clippy; `git diff --stat rust/testdata/golden` is empty. Record in `specs/011-one-review-decision/evidence/checks.md`.

## Phase 4: Slice 3 - Hook and counts (US2, US4)

**Goal**: the navigation and the scan sentence read the snapshot. Review's own heading follows in slice 4, so slices 3 and 4 are not released apart.

**Independent test**: `npx vitest run src/hooks/useReviewSnapshot.test.tsx src/lib/reviewEmpty.test.ts src/lib/scanStatus.test.ts src/components/reviewBadge.test.tsx`.

### Failing tests first

- [X] T016 [US2] `frontend/src/lib/reviewSnapshot.ts` (new: the types of the wire shape) and `frontend/src/test/reviewSnapshot.ts` (new: a builder that derives counts from the rows it is given, and the shared "eight albums, eleven findings on five" data, three of them without a cover).
- [X] T017 [P] [US2] `frontend/src/hooks/useReviewSnapshot.test.tsx` (new): a lower `revision` than the one held is dropped, an equal or higher one taken; answers arriving twice or in reverse leave the same five rows; after the stream reopens a restarted app's lower number is accepted (N7); a failed read keeps the last snapshot as stale and reports `review` as incomplete; a first read that fails is unavailable, not zero.
- [X] T018 [P] [US2] `frontend/src/hooks/useLibraryEventsStream.test.tsx`: `["review"]` is refreshed by each event of research D4 and N9, and not by `TrackFingerprinted` or `AlbumCoverChanged`, whose findings follow with `ChecksRerunFinished`; an event that arrives while a read is in flight causes a later read (N8). Keep the existing cases green, "leaves the album caches alone" included.
- [X] T019 [P] [US2] `frontend/src/hooks/useChecksStream.test.tsx` (new): a `state` frame (run start and end, ignore, unignore) refreshes `["review"]`; a `sweep` frame does not.
- [X] T020 [P] [US4] `frontend/src/lib/reviewEmpty.test.ts` (new): the states in order (filter matches nothing, working, incomplete, all clear), each pair of conditions together, and N16: requests with zero albums, and all matching rows skipped, are never all clear. All clear needs: nothing incomplete, no `checks_failed`, no scan, no sweep running or waiting, no check running, no research queued or held.
- [X] T021 [P] [US2] `frontend/src/components/reviewBadge.test.tsx` (new): with five albums and eleven findings the navigation says 5 and is named "5 albums"; with only a request it shows that something waits, named "1 request"; with an incomplete part "5+"; unknown is "?"; nothing on a complete zero. Update the assertions on the entry in `frontend/src/components/chromeControls.test.tsx` and `frontend/src/components/sidebarActive.test.tsx` to seed the snapshot.
- [X] T022 [P] [US2] `frontend/src/lib/scanStatus.test.ts` and `frontend/src/components/ScanStatus.test.tsx`: "5 albums need a look", "At least 5 albums…", "1 request…" with zero albums; nothing-found only under the conditions of T020 and only with a snapshot read after the checks that followed the scan reported.

### Implementation

- [X] T023 [US2] `frontend/src/lib/api.ts` (`getReview`), `frontend/src/hooks/useReviewSnapshot.ts` (new: `["review"]`, `staleTime: Infinity` with its reason, the revision guard and its reset).
- [X] T024 [US2] `frontend/src/hooks/useLibraryEventsStream.ts` and `frontend/src/hooks/useChecksStream.ts`: the invalidations of T018 and T019, the reset on `open`, and both header comments. No mutation handler changes.
- [X] T025 [US4] `frontend/src/lib/reviewEmpty.ts` (new): one pure function over the snapshot and what runs (`lib/scanActivity.ts`, `hooks/useCheckSweepStatus.ts`, the checks' last run).
- [X] T026 [US2] `frontend/src/components/Sidebar.tsx`: the badge from the snapshot. The "Jobs to review" collection filter keeps its own labelled numbers (`lib/filters.ts`); correct the comments there and in `Sidebar.tsx` that call it part of Review's count.
- [X] T027 [US2] `frontend/src/lib/scanStatus.ts` and `frontend/src/components/ScanStatus.tsx`: the sentence and its all-clear through `reviewEmpty`.
- [X] T028 [US2] Tests that render these without a snapshot: `frontend/src/pages/review.test.tsx` (badge assertions only; the page still lists items), `frontend/src/pages/reviewSources.test.tsx`, `frontend/src/pages/libraryFlow.test.tsx`, `frontend/src/pages/firstRun.test.tsx`, `frontend/src/test/noProviderWording.test.tsx`, `frontend/src/test/libraryHarness.tsx`: answer `/api/review` or seed `["review"]`. Weaken no assertion; list any that had to change its meaning in `specs/011-one-review-decision/evidence/checks.md`.
- [X] T029 Checkpoint: the independent test above, `npx vitest run src/hooks src/lib src/components/chromeControls.test.tsx src/components/ScanStatus.test.tsx src/pages`, then lint, both typechecks and the build. Record in `specs/011-one-review-decision/evidence/checks.md`.

## Phase 5: Slice 4 - Album rows (US1, US2, US3, US4)

**Goal**: Review lists albums; waiting work is in Activity. The 50-row cap stays until slice 5.

**Independent test**: `npx vitest run src/pages/reviewRows.test.tsx src/pages/review.test.tsx src/components/activityPanel.test.tsx`.

### Failing tests first

- [X] T030 [US1] `frontend/src/pages/reviewRows.test.tsx` (new): eleven findings on five of eight albums give five rows, each with title, a summary by kind that adds up, and exactly one next action; the next action per `next.kind` (N11); opening a row lists every item with today's controls, one row open at a time; a specialist finding opens the same dialog as today; a group row names its members and counts once, and no member's row repeats it; a Missing album's row per N17; permission requests come first, in rows of their own.
- [X] T031 [US2] `frontend/src/pages/reviewRows.test.tsx`: the heading says five albums; filtered to missing covers it says "3 of 5 albums" with the filter's name and shows three rows, matching items first; each number in the rail is labelled with its unit; an incomplete part gives "at least" everywhere and is named; "1 request" beside zero albums; duplicate and out-of-order snapshots leave five rows in the same order with the same DOM nodes; the bulk confirmation still states and confirms findings.
- [X] T032 [US3] `frontend/src/pages/reviewRows.test.tsx`: a waiting-only album is absent; with an unrelated finding it is present for the finding and says research is in progress; a cancelled request does not list its album; a returned result updates or adds the row, is announced once, and leaves `document.activeElement` and `scrollTop` as they were; each request appears in one place on the page (SC-003).
- [X] T033 [US1] `frontend/src/pages/reviewRows.test.tsx`: with a recording `fetch`, drawing the page makes no `GET /api/research/groups/…` and no request per album (FR-035); expanding a row makes one per request group in it; an item absent from the capped findings list is read on expansion (N10).
- [X] T034 [P] [US3] `frontend/src/components/activityPanel.test.tsx`: Activity lists queued and held requests, batched ones included, with holder, last heard from, lease and "Waiting for an assistant"; cancelled ones as cancelled, never failed, with "Send to assistant again"; a batch opens to its items; an old failed record keeps its transcript and Remove (N13, N14); a list that fails to load says so; closing returns focus to where the panel was opened from, from Library and from Review. Move the cases of `frontend/src/components/DelegatedWork.test.tsx` here, so none is lost.
- [X] T035 [P] [US1] `frontend/src/components/ResearchGroup.test.tsx`: accepts a group id with its album and no job card (N12); fetches only when mounted by an expanded row; for a Missing album offers no Preview, Apply or Send again and says why, and keeps Discard and Cancel (FR-008). Enter in a text field sends nothing.
  - Note: the component has no text field, so there is no Enter case to drive.
- [X] T036 [P] [US6] `frontend/src/lib/reviewScope.test.ts` and `frontend/src/lib/reviewLinks.test.ts`: the scope over snapshot rows: `finding=`, `job=` (group id, and work id for a batched request) and `album=` find the row that holds them; a link to an album in the library with nothing open is not stale; nothing is stale while the snapshot loads or is incomplete; `bulkOffer` cases unchanged; `reviewUrl` accepts `kind: "approvals"`, and an album link carries `from=review` with `finding` or `job`.
- [X] T037 [US4] `frontend/src/pages/reviewSources.test.tsx`: failed first read, failed refresh with a kept snapshot, retry, an `incomplete` part and a failed check, each with its text; the all-clear only in the fourth situation of spec User Story 4.
- [X] T038 [US1] `frontend/src/pages/review.test.tsx`: replace item-count and row-key assertions by album-row ones and keep every scenario: filters, old links and redirects, stale links, bulk scope, Clear failed, ignored findings with Restore, Back, linked finding and request. Drop only what moved to Activity (T034), and name each dropped case in `specs/011-one-review-decision/evidence/checks.md`.

### Implementation

- [X] T039 [US6] `frontend/src/lib/reviewScope.ts` and `frontend/src/lib/reviewLinks.ts`: per T036. `reviewViewName` names the approvals view too.
- [X] T040 [US1] `frontend/src/components/ResearchGroup.tsx`: per T035; the two uses in `frontend/src/components/DetailSheet/index.tsx` and the one in `frontend/src/components/JobRow.tsx` behave as before for a present album.
- [X] T041 [US1] `frontend/src/components/ReviewAlbumRow.tsx` (new): summary with the checks' own names, notes, next action, "More", items grouped so a request group renders once, `FindingRow` and `ResearchGroup` for the items; a stable `data-review-row` id and today's `data-review-item` on each item.
- [X] T042 [P] [US1] `frontend/src/components/ReviewGroupRow.tsx` (new): the finding's headline, its members as labels with links to the albums, today's Resolve and Ignore.
- [X] T043 [US3] `frontend/src/components/ActivityPanel.tsx`, `frontend/src/hooks/useActivity.ts`, `frontend/src/components/ResearchBatch.tsx`: per T034. Links that said "See in Review" for a waiting or cancelled request go. Delete `frontend/src/components/DelegatedWork.tsx` and `frontend/src/components/DelegatedWork.test.tsx` once nothing uses them.
- [X] T044 [US1] `frontend/src/pages/Review.tsx`: rows, heading, rail and empty states from the snapshot and `reviewEmpty`; one `useFindings()` for controls (N10); `<DelegatedWork/>` removed; a link to a waiting or cancelled request opens Activity at it; a returned suggestion is announced politely; the ignored view, Clear failed and the bulk offer unchanged. Update the header comment.
- [X] T045 [US1] Remove `frontend/src/hooks/useReview.ts` and `frontend/src/hooks/useReview.test.ts`; move `SourceState`, `SourceStatus`, `sourceStateOf` and `FINDINGS_LIST_LIMIT` to `frontend/src/lib/sourceState.ts` (new) with their tests, and update `frontend/src/components/SourceNotice.tsx`, `frontend/src/lib/reviewScope.ts`, `frontend/src/hooks/useJobs.test.tsx` and `frontend/src/lib/filters.ts` (N15).
- [X] T046 Checkpoint: the independent test above, then `npx vitest run src/pages src/components src/lib src/hooks`, lint, both typechecks, build. Check SC-010 by hand against the diff: each action of the old rows is reachable in at most two steps, or is in Activity. Record in `specs/011-one-review-decision/evidence/checks.md`.

## Phase 6: Slice 5 - Pass and focus (US1, US5, US6)

**Goal**: going through Review by keyboard, in any size of library.

**Independent test**: `npx vitest run src/lib/reviewPass.test.ts src/lib/virtualRange.test.ts src/pages/reviewPass.test.tsx src/pages/reviewLarge.test.tsx`.

### Failing tests first

- [X] T047 [P] [US5] `frontend/src/lib/reviewPass.test.ts` (new): skipped ids are held in memory only and cleared on leaving Review; a renamed or merged album keeps its place under the new id; nothing is written to storage.
- [X] T048 [P] [US1] `frontend/src/lib/virtualRange.test.ts`: one expanded row of a measured height at any index: drawn range, spacers, total height, reveal; with none expanded every existing case gives the same numbers (N18).
- [X] T049 [US5] `frontend/src/pages/reviewPass.test.tsx` (new): Skip removes the row, moves focus to the next, sends nothing and leaves the navigation's number alone; "Show skipped (n)" shows only skipped rows that match the filter and brings them back; ignoring one of two findings keeps the row and changes its summary, the last one removes it, Restore returns it; Discard touches only its suggestion and Cancel only its request; the four are named distinctly.
- [X] T050 [US6] `frontend/src/pages/reviewPass.test.tsx`: a focused row that leaves (resolved elsewhere, renamed away, merged) hands focus to the next row, else the heading, with one status message saying why; a renamed album keeps focus; a refresh never moves focus or scroll; a linked finding or request expands its row, is focused and announced once, also when its row is far outside the drawn range; Back from an album restores focus and position; after "All clear" focus is on the heading, never on `<body>`.
- [X] T051 [P] [US6] `frontend/src/components/approvalRow.test.tsx`: Approve and Deny go at the moment the request expires (fake clock, not the 30-second tick), the row says so, and focus is not lost.
- [X] T052 [P] [US1] `frontend/src/pages/albumPanel.test.tsx` and `frontend/src/components/DetailSheet/missingAlbum.test.tsx`: with `from=review`, or a named `finding` or `job`, the inspector opens with its requests and findings first and their heading (or the named item) focused; from Library, tracks first as today; a Missing album opens at its notice; opening sends nothing beyond today's reads; `from` and `job` do not survive closing into the Library's address.
- [X] T053 [US1] `frontend/src/pages/reviewLarge.test.tsx` (new; fake layout of `frontend/src/test/layout.ts`): 10,000 albums with 3,000 rows and with 300 draw the same number of rows; scrolling to the end and back makes no request; the last row can be reached by keyboard; one expanded row leaves no gap or overlap; a filter returns to the top.

### Implementation

- [X] T054 [US5] `frontend/src/lib/reviewPass.ts` (new) and the rename note to it from `frontend/src/hooks/useLibraryEventsStream.ts` (its test gains the case).
- [X] T055 [US1] `frontend/src/lib/virtualRange.ts` and `frontend/src/lib/listGeometry.ts` (header comment: Review reads layout here too): per T048.
- [X] T056 [US1] `frontend/src/pages/Review.tsx` and `frontend/src/components/ReviewAlbumRow.tsx`, `frontend/src/components/ReviewGroupRow.tsx`: the drawn window, one collapsed height for all rows (a line that may be empty is reserved), the focused row kept drawn, list position and size for assistive technology; `SECTION_ROW_LIMIT` and "Show all" go, and an old `all=1` is accepted and ignored.
  - Note: the window is `hooks/useRowWindow.ts` (spacers between the drawn rows), and permission requests are a short list of their own above it, not windowed.
- [X] T057 [US5] `frontend/src/pages/Review.tsx` and `frontend/src/components/ReviewAlbumRow.tsx`: Skip, "Show skipped", focus when a row leaves, links to items through the drawn window, Back keyed by row id.
- [X] T058 [P] [US6] `frontend/src/components/ApprovalRow.tsx`: a timer set to the expiry itself.
- [X] T059 [P] [US1] `frontend/src/components/DetailSheet/index.tsx`, `frontend/src/components/DetailSheet/FindingsSection.tsx`, `frontend/src/pages/Library.tsx`, `frontend/src/lib/libraryLinks.ts`: decision first per T052.
- [X] T060 [US1] `frontend/src/pages/review.test.tsx` ("long lists" becomes the drawn window) and `frontend/src/pages/libraryFlow.test.tsx` (Back to a Review row).
- [X] T061 Checkpoint: the independent test above, `npx vitest run src/pages/library src/components/virtualAlbums.test.tsx` (the Library is unchanged), `npx vitest run src/lib/commands.test.tsx src/hooks/useGlobalShortcuts.test.tsx` (menu commands, FR-032), then the full gate of T002. Record in `specs/011-one-review-decision/evidence/checks.md`.

## Phase 7: Slice 6 - Docs and evidence

- [X] T062 [P] `CLAUDE.md`: crate map (`musaic-db`: `review.rs`; `musaic-app`: the `review` group in the list of `ops` modules; `musaic-checks` if T007 changed what "Adding a health check" must say: classify a check whose findings concern several albums); rule 5: Review, the navigation and the scan sentence read `["review"]`, which events alone refresh, never reusing a read in flight, and why; the Library list passage: Review draws a window too; the sentence "The Review UI refreshes on the `work` event family".
- [X] T063 [P] `docs/desktop.md` ("Review groups the results by album request" and the keyboard passage), `docs/agents.md` ("Request research and review a result", "Fix all and batches", and "**Review, Delegated work**"), `docs/mcp.md` ("Review shows **Delegated work**"): what is in Review and what is in Activity now. In `docs/operations.md` check the row of `GET /api/research/work` and the reason in `EXTRA_ROUTES` ("for Review") against what uses it now.
- [X] T064 [P] `CHANGELOG.md`, Unreleased: Added (Skip for now) and Changed (one row per album with one next action; the same number in the navigation, after a scan and in Review; waiting research in Activity; four empty states; decision first from Review). What the collector notices, no internals.
- [X] T065 [P] `scripts/mac-checks/40-spec-011-one-review-decision.sh`, in the manner of `scripts/mac-checks/30-spec-010-virtualized-list.sh`, skipped with a `note` when this spec's quickstart is absent. `manual`, each with its own id: VoiceOver reads a row with its album, summary, next action and position, says "expanded", and speaks the status messages (skip, a row that left, a returned suggestion) once; the badge is read as albums or requests; Tab and Option+Tab through rows past the drawn range with keyboard navigation on and off; Show Review and Show Activity from the menu bar in the packaged window, focus back after Activity closes; enlarged text at 720 × 480 and 1280 × 860. Check with `bash -n` and `scripts/validate_on_mac.sh --list`.
- [X] T066 Real app, per `specs/011-one-review-decision/quickstart.md`, on a copy of the synthetic library, a scratch config dir, memory secrets and no network, keyboard only, at **1280 × 860** and again at **720 × 480**, with the text enlarged: all its steps, plus visible focus at every step, status messages read from the accessibility tree, an expired permission request if one can be made, and old links (`/attention`, `/health/<check>`, `/jobs`). Correct `quickstart.md` where a file name or step changed.
  - Note: an expired permission request could not be made (no assistant paired) and the all-clear state cannot be reached offline; see `evidence/checks.md`.
- [X] T067 Scale: with `scripts/bench/gen_bench_library.py` (10,000 albums, output under `work/` or the temp dir) and about 3,000 of them needing attention, time `GET /api/review` in a release build, and count drawn rows and requests while scrolling Review to the end and back. The plan expects well under a second; if it is not, say so and fix or report it. Not a timed test in the suite.
- [X] T068 `specs/011-one-review-decision/evidence/checks.md`: commands with counts, what T066 and T067 showed with platform and webview, FR-039's eight cases each with its test's name, and everything not verified (FR-040), the Mac checks by id. No screenshots, tokens, user names or home paths.
- [X] T069 File the deferred work in `get2knowio/musaic`, one issue each, after searching the open issues so nothing is filed twice; public-text rule. From `plan.md` "Deferred": an agent tool for the snapshot; edition conflicts as their own level of urgency; albums a check could not evaluate reported in `incomplete`; persisting skipped rows. An existing issue about windowing Review is commented on or narrowed, not duplicated. Record the numbers in `specs/011-one-review-decision/evidence/checks.md`.
  - Note: issues 432, 433, 434, 435, 436, 437, and a comment on 421.
- [X] T070 Clean up: scratch config dirs, the generated library, programs you started. `git status` shows only intended files.
- [X] T071 Final checkpoint: the full gate of T002; by name `ops_review`, `ops_boundary`, `ops_all_groups`, `thin_handlers`, `operations_inventory`, `inventory`, `stream_equivalence`; `cargo run -p musaic-cli -- catalog --check`; `rust/testdata/golden/`, `frontend/package.json` and `rust/Cargo.lock` unchanged; no `invalidateQueries` added outside the two stream hooks. Record in `specs/011-one-review-decision/evidence/checks.md`.
  - Note: `refreshReview` in `useReviewSnapshot.ts` also calls `invalidateQueries`, on behalf of the two stream hooks only (see T067).

## Dependencies

- Slices are done in order; T001 and T002 come first. Slices 3 and 4 are not released apart (the navigation counts albums while the page still lists items).
- Slice 1: T003 to T005 share a file, in order; T006 and T007 before T008; T008 before T009.
- Slice 2: T011 and T012 before T013; T014 after T013.
- Slice 3: T016 before T017 to T022; T023 before T024; T025 before T027; T028 after T026 and T027.
- Slice 4: T030 to T033 share a file; T039 and T040 before T041; T041 to T043 before T044; T045 after T044.
- Slice 5: T049 and T050 share a file; T054 and T055 before T056; T056 before T057; T060 last before the checkpoint.
- Slice 6: T066 and T067 before T068; T069 before T068 is closed; T070 after T067; T071 last.

| Story | Tasks | Priority |
| --- | --- | --- |
| US1 | T003, T005 to T009, T030, T033, T035, T038, T040 to T042, T044, T045, T048, T052, T053, T055, T056, T059, T060 | P1 |
| US2 | T004, T011 to T014, T016 to T019, T021 to T024, T026 to T028, T031 | P1 |
| US3 | T032, T034, T043 | P2 |
| US4 | T020, T025, T037 | P2 |
| US5 | T047, T049, T054, T057 | P2 |
| US6 | T036, T039, T050, T051, T058 | P3 |
| All | T001, T002, T010, T015, T029, T046, T061 to T071 | - |

### Parallel examples

- Slice 1: T007 beside T006. Slice 2: T011, T012.
- Slice 3: T017 to T022 together, after T016.
- Slice 4: T034, T035, T036 beside T030; T042 beside T041.
- Slice 5: T047, T048, T051, T052 together; T058, T059 beside T056.
- Slice 6: T062 to T065.

## Implementation strategy

The smallest version worth merging is slices 1 to 4 (both P1 stories, waiting work and the empty states). Slice 5 completes the pass, focus and scale; slice 6 the evidence the specification requires. The branch is merged as a whole. Never leave a slice with a red gate.

## Requirement coverage

| Requirement | Tests or evidence | Implementation |
| --- | --- | --- |
| FR-001, FR-002 | T003, T004, T005, T017, T030, T031 | T006, T008, T023, T044 |
| FR-003, FR-004 | T003, T005, T008, T030 | T008, T041 |
| FR-005 | T030, T046 | T041 |
| FR-006 | T003, T005, T007, T030 | T007, T008, T042 |
| FR-007 | T030, T051 | T044, T058 |
| FR-008 | T004, T030, T035 | T008, T040, T041 |
| FR-009 | T052 | T059 |
| FR-010 | T032 | T043, T044 |
| FR-011, FR-012 | T003, T004, T021, T022, T031 | T008, T026, T027, T044 |
| FR-013, FR-014 | T031 | T044 |
| FR-015 | T005, T017, T021, T031, T037 | T006, T023, T044 |
| FR-016 | T031, T036, T038 | none (unchanged, pinned) |
| FR-017, FR-018, FR-019 | T003, T032, T034 | T008, T041, T043 |
| FR-020 | T034, T065 | T043 |
| FR-021 | T032, T050 | T044 |
| FR-022, FR-023 | T004, T020, T022, T037 | T025, T027, T044 |
| FR-024 | T047, T049 | T054, T057 |
| FR-025 | T004, T049 | T041, T044 |
| FR-026, FR-027, FR-028 | T049 | T040, T057 |
| FR-029, FR-030 | T036, T038, T050 | T039, T044, T057 |
| FR-031 | T030, T035 | none (unchanged, pinned) |
| FR-032 | T061, T065 | none (unchanged) |
| FR-033, FR-034 | T050, T060 | T057 |
| FR-035 | T033, T053 | T040, T044 |
| FR-036 | T048, T053, T067 | T055, T056 |
| FR-037 | T018, T019, T071 | T024 |
| FR-038 | T038, T046 | none (unchanged) |
| FR-039 | five rows: T003, T030; duplicate and out of order: T017, T031; filter to three: T031; failed source: T005, T031; waiting only: T003, T032; unrelated finding: T003, T032; returned result: T032; requests with zero albums: T004, T021, T031 | - |
| FR-040 | T066, T068 | - |

| Success criterion | Tests or evidence |
| --- | --- |
| SC-001 | T003, T021, T022, T030, T031, T066 |
| SC-002 | T017, T031 |
| SC-003 | T005, T032 |
| SC-004 | T031 |
| SC-005 | T020, T031, T037 |
| SC-006 | T003, T032, T034 |
| SC-007 | T032, T050 |
| SC-008 | T053, T067 |
| SC-009 | T036, T038, T050 |
| SC-010 | T030, T046 |
