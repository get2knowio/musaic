# Research: One Review decision per album

Anchors were read on `main` at `9622bc3` (2026-12-23). `FE` = `frontend/src`, `RS` = `rust/crates`.

## What exists

- Review's data is stitched in the UI from four queries (`FE/hooks/useReview.ts:223-231`):
  findings (`GET /api/checks/findings`, capped at 10,000), job cards (`GET /api/ai/jobs`,
  capped at 200, plus its stream), pending approvals (`GET /api/agent/approvals`) and
  delegated work (`GET /api/research/work`). Rows are flat, keyed `finding:<id>`,
  `job:<id>`, `approval:<id>`; nothing is grouped by album.
- `count` is findings + approvals + cards (`useReview.ts:251`); the sidebar badge and the
  scan sentence use it (`FE/components/Sidebar.tsx:80`, `FE/lib/scanStatus.ts:150`).
- Delegated work is not a tracked source: when it fails to load, items vanish and
  `allClear` can still be true (`useReview.ts:227-229`, `:280`).
- An unbatched request is shown twice on the page: as a job row and in `<DelegatedWork/>`
  (`FE/pages/Review.tsx:809`). Each delegated job row fetches
  `GET /api/research/groups/{id}` on render (`FE/components/ResearchGroup.tsx:267`).
- Review is capped at 50 rows with "Show all" (`Review.tsx:76`), not windowed.
- Scope and stale links: `FE/lib/reviewScope.ts` (`reviewScope`, `bulkOffer`), from spec 008.
- Cluster findings carry one representative `album_id` and their members in `detail`
  (`RS/musaic-checks/src/checks/inconsistent_artist_sort.rs:349`); multi-disc findings use
  an anchor album (`multi_disc_layout.rs:129`).
- A request's states listed for the desktop: queued, claimed, running, awaiting_review,
  failed, cancelled, for the current library epoch
  (`RS/musaic-db/src/delegated_work.rs:267` `desktop_items`).
- Approvals: `RS/musaic-db/src/agent.rs:290` `list_approvals`; expiry 30 min
  (`RS/musaic-app/src/agent/proposal.rs:18`).
- The scan summary's all-clear already requires an idle sweep, no failed last run and
  findings refetched after the checks reported (`FE/lib/scanStatus.ts:46-60`); Review's
  own (`Review.tsx:557`) does not.

## Decisions

### D1. Fold in the app, not in the UI

**Decision**: a new read operation `review.snapshot` (group `review`) builds the rows from
one read transaction; `GET /api/review` renders it. The UI draws what it is given.

**Why**: the prompt asks that counts and actions come from the same snapshot. Four
independently refreshed queries with two different caps cannot give that: the badge can
count a finding whose request list has not arrived. Folding in the app also gives the
second face (agents, a later native UI) the same answer, which is rule 7's point.

**Alternatives**: fold in `useReview` (no backend change, but keeps the caps, the
unnoticed failure of one source and the momentary disagreement between counts); add a
count-only endpoint (two answers that can disagree).

### D2. Which albums and items

- Open, not ignored findings whose album has a row in the current library; a finding
  whose album has no row is left out (history of a removed album).
- Requests of the current library epoch in states `awaiting_review` and `failed` make an
  album actionable; `queued`, `claimed`, `running` are reported on the row as work in
  progress and never make it actionable; `cancelled` is left out (Activity shows it).
- A finding is a **group** when its stored members name more than one album
  (`inconsistent-artist-sort` always; `multi-disc-layout` only for a set in several
  folders) or it has no album. Membership is read
  from the stored detail for labels only (rule 2); the dialogs keep re-deriving.
- Approvals in state `pending`, with `expires_at`.

### D3. The next action is computed once, in the app

`failed` request → result that asks a question (`needs_input`) → returned suggestion (also a result with no proposal or no match) →
finding by severity (`error`, `warn`, `info`) then registry order. The operation returns the
chosen item's reference and a kind; the UI maps the kind to the existing control
(`FindingFixButton`, the research group's Preview, Send again). No new action exists.

### D4. One query key, refreshed by events

`["review"]`, `staleTime: Infinity`, invalidated from `useLibraryEventsStream`
(`ChecksRerunFinished`; `AgentStateChanged` for `work`, `approvals`; `AlbumRenamed`,
`AlbumDeleted`, `AlbumMarkedMissing`, `AlbumTagsChanged` with `missing_since`;
`LibraryScanCompleted`) and from `useChecksStream` (ignore, unignore, end of a run),
not taking a refetch in flight for the answer: many different events refresh it, and
one that arrives during an older read must cause a newer one (the running read finishes and
one more follows; see T067). No mutation handler
invalidates.

The snapshot carries a `revision`, a counter the app raises on every snapshot it takes,
under the same lock as the start of the read, so the UI can drop an answer older than the
one it holds when two refreshes answer out of order. The number restarts with the app, so
the UI forgets the held one when the event stream reopens. Rows are keyed by album id and ordered by the data alone, so a repeated event only
causes the same rows to be read again.

### D5. Details on demand

A row carries, per item, only what a line needs (ids, check, severity, summary, state,
kind). The research group detail (`GET /api/research/groups/{id}`) is fetched when the
collector expands the request, not when the row is drawn.

### D6. Review is windowed

Reuse `FE/lib/virtualRange.ts` and `listGeometry.ts` from the Library list: rows have one
collapsed height; an expanded row is measured. The 50-row cap goes.

### D7. "Decision first"

A row's title links to `/library/<id>?from=review[&finding=|&job=]`. The inspector opens
with its findings-and-requests section first and scrolled to, when `from=review` or a
`finding`/`job` is named; without them it opens at tracks as today.

### D8. Skip for now

Held in memory for the visit (a module-level set keyed by row id, cleared on leaving
Review), never stored, never sent.

### D9. Bulk actions are untouched

`bulkOffer` keeps its conditions and its finding counts; the per-check finding counts stay
on the filter rail, labelled "findings".

## Not in scope

Edition comparison (a later prompt), subset bulk actions, a new batch, any change to the
four Resolve dialogs, to approval rules or to the agent tools.
