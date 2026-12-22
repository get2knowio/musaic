# Data model: Keep cleanup actions inside the visible selection

Nothing is stored. No table, column or setting changes. These are the values the UI derives and the one value the bulk request gains.

## View scope (derived, `frontend/src/lib/reviewScope.ts`)

| Field | Type | Meaning |
| --- | --- | --- |
| `kind` | `whole-check` \| `narrowed` \| `all-open` \| `kind-list` \| `ignored` \| `stale` \| `loading` \| `unavailable` | What the Review list is |
| `check` | check id or none | The chosen check |
| `album` | album id or none | The album filter |
| `finding` | finding id or none | The finding a link names |
| `job` | request id or none | The request a link names |
| `stale` | list of `album` \| `check` \| `finding` \| `request` | What the address names that no longer exists (only when `kind` is `stale`) |

Rules:

- `whole-check` requires `check`, and no `album`, `finding` or `job`.
- Any `album`, `finding` or `job` makes the view `narrowed`, unless one of them is stale.
- `loading` while a list needed to decide (checks, findings, albums, requests) has not loaded. A view is never `stale` while `loading`.
- `stale` wins over `narrowed`: a stale view offers no action on findings, only the reset.
- `unavailable` when a list needed to decide failed to load. It is neither stale nor a bulk offer; the existing source notice explains it.
- A `job` that names a request in progress or finished is not stale: Review opens Activity at it, as today.

## Bulk offer (derived)

| Value | When |
| --- | --- |
| `offer { count }` | `kind` is `whole-check`, the check has a bulk label and a consequence statement, `open_count` is a positive number below the findings list limit |
| `withheld { reason: "count-unknown" }` | `whole-check` but `open_count` is missing or has reached the list limit: shown as a short notice |
| `none` | every other view: nothing is rendered |

`rowsShown < count` adds "includes N not shown here" to the label and to the confirmation.

## Consequence statement (static table, `frontend/src/lib/fixConsequences.ts`)

| Field | Type | Meaning |
| --- | --- | --- |
| `check` | check id | Key |
| `fileEffects` | list of `tags` \| `sort-tags` \| `track-numbers` \| `renames` \| `embedded-cover` \| `cover-sidecar` \| `none` | Every kind of change a fix of this check can make |
| `canDelegate` | boolean | Whether what cannot be settled can be sent to an assistant |
| `single` | sentence | For one album |
| `bulk` | sentence | For the whole check |

All eight checks have a row; the three with their own preview dialog are marked so and keep those dialogs. A check without a row has no bulk offer and no fix shortcut (FR-018). A unit test compares the table's checks with the checks list the backend reports, so a new check cannot ship without a statement.

## Fix request (the hint dialog's two outcomes)

| Hint | Sent | Files | Delegation |
| --- | --- | --- | --- |
| empty | `POST …/fix` with no body | the check's `fileEffects`, for what the catalog settles | the remainder, when `canDelegate` |
| typed | `POST …/fix {"hint"}` | none now | the album and the hint |

## Bulk run request (the one changed wire value)

| Parameter | Type | Required | Meaning |
| --- | --- | --- | --- |
| `research` | `1` or `true` | no | Send what cannot be settled to the assistant |
| `confirmed` | non-negative integer | yes | The number of open findings the collector confirmed |

State of the bulk confirmation: `idle → confirming(n) → starting → running → done | stopped`, and `starting → confirming(n')` when the run is refused with a new count. `confirming` has no start action while another run is `running`.

## Finding link

`/review?check=<check>&album=<album>&finding=<id>` and `/library/<album>?finding=<id>`. A link is stale when the finding is not open, or its album or check is unknown.
