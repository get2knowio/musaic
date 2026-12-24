# Implementation Plan: Research all unresolved albums without applying fixes

**Branch**: `015-research-all-unresolved` | **Date**: 2026-12-24 | **Spec**: [spec.md](spec.md)
**Input**: Feature specification from `specs/015-research-all-unresolved/spec.md`

## Summary

A read-only preview and a single confirmation that queue research requests for open
questions and change nothing else. New: a record of local lookup attempts, a pure
classifier of questions and exclusions, an enqueue that only inserts, a batch origin, a
selection in Review, and one preview dialog with four scopes. Decisions:
[research.md](research.md); shapes: [data-model.md](data-model.md); routes:
[contracts/research.md](contracts/research.md).

## Technical Context

**Language/Version**: Rust 1.99.1 (edition 2024); TypeScript, React
**Primary Dependencies**: existing only
**Storage**: SQLite, one schema step, v25 → v26 (a `local_attempts` table; an `origin`
column on `work_batches`; `delegated_work.attempt_digest`)
**Testing**: `cargo test --workspace`; `npm test`; boundary tests; before/after comparison
of files and tables; a concurrency test for confirmation; upgrade, backup and restore tests
**Target Platform**: desktop (macOS, Linux, Windows)
**Project Type**: desktop app (Rust backend, web UI)
**Performance Goals**: preview for 10,000 albums within two seconds (SC-007)
**Constraints**: no fix, no file write, no match stored, no outside request; the agent tool
catalog unchanged (`catalog --check` stays clean without `--write`)
**Scale/Scope**: thousands of requests per confirmation, one transaction each

## Constitution Check

| Principle | Holds because |
|---|---|
| I. The Library Is the User's | The action writes only request rows and their history; a test compares files and catalog before and after. Missing albums are excluded. Answers still need approval. |
| II. Local-First, Secure by Default | No outside request is made by the app. The preview states what is shared; no path is shared. Pairing sends nothing. |
| III. One Operations Surface, Events for Fan-Out | Two operations in `musaic_app::ops::research`; routes parse, call one, render. Requests publish through the existing outbox. |
| IV. Derive From Current State | Eligibility is classified from current rows at preview and again at confirmation; the preview keeps references. |
| V. Test-Backed, Deterministic Changes | Failing tests first per slice; generated data; no golden changes expected. |
| VI. Plain, Accessible Interface | Counts, reasons and what is shared in plain words; keyboard, focus and announcements checked at both sizes. |

## Project Structure

```text
rust/crates/
  musaic-db/src/         migrate.rs (next step), local_attempts.rs NEW, delegated_work.rs
                         (insert-only enqueue with the check in the transaction; batch origin),
                         research_scope.rs NEW (the one consistent read), renames/merge/remove
  musaic-services/src/   sources.rs (record attempts; pass the incomplete flag),
                         research_classify.rs NEW (pure)
  musaic-app/src/        ops/research.rs NEW (preview, confirm), desktop_research.rs
                         (enqueue_only), agent (assistants that may take work)
  musaic-api/src/routes/ research.rs (two routes)
frontend/src/
  pages/Review.tsx, lib/reviewSelection.ts NEW, lib/reviewScope.ts
  components/ResearchAllDialog/ NEW, components/ReviewAlbumRow.tsx (checkbox),
  lib/researchBatches.ts (title by origin), hooks/useResearchPreview.ts NEW
docs/operations.md, CLAUDE.md, CHANGELOG.md, scripts/mac-checks/70-spec-015-research-all.sh
```

## Slices

1. **Attempts.** Schema step, `local_attempts`, written by `resolve_checked` against a
   digest of the database facts a lookup reads; its callers stay as they are, so "Fix all"
   behaves as before; rename, merge (attempts dropped), adoption, removal; upgrade, backup
   and restore tests. (FR-011, FR-016)
2. **Classifier.** The consistent read and the pure function with every question and
   exclusion; table-driven tests including Night Drive and the two-question album.
   (FR-012 to FR-015)
3. **Preview and confirm.** Insert-only enqueue with the transactional check; batch origin;
   assistants that may take work; the two operations and routes, the confirmation streamed
   with progress and stopped when its client goes away; tests for subset,
   concurrency, partial then repeated confirmation, revoked pairing, Missing, library
   change, nothing-written. (FR-004 to FR-010, FR-017 to FR-031)
4. **Review UI.** Selection; the four entry points with counts; the dialog (preview,
   exclusions, shared, assistants, hint, confirm, result); batch title; announcements.
   (FR-001 to FR-003, FR-005 to FR-010, FR-023, FR-025, FR-026)
5. **Docs and verification.** Inventory, CLAUDE.md, changelog, Mac checks, real-app pass,
   evidence, the 10,000-album timing.

## Deferred, as issues

- A bulk local lookup for albums never looked up.
- Showing the reason an attempt failed in Review (related: issue #434).
- Edition conflicts as their own level in Review (issue #433).

## Complexity Tracking

| Addition | Why needed | Simpler alternative rejected because |
|---|---|---|
| `local_attempts` table | "After a completed local attempt" has no data today | Looking up at confirmation contacts the network and stores matches |
| A request's own attempt digest | "Settled until the album changes" cannot be read from a decided request, whose revision its own decision changes | Comparing `base_revision` |
| A second enqueue entry | The existing one resolves and may write | Changing it changes Fix all and the single fix |
| Preview kept in memory under an id | Thousands of pairs should not travel twice, and confirmation must be a subset | Sending the list back lets the client widen it |
