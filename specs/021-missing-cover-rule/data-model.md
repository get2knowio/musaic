# Data model: Add missing covers only with verified recovery

## Schema v31 (`musaic-db`)

Two new tables; spec 020's are not touched and the migration only creates.

`cover_runs`: `id`; `kind` (`scan` | `asked`); `scan_id` (unique, `ON DELETE
SET NULL`, so a waiting list outlives its trimmed scan record); `scope` (for
`asked`: `library`, `scan:<id>` or `albums`); `consent_id`; `library_path`;
`library_epoch`; `state`; `reason` (only with `skipped`: `lapsed`, `scan_gone`,
`no_albums`, `paused`); `created_at`, `updated_at`, `ended_at`; `refreshed`.

`cover_run_albums`: `run_id` (cascade), `position`, `album_id` (nullable, `ON
UPDATE CASCADE ON DELETE SET NULL`), `artist`, `title`, `outcome` (null while
pending), `reason`, `release_mbid`, `image_sha256`, `facts` (per-track facts as
JSON with bare file names), `tries`, `decided_at`; unique by run and position
and by run and album. No row holds a filesystem path.

- Run states: `owed` (list to prepare), `evaluating` (preparing),
  `awaiting_approval`, `running`, `done`, `skipped`, `cancelled`,
  `interrupted`. Nothing leaves `done`, `skipped`, `cancelled`, `interrupted`.
- Album outcomes: `eligible`, `left_out`, `written`, `partly_done`, `restored`,
  `partly_restored`, `gone`. A run answered from its record also says
  `writing`, `restoring` and `kept`.
- Reasons (checked list): `not_confirmed`, `no_release_id`,
  `image_unavailable`, `image_invalid`, `image_changed`, `embedded_art`,
  `cover_file_present`, `unreadable`, `not_writable`, `same_file`,
  `layout_unsupported`, `held`, `missing`, `checks_unfinished`,
  `insufficient_recovery_capacity`, `insufficient_library_capacity`,
  `space_unknown`, `content_changed`, `release_changed`, `consent_ended`,
  `offline`, `io`, `stopped`, `interrupted`, `paused`, `not_approved` (on the
  list, and not among the albums approved).
- The database holds owed runs and lists not yet approved; from the approval
  on, the record under `cover-runs/` is the authority. An approval the database
  refuses after the record is saved is taken back: the record ends `interrupted`
  and nothing is written. Finished runs are dropped
  90 days after they ended.
- A rename moves the listed album; a removed or merged-away album's undecided
  row ends `gone`. Where a merge folds two written albums of one run, the survivor
  keeps one row and the other stays in the history with no album.
- Fixture `rust/testdata/db/v30-rules.db`, written by a v30 build before the
  constant was raised.

## Files in the config dir

| Path | Holds |
|---|---|
| `cover-rule.json` | the consent: state, consent id, library path and epoch, rule id, version, digest, lapse reason |
| `cover-images/<sha256>.jpg` | a verified, converted front image |
| `cover-runs/<run id>.json` | the list's members as approved, each album's state, each file's state and digests |
| `cover-runs/<run id>/<album n>/<track n>.lead` | a track's bytes before its audio, named by position (a rename changes the album id) |

## Cover list member (in the run's album row and the record)

`album_id`, `release_id`, `image_sha256`, `image_bytes`, per track: file name, length,
content fingerprint, whole-file SHA-256, lead length; `space_needed` (recovery, library).

## List digest

SHA-256 over the rule digest, consent id, and each member's album id, release id, image
digest and track fingerprints, in order. An approval names it.

## Recovery record states

`intact` → `used` (restored) or `discarded`; `damaged` when its own digest fails.

Per file: `pending`, `recovery_kept`, `staged`, `written`, `different`; for a
restore `restoring`, `restored`, `left_edited`, `left_missing`, `left_copies` (it is not under its
name, and which file it is cannot be told), `left_renamed` (a `cover.jpg` that
has another name now). The digest the
file will have is recorded as `staged` before it replaces the original.

The record also keeps each album's own state: `pending`, `writing`, `written`,
`not_written`, `partly_done`, `restoring`, `restored`, `partly_restored`, `kept`,
`gone` (its row went before its turn).
`writing`, `partly_done` and `restoring` hold the album (from every writer; from a
scan only while its row is not Missing). A `cover.jpg` found never to have been
created by an interrupted write is dropped from the record, so that a later one is
never taken for the run's. A recovery is damaged when
a track's kept lead is gone or its digest is not the recorded one; the record
file carries no digest of its own, and one that cannot be read is left in place
and reported.

When a disc's album is folded into another by a multi-disc conversion, its entry
follows to the surviving album and folder and is marked `merged` (left out of the file
when false), so one record can list an album more than once; the leads stay where they are,
by position. An entry that had not had its turn ends `gone`. File names are not changed
by a rename or a merge. When a recorded name is gone, or holds another track of the
run, a restore reads the plain files of the album's folder (no links, no subfolders), each
once, and takes for each such track the one file with exactly the content the run left; so
tracks that exchanged names are restored too, each under the name it has now. The record
gets all the new names, in one write, before the first file is replaced, and a restore that
stopped earlier is read back by the same search. A file is matched to one track at most.
More files with a track's content than tracks that had it are all `left_copies`. Tracks
with the same bytes before and after the write stand for each other; tracks alike only as
written are all `left_copies` once one of them has lost its name.

Limits: a track that was renamed and also retagged or edited is not found: `left_missing`.
A name that holds content the run did not record is `left_edited`, and its track is not
looked for: a file elsewhere with the written content may be the collector's copy. A track
not found is listed under its recorded name, which another track can have by now.

A `cover.jpg` in the folder of a `merged` entry is never taken for the run's.

Each entry keeps its `position` in the run's database list (absent in older records).
At start a record that names another album than the database follows it: by that row,
which moves in the transaction of a rename, or by the conversion record that names the
album as gathered. What neither settles is left as it is.

A run's record also holds what the history needs once the database's rows are
pruned or restored over (kind, scan, scope, consent id, the times, state and
reason, whether a refresh is owed, whether recovery was discarded) and the
albums it left out, each with its reason.
