# Research: Approve one album and recover interrupted changes

Anchors were read on the branch of spec 013 (which this feature builds on) on 2026-12-24.
Paths are under `rust/crates/` unless they start with `frontend/`.

## What the code does today

| Fact | Where | Consequence |
|---|---|---|
| The plan's `derived_from` digest covers the album row, path, missing flag, stored match, templates, the in-memory held revision and each entry's name, length and time. It omits the release, the unticked ids, values, staged art and any content identity. | `musaic-services/src/change_plan.rs` `digest` | It marks a preview stale; it cannot serve as an approval. |
| A change id hashes album, release, kind, file and field, not values. | `change_plan.rs` (change id) | Approving by ids does not pin what is written. |
| Held editions and staged art live in memory and their revision counter restarts with the process. | `musaic-services/src/editions.rs` | Recovery cannot re-derive an earlier preview; it needs its own record. |
| The apply pipeline writes an album field to every file whose value is not exactly equal, while the plan compares with collapsed whitespace and the first four characters of a year. | `musaic-tags/src/apply.rs`, `change_plan.rs` | Apply can write files the preview did not list. |
| The pipeline is not transactional or resumable, reports per-file errors, logs but does not report a failed `cover.jpg`, and treats "save returned" as saved. | `musaic-services/src/apply.rs`, `musaic-tags/src/sidecar.rs` | A save needs read-back and an explicit sidecar result. |
| A stop between the two rename passes leaves `.NAME.renaming.tmp`, which the scanner ignores, so the track vanishes. Only multi-disc code looks for these. | `musaic-tags/src/apply.rs`, `musaic-scan/src/listing.rs`, `musaic-fsops/src/multi_disc.rs` | Reconciling must finish or reverse a caught rename. |
| The stored match has four columns and no mark of who chose it; the resolver's conditional setter compares only the release group. | `musaic-db/src/mb_anchor.rs`, `musaic-resolve/src/resolver.rs`, `musaic-services/src/production.rs`, `sources.rs` | A chosen edition in the same group is overwritten. |
| The pipeline never writes the match. | `apply.rs` | Storing the match is its own step of a save. |
| The work guard is a shared counter, refused only during a restore. Nothing excludes two writers on one album. | `musaic-services/src/gate.rs` | A per-album exclusion is needed. |
| The multi-disc conversion keeps an fsynced record per conversion under the config folder, written before the first write, with a test seam that stops at a named step, and the scan holds its albums. | `musaic-fsops/src/conversion_log.rs`, `musaic-services/src/multi_disc_convert.rs` | The pattern to follow for the save record. |
| Agent changes keep before-images and read-after comparisons. | `musaic-services/src/agent_changes.rs` (`BeforeImage`, `read_after`, `changed_since`) | Reused for before / intended / present comparison. |
| Durable agent operations have request idempotency, keyed by a principal that must be a pairing. | `musaic-db/src/operation_schema.sql`, `musaic-app/src/agent/operations.rs` | Not usable for the desktop as it stands. |
| Activity is an overlay fed from frontend memory and the jobs API; its states have no partial or unverified. | `frontend/src/components/ActivityPanel.tsx`, `lib/activityModel.ts` | A section of its own, fed from the backend. |
| Settings are a key/value table; the closest model for a validated enum is the UI preferences write. | `musaic-app/src/ops/settings.rs` | No migration for the mode. |
| The library has an epoch that a switch and a restore rotate. | `musaic-db/src/delegated_work.rs` (`sync_root`, `rotate_in`), `backup.rs` | The library part of the binding. |
| The previewed cover is a 500 px thumbnail. | `musaic-net/src/caa.rs` | The full-size bytes are unknown at preview. |

## Decisions

### D1. The approval is a set of named digests the server issues with the preview

The preview answer gains `approval`: five SHA-256 digests, each over a canonical encoding.

- `library`: the library epoch and the album id.
- `files`: for every file the selected changes touch, its listed name, the filesystem's
  identity for it (the same-file handle: device and file index), size, modification time,
  and a content fingerprint: the audio signature FLAC keeps in its stream header plus a
  hash of the file's metadata blocks. For a non-FLAC file (a cover beside the music), a
  hash of its bytes. The folder's listing of cover files is included, so a new cover is a
  difference.
- `settings`: the naming templates and numbering settings the plan reads.
- `evidence`: the source of the changes (D8) with the held revision or stored match it
  came from.
- `selection`: each selected change's id with its old and new value; for a supplied cover
  the hash of its bytes; for an edition's cover the artwork's identity.

