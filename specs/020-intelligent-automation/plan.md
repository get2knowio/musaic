# Implementation Plan: Intelligent automation for verified catalog matches

**Branch**: `020-intelligent-automation` | **Spec**: [spec.md](spec.md) | **Date**: 2026-12-26

## Summary

A third cleanup mode and one rule. The mode is a stored value that behaves as Assisted
everywhere. The rule is activated per library through a consent file outside the
database. A scan that commits while consent is active is owed one run; a runner on the
existing after-scan thread evaluates the scan's new albums one at a time with a strict
"exactly one release fits" comparison over a complete list of releases, and records a
confirmation through one compare-and-set write that also records who confirmed. Research
after scans waits for the run of its scan. Run now evaluates a scope, stores the list and
waits for approval. Schema v30 adds the confirmation record and the run history.

## Technical context

Rust 1.99 workspace (`rust/`), React + TanStack Query UI (`frontend/`), SQLite schema
v29 → v30. No new dependency. Lookups use `musaic-net`'s paced background path; tests use
the replay transport and generated data. Decisions D1–D14 are in [research.md](research.md);
tables in [data-model.md](data-model.md); operations and wire shapes in
[contracts/automation.md](contracts/automation.md); the acceptance walk in
[quickstart.md](quickstart.md).

## Constitution check

| Principle / rule | How it holds |
|---|---|
| I. The library is the user's | The rule writes one catalog field and its record; no file. A collector's choice or rejection is never replaced (compare-and-set, D6). Missing and held albums are skipped (rule 6). |
| II. Local-first, secure | No new listener; routes under `/api/automation` behind the existing checks; the consent file holds no secret and no path leaves through the new routes beyond what settings already return. |
| III. One operations surface, events for fan-out | New group `ops::automation`; routes only parse, call, render; rows in `docs/operations.md`. The confirm publishes `AlbumMbAnchorSet` (source `rule`); a run works under `in_bulk_run` and publishes one `BulkBatchCompleted`; `AutomationChanged` is a report with no rerun subscriber (rule 1). |
| IV. Findings and previews re-derive | The preview, the run-now list and each effect are derived from current state; a stored evaluation is used only if its inputs digest still matches (rule 2). |
| V. Event-driven UI | `["automation"]` and `["automation-runs"]` are refreshed only by events; no mutation handler invalidates (rule 5). The run-now list awaiting approval is not moved by events. |
| VI. Tests first, generated data | Each slice starts with failing tests; replay answers are synthetic. |
| Rule 3 (same-file) | No path comparison is added. Rule 4: artist and title are read through the existing accessors. |

No violation to justify. Spec 014's FR-034 (an automatic mode cannot be stored) is
superseded by this spec's FR-001; the tests that pin it change in slice 2 and say why.

## Slices (each leaves the workspace green)

1. **Storage and identity** — v30 migration, fixture `v29-*.db`, `release_confirmations`
   written by the one existing collector path (the approved save, which a batch also uses), cleared by
   "wrong match", moved by rename, settled by merge; `automation_runs`,
   `automation_decisions`; the compare-and-set `confirm_by_rule`.
2. **Mode and consent** — `CleanupMode::Intelligent`; `automation_consent.rs`; operations
   status, preview, activate, pause, resume, deactivate; lapse on restore, folder change
   and mode change; routes and inventory rows.
3. **The rule** — the pure strict fit in `musaic-resolve`; the rule's own complete
   listing of releases and the evaluation service over it; exclusions; the inputs digest
   (a file part and a database part).
4. **After a scan** — owed row in the snapshot save; the runner on the after-scan thread;
   recheck before each effect; pause, lapse, restart, replay; research waits for the run.
5. **Run now** — prepare, list, approve, cancel; scope by library, scan or album ids.
6. **UI** — the third mode, the preview dialog, pause/resume, Activity runs and details,
   the scan sentence and announcements, the run-now dialog.
7. **Docs and verification** — `CLAUDE.md`, `docs/operations.md`, `docs/agents.md`,
   `CHANGELOG.md`, `rust/testdata/db/README.md`, `scripts/mac-checks/97-spec-020-…sh`,
   the real-app pass, the 10,000-album timing, `evidence/checks.md`, follow-up issues.

## Structure

```
rust/crates/musaic-db/src/        automation_v30.sql, release_confirmations.rs, automation_runs.rs, migrate.rs
rust/crates/musaic-resolve/src/   unique_fit.rs
rust/crates/musaic-services/src/  automation_consent.rs, automation_listing.rs, automation_rule.rs, settings_patch.rs
rust/crates/musaic-events/src/    event.rs (AutomationChanged), catalog.rs
rust/crates/musaic-app/src/       automation.rs, automation/run.rs, ops/automation.rs, research_after_scan/dispatch.rs
rust/crates/musaic-api/src/       routes/automation.rs, render/
frontend/src/                     hooks/useAutomation.ts, components/AutomationRuleDialog.tsx, components/AutomationRunNowDialog.tsx, lib/automationWords.ts, pages/SettingsCleanupMode.tsx, components/ActivityPanel.tsx, components/ScanStatus.tsx
```
