# Contracts

Every route is a face over one operation (`docs/operations.md` gets a row each).

## `GET /api/agent/research-readiness` → `agent.research_readiness`

```json
{ "assistants": [ { "id": "…", "name": "…", "setup": "authenticated",
    "listening": { "state": "last", "at": "2026-12-25T10:00:00Z" },
    "missingRights": [], "eligible": true } ],
  "host": { "…": "the existing Claude Desktop report" },
  "supportedHosts": ["claude-desktop", "claude-code"] }
```

No path, token or secret. Refreshed by `AgentStateChanged` (`pairings`, `hosts`).

## `POST /api/agent/pairings/{id}/research-rights` → `agent.grant_research_rights`

Empty body. Sets the two research rights to Allow; 404 unknown or revoked; idempotent.
Publishes `AgentStateChanged(pairings)`. Audit entry in the same transaction.

## Work summaries (`GET /api/research/work`, batches, Review snapshot)

Additive fields from `data-model.md`. Existing fields unchanged.

## Unchanged, relied on

`POST /api/research/preview`, `POST /api/research/confirm` (refuses a preview made for
other assistants), pairing creation, the Claude Desktop hand-off, `events/poll`,
`events/stream`, `work.claim` (cap 25), per-item completion.

## Skill

`SKILL.md` `metadata.version` 1.2.0: cursor first, then list, then listen; list again on
reconnect and `truncated`; skip handled event ids.
