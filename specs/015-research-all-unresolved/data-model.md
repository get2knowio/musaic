# Data model: Research all unresolved albums

## `local_attempts` (new table)

| Column | Meaning |
|---|---|
| `album_id` | the album (primary key with `inputs_digest`) |
| `inputs_digest` | what the attempt was made against: a digest of the database facts a lookup reads (research.md D1) |
| `outcome` | `matched`, `no_match`, `ambiguous`, `failed` |
| `reason` | for `failed`: `offline`, `service`, `audio_incomplete`; else null |
| `cover` | `found`, `none`; null when not known |
| `unmatched_tracks` | tracks the lookup could not place; null when not known |
| `at` | when (unix milliseconds) |

Latest row per album is the one read. Completed = digest equals the album's present digest
and outcome is not `failed`; a `failed` outcome never replaces a completed row for the same
digest. Moves with the album on rename and adoption; removed with it, and by a merge. Kept
at most three rows per album, the completed row for the present digest never pruned.

## `work_batches` (changed)

`origin` text not null default `fix_all`, values `fix_all`, `research_all`. `check_id` stays
`NOT NULL`, empty for `research_all` and read as none.

## `delegated_work` (changed)

`attempt_digest` text, nullable: the digest the request was made against. Null on requests
from before the upgrade, which are never counted as settled.

## Question and exclusion (values, not stored)

```text
Question  = {album_id, kind: "identification"|"metadata"|"artwork",
             request_kind: "metadata.identify"|"metadata.correct"|"cover.research",
             edition: bool}
Exclusion = {album_id, kind|null, reason}
```

Reasons: `awaiting_approval`, `ignored`, `rejected_release`, `missing`, `attempt_failed`,
`no_attempt`, `duplicates`, `layout_only`, `held`, `settled`,
`waiting_for_identification`. A question with a pending request is kept and flagged
`already_requested`.

## Preview (memory, by `preview_id`)

Library epoch, scope, ordered questions, the assistants that may take work, created time.
Bounded (the last eight previews, fifteen minutes).

## Confirmation result

```text
{batch_id|null, queued, already_requested, settled, blocked, failed,
 blocked_albums: [{album_id, reason}], failed_albums: [{album_id, reason}]}
```
