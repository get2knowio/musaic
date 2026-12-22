# Implementation Plan: Keep cleanup actions inside the visible selection

**Branch**: `008-scoped-cleanup-actions` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/008-scoped-cleanup-actions/spec.md`

## Summary

Review and the album panel offer shortcuts whose real target is wider than the screen, and several of them write files or send work to an assistant without saying so. The plan:

1. **Backend guarantee.** The bulk run (`fixes.quick_fix_all`) takes the number of findings the collector confirmed and refuses when it differs from the check's open findings. The route refuses any query parameter it does not know, so a request that tries to narrow the run is refused instead of silently running the whole check.
2. **Scope in Review.** One pure function decides what the current view is (whole check, narrowed, stale). The bulk action is rendered only for a whole check. Stale links show a message and a reset.
3. **Consequences.** One table states, per check, what a fix writes and whether it can send work. The bulk dialog, the single-fix dialog (now two steps), the artist-sort dialog and the cover dialog read it.
4. **Enter.** Enter in the artist-sort field, the hint field's submit shortcut and the personal-tags picker no longer write. Tests pin that the search field and the cover address field never did.
5. **Links.** Review row titles become links; the album panel links each finding to itself in Review; `finding=` joins the Review address.
6. **Failed-request rows.** Wrapping, keyboard reach and focus on arrival.

No new page, no new check, no schema change, no new event.

## Technical Context

**Language/Version**: Rust 1.99.1 (edition 2024, `unsafe` forbidden); TypeScript with React (versions as pinned in `frontend/package.json`)

**Primary Dependencies**: axum (HTTP face), rusqlite (via `musaic-db`), TanStack Query, React Router, Radix dialogs, Tailwind v4

**Storage**: SQLite (`library.db`), unchanged. No migration; schema stays v24.

**Testing**: `cargo test` (ops tests in `musaic-app/tests`, route and inventory tests in `musaic-api/tests`); Vitest + Testing Library + jsdom with `vi.stubGlobal("fetch", …)` (no msw); the real app through the `run` skill on a scratch config dir, offline

**Target Platform**: desktop (macOS, Windows, Linux) through the Tauri shell; the same UI against `musaic-api` in development

**Project Type**: desktop app: Rust workspace `rust/` plus React UI `frontend/`

**Performance Goals**: no new work on the hot path. The bulk run's count check is the listing it already does.

**Constraints**: layouts from 720 × 480; keyboard-only operation with visible focus; offline tests; UI caches refreshed only by events (rule 5); routes stay thin (rule 7)

**Scale/Scope**: about 12 UI files and their tests; 3 Rust crates (`musaic-services`, `musaic-app`, `musaic-api`); 1 route's contract; 2 docs

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status | How this plan meets it |
| --- | --- | --- |
| I. The Library Is the User's | Pass | The feature removes paths to unintended writes. The bulk run still skips Missing albums; nothing new touches files. |
| II. Local-First, Secure by Default | Pass | No new network call, host, secret or path in a response. The route becomes stricter (unknown parameters refused). |
| III. One Operations Surface, Events for Fan-Out | Pass | The count check lives in the operation and the service, the route only parses the two parameters and renders `OpError`. The inventory row and `docs/operations.md` are updated; an ops test covers the refusal. No new event; `BulkBatchCompleted` is unchanged. |
| IV. Derive From Current State | Pass | The confirmed number is compared with the findings listed at start, so the run acts on current state or not at all. Stale links are reported as stale, never as empty. A view is called stale only once the data that proves it has loaded. |
| V. Test-Backed, Deterministic Changes | Pass | Failing regression tests are written first in every slice. Two existing UI tests that pin the mismatch are rewritten with the reason. Goldens are not edited (see research R2). |
| VI. Plain, Accessible Interface | Pass | Every new step is keyboard-operable with visible focus and announced. "Browsing never starts work" is enforced for Enter and for links. No command is added to the registry. |

Post-design re-check: unchanged, all pass. No entry in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/008-scoped-cleanup-actions/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── bulk-fix-request.md
│   ├── review-address.md
│   └── consequence-statements.md
├── checklists/requirements.md
└── tasks.md                      # written by /speckit-tasks
```

