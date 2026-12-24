# Research: Compare editions and preview exact changes

Surveyed at `0f5b4ba` (`main`). Paths are under `rust/crates/` unless they start with
`frontend/` or `docs/`. Line numbers are anchors for that commit; recheck before relying
on one.

## What exists

**Resolution**

- `AlbumResolution` (`musaic-resolve/src/resolution.rs:113`) holds one release-group
  anchor, canonical album fields, one cover address, per-file tracks and notes. It has no
  candidates, no release date and no catalog tracks without a file.
- The resolver picks an edition silently: Tier 1 browses the group's releases and takes
  `best_fit_release` (`musaic-resolve/src/find_release.rs:508`). `Fit` (:453) knows the
  count gap, the unpaired tracks and the duration difference, then discards them. A count
  mismatch deliberately adds no note (`resolution.rs:374`).
- Stored: four columns on `albums` (`mb_release_group_mbid`, `mb_release_mbid`,
  `mb_match_score`, `mb_last_checked_at`) and the blocked groups
  (`musaic-db/src/mb_anchor.rs`). No table of candidates.
- The one lookup (`ops/library.rs:267` `resolution`) may write: a name-search hit of 88 or
  more, any accepted AcoustID vote, and Tier 1's renewal, which rewrites `mb_release_mbid`
  whenever best fit differs (`resolver.rs:856`). It cannot back a read-only comparison.
- `stored_resolution` (`ops/library.rs:294`) reads the resolver's in-memory memo, not the
  database: after a restart it is empty even when an anchor is stored.
- The parts are reusable without writing: `find_release` (`find_release.rs:560`) does not
  persist; `parse_search`, `parse_listing`, `fit`, `align`, `positional_alignment` are pure;
  `NetMusicBrainz` (`musaic-services/src/sources.rs`) makes the requests through the paced
  client.
- Requests today (`musaic-net/src/clients.rs`): search `limit=5` (:155); browse a group's
  releases `limit=25` without paging (:164); release by id without `inc`, so no tracklist
  (:204). `ListedRelease` keeps id, date, title, artist and tracks; a release with an
  incomplete tracklist is dropped. Country, format and barcode are not parsed.

**Corrections and apply**

- Proposed corrections are worked out in the browser (`frontend/src/components/DetailSheet/corrections.ts:38,68,121`,
  `frontend/src/lib/suggestions.ts:128,183`). `CorrectionsDiff.tsx` guesses the renamed
  file with a two-digit prefix, while the backend uses the configured numbering
  (`musaic-services/src/apply.rs:213`), so the two can disagree. Rows are independent.
- `ApplyChanges.dry_run` (`ops/apply.rs:80`) runs the pipeline (`apply.rs:565`) up to
  :680. A dry run downloads the cover when an address is given, says nothing about
  sidecars, and finds no rename collision (`fin.exists()` runs only when writing,
  `musaic-tags/src/apply.rs:1012`).
- `agent_proposal::plan` (`musaic-services/src/agent_proposal.rs:165`) is the nearest
  derivation: pipeline dry, renames predicted through `render_targets`, a `FixDiff`,
  effects and a digest, no write and no fetch. Its limits here: the album-level "before"
  is the first file's value (:269); a collision is an error (:432); no sources, sidecars
  or anchor effect; agent types in its signature.
- Apply renames only the number prefix of a file. Renaming to the template and renaming
  the folder are a separate fix; a folder rename changes the album id.
- Pure helpers: `compute_diffs` (`musaic-checks/src/checks/tags_out_of_sync.rs:340`),
  `proposed_filename_with` (`musaic-tags/src/apply.rs:500`), `render_targets`
  (`musaic-fsops/src/plan.rs:403`), `RenameEntry.collides_with`, `is_cover_sidecar_name`,
  `COMPETING_COVER_FILES` (`musaic-tags/src/sidecar.rs`).

**Previews that exist** (rule 2): `plan-preview`, `cluster-preview`, `conversion-preview`
(`ops/checks.rs:243,248,255`; routes `musaic-api/src/routes/checks.rs:123-157`; renderers
`render/checks.rs`). All are GETs keyed by a finding, take no guard, and are fetched with
`staleTime: 0, gcTime: 0`. The conversion preview returns a digest that the conversion
must send back: the model for a later apply.

