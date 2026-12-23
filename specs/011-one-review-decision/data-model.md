# Data model: Review snapshot

No table changes. The snapshot is derived on each read.

## ReviewSnapshot

| Field | Meaning |
| --- | --- |
| `revision` | Monotonic within a run of the app, taken under one lock with the start of the read; a UI holding a higher one ignores a lower one, and forgets its held number when the event stream reopens |
| `albums` | `AlbumDecision[]`, most urgent first, then artist/title sort key |
| `groups` | `GroupDecision[]` |
| `requests` | `PermissionRequest[]` (pending approvals) |
| `counts` | Each with its unit: `albums` (rows: album rows + group rows), `requests` (permission requests), `by_check` (findings per check), `suggestions` (albums), `failures` (albums), `waiting` (albums with only work in progress) |
| `incomplete` | Names of parts that could not be read or were cut off; empty when whole |
| `checks_failed` | Check ids whose last run failed or never completed on this library |
| `working` | Whether research is queued or running (scan and sweep state come from their own feeds) |

## AlbumDecision

| Field | Meaning |
| --- | --- |
| `album_id` | Stable identity; the row key |
| `title`, `artist` | Via the one accessor (rule 4) |
| `missing` | `missing_since` is set |
| `next` | `{ kind, ref }`: `failed_request`, `question`, `suggestion`, `finding`, or `open_album` for a Missing album |
| `rank` | Urgency of the first item, lower first; the page merges album and group rows by it (at equal rank, album rows first) |
| `items` | `Item[]` in next-action order; waiting requests (queued, claimed, running) last, so they can be cancelled from the row |
| `in_progress` | Count of requests queued, claimed or running |

## Item

`finding` (`id`, `check_id`, `severity`, `summary`) or `request` (`id`, `group_id`,
`kind`, `state`, `asks_question`). An item belongs to exactly one album row.

## GroupDecision

`finding_id`, `check_id`, `severity`, `summary`, `rank`, `members` (album ids and labels read from
the stored detail, for display only), `anchor_album_id` when the finding has one.

## PermissionRequest

`id`, `title`, `album_id?`, `expires_at`.

## Rules

- An album appears in `albums` iff it has at least one open, not ignored, non-group
  finding, or a request `awaiting_review` or `failed`.
- A group finding never appears in any album's `items`.
- `counts.albums == albums.len() + groups.len()`.
- A Missing album's `next.kind` is always `open_album`.
- Order is total and depends only on the data, so equal data gives equal order.

## UI state (not stored)

- `skipped`: set of row ids for the visit.
- `expanded`: the row whose items are shown; a link naming a finding or request expands
  its row.