### Source Code (repository root)

```text
rust/crates/
├── musaic-services/src/check_fixes.rs      # quick_fix_all: confirmed count, refusal
├── musaic-services/src/error.rs            # Details: the current open count
├── musaic-app/src/ops/fixes.rs             # quick_fix_all(check_id, BulkRun { research, confirmed }, sink)
├── musaic-app/tests/ops_fixes.rs           # refusal and acceptance; the three-covers evidence test
├── musaic-api/src/routes/fixes.rs          # parse `confirmed`, refuse unknown parameters
├── musaic-api/src/lib.rs                   # .query(&["research", "confirmed"])
├── musaic-api/src/render/                  # the refusal's body (open count)
└── musaic-api/tests/                       # inventory.rs, check_fixes_http.rs, stream_equivalence.rs, quick_fix_no_pause.rs, genre_hint.rs

frontend/src/
├── lib/reviewScope.ts                      # NEW: view scope, bulk offer, stale reasons (pure)
├── lib/fixConsequences.ts                  # NEW: per-check consequence statements (pure)
├── lib/reviewLinks.ts                      # `finding`, findingUrl()
├── lib/findingActions.ts                   # labels that say "apply" when they apply
├── lib/bulkRuns.ts, hooks/useChecks.ts     # send `confirmed`; surface the refusal's count
├── pages/Review.tsx                        # bulk only for a whole check; stale banner; title links; focus
├── pages/Library.tsx                       # `?finding=` focuses the finding in the album panel
├── components/BulkQuickFixDialog.tsx       # scope, effects, delegation; ask again; run in progress
├── components/DetailSheet/HintDialog.tsx   # two steps; shortcut never past the review step
├── components/DetailSheet/FindingsSection.tsx  # per-finding links; no Bulk fix link
├── components/ArtistSortResolveDialog.tsx  # Enter does not apply; confirm lists albums
├── components/DetailSheet/CoverUploadDialog.tsx  # effect statement beside Apply cover
├── components/DetailSheet/MyTagsSection.tsx      # Enter with nothing typed does nothing
├── components/FindingRow.tsx               # album title is a link
├── components/JobRow.tsx, ResearchGroup.tsx  # wrapping, keyboard, highlight and focus
└── (tests beside each file; pages/review.test.tsx)

docs/
├── operations.md                           # row 148 and its notes
└── agents.md                               # the "Fix all" paragraph
```

**Structure Decision**: The existing two-part layout is kept. Scope and consequence logic go into two new pure modules under `frontend/src/lib/` so they can be tested without rendering and so every dialog reads the same statements. No new crate, route or page.

## Design

### Backend: a bulk run starts only for the confirmed number

Contract: [contracts/bulk-fix-request.md](./contracts/bulk-fix-request.md).

- `check_fixes::quick_fix_all` gains `confirmed: usize`. After the unknown-check lookup and the listing it already does, it compares `ids.len()` with `confirmed`. On a difference it returns `OpError::Conflict` with a new `Details::OpenFindings { open: usize }`, before any event, any write and before `BulkBatchCompleted`.
- `ops::fixes::quick_fix_all` takes a small request value (`BulkRun { research: bool, confirmed: usize }`) and passes it down. Guard and order: work guard, unknown check, count, then the run.
- The route reads `research` and `confirmed`. `confirmed` is required and must be a non-negative integer (422 otherwise, as the other path and body integers are). Any other query parameter is a 422 naming it: this is what makes "refused, never widened" (FR-004) hold for a client that sends `album=` or `finding=`. The inventory declaration becomes `["research", "confirmed"]`.
- The refusal is a status (409) with the open count in the body, not a stream item: it happens before the first event. The generic error rendering carries only `detail`, so `render/fixes.rs` renders this refusal with `open`, and `lax.rs` gains a required non-negative integer query parameter and the refusal of undeclared names.
- The Python-recorded goldens call the service function directly; they pass the count they list (a test helper), so no golden file changes.

