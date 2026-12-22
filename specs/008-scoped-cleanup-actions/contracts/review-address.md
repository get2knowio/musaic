# Contract: Review addresses and what each view may offer

## Parameters

| Parameter | Meaning | New |
| --- | --- | --- |
| `check=<id>` | One check's open findings | |
| `kind=proposed\|failed\|approvals` | Proposed changes, failed requests, or approvals | |
| `show=ignored` | Ignored findings | |
| `album=<id>` | Narrows to one album | |
| `finding=<id>` | Names one finding: highlighted and focused; clearing the album filter drops it too | yes |
| `job=<id>` | Names one request: highlighted and focused | focus is new |
| `all=1` | Lifts the row cap | |

`reviewUrl()` gains `finding`. `findingUrl(finding)` returns `check`, `album` and `finding` together. The album panel's links to Review always carry the album.

## What a view offers

| View | Bulk action | Single-finding actions | Message |
| --- | --- | --- | --- |
| `check`, nothing else | Yes, if the count is exact and the check has a statement | Yes | When rows are capped: the label says how many are not shown |
| `check` + `album` | No (not rendered) | Yes | Album chip, as today |
| `check` + `album` + `finding` | No | Yes; the named row is highlighted and focused | |
| `album` only, or All open | No (as today) | Yes | |
| `kind=failed`, no album | "Clear failed", with the real number | Per-request actions | |
| `kind=failed` + `album` or `job` | No | Per-request actions | |
| Stale album, check, finding or request | No | No | "This link points to … that is no longer …" and "Reset filters" |
| `job` naming a request in progress or finished | No | n/a | Not stale: opens Activity at it, as today |
| A needed list failed to load | No | As the loaded lists allow | The existing source notice; never the stale message |
| Needed data not loaded | No | No | The existing loading state |

"Reset filters" goes to `/review` with no parameters.

## Requests a narrowed view may send

Allowed: single-finding fix, ignore and undo, the dialog fixes of one finding, per-request decisions. Never: `POST /api/checks/{id}/quick-fix-all`, `DELETE /api/ai/jobs?status=failed`.

## Links into the album

A Review row's album title links to `/library/<album>?finding=<id>`. The album panel scrolls its findings into view and focuses that finding. A `finding` the album does not have open is ignored by the panel without a write. `finding` is dropped from the address when the panel closes and is not part of the remembered Library address. The panel opens its findings section (and the ignored sub-list, for an ignored finding) to show it.

## Tests

`frontend/src/lib/reviewScope.test.ts` covers every row of the table above. `frontend/src/pages/review.test.tsx` records every request URL and asserts the "never" list for each narrowed view, by mouse and by keyboard.
