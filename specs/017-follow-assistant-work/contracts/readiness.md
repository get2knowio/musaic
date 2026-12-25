# Contracts

Every route is a face over one operation (`docs/operations.md` gets a row each).

## `GET /api/agent/research-readiness` → `agent.research_readiness`

```json
{ "assistants": [ { "id": "…", "name": "…", "setup": "authenticated",
    "listening": { "state": "last", "at": "2026-12-25T10:00:00Z" },
    "missingRights": [], "eligible": true } ] }
```

`setup` is `added` or `authenticated`. `listening.state` is `now`, `last` (with `at`) or
`never`. `missingRights` holds `library.read` and/or `proposal.submit`. The Claude Desktop
report stays on `GET /api/agent/claude-desktop` (N14).

No path, token or secret. Refreshed by `AgentStateChanged` (`pairings`, `hosts`).

## `POST /api/agent/pairings/{id}/research-rights` → `agent.grant_research_rights`

Empty body. Adds `library.read` and `proposal.submit` to the pairing's scope when it lacks
them and sets their policy to Allow, in one transaction; nothing else changes. Answers the
pairing. 404 unknown or revoked; busy during a restore; idempotent (a second call changes
and publishes nothing). Drops the pairing's tokens when its scope grew, so its program
exchanges again. Writes a process-log line (there is no audit table for pairings, N3) and
publishes `AgentStateChanged(pairings)`.

## Work summaries (`GET /api/research/work`, batches, Review snapshot)

Additive fields from `data-model.md`: `claimedAt`, `outcome`, `endReason`, `batchOrigin`
on work items, `waiting` on batch summaries. Existing fields unchanged. The Review snapshot
gains nothing (Review reads the work list, N9).

## `POST /api/research/preview` (optional field)

`compare_with`: the id of an earlier preview. The answer then has `changes`
(`comparable`, `no_longer_listed`, `newly_listed`, `renamed`, `rows`).
`rows_of` (optional, read only with `compare_with`): album ids whose present rows `rows` holds. A kept preview can be compared
after it is too old to confirm; one that was evicted (8 are kept) answers
`comparable: false`. A request without the field is answered as before. Keys are
`snake_case`, as everywhere on this route; `renamed` is `[{from, to}]` (album ids).
`no_longer_listed` also has `ids`, all of them (not capped at 100), so the dialog can drop
the ticks it holds for them.

## Unchanged, relied on

`POST /api/research/preview`, `POST /api/research/confirm` (refuses a preview made for
other assistants), pairing creation, the Claude Desktop hand-off, `events/poll`,
`events/stream`, `work.claim` (cap 25), per-item completion.

## Skill

`SKILL.md` `metadata.version` 1.2.0: cursor first, then list, then listen; list again on
reconnect and `truncated`; skip handled event ids.
