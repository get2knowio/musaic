# Data model: Compare editions and preview exact changes

Nothing here is stored in the database. No schema change.

## Edition (held, in memory)

| Field | Notes |
|---|---|
| `release_id` | catalog id of the release |
| `group_id` | catalog id of the work it belongs to |
| `title`, `artist` | as the catalog gives them |
| `date` | may be unknown, or a year only |
| `country`, `format` | may be unknown |
| `discs` | each a list of tracks: position, title, duration (may be unknown) |
| `tracklist_complete` | false when the catalog's listing was partial |
| `art` | `Held(bytes, mime)`, `None` (catalog has none), `Unknown` (not asked or failed, with reason) |

## HeldSet (per album, in memory)

`album_id`, `editions`, `revision` (rises on every lookup that changes it), `looked_up_at`,
`truncated` (shown / total when a group was cut off), `staged_art` (token → bytes).
Bounded to 64 albums; dropped on `AlbumDeleted`; rekeyed on `AlbumRenamed`.

## Comparison (derived)

Per edition: `paired` (file, track, title difference, duration difference in ms or
unknown), `missing_on_disk` (tracks), `extra_on_disk` (files), `disc_counts`,
`reading` (`Complete` | `IncompleteCopy` | `DifferentEdition` | `CannotTell`), `reasons`
(a closed list of codes the UI words), `unknown` (which attributes could not be compared).
Also per album: `indistinguishable` (sets of editions equal on every compared attribute)
and `owned_by_stored_match` (the edition the stored match names, only when the stored
match names a release and was not inferred from a work alone).

## ChangePlan (derived)

| Field | Notes |
|---|---|
| `album_id`, `release_id` | what it is for |
| `kinds` | the kinds asked for: `match`, `tags`, `cover`, `files` |
| `changes` | see Change |
| `removed` | `{id, needed}` for each change left out because its prerequisite is unticked |
| `derived_from` | digest of the state read (D7) |
| `presence` | `Present` or `Missing`; a Missing album has no file changes |

### Change

| Field | Notes |
|---|---|
| `id` | stable for (album, release, kind, target) |
| `kind` | `match`, `tag`, `cover`, `file` |
| `group` | `Verified`, `Conflict` (with a reason code), `Excluded` (with a reason code) |
| `target` | album, or one file (by name as the folder lists it) |
| `field` | for tags |
| `old`, `new` | values; for `cover`, a description (dimensions, source) and an image reference |
| `source` | `Edition`, `StoredMatch`, `Files`, `Collector` (staged art, hint) |
| `certainty` | `Verified`, `Likely`, `Unknown` |
| `marks` | any of `Overwrite`, `Rename`, `Replacement` |
| `effects` | files and sidecars touched: `{path_before, path_after?, what}` |
| `requires` | ids of prerequisite changes |
| `inseparable` | the reason, when the change bundles effects that cannot be split |
| `ticked` | false when the request unticked it |

Conflict reasons: `RenameCollision(with)`, `ValueDisagrees`, `ArtUnavailable(why)`.
Exclusion reasons: `NotRequested`, `FolderRenameSeparate`, `ExtraFileUntouched`,
`ResearchProposalWaiting`, `AlbumMissing`.

## Selection (UI only)

`release_id`, `unticked` (set of change ids), `staged_art` token. Not saved.

## Rules

- Nothing derives a plan from a stored description; each request reads the album's files
  and row again (rule 2).
- "Same file" for a collision is the filesystem's answer (rule 3).
- A Missing album yields a comparison and no file changes (rule 6).
