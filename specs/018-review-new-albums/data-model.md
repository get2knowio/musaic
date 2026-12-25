# Data model

## Stored (schema v28, or the next free number)

`scan_commits`: `id` (UUID, PK), `library_path`, `library_epoch`, `committed_at`,
`first_scan`, `album_count`.

`scan_commit_albums`: `scan_id` → `scan_commits.id` (cascade), `album_id`, `kind`
(`new | changed | returned | missing`); PK (`scan_id`, `album_id`, `kind`).

Written only by the snapshot save, in its transaction. Moved by rename, adoption and
merge; removed with the album; trimmed to 20 records per library. A restore replaces
them with the snapshot's own.

Fixture for the migration test: a database written by the previous schema version.

## Derived

**Record** (`scan.record`): id, committedAt, firstScan, counts by kind, `current`
(library path and epoch match now).

**Summary** (`scan.summary`): the latest current record, plus `newNeedingReview` and
`checks`: `final | running | incomplete` with the checks that are incomplete.

**Scope** `scan=<id>`: the record's `new` album ids. Unknown or not current → Gone.

## Client

Dismissed scan id (localStorage). Nothing else.