### UI: what is the view, and may it offer a bulk action

Contract: [contracts/review-address.md](./contracts/review-address.md). Entities: [data-model.md](./data-model.md).

`lib/reviewScope.ts` exports one pure function over the parsed address and the loaded lists. It returns:

- `whole-check`: `check` set, no `album`, no `finding`, no `job`, not the ignored view;
- `narrowed`: anything with `album`, `finding` or `job`;
- `stale`: a named album, check, finding or request that the loaded data does not contain, with the reasons;
- `loading`: a list needed to decide has not loaded. Nothing is called stale while loading (principle IV).

`bulkOffer(scope, check, run)` returns `offer` only for `whole-check` with a bulk label, an exact `open_count > 0`, and a consequence statement for the check. Otherwise `withheld` with a reason that is shown only where it helps (unknown count). Review renders the button from this value and nowhere else. The note "works on all N … not only the M shown here" becomes part of the button's visible label region when the list is capped.

### UI: consequence statements

Contract: [contracts/consequence-statements.md](./contracts/consequence-statements.md).

`lib/fixConsequences.ts` holds, per check: the kinds of file change a fix can make, whether it can delegate, and the sentences used for a single album and for the whole check. A check with no entry has no bulk action and its single-fix shortcut points to the album (FR-018). Dialogs build their text only from this table plus scope and the hint.

### UI: dialogs

