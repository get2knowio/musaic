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

The answer holds only the assistants. The Claude Desktop report and the list of supported
hosts are not part of it (N14): the report reads files no event reports, so setup asks the
existing `GET /api/agent/claude-desktop`.

**Work item** (`DelegatedItem`) additions only: `claimedAt` (start of the current attempt,
while held), `outcome` (awaiting review only: `proposal`, `no_match`, `needs_input`),
`endReason` and `batchOrigin` (`research_all`, `fix_all`, or null for a request made on its
own). `holder` (claimed or running only), `attempts`, `maxAttempts`, `lastHeartbeatAt`,
`leaseExpiresAt`, `lastError` and `waitingForAgent` exist already; the rule behind
`waitingForAgent` is corrected (N5). The agent's `WorkSummary` is not changed.

**`endReason`** (N6), from the latest attempt's `terminal_reason` or, for a cancelled
request, `last_error`:

| State | `endReason` |
|---|---|
| queued again after an attempt, or failed | `lease_expired`, `released`, `revoked`, `failed` |
| failed while applying its answer | `apply_failed` |
| cancelled | `stale_context` when the album changed or the library was replaced, else `cancelled` (who cancelled is not stored) |
| any other | none |

`lastError` is the assistant's own text after a release or a failure and is shown as the
assistant's words, never as Musaic's reason.

**Batch totals** additions: `waiting` beside the existing counts: every queued request of
the batch when no eligible assistant is listening, else 0 (N26).

**Preview** (`research.preview`), optional `compare_with` preview id (N11): the answer then
has `changes`: `comparable`, `no_longer_listed` and `newly_listed` (a count and at most 100
album names each) and `no_longer_listed` also carries all the ids, so held ticks can be dropped;
`renamed` (old and new album id, so ticks follow a rename); `rows`, the present rows of the
albums the request named in `rows_of` (the ticked-out ones), so the dialog's counts leave out
what they ask now even outside its window. Without `compare_with` the answer is as before.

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
- A revoke returns the pairing's held requests to the queue, or fails them when attempts are
  spent, in its own transaction (N7).
- A claim or completion refused because the album's facts changed cancels that one request
  (`stale_context`). A Missing or unreadable album, an album held by an unfinished save or
  conversion, and a rename whose context is not yet re-derived, leave it queued (N8). A
  request held during a rename is re-derived when it is back in the queue.
- A claim reads in its own transaction whether the pairing was revoked, so a revoke that
  commits first leaves the pairing nothing (N7).
- Setup writes only: a pairing (existing operation), the two research rights (new
  operation, which widens the pairing's scope when it lacks one and sets the policy to
  Allow, in one transaction; N2), what the host installation flow already writes.
