# Contract: the `editions` operations and their routes

All routes are under the existing gates (loopback, Host / Origin, launch cookie). None
writes to the database, the library or the keyring. Each gets a row in
`docs/operations.md` and an entry in `EXTRA_ROUTES` where needed.

| Method and path | Operation | Guard | Network |
|---|---|---|---|
| `GET /api/albums/{id}/editions` | `editions.held` | none | never |
| `POST /api/albums/{id}/editions/look-up` | `editions.look_up` | none | yes, paced |
| `POST /api/albums/{id}/editions/preview` | `editions.preview` | none | never |
| `POST /api/albums/{id}/editions/art` | `editions.stage_cover` | none | only for an address |
| `GET /api/albums/{id}/editions/art/{ref}` | `editions.cover` | none | never |

## `editions.held`

Result: the album's files as compared (name, title, duration), the stored match (group,
release or none, and whether it names an edition), the held editions with their
`Comparison`, `revision`, `looked_up_at`, `truncated`, and whether a research proposal is
waiting for the album. With nothing held: an empty list and `revision` 0.
Errors: `NotFound`.

## `editions.look_up`

Request: `hint` (optional text). Result: as `editions.held`, after the lookup.
Errors: `NotFound`; `Unavailable` (offline, or the catalog did not answer; the held set is
unchanged); `Conflict` when the album is Missing and has no stored match to browse from.
Never stores a match; publishes no event. Two calls for one album at once share one run.

## `editions.preview`

Request: `release_id` (must be held), `unticked` (change ids), `kinds` (optional subset),
`staged_art` (optional token).
Result: `ChangePlan` (see `data-model.md`).
Errors: `NotFound` (album); `Stale` when `release_id` is no longer held (the UI offers
the lookup again); `Invalid` for an unknown kind. Unknown ids in `unticked` are ignored.
A POST because of its body; it is a read and is covered by the reads-only test.

## `editions.stage_cover`

Request: either image bytes (25 MiB limit) or `url`. An address must pass
`check_public_url`. Result: a token and the image's dimensions and type.
Errors: `Invalid` (not an image, too large, address refused, with the reason);
`Unavailable` (could not fetch). Held in memory for the album's held set only.

## `editions.cover`

`ref` is a held `release_id` or a staged token. Result: image bytes, `no-store`.
Errors: `NotFound`. Never fetches.

## UI contract

- Query keys `["album-editions", id]` and `["album-editions-preview", id, release, unticked, kinds, art]`,
  both `staleTime: Infinity`, both outside the event invalidation map, each with a comment
  saying why: events mark the open comparison stale and only "Refresh" refetches.
- Mutation handlers call no `invalidateQueries`; the lookup writes its answer into
  `["album-editions", id]` as the album lookup does today.
- The hint field submits nothing on Enter; "Look up editions" is a button of its own.
- The dialog has "Done" and "Skip"; no control that writes.
