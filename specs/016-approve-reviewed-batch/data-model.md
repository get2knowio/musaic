# Data model: Approve a reviewed batch in Assisted mode

No database change.

## Prepared batch (memory, `musaic-app`)

| Field | Meaning |
|---|---|
| `id` | random hex |
| `library` | library epoch at preparation |
| `scope` | `category{filter}` \| `page` \| `selection` \| `all` |
| `members` | ordered: album id, display artist and title, track count, `editions_compared`, changes, frozen state, and for a cover its own copy of the edition |
| `left_out` | ids asked for (for `all`, albums that had something to approve) that are not members, with reason: `nothing_eligible`, `missing`, `unfinished_save`, `proposal_waiting`, `conversion_unfinished`, `shared_folder`, `skipped_for_now` |
| `excluded` | set of change ids (`<album id>:match`, `<album id>:cover`) |
| `review_ids` | Review's album, group and request ids at preparation, to say "new items" (its revision rises with every read) |

Change: `kind` (`match` \| `cover`), `id`, `effects` (music files, cover files).

Frozen per member: the stored match (group, release, score, chosen, blocked), and name, size
and modification time of its FLACs and cover files.

Also frozen: which folder on disk the album's row named (its identity, not its spelling). At
the member's turn a folder that is now another one, for example a link pointed into another
member's folder, is skipped as changed.

Totals (derived): `albums`, `changes`, `music_files`, `cover_files`, `digest` (over the batch
id, the included change ids, their frozen values and the totals).

Rules: membership never changes after creation. `excluded` only names change ids of members.
A batch is dropped on approval, discard, library change, restore, a switch to Manual,
restart, or when a fifth is prepared.

## Batch record (files under `<config dir>/album-save-batches/`)

`<id>.json`: `version` 1, `id`, `request_key`, `request_digest`, `library_epoch`, `mode`, `scope`,
`totals`, `started_at`, `ended_at`, `state`, `dismissed_at`, `members[]` (`album_id`,
`artist`, `title`, `changes[]`), `excluded[]` (change ids), `left_out[]`.

`<id>.outcomes.jsonl`: one line per member reached: `album_id`, `outcome`, `reason`,
`save_id`.

States: `running` → `finished` \| `finished_with_problems` \| `stopped`; `running` found at
start → `interrupted`. A run that stops unexpectedly, or whose outcomes can no longer be
recorded, is `interrupted` too, at once. A state that cannot be written still ends the run in
the app, so the next batch is not refused; the next start reads the file.

Outcomes: `saved`, `partly_saved`, `failed`, `skipped`, `not_reached`, `unfinished` (the save
cannot be accounted for yet). Skip reasons: `changed`, `missing`, `busy`, `unfinished_save`,
`shared_folder`. A partly saved or failed member carries its save's first reason code.

## Save record

`SaveRecord.batch_id: Option<String>` (`#[serde(default)]`, record version unchanged).

## Event

`AlbumBatchChanged { batch_id }`: a report; relay family `saves`. Published at the start, at
the end, on dismissal and at most twice a second between.