**Cover art**: `GET /api/albums/{id}/cover-preview` (`ops/apply.rs:428`) takes its address
only from the stored anchor. The Cover Art Archive client knows the release-group front
only (`musaic-net/src/caa.rs:228,293`). Every remote image goes through `fetch_preview` /
`check_public_url` (`musaic-net/src/preview.rs:261,160`); bytes are not cached. Importing
art writes at once (`POST …/cover/upload`, `ops/apply.rs:333`; `cover_url` in apply).

**Hints**: `HintDialog.tsx` leads to a fix or a research request. `resolution()` takes a
`hint` that reranks search hits (`pick_with_hint`, `find_release.rs:184`).

**Review**: no edition conflict exists as a kind of row (spec 011 said so and deferred
it). An uncertain match appears only as an `unidentified-album` or `tags-out-of-sync`
finding, whose fix button may write.

**Network modes**: the server binary takes `--network live | offline | replay` and
`--replay-dir DIR` (`musaic-api/src/main.rs`). Tests stub with a `Transport`
(`musaic-api/tests/lookup_outcome_http.rs:43`); `musaic-resolve/tests/synthetic/mod.rs`
has builders for catalog answers.

**Test data**: the synthetic library has no album with editions; tracks are 10 s and
albums have 2 to 5. "Night Drive" and "Tides" exist only as names in scan tests.

## Decisions

**D1. A new operations group, `editions`.** Three operations and one image read:
`editions.held` (read), `editions.look_up` (network, stores nothing in the database),
`editions.preview` (derive), `editions.cover` (image bytes of a held edition or a staged
image), plus `editions.stage_cover` for the collector's own image. *Why*: none of the
existing groups fits; `library.resolution` accepts matches and `apply` writes. A group of
its own makes "nothing here writes" one test (`ops_editions.rs` plus the before/after
comparison). *Rejected*: extending `library.resolution` with a no-store flag, since one
missed branch would store a match.

**D2. Held editions live in memory**, in the app object, keyed by album id, bounded (64
albums, least recently used out), dropped on `AlbumDeleted`, moved on `AlbumRenamed`. *Why*:
they are observations with no decision in them; a table would be a schema version for
data that a lookup regenerates, while a storage evaluation is open. *Cost*: nothing is held
after a restart. *Rejected*: a `held_editions` table (kept as the obvious next step if
collectors find re-asking tiresome).

**D3. The lookup browses, it never resolves.** With a stored anchor (and no hint): browse
that group's releases, paging to 100. Without one: name search, then browse the three best
groups. With a hint the name search runs beside the stored group too, the hint chooses the
first group, and editions whose label, catalog number, barcode, country, format, date or
title contain it are marked (a mark, never evidence). Blocked groups are skipped, a
blocked stored one included (amended 2026-12-23: N6, N8). Each release becomes an edition with its tracks; releases
with an incomplete tracklist are kept and marked incomplete instead of dropped. The lookup
is given no `AnchorStore`, so it cannot store. Pacing is the client's. Offline it fails
with `Unavailable` and leaves the cache as it was. Two lookups for one album at once share
one run.

**D4. Evidence is a pure function in `musaic-resolve`** (`compare.rs`): the files on disk
and every held edition in, one `Comparison` per edition out. Its own disk-track type (name,
disc, number, title, duration); pairing by disc and number when the disc is known, else by
linear position across discs; a repeated, absent or unparsable number pairs by title and
duration only when exactly one track fits. Readings, first match wins (amended 2026-12-23:
N2, N3):
1. no files or folder unreadable → `CannotTell`;
2. a file pairs with no track, or more than half of the pairs with known durations are off
   by more than 3%, or most known titles differ → `DifferentEdition`; a file left unpaired
   only because its number is ambiguous → `CannotTell`;
3. the edition's tracklist is incomplete → `CannotTell`;
4. all files pair, nothing left over → `Complete`;
5. all files pair and the edition has more → `DifferentEdition` when a held edition is
   `Complete` and has none of the missing tracks; else `IncompleteCopy` (a gap in the middle
   is stronger evidence than one at the end); `CannotTell` when nothing but the count
   supports either.
