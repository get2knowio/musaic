# Contract: the `research` operations

Under the existing gates. JSON names are `snake_case`. No path is sent.

| Method and path | Operation | Writes | Network |
|---|---|---|---|
| `POST /api/research/preview` | `research.preview` | nothing | never |
| `POST /api/research/confirm` | `research.confirm` | request rows, their history, a batch | never |

## `research.preview`

Request: `{scope: {kind: "all"} | {kind: "matching", filter} | {kind: "selected", album_ids}
| {kind: "album", album_id}, offset?, limit?}`; `filter` is `{kind:
"all"|"check"|"suggestions"|"failed", check?, album?}`, the Review filter. Unknown fields are
refused.

Answer:

```text
{ preview_id, albums: n, questions: {identification, metadata, artwork},
  already_requested: n,
  rows: [{album_id, title, artist, questions: [{kind, edition, already_requested}]}],  // a window
  exclusions: [{reason, albums: n, sample: [{album_id, title}]}],
  shared: ["album_title","artist","track_titles","file_names","hint"],
  assistants: [{pairing_id, name, may_take_work, listening, permissions: [{kind, decision}]}],
  confirmable: bool, not_confirmable_reason: null|"no_assistant"|"nothing_eligible",
  hint_limit: 1000 }
```

Errors: `NoLibrary` (409); `InvalidInput` (422) for an unknown scope or album.

## `research.confirm`

Request: `{preview_id, removed: [album_id], hint: string|null}`.

Answer: an event stream, as quick-fix-all's: `start` `{batch_id|null, total}`, `progress`
`{done, total}`, then `done` with the confirmation result of the data model. A client that
goes away stops the run; what was queued stays, and confirming again completes it.
Refusals are statuses before the first event, and none of them queues anything:
`Gone` (410) unknown or expired preview; `Conflict` (409) with `library_changed` or
`assistants_changed`; `InvalidInput` (422) hint over 1000 characters (code points); `Busy` (409) during a
restore.

Cancelling uses the existing `POST /api/research/batches/{id}/cancel`.
