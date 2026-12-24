# Data model: Approve a reviewed batch in Assisted mode

No database change.

## Prepared batch (memory, `musaic-app`)

| Field | Meaning |
|---|---|
| `id` | random, 22 url-safe characters |
| `library` | library epoch at preparation |
| `scope` | `category{filter}` \| `page` \| `selection` \| `all` |
| `members` | ordered: album id, display artist and title, track count, changes |
| `left_out` | ids asked for but not eligible, with reason (`nothing_eligible`, `missing`, `unfinished_save`, `proposal_waiting`, `shared_folder`, `cover_limit`) |
| `excluded` | set of change ids (`<album id>:match`, `<album id>:cover`) |
| `review_revision` | Review's revision at preparation, to say "new items" |

Change: `kind` (`match` \| `cover`), `id`, `frozen` (anchor release ids and score for a
match; held image digest for a cover), `effects` (music files, cover files).

Totals (derived): `albums`, `changes`, `music_files`, `cover_files`, `digest`.

Rules: membership never changes after creation. `excluded` only names change ids of
members. A batch is dropped on approval, discard, library change, restore, restart, or
when a fifth is prepared.

## Batch record (file, `<config dir>/album-save-batches/<id>.json`)

`version` 1, `id`, `key`, `request_digest`, `library`, `scope`, `totals`, `started_at`,
`ended_at`, `state`, `members[]`: `album_id`, `artist`, `title`, `changes[]` (kinds),
`outcome`, `reason`, `save_id`.

States: `running` → `finished` | `finished_with_problems` | `stopped`; `running` found at
start → `interrupted`.

Outcomes: `saved`, `partly_saved`, `failed`, `skipped`, `not_reached`. Skip reasons:
`changed`, `missing`, `busy`, `unfinished_save`, `shared_folder`.

## Save record

`SaveRecord.batch_id: Option<String>` (`#[serde(default)]`, record version unchanged).

## Event

`AlbumBatchChanged { batch_id }`: a report; relay family `saves`.
