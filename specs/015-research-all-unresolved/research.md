# Research: Research all unresolved albums without applying fixes

Anchors read on `main` at `352ddb7` on 2026-12-24. Paths are under `rust/crates/` unless
they start with `frontend/`. Spec 014 (in progress) raises the schema to v25 and adds a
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

Table `local_attempts` (schema step after spec 014's): album id, the digest of what the
attempt was made against (the album's `base_revision` inputs: row, file names, sizes,
times), outcome, time. Outcomes: `matched`, `no_match`, `ambiguous` (several plausible
releases), `failed` (a passing reason: offline, a service error, incomplete audio).
Written by the one function every lookup goes through (`resolve_checked`), so the
collector's lookup, a fix, the check sweep and an enqueue all leave a record. The two
callers that drop the incomplete flag are corrected to pass it on. A completed attempt is a
row whose digest equals the album's present digest and whose outcome is not `failed`.

The table follows the album through rename, merge and adoption, and is removed with it.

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
| no cover art, cover not found locally, identification not open | artwork |

Exclusion reasons: `awaiting_approval`, `ignored`, `rejected_release`, `missing`,
`attempt_failed`, `no_attempt`, `duplicates`, `layout_only`, `held`, `settled`,
`waiting_for_identification`, `already_requested` (shown separately: it is counted, not
hidden).

### D3. Preview and confirmation

`research.preview(scope, hint?)` returns counts, a window of albums, exclusions, the
shared fields, the assistants that may take work with their permissions, and a
`preview_id`: a digest of the library epoch, the ordered (album, kind) list and the set of
assistants that may take work. The full list stays in the service for a short time under
that id (memory, bounded), so a library of thousands does not travel twice.

`research.confirm(preview_id, removed[], hint?)` reads the kept list, classifies again,
and queues the intersection. Unknown or expired id, another epoch, or another assistant
set: refused, nothing queued. Scope kinds: `all`, `matching` (the filter's album ids,
resolved by the server from the filter, not sent by the UI), `selected` (ids), `album`.

### D4. Enqueue without resolving

A second entry beside `enqueue`: explicit kind, no resolver call, no local result kept.
The album-and-kind check for a pending request runs inside the immediate transaction that
inserts, so concurrent confirmations cannot both insert (FR-021). Each request is its own
transaction, as in Fix all; publishing is deferred to every 128th and the end.

### D5. Batch origin

`work_batches.check_id` becomes nullable and an `origin` column is added (`fix_all`,
`research_all`). The batch title in the UI follows the origin. The agent contract does not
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

One limit, 1000 characters, enforced where it is typed and at the operation; nothing is
shortened unseen.

## Risks

- The schema step and the attempt writes touch the lookup path that every check uses.
- Depends on spec 014 for the schema number and the hold list; implemented after it merges.
- Libraries with no recorded attempts show most albums as "not looked up yet" until
  lookups run; the preview must make that plain.
