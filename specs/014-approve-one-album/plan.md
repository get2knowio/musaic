# Implementation Plan: Approve one album and recover interrupted changes

**Branch**: `014-approve-one-album` | **Date**: 2026-12-24 | **Spec**: [spec.md](spec.md)
**Input**: Feature specification from `specs/014-approve-one-album/spec.md`

## Summary

The preview of spec 013 gains an approval. The server issues, with each preview, a set of
named digests binding it to the library, the files, the settings, the evidence and the
selection; an approval returns them and is refused if the present state gives different
ones. An accepted approval becomes an album save: a record file written before the first
write, exact writes through the existing file services with read-back, an outcome per
change, and reconciliation of anything left in doubt after a stop. A persistent cleanup
mode, a mark on a match the collector chose, an Activity section for saves, and the move of
the older one-album shortcuts into the preview complete it. Decisions:
[research.md](research.md); shapes: [data-model.md](data-model.md); routes:
[contracts/album-saves.md](contracts/album-saves.md). The gaps listed at the end of
[tasks.md](tasks.md) are settled in `research.md`, "Settled implementation notes".

## Technical Context

**Language/Version**: Rust 1.99.1 (edition 2024); TypeScript, React
**Primary Dependencies**: existing only. No new crate, no new package.
**Storage**: SQLite schema v24 → v25 (one column on the album row). Save records are files
under `<config dir>/album-saves/`. The mode is a row of the settings table.
**Testing**: `cargo test --workspace`; `npm test`; the boundary tests; before/after
comparison of files and tables; stop-at-step tests for interruption; migration, backup and
restore tests for v25
**Target Platform**: desktop (macOS, Linux, Windows)
**Project Type**: desktop app (Rust backend, web UI)
**Performance Goals**: first progress within one second, a twelve-track tag save within ten
seconds on a local disk (SC-010); the preview stays within spec 013's one second
**Constraints**: one album per approval; nothing written before the comparison passes;
nothing written that the preview did not list; MusicBrainz pacing untouched; a full-size
cover fetch only on approval
**Scale/Scope**: one save per album at a time; records kept 90 days

## Constitution Check

| Principle | Holds because |
|---|---|
| I. The Library Is the User's | Nothing is written without an approval naming exact values; a mismatch writes nothing; Missing albums are refused; an interrupted save is accounted for from the files and never replayed blindly. |
| II. Local-First, Secure by Default | Routes sit behind the existing gates. The cover fetch goes through `check_public_url`. No key is touched. Records hold no secret. |
| III. One Operations Surface, Events for Fan-Out | A new group `musaic_app::ops::album_saves`; routes parse, call one, render. Writes publish the existing events where they happen; `AlbumSaveChanged` is a report only. |
| IV. Derive From Current State | The approval is checked by deriving again; reconciliation reads the files; the record stores references and values, never a plan to replay. Same-file identity decides collisions and library identity. |
| V. Test-Backed, Deterministic Changes | Failing tests first per slice; generated data, isolated config, recorded answers offline; goldens change only where a withdrawn route's shape goes, saying why. |
| VI. Plain, Accessible Interface | Approval, outcomes and Activity are keyboard-operable with visible focus and announced status, checked at 720 × 480 and 1280 × 860 with enlarged text; wording says what is written where and that a catalog backup cannot undo file changes. |

No violation to justify.

## Project Structure

```text
rust/crates/
  musaic-db/src/            migrate.rs (v24→v25), mb_anchor.rs (chosen mark, setters respect it)
  musaic-events/src/        event.rs (AlbumSaveChanged), catalog.rs (report-only), relay
  musaic-services/src/
    change_plan.rs          sources, approval digests, mode-aware ticks
    album_write.rs          NEW: pure write list from selected changes
    album_save.rs           NEW: the save: check, record, exact writes, read-back, outcomes
    album_save_record.rs    NEW: record file, index, retention
    album_save_reconcile.rs NEW: reconcile at startup and on open
    gate.rs                 per-album slot
    apply.rs                second entry for exact writes; cover result made explicit
    scan.rs / app wiring    hold list includes unfinished saves
  musaic-app/src/ops/       album_saves.rs NEW (approve, get, list, reconcile, dismiss);
                            editions.rs (sources, approval in preview); settings.rs (mode);
                            fixes.rs (Manual refusals)
  musaic-api/src/routes/    album_saves.rs NEW; editions.rs; withdrawn routes removed
frontend/src/
  components/AlbumChangesDialog/   the dialog of spec 013, generalised: sources, Approve, outcome
  components/ActivityPanel.tsx     "Album saves" section
  hooks/useAlbumSaves.ts NEW, useLibraryEventsStream.ts, useCleanupMode.ts NEW
  lib/albumSave.ts NEW, activityModel.ts, settingsSections.ts
docs/operations.md, CLAUDE.md, CHANGELOG.md, scripts/mac-checks/60-spec-014-album-save.sh
```

## Slices

Each leaves the workspace green and is reviewable on its own.

1. **Mode.** Setting, validated write, `SettingsChanged`; Manual refusals in the two
   several-album operations; preview ticks follow the mode; Settings control with the
   unavailable automatic mode; ticks cleared on change. (FR-030 to FR-035)
2. **Collector's choice.** Schema v25, the mark, every setter and the resolver respect it,
   clear clears it; v24 fixture database, upgrade, backup and restore tests. (FR-008,
   FR-029, FR-043)
3. **Binding and exact writes.** Approval digests in the preview; the pure write list; the
   per-album slot taken by every one-album writer; the save service with record file,
   pre-write comparison, exact writes, read-back, outcomes, request identity; operations
   and routes; `AlbumSaveChanged`. Tests: the mismatch matrix of SC-002, exactness of
   SC-001, replay and changed input of SC-003, double submission, Missing. (FR-001 to
   FR-020, FR-040 to FR-042, FR-044)
4. **Interruption.** Stop-at-step seam; reconcile at startup and on open; half-way renames;
   scan hold; other-library and after-restore records; retention. Tests: stop after one
   track, after the cover file, between rename passes; retry excludes saved and unticked.
   (FR-021 to FR-025, FR-039)
5. **UI.** Approve with grouped effects and the backup sentence; outcome view; running
   state that survives closing; Activity section; event refresh; announcements; both window
   sizes with enlarged text. (FR-002 to FR-004, FR-017, FR-036 to FR-038)
6. **Other sources.** Stored-match corrections, supplied cover, file names as plan sources;
   the dialog opened from the old controls. (FR-027)
7. **Withdraw the shortcuts.** Remove the direct routes of the migrated flows and their UI
   paths; move their tests; inventory, docs, Mac checks, real-app pass, evidence. (FR-026,
   FR-028)

## Deferred, as issues

- Undo of a desktop save from Activity (the record already holds the before values).
- Moving the bulk fix to exact writes.
- Whether a lookup should stop storing a match without approval.
- Approving several albums (a later prompt).

## Complexity Tracking

| Addition | Why needed | Simpler alternative rejected because |
|---|---|---|
| A second entry into the apply service for exact writes | The old entry writes fields the preview did not list | Changing the old entry changes the bulk fix and the agent path in the same change |
| Record files beside the database | A restore must not lose or revive a save | A table is wrong after a restore |
| Schema v25 | The choice is catalog data that backups must carry | A settings row per album does not follow renames and merges |
