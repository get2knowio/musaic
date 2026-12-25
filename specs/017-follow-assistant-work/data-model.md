# Data model

## Stored

| Where | Change |
|---|---|
| pairing row (`musaic-db/src/agent.rs`) | new nullable `last_listened_at` (schema v27; fixture `v26-*.db` for the migration test) |

Nothing else is stored. No late answer, no setup session, no copy of a preview.

## Derived at read time

**Assistant readiness** (`agent.research_readiness`), per unrevoked pairing:

| Field | Meaning |
|---|---|
| `id`, `name` | references |
| `setup` | `added` (never exchanged a token) or `authenticated` |
| `listening` | `now`, or `last` with a time, or `never` |
| `missingRights` | subset of the two research rights |
| `eligible` | `missingRights` is empty |

plus `host`: the existing Claude Desktop report, and `supportedHosts`.

**Work summary** additions: `waiting` (bool), `holder` (name, only claimed/running),
`attempt`, `claimedAt`, `renewedAt`, `leaseEndsAt`, `outcome` (awaiting review only:
`proposal`, `no_match`, `needs_input`), `endReason` (`stale_context`, `lease_expired`,
`revoked`, `cancelled_by_collector`, `failed`).

**Batch totals** additions: `waiting` beside the existing counts.

**Review child** additions: `contributor`.

## States shown

Assistant: added → authenticated → listening now ⇄ last listened <time>; revoked ends it.

Request: queued (waiting for a prompt | an assistant is listening) → claimed (holder) →
running → awaiting review (suggestion | no match | needs input) → applied | dismissed;
or failed | cancelled (reason). A claim that runs out returns to queued with the attempt
raised, or fails when attempts are spent.

## Rules

- `waiting` = state is queued AND no eligible pairing is listening now.
- `holder` is absent unless the state is claimed or running.
- Setup writes only: a pairing (existing operation), the two research rights (new
  operation), what the host installation flow already writes.
