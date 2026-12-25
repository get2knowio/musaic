# Implementation Plan: Connect once and follow assistant work back to Review

**Branch**: `017-follow-assistant-work` | **Date**: 2026-12-25 | **Spec**: [spec.md](spec.md)

## Summary

Join what exists: setup inside the Research all preview (reusing pairing creation, the
host installation flow and the skill), one rule for "can an assistant take this", truthful
work states with the holder after claim and "waiting for a prompt" with instructions to
copy, the answer reachable from its album with its contributor, and a skill that lists
after its first cursor. One stored field (`last_listened_at`, schema v27). No new agent
runtime, right or launch.

## Technical Context

**Language**: Rust 1.99 (edition 2024, `unsafe` forbidden); TypeScript, React, TanStack Query.
**Storage**: SQLite, schema v26 → v27 (one nullable column).
**Testing**: `cargo test` per crate; vitest; the catalog check; real-app pass offline.
**Constraints**: rules 1–7 of `CLAUDE.md`; security posture (no path or secret on a new
route; the agent guard unchanged); events carry references only.
**Amended**: the code notes settled before implementation are in `research.md` ("What the
code changed").
**Scale**: 10,000 albums, batches of thousands; readiness and `waiting` must be O(pairings).

## Constitution Check

| Principle | How it holds |
|---|---|
| I. Events, not fan-out | New writes publish `AgentStateChanged`; the UI refreshes from events; no handler invalidates. |
| II. References, re-derive | `waiting`, `holder`, readiness and conflicts are derived at read time; nothing of a preview is stored. |
| III. Same-file identity | No path comparison is added. |
| IV. One accessor | Eligibility becomes one function used by all three callers. |
| V. Presence is data | No change to scans; Missing albums stay out of previews. |
| VI. Operations surface | Two new operations (and one optional field on the preview) with inventory rows; routes stay thin. |

No violation to justify. Re-checked after design: unchanged.

## Structure

```
rust/crates/musaic-db/src/agent.rs, migrations        last_listened_at (v27)
rust/crates/musaic-app/src/agent/{mod,hosts,delegation}.rs   one eligibility rule; listening record
rust/crates/musaic-app/src/ops/agent.rs              research_readiness, grant_research_rights
rust/crates/musaic-app/src/desktop_research.rs       waiting rule, claimedAt, outcome, end reason, contributor
rust/crates/musaic-db/src/delegated_work.rs          release on revoke; a changed album ends the request
rust/crates/musaic-app/src/ops/research.rs           compare_with on the preview
rust/crates/musaic-api/src/{routes,render}/          two routes, additive fields
skills/musaic-work-delegation/SKILL.md               1.2.0 (+ lock, generated references)
frontend/src/components/ConnectAssistant/            shared by Settings and the dialog
frontend/src/components/ResearchAllDialog/           setup phase, re-preview notice
frontend/src/components/CopyInstructions.tsx         beside waiting work
frontend/src/components/{ReviewAlbumRow,ResearchGroup,ActivityPanel}.tsx, DetailSheet/
docs/{agents,mcp,operations}.md, CLAUDE.md, scripts/mac-checks/
```

## Slices (each leaves the workspace green)

1. **One rule and truthful states (backend)**: the shared eligibility function;
   `last_listened_at` and its migration; work summary and batch additions;
   `research_readiness`; the every-mode approval test. Tests first.
2. **Setup in the preview**: `grant_research_rights`; `ConnectAssistant` extracted and
   used by Settings unchanged in behaviour; the dialog's setup phase, re-preview and
   difference notice; cancel at every step.
3. **Waiting, holder, copy, announcements**: `CopyInstructions`; states in Review, the
   album, Activity and the dialog result; polite announcements, no focus moves.
4. **The answer on the album**: banner link and wording; contributor and conflict line;
   no-match and needs-input wording; stale-context wording with Ask again.
5. **Listening hosts**: skill 1.2.0, docs, the simulated listener and its race tests
   (between list and cursor, duplicate, two claimants, 26, expiry, cancel, mixed).
6. **Docs and verification**: `docs/agents.md` (hosts table, states), `docs/mcp.md`,
   `docs/operations.md`, `CLAUDE.md`; study script and record sheet; Mac checks; real-app
   pass; issues for what is deferred.

## Risks

- Extracting `ConnectAssistant` from a 639-line page can change Settings by accident:
  its existing tests (`settingsAgents.test.tsx`) must pass untouched before the dialog
  uses it.
- `waiting` computed per item must not query per item: compute "is any eligible pairing
  listening" once per read.
- The listening write must not wake the check sweep or loop (it publishes at most the
  existing `hosts` report).
- Spec 016 edits `Review.tsx`, `ActivityPanel.tsx` and the events hook too: this branch
  holds it, so the work builds on it.
