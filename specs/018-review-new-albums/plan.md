# Implementation Plan: Review only new albums after a rescan

**Branch**: `018-review-new-albums` | **Date**: 2026-12-25 | **Spec**: [spec.md](spec.md)

## Summary

The snapshot save writes a record of each committed scan (identity, library, epoch, and
which albums are new, changed, returned, missing). The sentence after a scan and Activity
read it; Review, batch preview and Research all accept a scope naming a scan; a record
from another epoch or library is gone. A forced Rescan adopts respelled folders so they
are not reported as new. No write to music files, no automatic follow-up.

## Technical Context

**Language**: Rust 1.99 (edition 2024, `unsafe` forbidden); TypeScript, React, TanStack Query.
**Storage**: SQLite, two new tables (next schema version).
**Testing**: `cargo test` per crate, scan goldens (changed deliberately), vitest, real-app pass.
**Constraints**: `CLAUDE.md` rules 1–7; the snapshot save stays one transaction and the
commit point; a scan still never deletes a row.
**Scale**: 10,000 albums; a first scan records 10,000 rows in one insert batch; the
summary is O(new albums).

## Constitution Check

| Principle | How it holds |
|---|---|
| I. Events, not fan-out | The record is written by the save; `LibraryScanCompleted` only gains a reference. No subscriber is triggered by the summary. |
| II. References, re-derive | The record holds ids; counts needing review and check state are derived at read time. |
| III. Same-file identity | Adoption (unchanged rule) decides "same folder"; no path comparison is added. |
| IV. One accessor | Not touched. |
| V. Presence is data | The record observes; Missing handling is unchanged; an interrupted scan records nothing. |
| VI. Operations surface | Four new operations in group `scan`, inventory rows, thin routes. |

No violation to justify. Re-checked after design: unchanged.

## Slices (each leaves the workspace green)

1. **The record**: migration and fixture; digest for "changed"; the save writes the
   record; rename, adoption, merge and delete keep it right; retention; forced Rescan
   adopts. Tests first (commit, abort, cancel, replay, respelled folder, held albums).
2. **Reading it**: `scan.record`, `scan.records`, `scan.record_albums`, `scan.summary`
   with check state, `scan.retry_checks`; `scan_id` on `done` and `LibraryScanCompleted`;
   routes, inventory, goldens.
3. **The scope**: `scan` in Review's filter (Rust and TypeScript, shared cases), batch
   and research scopes, Gone handling, return navigation.
4. **The UI**: the summary in `ScanStatus`, dismissal by scan id, the limited view's
   heading and "Show everything", Activity's scan lines, announcements.
5. **Docs and verification**: `CLAUDE.md`, `docs/operations.md`, db README, Mac checks,
   real-app pass on the acceptance library and on 10,000 albums, issues for what is
   deferred.

## Risks

- The digest must not make the save slow on 10,000 albums: one read of the rows it
  replaces, hashed in memory.
- Changing adoption on a forced Rescan touches the sanity check's inputs; its tests and
  the scan goldens are the guard.
- Spec 017 (in review) changes `useLibraryEventsStream.ts`, `ActivityPanel.tsx` and the
  schema version: build this after it merges.
