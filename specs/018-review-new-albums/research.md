# Research: Review only new albums after a rescan

Anchors are on `main` at `019a5cd`. The branch is built on spec 017, which takes schema
v27, so this feature is v28.

## D1. A scan record written inside the snapshot save

**Decision**: two tables, written by `save_snapshot_keeping`
(`musaic-db/src/albums.rs:229-337`) in its one transaction (columns in
[data-model.md](data-model.md)): `scan_commits` and `scan_commit_albums(scan_id, album_id,
kind)` with kind in `new | changed | returned | missing`, one kind per album in that
order of preference (`new`, `returned`, `changed`, `missing`). "New" is a row no library
had (so going back to an earlier folder does not make its albums new). Rows of albums
another operation holds are neither written nor moved between states, so get no kind. The save already computes `inserted`, `returned`, `newly_missing` and `adopted`
(`SnapshotResult`, `:54-67`); today `inserted` is dropped after the sidecar import
(`scan.rs:1553`).
**Why**: FR-001–FR-003. Same transaction means a scan that does not commit leaves nothing.
**Set aside**: a JSON file per scan beside the saves' records (a restore must discard
scan records with the data they describe, so they belong in the database); deriving the
delta afterwards from `created_at` columns (FR-003 forbids timestamps).

## D2. "Changed" compares the old row with the new one

**Decision**: before the upserts the save reads, once, the scanner-owned columns of the
rows it will replace, and compares them with the row it is about to write. No digest is
stored: the old row is still there when the save runs, and the check inputs' album digest
(`musaic-checks/src/inputs.rs`) covers fingerprints and research too and lives in a higher
crate, so it cannot be reused. NULL equals empty text; JSON columns compare as values;
`total_seconds` compares with a tolerance. Left out of the comparison:

