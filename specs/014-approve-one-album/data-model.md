# Data model: Approve one album and recover interrupted changes

## Setting

| Key | Values | Default | Notes |
|---|---|---|---|
| `cleanup_mode` | `assisted`, `manual` | `assisted` when absent | Any other value is refused, `automatic` included. Written by `settings.set_cleanup_mode`, which publishes `SettingsChanged(["cleanup_mode"])`. |

## Album row (schema v25)

| Column | Type | Meaning |
|---|---|---|
| `mb_anchor_chosen` | integer, 0 or 1, default 0 | The stored match was approved by the collector. Set only by a save. Cleared with the match. |

Rules: no setter replaces the match of a row where it is 1, except a save. The migration
adds the column with 0 for every row. It moves with the row on rename, merge and adoption.

## Plan sources (request side)

```text
Source = {kind: "edition", release_id}
       | {kind: "stored_match"}
       | {kind: "supplied_cover", art: ref}
       | {kind: "file_names"}
```

A fifth source, `{kind: "save", save_id}`, rebuilds a preview from a save record's
outstanding intended values against the present files (N4): held editions do not outlive the
process. It needs its own approval like any other.

A request carries one or more sources. Two sources proposing different values for one
field of one file is a conflict the plan reports as today's conflicts are.

## Approval (issued with a preview, returned with an approval request)

| Field | Covers |
|---|---|
| `library` | library epoch, album id |
| `files` | per touched file: listed name, file identity, size, modification time, content fingerprint; the folder's cover files |
| `settings` | naming templates, numbering settings |
| `evidence` | a random id of the running process (N6), the sources, the held revision, the stored match |
| `selection` | selected change ids with old and new values; supplied cover hash or artwork identity |

The file identity is the `same_file::Handle` of the file fed into the digest through its
`Hash` (N8); it is never stored.

Each is a lower-case hex SHA-256. `request_digest` = SHA-256 over the five and the sources.

## Write list (pure, from the selected changes)

```text
WriteList = { match: null | {group_id, release_id},
              cover_source: null | {kind: "edition_art", artwork} | {kind: "supplied", art},
              files: [{ file, set: [{field, value}], embed_cover: bool, rename_to: null|name }],
              sidecar_cover: bool }
```

Order of a save: record → fetch cover (if any) → per file: check, write tags and picture,
read back → renames (two passes, recorded) → cover beside the music → match → refresh row
and publish. A step whose prerequisite did not succeed is skipped.

## Save record (`<config dir>/album-saves/<save id>.json`)

```text
{ version: 1, save_id, request_key, request_digest,
  library: {epoch, root},            // root as the filesystem lists it; matched by same-file
  album: {id, path, title, artist},  // labels only; never the source of what to write
  mode, approved_at, sources,
  unticked: [{kind, file|null, field|null}],          // what was declined (N3)
  steps: [{ id, change_ids: [], group: "catalog"|"tags"|"names"|"beside",
            file: null|name, before, intended,           // values or fingerprints
            write: null|key,                             // steps of one file write
            requires: [step id],
            outcome: null|"confirmed"|"skipped"|"failed"|"unverified",
            reason: null|code, at: null|time }],
  rename: null | {pass: "to_temp"|"to_final", pairs: [{from, temp, to, content, spare}]},
  state: "running"|"confirmed"|"partly_saved"|"failed"|"unfinished",
  dismissed_at: null|time, finished_at: null|time }
```

- Written and fsynced before the first write and after every step.
- A step is one change in one file. The steps of one file write (all its fields and its
  picture) share `write` and are recorded together, so a stop leaves at most one file's write
  in doubt (N2). A change's result is the combination of its steps.
- The bytes of every picture a save replaces, and the cover it writes, are kept in
  `album-saves/<save id>.files/` and deleted with the record (N5).
- `state`: `running` while the process that started it is alive; found at startup with a
  step lacking an outcome → `unfinished` until reconciled; all confirmed → `confirmed`; all
  failed or skipped with nothing confirmed → `failed`; otherwise `partly_saved`.
- Resolved = `confirmed`, or any ended state with `dismissed_at`. Deleted 90 days after.

## Index (memory)

`save_id → summary`, `request_key → (request_digest, save_id)`, `album_id → running or
unfinished save`. Built from the folder at startup; the album id of a record follows
`AlbumRenamed` (the record file is rewritten with the new id and path).

In a rename pair `content` is a fingerprint of the file, by which it is known again under any
name, and `spare` is the visible name (`<stem> (recovered).flac`) of a track that could have
neither its new name nor its old one, recorded before it is used. Removing the album from the
library ends its unfinished save.

## Change outcome

| Outcome | Meaning |
|---|---|
| `confirmed` | read back; holds the intended value |
| `skipped` | not attempted: a prerequisite did not succeed |
| `failed` | attempted, not saved; `reason` says why |
| `unverified` | the file holds neither the earlier nor the intended value, or could not be read |

Reason codes: `file_changed`, `not_writable`, `name_taken`, `cover_fetch_failed`,
`cover_not_public`, `cover_too_large`, `offline`, `file_gone`, `interrupted`, `io`.

"Not saved" (a change found holding its earlier value after a stop) is `failed` with reason
`interrupted`; the UI words it "not saved" (N1).

## Event

`AlbumSaveChanged { save_id, album_id }`: report only. Relay family `saves`.
