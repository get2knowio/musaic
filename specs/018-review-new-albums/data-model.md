# Data model

## Stored (schema v28)

`scan_commits`: `seq` (integer primary key: commit order), `id` (UUID, unique),
`library_path`, `library_epoch`, `committed_at`, `first_scan`, `album_count`, `new_count`,
`changed_count`, `returned_count`, `missing_count`, `last_check_run_id` (highest
`check_runs.id` at commit, so "a run after the commit" needs no clock).

`scan_commit_albums`: `scan_id` → `scan_commits.id` (cascade), `album_id` → `albums.id`
(cascade on update and delete), `kind` (`new | changed | returned | missing`); PK
(`scan_id`, `album_id`); index on `album_id`.

`check_runs.unevaluated_json` (nullable): the album ids a completed run could not evaluate.

Written only by the snapshot save (the first two) and the check runner (the column).
Followed by rename and adoption (cascade), moved by merge, removed with the album; per
library the newest record and the 20 newest that list an album are kept. A restore
replaces them with the snapshot's own, whose epoch is no longer current.

Fixture for the migration test: `rust/testdata/db/v27-scans.db`, written at schema v27.

## Derived

**Record** (`scan.record`): id, library, committedAt, firstScan, albumCount, stored counts
by kind, `current` (library path and epoch match now), and the four lists. No face renders
the library path.

**Summary** (`scan.summary`): the latest current record that listed an album (else the latest)
without its lists, `latest` (id and time of the newest current record), and `checks`:
`final | running | incomplete` with each incomplete check and why (`failed`,
`not_evaluated`, `needs_network`). The number of new albums needing review is not here: the
UI counts it from the held Review answer.

**Scope** `scan=<id>`: the record's `new` album ids. Unknown or not current → Gone.

## Client

Dismissed scan id (localStorage). Nothing else.
