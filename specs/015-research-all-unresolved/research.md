# Research: Research all unresolved albums without applying fixes

Anchors read on `main` at `352ddb7` on 2026-12-24. Paths are under `rust/crates/` unless
they start with `frontend/`. Spec 014 (merged) raised the schema to v25 and added a
per-album write slot and a hold list for unfinished saves; this feature is implemented on
top of it.

## What the code does today

| Fact | Where | Consequence |
|---|---|---|
| Every route to a research request ends in `desktop_research::enqueue`, which first runs the resolver: it may contact MusicBrainz, store a match and fingerprints, and keep a local result. | `musaic-app/src/desktop_research.rs` `enqueue`; `musaic-services/src/sources.rs` | "Without applying fixes" needs an enqueue that only inserts. |
| The only predicates for "needs research" live inside fixes that write first. | `musaic-services/src/check_fixes.rs` (`needs_research`, `tags_quick`, `unidentified_quick`, `cover_quick`, `gaps_quick`) | A side-effect-free classifier is new. |
| Request kinds are `metadata.identify`, `metadata.correct`, `cover.research`; identify vs correct follows whether a match is stored. No edition kind. | `musaic-db/src/delegated_work.sql`; `musaic-commands/src/tools/work.rs` | Edition questions are asked as `metadata.identify`; the contract stays. |
| The shared context is album id, title, artist, hint and up to 500 tracks with id, file name and title; no path. A hint over 2000 bytes is refused, then cut to 1000 characters unseen. | `tools/work.rs` `WorkContext`; `musaic-app/src/research.rs` | The preview's "what is shared" text; one visible limit. |
| Pending requests are unique by (epoch, album, kind, input digest). The batch path's album-and-kind reuse check runs outside the inserting transaction. | `delegated_work.sql` `delegated_work_unresolved`; `desktop_research.rs` | Two confirmations with different hints can both insert. The check moves into the transaction. |
| A batch needs a check id; its title is hardcoded to "from Fix all". | `musaic-db/src/research_v24.sql` `work_batches`; `frontend/src/lib/researchBatches.ts` | A batch needs an origin. |
| Batch cancel exists and stops only queued, claimed and running items. Reused items keep their own batch. | `musaic-app/src/ops/jobs.rs`; `delegated_work.rs`; `frontend/src/components/ResearchBatch.tsx` | Reused as is. |
| Nothing persists "the local lookup ran and found nothing". `record_mb_lookup_failure` has no caller; the resolver's memo is in-process; `incomplete` is known only at call time, and two callers drop it, so an offline attempt becomes a research request today. | `musaic-db/src/albums.rs`; `musaic-resolve/src/resolver.rs`; `sources.rs` `resolve_checked`; `musaic-app/src/ai.rs`; `musaic-services/src/production.rs` | An attempt record is new data. |
| The Review snapshot has one row per album with findings and requests; it carries no question kind, no ignore state and no failure reason. | `musaic-db/src/review.rs`; `musaic-app/src/ops/review.rs` | The classifier reads findings with their detail, not the snapshot. |
| Edition readings exist only over editions held in memory after an explicit lookup. | `musaic-resolve/src/compare.rs`; `musaic-app/src/ops/editions.rs` | The edition question's persisted source is the attempt record and the stored match. |
| Any unrevoked pairing with `library.read` and `proposal.submit` allowed can claim any queued item. "Added", "reachable" and "listening" are three facts. Revoking leaves queued work queued. | `musaic-commands/src/kinds.rs`; `musaic-app/src/agent/delegation.rs`, `hosts.rs`; `ops/agent.rs` | "May take work" is derived from policy; the preview binds to that set. |
| Review has no selection; its one bulk action is a whole-check Fix all. | `frontend/src/pages/Review.tsx`; `lib/reviewScope.ts`; `components/BulkQuickFixDialog.tsx` | Selection is new; the dialog's pinned-count pattern is reused. |
| Spec 006 rejected a separate research-all operation. | `specs/006-external-agents-only/research.md` | Reversed here, with the reason. |

## Decisions

### D1. A local attempt is recorded where the lookup runs

Table `local_attempts` (schema v26): album id, the digest of what the attempt was made
against, outcome, time, and two facts the classifier needs later (`cover`,
`unmatched_tracks`). Outcomes: `matched`, `no_match`, `ambiguous`, `failed` (a passing
reason: offline, a service error, an AcoustID request that did not finish).

The digest is its own, computed from the database alone over what a lookup reads: title,
artist, album artist, the artist and album parsed from the folder name, track count, total
length, track and disc numbers, and the rejected release groups. The album's
`base_revision` cannot serve: it covers the stored match and stamps (so the match a lookup
stores would make its own record out of date, and every rename would), and it lists folders
and reads covers, too slow for 10,000 albums. A change on disk counts once a scan has seen
it.

