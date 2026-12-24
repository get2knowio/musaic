# Implementation Plan: Approve a reviewed batch in Assisted mode

**Branch**: `016-approve-reviewed-batch` | **Date**: 2026-12-24 | **Spec**: [spec.md](spec.md)
**Input**: Feature specification from `specs/016-approve-reviewed-batch/spec.md`

## Summary

A batch is a list of albums, fixed when it is prepared, each with a single-album plan of
only two kinds of change: recording the stored match as the collector's choice, and adding a
held cover to an album that has none. The running app holds the prepared batch in memory
(as it holds editions), serves it in pages, and keeps the exclusions. Approval starts one
run that walks the included members in order and, for each, calls the single-album approved
save of spec 014 with the approval the batch froze: the save derives again, refuses on any
difference, records, writes and reconciles as it does today. The batch adds only what a
single save has no notion of: membership, totals, the cross-album folder check, a stop flag
between albums, a batch record file, and a grouping in Activity.

No schema change. No new writer of music files: every byte is written by
`album_save::run`.

## Technical Context

**Language/Version**: Rust 1.99.1 (edition 2024, `unsafe` forbidden); TypeScript, React
**Primary Dependencies**: existing only (axum, rusqlite, serde, sha2; TanStack Query)
**Storage**: prepared batches in memory; batch records as JSON files under
`<config dir>/album-save-batches/`; `SaveRecord` gains an optional `batch_id`
**Testing**: `cargo test` per crate; vitest; the real app, offline, on generated data
**Target Platform**: macOS, Linux, Windows desktop
**Project Type**: desktop app (Rust backend, web UI in one webview)
**Performance Goals**: first page of an all-matching preview on 10,000 albums within 3 s;
preparation reads no music file's audio (digests are taken at each member's turn, see
research D4)
**Constraints**: nothing written before approval; one batch run at a time; no path in any
answer
**Scale/Scope**: up to every album of a 10,000-album library in one batch

## Constitution Check

| Principle | Holds because |
|---|---|
| I. Events, not fan-out | Each member's save publishes what a save publishes; the batch adds one report event, `AlbumBatchChanged`, with no rerun subscriber and no sweep wake |
| II. References, re-derive | The batch stores album ids and ticked change ids; every value is derived again at each member's turn |
| III. Same-file identity | The cross-album folder check uses `same_file`, and nesting is decided on canonical ancestors, never on path text |
| IV. One accessor | Display names come from `album_fields` |
| V. Event-driven refresh | `["album-batches"]` refreshes on `AlbumBatchChanged`; the batch preview is outside the invalidation map (like the edition comparison) and is marked out of date, never moved under the reader |
| VI. Plain, accessible interface | Dialog by keyboard, totals as text, rate-limited announcements, both window sizes |
| Rule 6 (presence) | Missing albums are never members and are skipped at their turn |
| Rule 7 (operations) | New group `batches` in `musaic_app::ops`; routes parse, call one operation, render; inventory rows |

No violation to justify.

## Project Structure

```text
rust/crates/musaic-services/src/
  batch_plan.rs          eligibility, the batch-kind single-album plan, totals, folder check (pure over a connection and the held editions)
  batch_record.rs        the batch record file and its store
  batch_run.rs           the run: members in order, stop flag, outcomes
  change_plan.rs         a `Source` for the batch kinds, reusing derive
  album_save_record.rs   optional `batch_id`
  editions.rs            pin held editions of an open batch against eviction
rust/crates/musaic-app/src/
  ops/batches.rs         prepare, page, select, approve, stop, discard, list, get
  app.rs                 the prepared-batch store, shutdown stops a run, interrupted batches at start
rust/crates/musaic-events/src/event.rs, catalog.rs   `AlbumBatchChanged`
rust/crates/musaic-api/src/routes/batches.rs, render/batches.rs
frontend/src/
  hooks/useBatch.ts, useAlbumBatches.ts
  components/BatchDialog.tsx, BatchRow.tsx
  pages/Review.tsx       row ticks, the batch entries per scope
  components/ActivityPanel (the batch entry over its saves)
docs/operations.md, CLAUDE.md, CHANGELOG.md, scripts/mac-checks/70-spec-016-batch.sh
```

## Slices

Each leaves the workspace green and is reviewable on its own.

1. **Eligibility and the batch plan.** `batch_plan`: which albums are eligible and for
   what, the single-album plan limited to the two kinds, effects and totals, the folder
   check. Tests on the five acceptance albums plus clean ones: the totals of SC-002, every
   exclusion of FR-001 and FR-003, same folder and nested folders. (FR-001 to FR-004,
   FR-009, FR-012)
2. **Prepare, page, select.** The in-memory store, scopes, frozen membership, exclusions
   across sort and page, the completeness rule for all matching, Manual refusal, pinning of
   held covers; operations and routes. Tests: late arrival, scope reset, paging on 10,000
   albums, nothing written. (FR-005 to FR-008, FR-011 to FR-014, FR-021, FR-028, FR-029)
3. **Approve, run, stop.** Approval check against the held batch, request identity, one
   run at a time, the run over `album_save`, skip reasons, stop flag, shutdown, library
   change and restore, the batch record, interrupted batches at start, `AlbumBatchChanged`.
   Tests: exactness (SC-004), stale member, busy member, double approval, stop after the
   album in hand, kill and restart, offline covers. (FR-015 to FR-020, FR-022 to FR-024)
4. **UI.** Row ticks in Review, the entries per scope, the dialog (pages, lazy images,
   totals, exclusions, reset notice, new-items notice, running state, stop), Activity's
   batch entry, announcements. (FR-010, FR-011, FR-013, FR-025 to FR-027, FR-030)
5. **Docs and verification.** Inventory, CLAUDE.md, changelog, Mac checks, the real-app
   pass at both sizes, the 10,000-album run, evidence.

## Deferred, as issues

- Holding lookup evidence across restarts so covers are eligible without a lookup in this
  run (existing issue on held editions).
- Tag corrections (year, numbering) as batch changes.
- Undo of a batch.

## Complexity Tracking

| Addition | Why needed | Simpler alternative rejected because |
|---|---|---|
| A batch record file | Albums not reached have no save record, and a restore must not lose the run's account | Grouping saves by an id alone cannot show what was never started |
| An in-memory prepared batch | Membership and exclusions must be enforced by the app, not the page | A page-held list lets a request name albums the collector never saw |
| A report event | Activity must refresh on batch progress | Reusing `AlbumSaveChanged` cannot report a skipped or unreached album |