- **BulkQuickFixDialog**: body states the check, "every open finding in your library", the number, the file effects and the delegation sentence (present whenever the research option is on). Start sends `confirmed=<n>`. A 409 replaces the number, says the list changed and returns to the unconfirmed state. While `bulkRuns` reports a run in progress the dialog says so and has no Start.
- **HintDialog**: step 1 is the hint; "Continue" (and Cmd/Ctrl+Enter) moves to step 2. Step 2 shows the statement for an empty or typed hint, "Back" and the applying action. Cmd/Ctrl+Enter on step 2 does nothing: the applying action needs an explicit activation. The shortcut ignores `isComposing` and a pending submission. Used the same way for "Request research…" from the album panel, where step 2 says only the request is sent.
- **ArtistSortResolveDialog**: the field is no longer inside a submitting form path. Enter moves focus to "Review change". The review lists the albums written to and how many are outside the view it was opened from (the caller passes the view's album, if any). Confirm writes; advancing to the next finding does not pre-arm anything.
- **CoverUploadDialog**: a sentence beside "Apply cover" (embedded in the album's files, written as the sidecar, replaces an existing cover). A test pins that Enter in the address field sends nothing.
- **MyTagsSection**: Enter with an empty query returns early.
- **FindingFixButton**: a check with no hint step is no longer fixed in one click; it gets the review step or is withheld with a link to the album. The unmounted `RequestResearch` form in `ResearchGroup.tsx`, which sends on Enter, is removed.
- **Descriptions and focus**: the bulk, artist-sort and Clear failed dialogs stop suppressing their accessible descriptions and return focus to their opener.
- **Clear failed**: confirmation states the server's number and that it can include records not listed; no number, no button.

### UI: links and focus

- `reviewLinks.ts`: `finding` joins the address; `findingUrl(finding)` builds `check + album + finding`.
- `FindingRow`: the album title is a router link to `/library/<album>?finding=<id>`; the separate icon link is removed. `Library.tsx` passes `finding` to the album panel, which scrolls its findings section into view and focuses that finding. Review's existing "focus the last-opened row on Back" now targets the title link.
- `FindingsSection`: each finding has "Open in Review" (`findingUrl`). "Bulk fix ↗" is removed. Check labels link with the album.
- Review highlights and focuses the row named by `finding`, lifting the row cap for it as it already does for a highlighted item.
- Stale banner: role `status`, names what no longer exists, one "Reset filters" button that navigates to `/review`.

### UI: failed-request rows

`JobRow` moves from a fixed five-column grid to a layout that wraps below a container width; error and hint wrap (`break-words`) instead of truncating. The row's pointer action is offered as a real button or link inside the row, so the row div needs no key handler. `highlight` is passed through to `ResearchGroup`, whose failed card also shows the request's error and hint in full. A `?job=` row gets focus as well as scroll, announced through the existing live region.

## Slices

Each slice leaves `cargo test --workspace`, clippy, fmt, lint, both typechecks, Vitest and the build green.

| # | Slice | Contains | Stories |
| --- | --- | --- | --- |
| 1 | Confirmed bulk run | Service, operation, route, inventory, render, `Details`, ops and route tests, `docs/operations.md`, `docs/agents.md`; UI sends `confirmed` and handles the 409 minimally (number refreshed) | US2 (3), FR-004, FR-007 |
| 2 | Scope in Review | `reviewScope.ts`, `fixConsequences.ts` (the table: the bulk offer needs it), `finding` parsed from the address, Review renders the bulk action from it, capped-list wording, Clear failed wording, stale banner and reset; rewrite the two pinning tests | US1, US4 (4, 5), FR-001–FR-010, FR-027, FR-028 |
| 3 | Consequence statements | Dialogs read the table: bulk dialog text, run-in-progress state, two-step HintDialog, cover dialog sentence, labels | US2, FR-011–FR-019, FR-036, FR-037 |
| 4 | Enter | Artist-sort dialog, tags picker, composition and pending guards, pinning tests for search and cover address | US3, FR-020–FR-023 |
| 5 | Links | `finding` in link builders, row title links, album panel links, focus on arrival and on return | US4 (1–3), FR-024–FR-026 |
| 6 | Failed-request rows | Wrapping, keyboard, highlight and focus | US5, FR-029–FR-031 |
| 7 | Evidence | The three-covers before/after test, the real-app pass at both sizes with keyboard and enlarged text, the report of what was not verified | SC-001–SC-008 |

Slice 1 comes first because the UI of slices 2 and 3 relies on the refusal. Slices 4, 5 and 6 are independent of each other once 3 is in.

## Testing approach

- **Regression first**: each slice starts with a failing test for the behaviour it changes.
- **Forbidden calls**: UI tests record every `fetch` URL and assert that no `/quick-fix-all` request is sent from a narrowed view, and that Enter sends nothing.
- **Real arguments**: route tests assert the exact query the UI sends (`confirmed`, `research`) and that `album=` is a 422.
- **Evidence test** (`musaic-app/tests/ops_fixes.rs`): a scratch copy of the synthetic library with three real cover-less albums (the public library has one, and recorded answers are private), answered offline with synthetic data through the builder's seams. It snapshots files (hashes), `cover.jpg` sidecars, anchors and research requests, runs a single-finding fix on one album, and asserts the other two are byte-identical; a second case asserts that a refused bulk run changes nothing.
- **Existing tests that change on purpose**: `pages/review.test.tsx` "still states it under a narrower album filter" (it asserts the mismatch) becomes "offers no bulk action under an album filter"; "states the whole library's count and scope" keeps its intent with the new wording. Rust tests that call the route or the operation pass the count (`ops_fixes`, `ops_agent`, `ops_agent_events`, `ops_jobs_batches`, `claim_many_scale`, `golden_check_fixes`, `wired_golden`, `check_fixes_http`, `stream_equivalence`, `quick_fix_no_pause`, `genre_hint`, `deliberate`). Frontend tests that match old words or the old address change too (`quickFixSummary`, `resolveDialogCopy`, `FindingFixButton`, `findingActionLabels`, `requestResearch`).
- **Real app**: the `run` skill with a scratch config dir, memory secrets and `--network offline`, at 720 × 480 and 1280 × 860, keyboard only, with enlarged text.

## Complexity Tracking

No violations.