`Fit` is reused for ordering where one is needed; no new score.

**D5. The preview is a pure change plan in `musaic-services`** (`change_plan.rs`), extracted
from the core of `agent_proposal::plan`, which then calls it (its tests keep it honest).
Input: album, chosen edition, the set of unticked change ids, an optional staged cover, the
kinds wanted. Output: `ChangePlan`. The pipeline's dry run is not used for it: facts are
gathered read-only (shared with `agent_proposal::plan`, which keeps its own output and
digest) and folded by a pure function (amended 2026-12-23: N15). It adds what the dry run lacks: every file's own
"before", sidecar effects (`cover.jpg` written or replaced, competing `cover.*` removed,
track-tag sidecars resynced), collisions as conflict rows (through `render_targets` and
same-file, rule 3), the catalog effect, and a source and certainty per change. It fetches
nothing: the cover row uses bytes the lookup or the staging already hold, or says
unavailable.

**D6. Dependencies are data.** Each change has an id stable for (album, edition, kind,
target) and `requires: [id]`. The catalog effect ("record this edition as the match") is
required by every change whose value comes from the edition, including its cover. A track
number change and the file's prefix rename are one change with two effects, marked
inseparable. The server is stateless: the request carries the unticked ids; the plan omits
changes whose prerequisite is unticked and lists them under `removed` with the change they
needed. The UI adds every removed id to its unticked set, so ticking the prerequisite
again brings them back unticked (FR-025) without the server remembering anything.

**D7. Staleness by digest and by event.** A plan carries `derived_from`, a digest of what
it read (each file's size and modification time, the album row's tags, path and presence,
the stored match, the held set's revision). The UI marks an open preview stale when a bus
event names the album (`AlbumTagsChanged`, `AlbumCoverChanged`, `AlbumRenamed`,
`AlbumMbAnchorSet`, `AlbumMarkedMissing`, `AlbumDeleted`) or a new lookup lands; it does
not refetch (rule 5: the query is outside the invalidation map, with a comment saying
why, like `["album-lookup", id]`). "Refresh" refetches. The digest is what a later apply
will send back, as the multi-disc conversion does.

**D8. Artwork per edition.** The lookup makes one `fetch_preview` of each edition's
`front-500` (404: none; any other failure: unknown, with the reason; amended 2026-12-23:
N10) and holds the bytes with the edition (at most
12 editions' art per album; the rest read "Unknown"). Showing an image later is then a
read of held bytes. A staged image from a file (25 MiB limit, as upload today) or an
address (through `check_public_url`) is held under a random token for the open comparison
and dropped with the cache entry. No route takes an address to fetch on a GET.

**D9. Where it is reached.** A "Compare editions" action on the album's row in Review when
its next action is an `unidentified-album` or `tags-out-of-sync` finding or a research
question about the match, and in the detail view's lookup section. It opens a dialog in
the existing dialog pattern. The fix buttons and the corrections panel stay as they are
(FR-021). `CorrectionsDiff`'s own guessed rename is not changed here.

**D10. The collector's pick is not stored** and Tier 1 may still replace
`mb_release_mbid`. A marker for "the collector chose this release" is designed with the
apply feature. Filed as an issue so the gap is tracked.

**D11. Acceptance data is built by tests**, not added to the library generator (which
would change the manifest and goldens): "Night Drive" (eight files; held editions of
eight and ten tracks) and "Tides" (a match with a dependent cover), with catalog answers
from the synthetic builders. For the real app, the same answers are written in the replay
layout by an ignored test into a temp dir, and the server runs with `--network replay`.

**D12. Scope kept out**: any write; saving a selection; multi-album preview UI (the plan
type takes a list of albums, the dialog shows one); template and folder renames (shown as
"not part of this change" under exclusions when the edition implies another folder name);
research proposals (the comparison shows that one is waiting and links to it).

## Risks

- A group with more than 100 releases is cut off; the comparison says "showing 100 of N".
- Browsing three groups is up to six paced requests before art. The lookup shows a busy
  state only; it has no progress report and no cancel (amended 2026-12-23: N11).
- Extracting the plan core from `agent_proposal::plan` touches a path agents use; its
  existing tests are the guard and must pass unchanged.
