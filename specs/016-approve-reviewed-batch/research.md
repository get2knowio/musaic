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
- Match: `MbAnchorRow.score >= 88` (the high band of `find_release.rs`), `chosen` false, a
  release id present, the held view (if any) not `indistinguishable`, the release group not
  blocked.
- Cover: no picture in any track and no sidecar (the absence of `Mark::Replacement` in
  `change_plan.rs`), the album's release held by `editions.rs` with art state held, and the
  match eligible or already chosen.
- Never: `missing_since` set, an unfinished save (`SaveStore::held`), an unresolved
  research request or a proposal awaiting review for the album
  (`delegated_work::unresolved_for_albums`), a member of an unfinished multi-disc
  conversion.

**Rationale**: The album-field confidence is a fixed 0.95 whatever the anchor's score, so
eligibility reads the anchor itself. An album with only a match that is already chosen and
no eligible cover is not a member.

## D3. Where a prepared batch lives

**Decision**: In memory in `musaic-app`, keyed by a random id, at most four at once (oldest
dropped), dropped on library change, restore and restart. It holds: scope, the ordered
member ids, per member the ticked change ids and effects, the exclusions, the library
epoch.

**Rationale**: Same lifetime as held editions and as the evidence digest (which contains
the process id). The page sends only the batch id and what it excludes.

## D4. What is frozen, and when the files are read

**Decision**: Preparation freezes, per member, the *selection* (change ids and intended
values: anchor ids, the held image's digest) and a light fingerprint of the album row
(anchor, track count, cover presence, row revision). It does not hash music files. At a
member's turn the run asks `change_plan::derive` for the batch-kind plan, checks that its
selection equals the frozen one, and passes that plan's `Approval` to `album_save::begin`,
which hashes and re-checks the files itself immediately before writing.

**Rationale**: Hashing every file of 10,000 albums at preparation would take minutes and
buy nothing: the single save's own check happens closer to the write. What the collector
approved is the selection and the totals; a member whose selection no longer derives the
same is skipped as changed. Tag edits that do not touch what the batch writes do not make a
member stale, as in a single save (`plan.touched`).

**Alternatives**: full digests at preparation (rejected: cost; a second, weaker window).

## D5. Totals

**Decision**: Computed by the app from the included members: albums with at least one
included change; changes; music files = sum over albums with an included cover of their
track count; cover files = albums with an included cover. Returned with every page and
every selection change, with a `totals_digest` the approval echoes.

## D6. Cross-album folders

**Decision**: At preparation and again at approval, canonicalise each member's folder;
two members conflict when `same_file` says their folders are one, or when one's canonical
ancestors include a folder that is the same file as the other's. Both are left out with
reason `shared_folder`. Cost: one `same_file` identity per member, compared by (device,
index) in a set, plus an ancestor walk.

## D7. The run

**Decision**: One run at a time (`BatchRuns` in the app, refuses a second with `busy`).
It takes the work gate once as `WorkKind::AlbumSave` for its whole length and each album's
slot at that album's turn (a busy slot skips the member). Order: the preview's default
order (artist, album). A stop flag is checked between members; `App::shutdown`, a library
change and a restore set it. Each member's save runs on the run's thread through the same
`begin` and `run`; the save's record carries `batch_id`. The request key of a member's save
is derived from the batch key and the album id, so a replay finds it.

## D8. The batch record

**Decision**: `<config dir>/album-save-batches/<batch id>.json`, written before the first
member and after each: key, request digest, library epoch, scope, totals, members in order
with outcome (`saved`, `partly_saved`, `failed`, `skipped{reason}`, `not_reached`) and save
id, state (`running`, `finished`, `finished_with_problems`, `stopped`, `interrupted`). At
start a `running` record becomes `interrupted` after single-save reconciliation; members
without an outcome become `not_reached`. Kept 90 days like saves. Holds album ids and
display names, no path.

## D9. Scopes

**Decision**: `category{filter}`, `page{album_ids}`, `selection{album_ids}`, `all`. For
category the app applies the Review filter itself from one `review.snapshot` read; page and
selection send ids, which the app intersects with eligibility. `all` is refused with
`incomplete` when the snapshot says incomplete, a check failed, or a scan or sweep is
working (`lib/reviewEmpty.ts` holds the same rule for the page).

## D10. Covers held

**Decision**: An open batch pins the held editions it previews covers from, so the LRU cap
of 64 albums does not evict them; a batch previews at most 500 covers, and albums beyond
that keep their match change with the cover reported as "not in this batch". The preview
image is served by the existing held-art route; the page mounts it only for drawn rows.

## D11. Activity

**Decision**: `GET /api/album-batches` lists batch records (counts per outcome);
`GET /api/album-batches/{id}` gives members with outcome and save id. The saves list keeps
its rows and gains `batch_id`, so the panel can fold a batch's saves under its entry.
Announcements: start, every tenth album or every five seconds whichever is later, end.
