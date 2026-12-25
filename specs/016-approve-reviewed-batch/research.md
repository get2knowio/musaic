# Research: Approve a reviewed batch in Assisted mode

Anchors verified on `main` at `c08ef61`.

## D1. What a batch change is

**Decision**: Two kinds. *Match*: set `mb_anchor_chosen` on the album's stored anchor (the
write `album_save` already does as its last step, effect `catalog`). *Cover*: the cover
steps of a single save for an album with no embedded picture and no sidecar.

**Rationale**: The acceptance numbers only fit this reading: three matches and two covers
give 16 music files and two cover files, so a match writes no music file. Tag corrections
from a match (`change_plan.rs` stored-match rows) can rename files through
`number_rename`, which the prompt excludes; they stay album by album.

**Alternatives**: including stored-match tag corrections (rejected: renames, and the
counts do not fit); a new writer for covers (rejected: `album_save::run` already does it
with record and recovery).

## D2. Eligibility

**Decision**, read in one transaction at preparation:
- Match: `MbAnchorRow.score >= HIGH_CONFIDENCE_SCORE` (a NULL score is not eligible),
  `chosen` false, a release id present, the held view (if any) not `indistinguishable`, the
  release group not blocked. With nothing held, or the release not among what is held, the
  match is eligible and `editions_compared` is false. Automatic lookups store only matches of
  88 or more, so the score filters little.
- Cover: no picture in any track and no sidecar (the absence of `Mark::Replacement` in
  `change_plan.rs`), the album's release held by `editions.rs` with art state held, and the
  match eligible or already chosen.
- Never: `missing_since` set, an unfinished save (`SaveStore::held`), an unresolved
  proposal awaiting review for the album (`delegated_work::unresolved_for_albums`, state
  `awaiting_review` only; a queued or claimed request does not exclude), a member of an unfinished multi-disc
  conversion.

**Rationale**: The album-field confidence is a fixed 0.95 whatever the anchor's score, so
eligibility reads the anchor itself. An album with only a match that is already chosen and
no eligible cover is not a member.

**Matches are decided from the database alone.** Files are read only for cover candidates
(their picture count) and for albums that hold editions (the comparison), both at most 64.
Every member's folder is listed and its FLAC and cover files stat-ed (D4).

**The match-only plan is a source of its own** (`Others::confirm_match`): the single-album
plan could not derive it (it adds the match row only for a held edition and only beside
another row). Its one row has the stored release as old and new value, needs no FLAC to be
read, and the group is read from the stored match. The save records it as that edition plus
`stored_match`. A cover (with or without its match) is the edition plan for the stored
release with the kinds `match` and `cover` and only the included rows selected.

## D3. Where a prepared batch lives

**Decision**: In memory in `musaic-app`, keyed by a random id, at most four at once (oldest
dropped), dropped on library change, restore and restart. It holds: scope, the ordered
member ids, per member the ticked change ids and effects, the exclusions, the library
epoch.

**Rationale**: Same lifetime as held editions and as the evidence digest (which contains
the process id). The page sends only the batch id and what it excludes.

## D4. What is frozen, and when the files are read

**Decision**: Preparation freezes, per member, the included changes, the stored match
(group, release, score, chosen, blocked), and the name, size and modification time of its
FLACs and cover files. At the member's turn the run compares these with the present and
skips the member as `changed` on any difference; then it derives the plan and hands its
`Approval` to `album_save::begin`, which hashes and re-checks the files immediately before
writing. So any edit of a member's music or cover file (a tag the batch does not write
included) makes it stale. An unrelated file in the folder, or a rescan that changes nothing,
does not.

**Alternatives**: deriving the approval only at the member's turn (rejected: the digests
would be compared with themselves and an edited file would go unnoticed); full digests at
preparation (rejected: reads every file).

## D5. Totals

**Decision**: Computed by the app from the included members: albums with at least one
included change; changes; music files = sum over albums with an included cover of their
track count; cover files = albums with an included cover. Returned with every page and
every selection change, with a `totals_digest` the approval echoes.

The totals digest is over the batch id, the included change ids with their frozen values,
and the totals, so swapping one excluded album for a similar one changes it.

## D6. Cross-album folders

**Decision**: At preparation and again at approval, canonicalise each member's folder;
two members conflict when `same_file` says their folders are one, or when one's canonical
ancestors include a folder that is the same file as the other's. Both are left out with
reason `shared_folder`. Cost: one `same_file` identity per member, compared by (device,
index) in a set, plus an ancestor walk.

## D7. The run

**Decision**: One run at a time, on its own thread under `in_bulk_run`, holding one work
guard of kind `AlbumSave` for its length and each album's slot at that album's turn (a busy
slot skips the member). Order: artist, album. Between members it waits while a scan runs
and then looks at the stop flag. A restore and a library change are refused while the guard
is held, as for any long work. `begin_shutdown` and `shutdown` set the stop flag before
waiting for a running save. Each save records `batch_id`; its request key is a hash of the
batch key and the album id. One `BulkBatchCompleted` follows the last save, when anything
was saved. No member starts a rerun of its own; holding the gate does keep the sweep
waiting, so `tags-out-of-sync`, `filename-mismatch` and `multi-disc-layout` refresh after
the run, which is acceptable as no batch change settles those findings.

## D8. The batch record

**Decision**: `<config dir>/album-save-batches/<batch id>.json` holds the header (key,
request digest, library epoch, scope, totals, members in order, exclusions, left out, state,
times, dismissal), written before the first member and rewritten only when the batch ends or
is dismissed; each member's outcome is one line appended to `<batch id>.outcomes.jsonl` and
flushed (rewriting the member list per member grows with the square of the batch). A cut last
line is ignored. At start a `running` record becomes `interrupted` at once (single-save
reconciliation is asynchronous); the outcome of a member with no line is read from its save,
found by the member's derived key: none means `not_reached`, an open save `unfinished`.
Resolved records (finished, or dismissed) are kept 90 days. No path.

## D9. Scopes

**Decision**: `category{filter}`, `page{album_ids}` (the album rows on screen; Review has no
pages), `selection{album_ids}`, `all`. For
category the app applies the Review filter itself from one `review.snapshot` read; page and
selection send ids, which the app intersects with eligibility. The category filter is
`ops::review::matching_albums` (albums of album rows and of group rows), for `all_open`,
`check:<id>`, `proposed` and `failed`; the page sends the ids it skipped for now. `all` is
refused with `incomplete`, naming why, while a scan or check runs, the sweep runs or waits,
a check has no completed run, or a part of the snapshot could not be read. Queued research
does not withhold it (unlike `lib/reviewEmpty.ts`). Offline, a check that needs the network
may never complete and `all` stays refused.

## D10. Covers held

**Decision**: The batch keeps its own copy of the one edition each cover comes from (the
image bytes are shared, held editions are capped at 64 albums), so nothing is pinned and no
cap on covers is needed. The image is served from the batch
(`GET /api/review/batches/{id}/covers/{album_id}`). It is a thumbnail: the full-size cover is
fetched at the member's turn, so a run contacts the archive and a fetch can still fail.

## D11. Activity

**Decision**: `GET /api/album-batches` lists batch records (counts per outcome);
`GET /api/album-batches/{id}` gives members with outcome and save id. The saves list keeps
its rows and gains `batch_id`, so the panel can fold a batch's saves under its entry.
Announcements: start, at most every ten seconds and only when the count changed, end. The
saves list leaves a batch's saves out unless the batch or an album is named.
