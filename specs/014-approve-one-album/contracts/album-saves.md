# Contract: the `album_saves` operations, the preview's approval, and the mode

All routes are under the existing gates (loopback, Host / Origin, launch cookie). JSON
names are `snake_case`. File names are names inside the album's folder; no absolute path is
sent. Each route gets a row in `docs/operations.md`.

| Method and path | Operation | Writes | Network |
|---|---|---|---|
| `POST /api/albums/{id}/editions/preview` | `editions.preview` (changed) | nothing | never |
| `POST /api/albums/{id}/saves` | `album_saves.approve` | files, catalog, record | only a full-size cover |
| `GET /api/albums/{id}/saves/current` | `album_saves.current` | nothing | never |
| `GET /api/album-saves` | `album_saves.list` | nothing | never |
| `GET /api/album-saves/{save}` | `album_saves.get` | nothing | never |
| `POST /api/album-saves/{save}/reconcile` | `album_saves.reconcile` | record; a caught rename | never |
| `POST /api/album-saves/{save}/dismiss` | `album_saves.dismiss` | record | never |
| `PUT /api/settings/cleanup-mode` | `settings.set_cleanup_mode` | settings | never |

## `editions.preview` (changed)

Request: `{sources: [Source], unticked: [change id], ticked: [change id], staged_art: ref|null,
kinds: [kind], derived_from|null}` (the names spec 013 already sends, N10). `ticked` belongs
to Manual and `unticked` to Assisted; a request carrying both is 422.
The spec 013 form `{release_id, …}` is read as one `edition` source.

The answer gains:

```text
approval: null | {library, files, settings, evidence, selection},
effects: {catalog: n, tags: n, names: n, beside: n},
blocked: null | "album_missing" | "save_unfinished" | "stale" | "nothing_selected",
unfinished_save: null | save_id
```

`approval` is null whenever `blocked` is not. In Manual every change has `ticked: false`
unless the request names it in `ticked: [change id]`; in Assisted the request's `unticked`
applies as in spec 013.

## `album_saves.approve`

Request:

```text
{ request_key,                       // random, made when Approve is activated
  sources, unticked|ticked, staged_art, kinds,  // exactly what the preview was asked
  approval: {library, files, settings, evidence, selection} }
```

Answer `202`: `{save: Save}` with `state: "running"`; progress and the end arrive as
`AlbumSaveChanged`. The save continues if the client goes away.

A repeated `request_key` with the same content answers `200 {save: Save}` with the recorded
save, whatever its state, and writes nothing.

Errors, none of which writes anything:

| Error | Status | When |
|---|---|---|
| `NotFound` | 404 | unknown album |
| `Conflict` | 409 | the album is Missing, as elsewhere in the app (N9); body `{reason: "album_missing"}` |
| `InvalidInput` | 422 | nothing selected; an inconsistent selection; a malformed key |
| `Stale` | 409 | a digest differs; body `{changed: ["library"|"files"|"settings"|"evidence"|"selection"]}` |
| `KeyReused` | 409 | the key is known with other content |
| `Busy` | 409 | the album has a running writer or an unfinished save; body names which |
| `Busy` | 409 | a restore is in progress, as elsewhere in the app (N9) |

## `Save`

```text
{ save_id, album_id, album: {title, artist}, state, mode, approved_at, finished_at|null,
  other_library: bool, dismissed: bool,
  counts: {confirmed, skipped, failed, unverified, pending},
  steps: [{id, group, file|null, change_ids, summary: {field|null, old|null, new|null},
           outcome|null, reason|null}] }
```

## `album_saves.list`

`GET /api/album-saves?album={id}` → `{saves: [Save without steps], revision}` newest
first, the last 90 days plus every unresolved save.

## `album_saves.reconcile`

Reads the files of every step without an outcome and records one. Completes or reverses a
rename caught half-way. Answers `{save: Save}`. `Busy` if the album has a running writer;
`Conflict` (409) with `other_library` if the save is not of the current library.

## `album_saves.dismiss`

Marks an ended save as seen. `Conflict` (409) for a running or unfinished save.

## `settings.set_cleanup_mode`

Request `{mode: "assisted"|"manual"}` → `{mode}`. Anything else: `InvalidInput` (422; the UI preferences write answers 400, this one follows
this contract, N27).
Publishes `SettingsChanged`. The settings read gains `cleanup_mode`.

## Refusals in Manual

`fixes.quick_fix_all` and the artist-sort apply answer `Refused` (403) with code
`manual_mode` and change nothing.

## Withdrawn (slice 7)

| Route | Replaced by |
|---|---|
| the one-album apply stream as the corrections panel calls it | source `stored_match` |
| the cover upload | source `supplied_cover` |
| the filename fix's apply for one finding | source `file_names` |
| the one-finding fix for tags out of sync, track gaps, no cover art | sources `stored_match` / `edition` / `supplied_cover` |

The exact list of routes is fixed against `docs/operations.md` when the slice starts; a
route another face still needs (the bulk fix, an agent tool, undo) keeps its operation.
