# Implementation Plan: Compare editions and preview exact changes

**Branch**: `013-edition-compare-preview` | **Date**: 2026-12-23 | **Spec**: [spec.md](spec.md)
**Input**: Feature specification from `specs/013-edition-compare-preview/spec.md`

## Summary

A read-only comparison of an album's candidate editions and a read-only preview of what
choosing one would change. A new operations group, `editions`, holds what an explicit
lookup observed in memory, derives evidence with a pure function in `musaic-resolve`, and
derives a change plan with a pure function in `musaic-services` extracted from the plan an
agent proposal already uses. Nothing is stored and nothing is written. Decisions and their
reasons are in [research.md](research.md); shapes in [data-model.md](data-model.md);
routes in [contracts/editions.md](contracts/editions.md).

## Technical Context

**Language/Version**: Rust 1.99.1 (edition 2024); TypeScript, React
**Primary Dependencies**: existing only (axum, the paced MusicBrainz and Cover Art Archive
clients, TanStack Query). No new crate, no new package.
**Storage**: none added. The database schema stays at v24.
**Testing**: `cargo test --workspace`; `npm test` (vitest); the boundary tests; a
before/after comparison of files and tables
**Target Platform**: desktop (macOS, Linux, Windows)
**Project Type**: desktop app (Rust backend, web UI)
**Performance Goals**: a preview for one album within one second on the 10,000-album
collection when no art is fetched (SC-009)
**Constraints**: no write of any kind; no outside request except the explicit lookup and a
staged image address; MusicBrainz pacing untouched
**Scale/Scope**: one album per dialog; up to 100 editions listed, 12 with art

## Constitution Check

| Principle | Holds because |
|---|---|
| I. The Library Is the User's | No file, sidecar or row is written; a test compares them before and after every operation of the group. Missing albums get no file changes. |
| II. Local-First, Secure by Default | Routes sit behind the existing gates. Remote images only through `check_public_url`; no GET takes an address. No key is touched. |
| III. One Operations Surface, Events for Fan-Out | Five operations in `musaic_app::ops::editions`; routes parse, call one, render. The group publishes nothing because it changes nothing. |
| IV. Derive From Current State | Comparison and plan are derived per request from files and rows; a digest and events mark an open preview stale. |
| V. Test-Backed, Deterministic Changes | Failing tests first for each slice; catalog answers from synthetic builders; no golden changes. |
| VI. Plain, Accessible Interface | One dialog, keyboard-operable, live regions for derived / stale / failed, checked at both window sizes. |

No violations. Re-checked after design: none.

## Project Structure

```text
specs/013-edition-compare-preview/
  spec.md  plan.md  research.md  data-model.md  quickstart.md
  contracts/editions.md  checklists/requirements.md  evidence/ (written during implementation)

rust/crates/
  musaic-resolve/src/compare.rs            new: Comparison, Reading (pure)
  musaic-resolve/src/compare.rs            also the editions browse parser; find_release.rs is unchanged
  musaic-net/src/clients.rs, caa.rs        browse paging; release front
  musaic-services/src/change_plan.rs       new: ChangePlan (pure); agent_proposal::plan calls it
  musaic-services/src/editions.rs          new: the lookup (no AnchorStore), held sets
  musaic-app/src/ops/editions.rs           new group; tests/ops_editions.rs
  musaic-api/src/routes/editions.rs, render/editions.rs; tests/editions_http.rs
frontend/src/
  hooks/useAlbumEditions.ts
  components/EditionsDialog/ (comparison, preview, evidence inputs)
  lib/editionPlan.ts (selection and dependency bookkeeping), lib/api.ts
docs/operations.md, CLAUDE.md, scripts/mac-checks/50-spec-013-edition-preview.sh
```

## Slices

Each leaves the workspace green.

1. **Evidence.** `compare.rs` with its tests (Night Drive: eight files against eight and
   ten tracks; durations off; unknown attributes; extra files; multi-disc counts;
   indistinguishable editions), and its own parser of an editions browse page, which keeps
   incomplete listings and reads country, format, labels and barcode. `ListedRelease` and
   `parse_listing` stay as they are (Tier 1 depends on them). No caller yet.
2. **Held editions and the lookup.** Client additions (paging, release front), the lookup
   service with no store, the in-memory held sets and their event housekeeping,
   operations `held`, `look_up`, `cover`, `stage_cover`, their routes, inventory rows and
   HTTP tests with a stub transport: opening contacts nobody; a lookup stores no match and
   publishes nothing; offline; two lookups share a run; address refused.
3. **Change plan.** Extract the plan core; `agent_proposal` tests pass unchanged. Add
   per-file "before", sidecar effects, collisions as conflicts, the catalog effect,
   sources, dependencies, `removed`, the digest. Operation `preview`, route, tests: Tides
   (untick the match, the cover goes, with its reason), a collision, unavailable art, a
   track change tied to its rename, a Missing album, a stale release id.
4. **The dialog.** Hook, dialog, selection bookkeeping, stale marking from events, entry
   points in the Review row and the detail view; vitest for each acceptance scenario,
   including Enter in the hint field sending nothing and a removed dependent returning
   unticked.
5. **Whole-feature evidence.** The before/after comparison over a full session of the
   group's operations (extend `browse_reads_only.rs`); the real app on replayed answers at
   both window sizes with keyboard and enlarged text; timing on the 10,000-album
   collection; docs (`CLAUDE.md` crate map and rule 5's list of queries outside the map,
   `docs/operations.md`); Mac checks file; `evidence/checks.md`.

## Deferred, as issues

- Record the collector's chosen edition so later matching does not replace it (D10).
- Keep held editions across restarts (D2), if wanted.
- `CorrectionsDiff` guesses renames with a fixed two-digit prefix; it should use this plan.
- A dry run of apply downloads the cover.

## Complexity Tracking

None.

## Amendments (2026-12-23, from the code; see tasks.md notes N1 to N37)

- The listing Tier 1 reads lives in `find_release.rs` and is not touched; editions have their
  own request (limit 100, `offset`, `inc` with `labels`) and parser (N1, N7).
- One art fetch per edition (`front-500`), no HEAD before it (N10).
- A lookup shows a busy state only: there is no progress stream and no cancel (N11).
- `agent_proposal::plan` shares only the read-only gathering of facts with
  `change_plan.rs`; it keeps its output, messages, first-file rule and digest (N15).
- The preview proposes album fields by the resolver's rule (the work's title, artist and
  first release year), never a genre (N5).
- Housekeeping of held sets is a bus subscriber in `app.rs`; sets are also cleared on a
  database restore and when the library folder changes (N13).