- `dir_mtime` (zeroed by `drop_snapshot` before a forced Rescan, and touched by copies);
- `path`, `library_path`, `dir_name`; `sample_track` compares by file name only (it
  holds the folder's path);
- the folder-name fields (`dir_artist`, `dir_album`, `is_compilation`, `disc_number`,
  `disc_total`) of a row whose stored values only differ because the parser changed; the
  scan names those rows to the save;
- columns a row written by an older version never held (`track_numbers_json`,
  `sample_rate`, `bits_per_sample`, `channels`) going from NULL to a value, and
  `track_discs_json` / `tag_disc_total` where the row had no per-file disc numbers;
- for an adopted (respelled) row, `dir_artist`, `dir_album`, and the `title` when it
  comes from the folder name: they are the folder's spelling.

**Why**: FR-005; nothing computes "changed" today, and `fresh` includes every album on a
forced Rescan.

## D3. A forced Rescan adopts too

**Decision**: both `vanished` and `has_row` come from the stored rows (`before_rows`), not
from the cache a forced Rescan leaves empty. Fixing only `vanished` would leave a folder
that already has a row to the later in-use check alone. Adopted rows then leave the count
of vanished ones, so the sanity check sees fewer on a forced Rescan: intended.
**Why**: FR-004. Otherwise a Rescan reports a respelled folder as one Missing and one new
album, and the limited view would offer an old album as new.
**Limit**: adoption needs the old path to still open and be the same file, which is true
of a respelling and not of a folder renamed or moved elsewhere. That is recorded as one
missing and one new.

## D4. Records follow renames and merges; retention

**Decision**: the foreign key to `albums(id)` cascades on update and delete, so rename,
adoption and removal need no code. A merge moves each member's rows to the survivor before
it deletes the members, one row per scan, the preferred kind winning; stored counts do not
move (a new disc merged into an old album makes the survivor "new" in that scan). After
inserting a record the save deletes all of that library's records but the newest and the
20 newest whose stored counts list at least one album, ordered by insertion, not by the
clock. `drop_snapshot` (library folder change) keeps them: they are tied to the epoch.
**Why**: FR-006. Every launch starts a scan that usually finds nothing.

## D5. One operation reads a record; the summary is derived

**Decision**: `scan.record(id)` returns identity, library, commit time, first-scan mark,
whether the record is current (epoch and library path match), and all four lists.
`scan.records()` lists the current and kept records, newest first. `scan.summary()` returns
the counts of the latest current record that listed an album (else the latest) and the
check state for its new albums (D7), and `latest`, the id and time of the newest current
record. It does
**not** return how many of them need review: that number would come from another read of
Review than the one the UI holds, and the two could disagree on screen. The UI counts the
held `["review"]` answer against the record's ids with the matching rule both sides share.
**Why**: FR-008–FR-010, FR-021.

## D6. A scope is `scan=<id>`; the server resolves it

**Decision**: Review's `Filter` (`ops/review.rs:141,160`, mirrored in
`frontend/src/lib/reviewScope.ts:160` with shared cases in
`rust/testdata/review-filter-cases.json`) gains `scan: Option<ScanId>`. The Review
snapshot answer includes, for the latest 20 records, nothing; instead the limited view
asks `GET /api/scan/records/{id}/albums?kind=new` once (ids only) and filters the one
`["review"]` answer client-side, as the album filter does today. A record is **current**
only when its `library_path` and `library_epoch` equal the present ones; otherwise, or
when unknown, the read answers Gone and the view shows "Reset filters"
(`reviewScope.ts:68`, `Review.tsx:1072`).
**Why**: FR-013, FR-015, FR-016. The epoch already rotates on restore and on a changed
root (`backup.rs:456`, `delegated_work.rs:2125`).
**Carried through**: batch preview (`ops/batches.rs:304`) and Research all
(`ops/research.rs:48`) each gain a scope `Scan(id)` that the server resolves to the
record's new album ids intersected with what is eligible; ids outside are refused, an
unknown record refuses the preview. Return navigation (`Library.tsx:627`,
`reviewLinks.ts:24,72`) learns the `scan` parameter and its label ("New in the scan of
<time>").

## D7. "Have the checks finished for these albums?"

**Decision**: judged from `check_runs`, not from input digests (those turn `final` back
into `running` with every later edit or lookup, an unreadable old folder records none, and
runs limited to some albums record none for library-wide checks). For each registered check
and each Present new album take the newest finished run of this library after the record's
`last_check_run_id` whose scope covers the album: the whole library, any scope for a check
that always looks at the whole library, or a list that contains the id. Completed, and the
id not in the run's `unevaluated_json` (a new column) → done; failed, or listed there →
incomplete; no such run → running. Any running gives `running`; otherwise any incomplete
gives `incomplete`; otherwise `final`. No new albums is `final`.

- A check that reads fingerprints (duplicate tracks) is also not done while a new album has
  fewer fingerprinted or rejected files than tracks and the fingerprint pool or a scan is
  running, or while a fingerprint of a new album is later than the covering run's start.
- A check that needs the network, with the network off, is `incomplete` with that reason
  when it has no covering run or the run could not evaluate the album: offline is never
  `final`, and never `running` for ever.

`scan.retry_checks(scan_id)` runs each incomplete check once, scoped to the record's
Present new albums (two checks always look at the whole library). It refuses with 409
while a scan runs, which the work gate alone does not.
**Why**: FR-011. `ChecksRerunFinished` carries no scan reference and must not be given
one as a trigger; the state is derived at read time and refreshed by that event.

## D8. Dismissal is client state keyed by the scan id

**Decision**: replace `endedAt` in sessionStorage (`ScanStatus.tsx:22,74`) with the
dismissed scan id in localStorage. A new record has a new id, so its summary shows.
**Why**: FR-012; nothing server-side changes when a summary is hidden.

## D9. Events

**Decision**: `LibraryScanCompleted` gains `scan_id` (reference only). The UI refreshes
`["scan-summary"]`, `["scan-records"]` and `["scan-record-albums", id]` on it, on
`AlbumRenamed`, `AlbumDeleted`, `SettingsChanged`, `AgentStateChanged(work)` (published when
the library changes) and after a reconnect, and the summary also on `ChecksRerunFinished`.
The event's `scan_id` is optional when read, and left out of its fields when empty, so
recorded goldens stay readable. The scan stream's `done` event gains `scan_id`, `new_count`,
`changed_count` (goldens updated deliberately). A replayed or re-followed `done` names the
same id.
**Why**: FR-020; rule 5.

## D10. First scan

**Decision**: `first_scan` is true when the library has no earlier record and no album row
under its path, both read before the upserts (the `libraries` row says nothing: an upsert
can create it, and `drop_snapshot` blanks its `scanned_at`; "no rows" alone would call the
second scan of an empty folder a first scan). The
summary then says "N albums added" and offers the ordinary Review link.

## D11. Activity

**Decision**: Activity's scan line reads the record ("3 new, 1 changed, 2 returned")
and lists the last few scans with "Review new" where current.