The approval request returns them. The server derives the plan again from the present
state with the same sources and selection, computes the five, and refuses on any
difference, naming the parts that differ. Named parts are what lets the message say "a file
changed" rather than "something changed".

*Why a fingerprint and not a full hash*: hashing twelve lossless files reads hundreds of
megabytes per preview. The stream header's audio signature changes when the audio is a
different recording, the metadata hash when a tag or picture changed, and the file index
when the file was replaced; together they detect a replacement that keeps name, size and
time (FR-011) at the cost of reading headers the preview already reads. A file whose
stream header has no audio signature falls back to a hash of its first and last megabyte.

*Rejected*: extending `derived_from` (its job is cheap staleness, and it runs on every
event); a signed token (nothing to sign against: one process, one user).

### D2. Exact writes

A pure function turns the selected changes into a write list: per file, the fields to set
with their values, the rename, the embedded picture; plus the cover beside the music and
the match. The save runs that list through the existing tag, cover and rename primitives
(`musaic-tags`, `musaic-fsops`) inside the apply pipeline's service, as a second entry
beside `apply_restore`, so events, the row refresh and the read-back of listed spellings
stay where they are. Fields and files not on the list are not touched: the plan's notion of
"different" is the only one (FR-006).

Each file is read back after its write and compared with the intended values. The cover
beside the music reports its own result. Immediately before a file is opened for writing
its `files` entry is checked again (FR-014).

### D3. The record is a file per save; nothing new in the database for it

`<config dir>/album-saves/<save id>.json`, written and fsynced before the first write and
after every step, as the conversion record is. It holds the library epoch and root, the
album id and path, the request identity and digest, each change with before and intended
values, each step's outcome, and what the outcome answer was.

*Why a file*: a snapshot restore puts back an older database while the music files keep
what the save wrote. A row would vanish or return as "running"; a file keeps telling the
truth. It is also the project's existing pattern for an operation on files that must
survive a crash. Activity and idempotency read an in-memory index built from the folder at
startup and kept current by the save service.

*Rejected*: a table (wrong under restore, and a second source of truth if both exist); the
agent operations table (its principal is a pairing).

### D4. Request identity

The UI makes a random identity when the collector activates Approve and sends it with the
request. The service keeps identity → (request digest, save id) in the index. Same identity
and digest: the recorded outcome, or "running" with the save id. Same identity, other
digest: refused. An empty selection is refused before any record is made.

### D5. One writer per album

A registry of album ids in the services gate. Taking an album's slot fails when it is
held. The save takes it for its whole run; so do the existing writers of one album: apply,
cover upload, one-album fixes, the filename fix, the agent's apply and undo, and the
multi-disc conversion for its albums. Bulk loops take each album's slot as they reach it
and skip, reporting, an album that is held.

The scan's hold list (today the albums of unfinished conversions) also takes the albums of
unfinished saves of the current library (FR-025).

### D6. Reconciling

At startup, after the database is open and before the first scan, and when an album with an
unfinished save is opened: for each step without an outcome, read the file and compare with
the record's before and intended values (the agent changes' comparison). Intended →
confirmed. Before → not saved. Otherwise → unverified. A rename caught half-way (a
`.renaming.tmp` the record names) is completed if the target is free and reversed
otherwise; nothing else is written. The save then ends as partly saved, and the database
row of the album is refreshed from the files through the pipeline's refresh so events are
published as for any change.

A save recorded for another library epoch is listed, marked as belonging to another
library, and left alone until that library is current. A restore rotates the epoch, so a
save of the same folder is matched by the root's same-file identity instead (the epoch
alone would orphan it).

### D7. The collector's choice

A column `mb_anchor_chosen` on the album row (schema v25), set when a save stores a match.
Both setters, the resolver's `persist`, the sources path and the track-gaps fix leave a
chosen match alone. Clearing the match clears the mark. It follows the row through
renames, merges and adoption because it is a column of the row. This closes issue #445.

It is catalog data, so it belongs in the database and in backups, unlike the save record.

### D8. One preview, several sources

The plan takes a list of sources instead of one release:

