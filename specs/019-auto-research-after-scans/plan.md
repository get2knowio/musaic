# Implementation Plan: Opt in to automatic research after scans

**Branch**: `019-auto-research-after-scans` | **Spec**: [spec.md](spec.md) | **Research**: [research.md](research.md)

## Summary

Consent is a file outside the database, bound to the library, the database epoch and the
eligible assistants. The snapshot save records, in its transaction, that research is owed
for a desktop scan committed while consent is in force. One dispatcher, woken by events,
startup and a timer but deciding only from stored state, sends each owed scan's new
unresolved albums through the Research all path once the scan's checks are final.

## Technical context

Rust 1.99 workspace (`musaic-db`, `musaic-services`, `musaic-events`, `musaic-app`,
`musaic-api`), React/TypeScript UI. SQLite schema v28 → v29. No new dependency. Tests:
cargo per crate, vitest. Targets: Linux, macOS, Windows.

## Constitution check

| Principle / rule | How it holds |
|---|---|
| Events, not fan-out (rule 1) | The dispatcher is a subscriber; it publishes what an enqueue publishes plus a report event; it never calls a rerun. |
| References, re-derive (rule 2) | A dispatch stores the scan id and counts; the albums and questions are derived at dispatch. |
| Same-file identity (rule 3) | Untouched; the library is identified by the record's path and epoch as spec 018 does. |
| One accessor (rule 4) | Untouched. |
| Event-driven refresh (rule 5) | New keys refreshed only by events; no invalidation in mutation handlers. |
| Presence is data (rule 6) | Missing and held albums get no request; a scan still deletes nothing. |
| Operations surface (rule 7) | Four operations, four routes, inventory rows, ops tests. |
| Security posture | Desktop routes only; no assistant tool reads or sets consent; no path or secret in any output. |

No violation to justify.

## Slices (each leaves the workspace green)

1. **Storage**: fixture, schema v29, `scan_commits.origin`, `scan_dispatches`,
   `work_batches.scan_id`, `delegated_work.question_digest` and its index (no table is
   rebuilt); the consent file module.
2. **Owed at commit**: scan origin fixed at creation; the save writes the owed row.
3. **Consent operations**: status, enable, disable, the sticky pause, events.
4. **The dispatcher**: shared classification with Research all, digest equivalence,
   wakes, restart, skip reasons; cancel-waiting; records and summary carry the dispatch.
5. **UI**: Settings block and confirmation, the Research all offer, Activity, scan status
   line, announcements.
6. **Docs and verification**: `CLAUDE.md`, `docs/operations.md`, `docs/agents.md`,
   `CHANGELOG.md`, Mac checks, real-app pass, evidence, issues.

## Structure

```
rust/crates/musaic-db/src/{migrate.rs, scan_commits.rs, scan_dispatches.rs (new), delegated_work.rs}
rust/crates/musaic-services/src/{scan.rs, research_consent.rs (new)}
rust/crates/musaic-events/src/{event.rs, catalog.rs}
rust/crates/musaic-app/src/{research_after_scan.rs (new), app.rs, ops/research.rs, ops/scan.rs, ops/scan_records.rs, agent/run.rs}
rust/crates/musaic-api/src/{routes,render}/research.rs
frontend/src/{hooks/useResearchAfterScan.ts (new), pages/SettingsCleanupMode.tsx, components/ResearchAllDialog/, components/ActivityPanel.tsx, components/ScanStatus.tsx, hooks/useLibraryEventsStream.ts}
```
