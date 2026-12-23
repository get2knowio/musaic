# Implementation Plan: One Review decision per album

**Branch**: `011-one-review-decision` | **Date**: 2026-12-23 | **Spec**: [spec.md](spec.md)
**Input**: Feature specification from `specs/011-one-review-decision/spec.md`

## Summary

Review becomes a list of albums. A new read operation, `review.snapshot`, folds open
findings, research requests and pending permission requests into one row per album (plus
group rows for findings about several albums) with one next action and the counts, all
from one read. `GET /api/review` renders it. The Review page, the sidebar number and the
scan sentence read that one answer. The page draws rows a window at a time, fetches a
request's details only when it is expanded, keeps every existing item action inside the
row, and tells four empty states apart. Waiting work stays out of Review and in Activity.

No table changes, no new mutation, no change to bulk actions, dialogs or approvals.

## Owner decisions

None blocks the work. Six clarifications were decided without the owner (spec,
Clarifications); the two most likely to be overruled are that a cluster finding is one
group row of its own, and that a Missing album is counted and shown with "open the album"
as its action.

## Findings from the code

See [research.md](research.md), "What exists". The ones that shape the plan:

- Counts and rows come from four queries with different caps; one of them can fail
  unnoticed.
- A request is shown twice on the page and each delegated row fetches its group on render.
- Review is not windowed.
- The scan sentence and Review's empty state use different all-clear conditions.

## Technical Context

**Language/Version**: Rust 1.99.1 (edition 2024); TypeScript, React
**Primary Dependencies**: axum, rusqlite (existing); TanStack Query, react-router (existing). No new dependency.
**Storage**: SQLite `library.db`, schema v24, unchanged
**Testing**: `cargo test` (ops tests, boundary tests, golden route list); vitest (jsdom)
**Target Platform**: desktop (macOS, Windows, Linux) and the standalone API server
**Project Type**: desktop app: Rust backend + web UI
**Performance Goals**: the snapshot for 10,000 albums with 3,000 actionable in well under a second on the bench machine; Review draws a bounded number of rows
**Constraints**: read-only operation; refresh by events only; no per-row request on draw
**Scale/Scope**: one operation, one route, one hook, the Review page, sidebar, scan sentence, inspector entry point

## Constitution Check

| Principle | Status |
| --- | --- |
| I. The Library Is the User's | Pass. Read-only; Missing albums get no fix or research from a row (FR-008). |
| II. Local-First, Secure by Default | Pass. One more loopback `GET` behind the same Host/Origin check and launch cookie; returns no path. |
| III. One Operations Surface, Events for Fan-Out | Pass. Folding is an operation (rule 7); the route parses nothing, calls it, renders; the UI refreshes from events (rules 1, 5). |
| IV. Derive From Current State | Pass. Rows are derived on each read; group membership from stored detail is used for labels only, the dialogs re-derive (rule 2). |
| V. Test-Backed, Deterministic Changes | Pass. Ops tests and UI tests first; the order is a pure function of the data. |
| VI. Plain, Accessible Interface | Pass. Keyboard, focus and status-message contract in `contracts/review-page.md`; checked in the app at two sizes. |

Re-checked after design: no violation, nothing in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/011-one-review-decision/
├── spec.md, plan.md, research.md, data-model.md, quickstart.md
├── contracts/review-snapshot.md, contracts/review-page.md
├── checklists/requirements.md
├── tasks.md            (speckit-tasks)
└── evidence/           (checks run, what was seen in the app)
```

### Source Code (repository root)

```text
rust/crates/musaic-db/src/review.rs            new: the reads of one snapshot, in one read transaction
rust/crates/musaic-app/src/ops/review.rs       new: group `review`, `snapshot()`, the pure fold and order
rust/crates/musaic-app/src/ops/mod.rs          register the group
rust/crates/musaic-app/tests/ops_review.rs     new: the twelve guarantees of the contract
rust/crates/musaic-api/src/routes/review.rs    new: GET /api/review (thin)
rust/crates/musaic-api/src/render/             the snapshot's wire shape
rust/crates/musaic-api/src/lib.rs (EXTRA_ROUTES), tests/inventory.rs   the new extra route; the goldens do not change
docs/operations.md                             group list, one row, totals