- `edition`: a held edition (spec 013).
- `stored_match`: the corrections the stored match proposes (today's corrections panel).
- `supplied_cover`: an image the collector staged from a file or a link.
- `file_names`: track file names derived from the naming template (today's filename fix
  for one album; the plan is `musaic-fsops` `derive_plan`).

Each yields changes of the existing kinds with exact old and new values. The dialog of
spec 013 becomes the album's changes dialog and is opened with a source. Folder renames
stay out, as in spec 013.

### D9. Which direct writes are withdrawn

Routes removed, with their UI callers moved to the dialog: the one-album apply stream as
the corrections panel uses it, the cover upload, the filename fix's apply for one finding,
and the one-finding fix for tags out of sync, track gaps and no cover art. The services
behind them stay: the bulk fix, the agent's apply, undo and the research approval use them.
A test that drove a removed route moves to the operation or service it exercised; a golden
recorded for a removed route's wire shape is removed in the same change with the reason.

The lookup that stores a match keeps doing so (FR-029), now respecting D7. Whether it
should stop is a follow-up issue: checks and Review read the stored match in many places.

### D10. The mode

Setting `cleanup_mode`: `assisted` (default when absent) or `manual`; any other value,
`automatic` included, is refused. Written through a validated settings operation that
publishes `SettingsChanged`. The preview reads it: in Manual every change starts unticked.
`fixes.quick_fix_all` and the artist-sort apply refuse in Manual. The UI clears held ticks
when the setting changes. Agent operations do not read it.

### D11. Events

The writes publish what they publish today (`AlbumTagsChanged`, `AlbumCoverChanged`,
`AlbumRenamed`, `AlbumMbAnchorSet`). One new report event, `AlbumSaveChanged(save, album)`,
is published when a save is recorded, advances or ends. Like `ChecksRerunFinished` it is a
report: no rerun subscriber, no sweep wake, no findings notify; the relay carries it and
the UI refreshes `["album-saves"]` and the album's dialog.

### D12. The cover at approval

For an edition's cover the save fetches the full-size image through the existing public
image rule, normalises it and records its dimensions and hash in the outcome. The fetch is
the first step: if it fails, the cover changes fail and their dependents are skipped,
before any file is written. Offline it fails with that reason.

### D13. Retention

At startup, resolved save records older than 90 days are deleted. Unresolved ones are
never deleted by age. "Resolved" is: every step has an outcome and the collector has seen
a partly saved or unverified save (dismissed it in Activity) or it was fully confirmed.

## Risks

- **Scope**: seven slices; the last two (sources, withdrawn routes) touch many tests. They
  are ordered last so the earlier slices stand alone.
- **Exact writes vs. the old pipeline**: two entries into one service. The bulk fix keeps
  the old semantics; a follow-up should move it to exact writes.
- **Platform**: file index and rename recovery differ on Windows and on case-insensitive
  volumes; tests normalise separators and the Mac-only checks go in `scripts/mac-checks/`.

## Settled implementation notes

The notes at the end of `tasks.md`, each taken as recommended there.

- N1 to N5: record shape; see `data-model.md`.
- N6, N7, N8: the process id is part of `evidence`; approvals use the library epoch and a
  save is found again after a restore by the root's same-file identity; the file identity is
  hashed, never stored.
- N9: `Stale`, `KeyReused` and the busy album are `Conflict` with typed details; `Refused`
  (403) is added for Manual; a Missing album and a restore answer 409.
- N10: request names stay as spec 013 sends them.
- N11: a change from a source without a release hashes the source's identity in the
  release's place; edition change ids are unchanged.
- N12, N13: the stored match offers genre, unticked; research results keep their own
  decision in Review; with nothing memoized the source says a lookup is needed.
- N14: `AlbumMbAnchorSet` is published only when a match was written.
- N15: in a merge a chosen release wins over unchosen ones; two different chosen releases
  clear the release and the mark, keep a shared group, and are reported.
- N16 to N19: which routes are withdrawn: the unidentified-album fix stays; the one-finding
  fix refuses the three migrated checks; the filename apply keeps only the folder rename;
  the apply stream and cover upload routes are removed, their services kept.
- N20: temporary names are chosen and recorded before the first pass, and only recorded
  names are recovered.
- N21, N22: a save registers before it refuses on a running scan; running and unfinished
  saves of the current library are held, partly saved ones are not.
- N23: every writer named there takes the album slot.
- N24: the full-size front address is added; a thumbnail proves the release and the shown
  image only, which the preview says; the record is written before the fetch.
- N25, N30: reconciling takes the slot and the work guard before the first scan without
  delaying the window; `AlbumSave` is a work kind, and shutdown waits a bounded time.
- N26: `cleanup_mode` is a deliberate addition to the settings read.
- N28, N29: the statements that nothing writes are changed on purpose; a dialog whose save
  runs shows the save.
- N31: SC-010 is measured by hand.
- N32: both setters test the mark in the statement that writes.
