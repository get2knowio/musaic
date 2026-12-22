# Contract: the bulk fix request

`POST /api/checks/{check_id}/quick-fix-all` → operation `fixes.quick_fix_all`.

## Request

| Part | Value |
| --- | --- |
| Query `confirmed` | Required. Non-negative integer: the number of open findings of the check that the collector confirmed. |
| Query `research` | Optional. `1` or `true`. |
| Any other query parameter | Refused. |
| Body | None. |
| `Accept` | `text/event-stream`, as today. |

## Answers, in validation order

| # | Condition | Status | Body |
| --- | --- | --- | --- |
| 1 | A query parameter other than `confirmed` and `research` | 422 | names the parameter; nothing runs |
| 2 | `confirmed` missing or not a non-negative integer | 422 | names `confirmed` |
| 3 | A restore is running | 409 | the existing Busy answer |
| 4 | Unknown check | 404 | the existing answer |
| 5 | The check's open findings (not ignored, not resolved) are not `confirmed` in number | 409 | a plain sentence and `open`: the current number |
| 6 | Otherwise | 200 | the stream: `start`, `progress`…, `done` (or `error`), unchanged |

Rows 1 and 2 are parsing and belong to the route. Rows 3 to 5 are the operation's, in that order: guard, lookup, count.

## Guarantees

- A refusal at rows 1, 2 or 5 writes nothing, creates no research request and no batch, publishes no event and sends no stream item.
- The count in row 5 is taken from the same listing the run iterates. There is no second query.
- `start.total` of an accepted run equals `confirmed`.
- Missing albums are counted in `confirmed` (their findings are open) and are skipped by the run, as today.
- The operation takes a typed request (`research`, `confirmed`) and returns `OpError::Conflict` with the open count as typed details; it knows no status code.
- The face renders that refusal itself as `{"detail", "open"}`: the generic error rendering carries only `detail`.
- The listing stops at 10 000 rows, so a check at or above that number cannot be confirmed; the UI withholds the bulk action there.

## Tests

- `musaic-app/tests/ops_fixes.rs`: accepted when equal; refused when lower, higher and zero-versus-some; nothing written and no event on refusal.
- `musaic-api/tests/check_fixes_http.rs`: rows 1, 2 and 5 with exact statuses and bodies; `album=` is row 1.
- `musaic-api/tests/inventory.rs`: the query declaration `research`, `confirmed`.
- `musaic-api/tests/stream_equivalence.rs`: unchanged frames for an accepted run.
- Existing callers pass the count they list: `musaic-app/tests/` (`ops_fixes`, `ops_agent`, `ops_agent_events`, `ops_jobs_batches`, `claim_many_scale`) and `musaic-api/tests/` (`golden_check_fixes`, `wired_golden`, `check_fixes_http`, `quick_fix_no_pause`, `genre_hint`, `deliberate`). No golden file changes.
- `docs/operations.md`: the route's row states the order above.
