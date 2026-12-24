# Data model: Compare editions and preview exact changes

Nothing here is stored in the database. No schema change.

## Edition (held, in memory)

| Field | Notes |
|---|---|
| `release_id` | catalog id of the release |
| `group_id` | catalog id of the work it belongs to |
| `title`, `artist` | as the catalog gives them |
| `date` | may be unknown, or a year only |
| `group_title`, `group_artist`, `group_artist_sort`, `group_year` | the work's own fields; what a preview proposes (N5) |
| `labels`, `catalog_numbers`, `barcode` | may be empty or unknown |
| `matches_hint` | the typed hint occurs in them; a mark, not evidence (N6) |
| `country`, `format` | may be unknown |
| `tracks` | disc, number on the disc, linear position, title and duration (each may be unknown) |
| `tracklist_complete` | false when the catalog's listing was partial |
| `art` | `Held(bytes, mime)`, `None` (catalog has none), `Unknown` (not asked or failed, with reason) |

## HeldSet (per album, in memory)

`album_id`, `editions`, `revision` (rises on every lookup that changes it), `looked_up_at`,
`truncated` (shown / total when a group was cut off), `staged_art` (token → bytes).
Bounded to 64 albums (least recently used out); dropped on `AlbumDeleted`; rekeyed on
`AlbumRenamed` (an album merged into one with editions of its own does not replace them); all cleared on a database restore and on a library folder change.
`revision` comes from one counter for the app. One staged image per album; staged bytes
are bounded to 100 MiB in all (N12 to N14).

## Comparison (derived)

Per edition: `paired` (file, track, title difference, duration difference in ms or
unknown), `missing_on_disk` (tracks), `extra_on_disk` (files), `disc_counts`,
`reading` (`Complete` | `IncompleteCopy` | `DifferentEdition` | `CannotTell`), `reasons`
(a closed list of codes the UI words), `unknown` (which attributes could not be compared).
Also per album: `indistinguishable` (sets of editions equal on every compared attribute)
and `owned_by_stored_match`, which is always none here: nothing records that a stored
release is the collector's (N4). `compared_with` names the held edition the stored match
names, worded as the edition Musaic compares the album with.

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
| `old`, `new` | values (several values of one tag joined with `; `); an album tag carries each file's own old value; a match's old value is the stored release, or the stored work when it is another one; `cover` carries the current art and a reference to the new one (dimensions only for a staged image) |
| `source` | `Edition`, `StoredMatch`, `Files`, `Collector` (staged art, hint) |
| `certainty` | `Verified`, `Likely`, `Unknown` |
| `marks` | any of `Overwrite`, `Rename`, `Replacement` |
| `effects` | files and sidecars touched: `{path_before, path_after?, what}` |
| `requires` | ids of prerequisite changes |
| `inseparable` | the reason, when the change bundles effects that cannot be split |
| `ticked` | false when the request unticked it |

Conflict reasons: `RenameCollision(with)`, `ValueDisagrees`, `ArtUnavailable(why)`.
Exclusion reasons: `NotRequested(needed)`, `FolderRenameSeparate`, `ExtraFileUntouched`
(its own track title and number stay, it is never removed; album tags are written to it,
as apply writes them to every FLAC), `NoArtwork`, `ResearchProposalWaiting`,
`AlbumMissing`. Conflicts and exclusions are never ticked. A conflict that comes from the edition
still requires the match and leaves with it; names built from the templates follow the ticks.

## Selection (UI only)

`release_id`, `unticked` (set of change ids), `staged_art` token. Not saved.

A `removed` entry carries `id`, `needed` and the removed change's `kind`, `field` and
`file`, so the UI can name it. `presence` is `present` or `missing`.

## Rules

- Nothing derives a plan from a stored description; each request reads the album's files
  and row again (rule 2).
- "Same file" for a collision is the filesystem's answer (rule 3).
- A Missing album yields a comparison and no file changes (rule 6).
