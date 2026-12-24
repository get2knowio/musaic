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

All names in JSON are `snake_case`. File names are names inside the album's folder; no
absolute path is ever sent.

## `editions.held`

```text
{ album_id, presence: "present"|"missing",
  files: [{file, disc|null, number|null, title|null, duration_s|null}],
  stored_match: null | {group_id, release_id|null},
  compared_with: release_id|null, owned_by_stored_match: null,
  multi_disc: bool, research_waiting: bool,
  editions: [{release_id, group_id, title|null, artist|null, date|null, country|null,
              format|null, labels: [], catalog_numbers: [], barcode|null,
              tracklist_complete, matches_hint,
              tracks: [{disc, number, position, title|null, duration_ms|null}],
              art: {state: "held"|"none"|"unknown", reason|null},
              comparison: {reading: "complete"|"incomplete_copy"|"different_edition"|"cannot_tell",
                           reasons: [{code, count|null}],
                           paired: [{file, disc, number, title_differs: bool|null, duration_diff_ms|null}],
                           missing_on_disk: [{disc, number, title|null}],
                           extra_on_disk: [file],
                           disc_counts: [{disc, edition, files}],
                           unknown: [code]}}],
  indistinguishable: [[release_id]], revision, looked_up_at|null,
  truncated: null | {shown, total|null, reason|null} }
```

With nothing held: an empty list and `revision` 0. A Missing album: `files` is empty and
every reading is `cannot_tell` with `album_missing` (N20).
Errors: `NotFound` (404) unknown album; `NoLibrary` (409).

## `editions.look_up`

Request: `{hint?: text}`. Result: as `editions.held`, after the lookup.
Errors: `NotFound` (404); `NoLibrary` (409); `Unavailable` (503: offline, or nothing was
obtained from the catalog; the held set is unchanged); `Conflict` (409) when the album is
Missing and has no stored match to browse from. A page that fails after others succeeded
keeps the editions seen and sets `truncated.reason`. Never stores a match; publishes no
event. Two calls for one album with one hint share one run.

## `editions.preview`

Request: `{release_id, unticked?: [change id], kinds?: ["match"|"tags"|"cover"|"files"],
staged_art?: token}`.

```text
{ album_id, release_id, presence, folder, kinds: [..], derived_from,
  changes: [{id, kind: "match"|"tag"|"cover"|"file", group: "verified"|"conflict"|"excluded",
             reason: null | {code, with|null, detail|null},
             file|null, field|null, old|null, new|null,
             files: [{file, old|null}],
             cover: null | {embedded, sidecars: [name], new: null | {ref, mime, width|null, height|null}},
             source: "edition"|"stored_match"|"files"|"collector",
             certainty: "verified"|"likely"|"unknown",
             marks: ["overwrite"|"rename"|"replacement"],
             effects: [{what: "tags"|"rename"|"embed_art"|"write_sidecar"|"remove_sidecar"|"tags_sidecar",
                        before, after|null}],
             requires: [id], inseparable: null|code, ticked}],
  removed: [{id, needed, kind, field|null, file|null}] }
```

Errors: `NotFound` (404, album); `NoLibrary` (409); `Gone` (410) when `release_id` or the
`staged_art` token is no longer held; `InvalidInput` (422) for an unknown kind. Unknown ids
in `unticked` are ignored. A POST because of its body; it is a read and is covered by the
reads-only test.

## `editions.stage_cover`

Request: a multipart `cover` file (25 MiB limit) or `{"url": "https://…"}`.
Result: `{token, mime, width, height}`.
Errors: `InvalidInput` (422: not an image, address refused, with the reason); `TooLarge`
(413); `Upstream` (502: the address could not be fetched); `Unavailable` (503: offline);
`NotFound` (404), `NoLibrary` (409). Held in memory only.

## `editions.cover`

`ref` is a held `release_id` or a staged token. Result: image bytes, `no-store`.
Errors: `NotFound` (404). Never fetches.

## UI contract

- Query keys `["album-editions", id]` and `["album-editions-preview", id, release, unticked, kinds, art]`,
  both `staleTime: Infinity`, both outside the event invalidation map, each with a comment
  saying why: events mark the open comparison stale and only "Refresh" refetches.
- Mutation handlers call no `invalidateQueries`; the lookup writes its answer into
  `["album-editions", id]` as the album lookup does today.
- The hint field submits nothing on Enter; "Look up editions" is a button of its own.
- The dialog has "Done" and "Skip"; no control that writes.
