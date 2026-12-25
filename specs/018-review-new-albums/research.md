# Research: Review only new albums after a rescan

Anchors are on `main` at `019a5cd`. Spec 017 (not merged at the time of writing) takes
schema v27, so this plan says v28; if 017 has not merged when this is built, use the next
free number.

## D1. A scan record written inside the snapshot save

**Decision**: two tables, written by `save_snapshot_keeping`
(`musaic-db/src/albums.rs:229-337`) in its one transaction: `scan_commits(id TEXT PK
(UUID), library_path, library_epoch, committed_at, first_scan INTEGER, counts…)` and
`scan_commit_albums(scan_id, album_id, kind)` with kind in `new | changed | returned |
missing`. The save already computes `inserted`, `returned`, `newly_missing` and `adopted`
(`SnapshotResult`, `:54-67`); today `inserted` is dropped after the sidecar import
(`scan.rs:1553`).
**Why**: FR-001–FR-003. Same transaction means a scan that does not commit leaves nothing.
**Set aside**: a JSON file per scan beside the saves' records (a restore must discard
scan records with the data they describe, so they belong in the database); deriving the
delta afterwards from `created_at` columns (FR-003 forbids timestamps).

## D2. "Changed" is a digest comparison inside the save

**Decision**: before the upsert the save reads, for each row it will replace, a digest
of what a scan records about the album (track file names, sizes, mtimes and the tag
fields the scanner writes); after building the new row it compares. Different → kind
`changed`. The digest function lives beside the row builder so both sides hash the same
fields; rows held by an unfinished save or conversion are not compared (they are saved
as they are).
**Why**: FR-005; nothing computes "changed" today, and `fresh` (`scan.rs:1354-1365`)
includes every album on a forced Rescan.
**Check in T002**: whether an existing digest (the check inputs' album digest,
`musaic-checks/src/inputs.rs`) already covers these fields and can be reused instead.

## D3. A forced Rescan adopts too

**Decision**: `vanished` for adoption is taken from the stored Present rows, not from
`cached_rows` (empty when `force`, `scan.rs:1268,1412`), so a respelled folder is
adopted on a Rescan as on a normal scan.
**Why**: FR-004. Otherwise a Rescan reports a respelled folder as one Missing and one
new album, and the limited view would offer an old album as new.
**Risk**: adoption's ambiguity rules (`scan_adopt.rs:62`) are unchanged; the sanity
check counts adopted rows as neither vanished nor new, as today. Goldens for a forced
scan change only where a respelled folder is involved; say why in the same change.

## D4. Records follow renames and merges; retention 20

**Decision**: `renames::move_album_rows` and `merge::merge_album_rows` move
`scan_commit_albums` rows with the album (a merge keeps one row per scan and kind);
`delete_album` removes them. After inserting a record the save deletes all but the 20
newest for that library. `drop_snapshot` (library folder change) keeps them: they are
tied to the epoch, see D6.
**Why**: FR-006; an id that no longer exists would silently shrink a scope, a stale id
would widen nothing but mislead counts.

## D5. One operation reads a record; the summary is derived

**Decision**: `scan.record(id | latest)` returns identity, library, commit time, counts
and whether the record is current (D6). `scan.summary()` returns the latest current
record's counts plus, from the same read Review uses (`ops/review.rs` snapshot), how many
of its new albums have rows, and the check state for those albums: `final`, `running`
or `incomplete` (D7). The UI's sentence (`frontend/src/components/ScanStatus.tsx`,
`lib/scanStatus.ts:71-166`) reads this instead of counting all of `["review"]` and
instead of counting `fresh` events (`scanActivity.ts:111`).
**Why**: FR-008–FR-010, FR-021; one number, one source (spec 011's rule).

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

**Decision**: per album, for each check that concerns single albums, compare the
recorded inputs (`check_inputs`, `inputs.rs:393` `still_stale`) for the record's new
albums; for whole-library checks (one row with `album_id=''`) require a completed run
later than the scan's commit. State is `running` while a rerun or the sweep is active or
anything is stale, `incomplete` when a run after the commit failed or reported
`could_not_evaluate` for one of these albums (today that list is not kept,
`runner.rs:297`: keep it in memory per run for the summary) or a network check was
skipped offline, else `final`. Retry calls the existing `checks.run(check, albums, ids)`
(`ops/checks.rs:147`) for the incomplete checks, one call per check, from one new
operation `scan.retry_checks(scan_id)`.
**Why**: FR-011. `ChecksRerunFinished` carries no scan reference and must not be given
one as a trigger; the state is derived at read time and refreshed by that event.

## D8. Dismissal is client state keyed by the scan id

**Decision**: replace `endedAt` in sessionStorage (`ScanStatus.tsx:22,74`) with the
dismissed scan id in localStorage. A new record has a new id, so its summary shows.
**Why**: FR-012; nothing server-side changes when a summary is hidden.

## D9. Events

**Decision**: `LibraryScanCompleted` gains `scan_id` (reference only). The UI refreshes
`["scan-summary"]` on it and on `ChecksRerunFinished`, `AlbumRenamed`, `AlbumDeleted`.
The scan stream's `done` event gains `scan_id`, `new_count`, `changed_count` (goldens
updated deliberately). A replayed or re-followed `done` names the same id.
**Why**: FR-020; rule 5.

## D10. First scan

**Decision**: `first_scan` is true when the library had no rows before the commit. The
summary then says "N albums added" and offers the ordinary Review link.

## D11. Activity

**Decision**: Activity's scan line reads the record ("3 new, 1 changed, 2 returned")
and lists the last few scans with "Review new" where current.