Written inside `resolve_checked`, which has the incomplete flags, so no caller changes: the
two callers that drop the flag keep doing so, and "Fix all" behaves as before (FR-028). The
collector's lookup, a fix, the check sweep and an enqueue all leave a record; the name
searches inside the quick fixes (`find_release_for_fix`) do not. A `failed` outcome never
replaces a completed one for the same digest. A memoized answer writes only when there is
no row for the present digest, with the original outcome. A cancelled lookup records
nothing.

`ambiguous`: the audio vote's best release groups tie and none is accepted, or two or more
usable releases of the matched work fit equally well (same `count_gap` and `unpaired`) with
different tracklists (count or normalised titles). Pressings with one tracklist are not a
question. The resolver stores what it stored before.

The table follows the album through rename and adoption, and is removed with it. A merge
drops the attempts of every member and of the survivor: one disc's attempt says nothing
about the set.

*Rejected*: running the lookup at preview or confirmation (network, and it stores
matches: FR-004); reading the in-process memo (gone after a restart).

### D2. One pure classifier

`classify(album facts) -> [Question] + [Exclusion]`, in `musaic-services`, over data read
in one consistent read: the album row and presence, open findings with their detail,
ignored findings, rejected releases, the stored match, the latest attempt, the album's
requests, and the hold list. No I/O beyond that read; the same function serves preview and
confirmation (FR-015).

| Source | Question |
|---|---|
| unidentified album (needs a match), attempt `no_match` | identification |
| attempt `ambiguous`, or a stored match naming the work and no release | identification (edition) |
| tags out of sync or track gaps that the stored match cannot settle | metadata |
| no cover art, the lookup's `cover` is `none`, identification not open | artwork |

A missing genre the app can offer (`genre_available`) is a suggestion awaiting approval;
without one it is a question. While identification is open, metadata waits as artwork does.
Track gaps are a metadata question when tracks stayed unmatched or the album spans several
discs. Which reason shows when several hold: first the album as a whole (`missing`, `held`,
`rejected_release` while there is no accepted match, `attempt_failed`, `no_attempt`), then
per question (`ignored`, `awaiting_approval`, `settled`, `waiting_for_identification`);
`duplicates` and `layout_only` only when nothing else is open. Albums with no open finding,
request or edition question are not listed at all. A question is settled when a decided
request of its kind carries the present digest (`delegated_work.attempt_digest`).

Exclusion reasons: `awaiting_approval`, `ignored`, `rejected_release`, `missing`,
`attempt_failed`, `no_attempt`, `duplicates`, `layout_only`, `held`, `settled`,
`waiting_for_identification`, `already_requested` (shown separately: it is counted, not
hidden).

### D3. Preview and confirmation

`research.preview(scope)` returns counts, a window of albums, exclusions, the
shared fields, the assistants that may take work with their permissions, and a
`preview_id`: a digest of the library epoch, the ordered (album, kind) list and the set of
assistants that may take work. The full list stays in the service for a short time under
that id (memory, bounded), so a library of thousands does not travel twice.

`research.confirm(preview_id, removed[], hint?)` reads the kept list, classifies again,
and queues the intersection. Unknown or expired id, another epoch, or another assistant
set: refused, nothing queued. Scope kinds: `all` (the whole library), `matching` (the filter's album ids,
resolved by the server from the typed filter, not sent by the UI), `selected` (ids),
`album`. The confirmation is streamed (`start`, `progress`, `done`); refusals are statuses
before the first event, and a client that goes away stops the run. The set of assistants is
checked again before each request. Kept ids follow `AlbumRenamed`.

### D4. Enqueue without resolving

A second entry beside `enqueue`: explicit kind, no resolver call, no local result kept.
The album-and-kind check for a pending request runs inside the immediate transaction that
inserts, so concurrent confirmations cannot both insert (FR-021). Each request is its own
transaction, as in Fix all; publishing is deferred to every 128th and the end.

### D5. Batch origin

An `origin` column is added to `work_batches` (`fix_all`, `research_all`). `check_id` stays
`NOT NULL` (making it nullable would rebuild a table `delegated_work` refers to); it is
empty for `research_all` and read as none. The batch title in the UI follows the origin. The agent contract does not
carry either.

### D6. Assistants that may take work

Derived from each unrevoked pairing's effective policy (`library.read` and
`proposal.submit` allowed). Listed in the preview with the permission summary Settings
shows. None: the preview is not confirmable.

### D7. Selection in Review

A set of album ids held by the page, toggled per row (checkbox, Space), with select-all
for the current filter computed from data, cleared when the filter changes, following
`AlbumRenamed` as the review pass does. Counts never come from the DOM.

### D8. The hint

One limit, 1000 characters (Unicode code points, not bytes), enforced where it is typed and
at the operation; nothing is shortened unseen. The older single request keeps its own
limit.

## Risks

- The schema step and the attempt writes touch the lookup path that every check uses.
- Depends on spec 014 for the schema number and the hold list; implemented after it merges.
- Libraries with no recorded attempts show most albums as "not looked up yet" until
  lookups run; the preview must make that plain.