frontend/src/lib/reviewSnapshot.ts             types, fetch
frontend/src/hooks/useReviewSnapshot.ts        query ["review"], staleTime Infinity, revision guard
frontend/src/hooks/useLibraryEventsStream.ts   invalidation entries
frontend/src/hooks/useChecksStream.ts          invalidation entries
frontend/src/lib/reviewEmpty.ts                the four empty states, shared with the scan sentence
frontend/src/lib/reviewPass.ts                 skipped rows of the visit
frontend/src/pages/Review.tsx                  album rows, group rows, heading, filters, empty states
frontend/src/components/ReviewAlbumRow.tsx     new: row, summary, next action, expansion
frontend/src/components/ReviewGroupRow.tsx     new
frontend/src/components/ResearchGroup.tsx      fetch on expansion; Missing check
frontend/src/components/Sidebar.tsx            the number of albums
frontend/src/lib/scanStatus.ts                 the sentence and its all-clear
frontend/src/lib/reviewScope.ts, reviewLinks.ts  scope over album rows; `kind=approvals`; `from=review`
frontend/src/components/DetailSheet/           decision first when opened from Review
frontend/src/hooks/useReview.ts                removed; its shared helpers move to lib/sourceState.ts
frontend/src/components/ActivityPanel.tsx      gains what only <DelegatedWork/> showed (holder, waiting, cancelled with Send again, batches) and old failed records
docs/agents.md, docs/mcp.md                    where they describe Review's delegated work
scripts/mac-checks/40-spec-011-one-review-decision.sh
CLAUDE.md, docs/desktop.md, CHANGELOG.md
```

## Design

### The fold (`ops/review.rs`)

`musaic-db::review::read(conn)` returns, from one read transaction: open, not ignored
findings joined to their album row (title fields, `missing_since`); the desktop request
rows of the current epoch with whether their result asks a question; pending approvals;
the last run of each check. The operation passes these to a pure `fold` that builds the
snapshot of `data-model.md` and is unit-tested without a database. `fold` knows the check
registry order and the set of group checks (taken from the checks' metadata, not a list of
names in the operation, if the registry can say so; otherwise a constant beside the
registry with a test that every check is classified).

The operation takes no guard and publishes nothing. `revision` is an `AtomicU64` on the
app.

### The route

`routes/review.rs`: `GET /api/review` → `app.ops().review().snapshot()` → render. A row in
`docs/operations.md`; `EXTRA_ROUTES` and the pinned list in `tests/inventory.rs` gain the
route. The golden route files are the earlier app's inventory and do not change.

### The hook and refresh

`useReviewSnapshot` holds `["review"]`. A response with a lower `revision` than the held
one is discarded. Invalidation is added to the two existing stream hooks (D4); nothing
else invalidates. The sidebar, the scan sentence and the page all read this hook, so they
cannot disagree.

Sources of incompleteness shown to the collector: the query failed or is stale
(`incomplete: ["review"]` on the client side), or the snapshot's own `incomplete` and
`checks_failed`.

### The page

`contracts/review-page.md`. Structure:

- `Review.tsx` keeps URL handling, scope (`reviewScope` now over album rows, group rows
  and items), the filter rail, the bulk offer and the stale-link message.
- A filter keeps an album row when any of its items matches; the row then shows the
  matching items first. `finding=` / `job=` find the row holding the item.
- `ReviewAlbumRow` renders the summary, the next action by mapping `next.kind` to the
  existing control, the expansion, Skip.
- The list is windowed with `lib/virtualRange.ts`; the collapsed row height is read in
  `lib/listGeometry.ts`; one expanded row at a time is measured.
- `<DelegatedWork/>` leaves the Review page; its request rendering is reused inside the
  expanded row. Activity keeps its own lists, and shows cancelled requests.
- Empty states and the scan sentence call `reviewEmpty(snapshot, activity)`.

### Decision first

`reviewLinks.ts` builds `/library/<id>?from=review`; the inspector, given `from=review` or
a named finding/request, opens with its findings-and-requests section first and focuses
its heading; otherwise unchanged. Back returns to the row (existing mechanism, keyed by
row id instead of item key).

### What stays

`FindingFixButton`, the four Resolve dialogs, `HintDialog`, `BulkQuickFixDialog`, the
approval row, `reviewRedirects.tsx`, the commands and the menu.

### Amendments from the code (2026-12-23)

Found while the tasks were written; `tasks.md` notes N1 to N18 give the detail and win
over any sentence above or in `research.md` that says otherwise.

- A group row is a finding that names more than one album, or none. A multi-disc finding
  about one folder is an item of its album. A group stays while any member has a row.
- "Current library" for findings is the album's folder being the configured one; the bulk
  action keeps its own finding count.
- Severities are `error`, `warn`, `info`. A result with no proposal, or no match, ranks as
  a returned suggestion; only a result that asks for input ranks as a question.
- `revision` and the read share one lock; the UI forgets its held number when the event
  stream reopens. `["review"]` follows a read in flight with one more, and more events refresh it
  than D4 lists (all tag changes, bulk batches, settings, reconnect).
- The page keeps the findings list for controls only. The next action of a request
  expands its row, where today's controls are; details load then.
- What only `<DelegatedWork/>` showed moves to Activity in the same slice, with old failed
  records that no request names.
- Empty states gain two cases: requests with zero albums, and every matching row skipped.
- In Review a Missing album's items are listed without fix, Preview, Apply or Send again;
  Ignore, Discard and Cancel stay.
- `lib/virtualRange.ts` is extended for one expanded row without changing Library's results.

## Slices

Each leaves the workspace green.

1. **Snapshot operation**: `musaic-db::review`, `ops::review` with `fold`, `ops_review.rs`
   (the twelve guarantees, written first), group registered, `ops_all_groups` satisfied.
2. **Route**: `GET /api/review`, render, inventory row, golden route list, HTTP test.
3. **Hook and counts**: `useReviewSnapshot`, invalidation entries, sidebar number, scan
   sentence, shared empty-state function; tests first (five albums from eleven findings;
   lower bound; requests with zero albums).
4. **Album rows**: the page on the snapshot, rows and group rows, expansion with existing
   controls, filters and scope, no duplicate request list, details on expansion; tests
   first (filter to three; waiting-only; unrelated finding; returned result keeps focus;
   duplicate and out-of-order answers).
5. **Pass and focus**: Skip, Show skipped, focus when a row leaves, links to items,
   Back, decision first in the inspector, windowed list, 10,000-album test of rows drawn
   and requests made.
6. **Docs and evidence**: CLAUDE.md (crate map, rule 5 note on `["review"]`), `docs/`,
   CHANGELOG, mac checks, the app checked at both sizes, evidence written.

## Testing approach

- Operation: `ops_review.rs` on a temp database seeded through the existing test helpers;
  `fold` unit tests for order and determinism.
- Boundary: `ops_boundary`, `thin_handlers`, `operations_inventory`, `ops_all_groups`,
  golden route list.
- UI: a fixture builder for snapshots in `frontend/src/test/`; page tests replace the
  item-count assertions of `review.test.tsx` with album-row ones, keeping every scenario
  it covers (old links, stale links, bulk scope, Back, ignored); a request counter proves
  no per-row fetch.
- App: quickstart steps at 720 × 480 and 1280 × 860 by keyboard with enlarged text.

## Deferred (each becomes a GitHub issue during implementation, none an inline TODO)

- An agent tool for the snapshot.
- Edition conflicts as their own level of urgency (a later prompt).
- Reporting albums a check could not evaluate (`could_not_evaluate`) in `incomplete`.
- Persisting skipped rows, if wanted.

## Complexity Tracking

None.
