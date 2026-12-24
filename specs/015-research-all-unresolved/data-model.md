# Data model: Research all unresolved albums

## `local_attempts` (new table)

| Column | Meaning |
|---|---|
| `album_id` | the album (primary key with `inputs_digest`) |
| `inputs_digest` | what the attempt was made against: the album's revision inputs |
| `outcome` | `matched`, `no_match`, `ambiguous`, `failed` |
| `reason` | for `failed`: `offline`, `service`, `audio_incomplete`; else null |
| `at` | when |

Latest row per album is the one read. Completed = digest equals the album's present digest
and outcome is not `failed`. Moves with the album on rename, merge and adoption; removed
with it. Kept at most the last three rows per album.

## `work_batches` (changed)

`check_id` nullable; `origin` text not null default `fix_all`, values `fix_all`,
`research_all`.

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
