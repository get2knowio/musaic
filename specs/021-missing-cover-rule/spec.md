# Feature Specification: Add missing covers only with verified recovery

**Feature Branch**: `021-missing-cover-rule`
**Created**: 2026-12-26
**Status**: Draft
**Input**: Prompt 17 · Add missing covers only with verified recovery

## Summary

A collector can turn on a second, separate rule: **add the front cover to albums that have
none**. The rule finds albums whose release is confirmed, whose front image has been
downloaded and verified, and which carry no artwork at all. It never writes on its own.
After a scan, or when asked, it prepares a list; the collector approves that list; only then
does Musaic embed the image in each track and write `cover.jpg`, one album at a time. Before
it touches an album's files it stores and verifies what it needs to put them back, and each
finished album can be restored later, as long as nobody has edited the files since.

The constitution's principle I says files and tags change only on an explicit user action or
an approved fix. A standing consent that writes files after a future scan, with nobody acting
then, is not that. So this feature ships the form the planning prompt calls the Assisted
fallback: the standing consent covers **finding and preparing**, and every write follows an
approval of a list the collector was shown. The fully unattended write stays unavailable, and
the product says so plainly.

## Clarifications

### Session 2026-12-26

- Q: Does a standing consent to this rule allow file writes after a future scan with no
  approval at that time? → A: No. Principle I allows file changes "only on an explicit user
  action (or an approved fix)". The rule prepares; an approval of the prepared list writes.
  Unattended writing needs a constitution amendment, which is the collector's to make, and is
  out of scope.
- Q: Which cleanup modes offer the rule? → A: Assisted and Intelligent. Never Manual, which
  writes nothing in bulk. Turning the rule on is separate from the mode and from the
  release-confirmation rule; neither turns the other on.
- Q: What is a "confirmed edition"? → A: An album whose match is marked chosen with a release
  id, whether the collector or the release-confirmation rule confirmed it. A chosen match
  without a release id is not enough.
- Q: What is a "verified front image"? → A: The front image of that exact release (not of its
  release group), downloaded in full over the public-HTTPS rule, that decodes within the
  existing size limits and converts to JPEG. A failed conversion is a refusal, never a
  fallback to the original bytes.
- Q: What counts as existing art? → A: Any picture block of any type in any track; any file
  named `cover`, `folder` or `front` with a `.jpg`, `.jpeg` or `.png` ending, in any letter
  case. The catalog's flags are a hint only; the files are read.
- Q: What is recovery information, and where is it kept? → A: For each track, the exact bytes
  of the file before its audio frames (so the file can be rebuilt byte for byte), plus a
  digest of the whole file. It is kept under the config dir, outside the database, written
  durably, read back and compared before the first write to that album.
- Q: What is "sufficient recovery capacity"? → A: Enough free space for the recovery
  information where it is kept, and enough in the library for the largest rewritten track
  plus the image in every track and the sidecar, each with a margin. Free space that cannot
  be read counts as insufficient.
- Q: What does restore undo? → A: Only what the run recorded and can still see unchanged: a
  track is rebuilt only if its current bytes are exactly what the run left; `cover.jpg` is
  removed only if it is still the image the run wrote. Anything edited since is left and
  named. There is no promise that every album can be restored.
- Q: How long is recovery information kept? → A: Until the collector discards it or restores
  the album, with the space it uses shown. It is not expired silently.
- Q: Is the list prepared after a scan limited to that scan's new albums? → A: Yes, like the
  other after-scan work. "Prepare now" covers the library, a scan, or chosen albums.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Understand and turn on the rule (Priority: P1)

In Settings, the collector reads what the rule would do before agreeing: which albums
qualify, what image is used and how it is checked, that the image is embedded in every track
and written as `cover.jpg`, where recovery information is kept and how much space it may
take, when lists are prepared, and that nothing is written until a list is approved. The
collector turns the rule on, pauses it, resumes it or turns it off.

**Why this priority**: nothing else is permitted without this, and the explanation is the
product's promise.

**Independent Test**: turn the rule on in a scratch library; no file, sidecar or catalog
decision changes; turn it off; state is as before.

**Acceptance Scenarios**:

1. **Given** Assisted or Intelligent mode, **When** the collector opens the rule,
   **Then** the preview names eligibility, evidence, embedding, the sidecar, recovery
   storage and its location, timing, and every reason an album is left alone.
2. **Given** the preview, **When** the collector activates it, **Then** the consent is
   recorded with the rule's digest and nothing in the library changes.
3. **Given** Manual mode, **When** the collector looks for the rule, **Then** it is shown as
   unavailable in this mode with the reason, and cannot be activated.
4. **Given** an active rule, **When** the database is restored, the library folder changes,
   the mode becomes Manual or the rule's definition changes, **Then** the consent lapses and
   says why.
5. **Given** text entered anywhere in the dialog, **When** Enter is pressed, **Then** nothing
   is activated or approved.

---

### User Story 2 - Review and approve a prepared list (Priority: P1)

After a scan with the rule on, Musaic prepares a list of the scan's new albums that qualify,
and says so in the scan's sentence and in Activity. The collector opens the list: each album
with its release, the image, the number of tracks, and the space needed; and each album left
out with its reason. The collector approves the list (or part of it), and only then are
files written.

**Why this priority**: this is the write path, and the constitutional line runs through it.

**Independent Test**: six generated albums, one qualifying; prepare; before approval every
file hash is unchanged; after approval exactly that album's tracks carry the image and
`cover.jpg` exists; the five others are untouched.

**Acceptance Scenarios**:

1. **Given** a prepared list, **When** nobody approves it, **Then** no file, sidecar or
   catalog decision changes, however long it waits.
2. **Given** a list, **When** the collector approves it, **Then** each listed album is
   checked again at its turn (identity, exact content, consent, destinations, absence of
   art, image, capacity) and written only if everything still holds.
3. **Given** an album that fails any check at its turn, **Then** nothing of it is written,
   the reason is recorded, and it stays in Review.
4. **Given** an approval whose list has changed since it was shown, **Then** it is refused
   and the list is shown again.
5. **Given** a written album, **Then** every unrelated tag and every other file in the
   folder is as before, and audio is bit-identical.

---

### User Story 3 - Stop, crash and carry on safely (Priority: P1)

The collector pauses a running list; no later album is started. A crash or power loss in the
middle of an album leaves a record from which Musaic reads back what was done. Partial
results are reconciled before anything is tried again, and nothing is written twice.

**Why this priority**: a half-written album must be accounted for without guessing.

**Independent Test**: stop the process after one track, after all tracks, and after the
sidecar; restart; each track is reported as written, not written or different, from the
files themselves; no write is repeated without a new approval.

**Acceptance Scenarios**:

1. **Given** a running list, **When** paused, **Then** the album in hand is finished or left
   whole per file, and no later album is touched until resumed.
2. **Given** a crash after some tracks of an album, **When** the app starts, **Then** the
   album is shown as partly done with each file's state, and stays held from other writers
   until reconciled.
3. **Given** a partly done album, **When** the collector chooses, **Then** it is either
   restored (verified effects only), after which it can appear in a new list, or kept as it
   is; the old approval is never reused.
4. **Given** a lapse of consent while a list runs, **Then** it stops before the next album.

---

### User Story 4 - Restore an album the rule changed (Priority: P2)

From Activity, the collector restores an album a run wrote. Musaic rebuilds each track
exactly as it was and removes the `cover.jpg` it wrote, but only where the current state is
exactly what the run left. Anything edited since is left alone and listed.

**Why this priority**: recovery is the condition the prompt puts on the whole feature.

**Independent Test**: write an album, restore it, compare every file's digest with the one
recorded before the write; then repeat with a tag edited in between and see that track left
alone with its edit intact.

**Acceptance Scenarios**:

1. **Given** an untouched written album, **When** restored, **Then** every track's digest
   equals the digest recorded before the write and `cover.jpg` is gone.
2. **Given** a track edited after the write, **When** restore runs, **Then** that track is
   not rewritten, the edit survives, and the result names it.
3. **Given** a `cover.jpg` replaced after the write, **Then** it is left and named.
4. **Given** recovery information that fails its own check, **Then** nothing is restored
   from it and the result says so.
5. **Given** a Missing album, **Then** restore is refused until it returns.

---

### User Story 5 - Read what happened (Priority: P2)

Activity lists each prepared list and run: how many albums were written, left out and why,
which can still be restored, and how much space recovery information uses. Albums left out
remain in Review like any album with no cover.

**Independent Test**: after a run and a restart, the history shows the same albums, reasons
and counts.

**Acceptance Scenarios**:

1. **Given** finished runs, **When** Activity opens, **Then** each run shows true counts and
   each album its outcome and reason.
2. **Given** recovery information, **Then** its size is shown and the collector can discard
   it per run, after a confirmation that names what can then no longer be restored.

---

### User Story 6 - Assisted work is unchanged (Priority: P3)

With the rule off, paused, lapsed or unavailable, previewing and approving a cover for one
album or a reviewed batch works exactly as before.

**Acceptance Scenarios**:

1. **Given** the rule in any state, **When** a cover is approved for one album through the
   existing preview, **Then** the result is identical to today's.
2. **Given** Manual mode with nothing selected, **Then** nothing is prepared or written.

### Edge Cases

- One track of an album has an embedded picture of any type: the album is left out.
- A `cover.jpg`, `Folder.JPG` or `front.png` exists: left out. A file appears between the
  list and the turn: left out at the turn.
- The image kept for a list no longer matches the digest the list names (damaged, replaced
  or removed): not written. The source is not asked again at the turn; a later list
  downloads afresh.
- A track or the folder is read-only: left out before any write, with the reason.
- Recovery storage is full, or free space cannot be read: nothing is written for that album.
- A track is replaced by another file under the same name between list and turn: left out.
- An external edit lands between the last check and the write: the write of that file is
  refused by the content check made immediately before it; the album ends partly done and is
  reconciled.
- The library folder goes away mid-run: the run waits; nothing is marked.
- Offline: no list can be prepared for albums whose image is not already verified; nothing
  is written from an unverified image.
- An album is renamed, merged or removed between list and turn: a renamed album is handled
  under its new identity only if its content is unchanged; a merged or removed one is
  recorded as gone.
- The same album appears in an unfinished single-album save, conversion or batch: it is held
  and left out.
- Two tracks are the same file, or a track is a symbolic link or has another hard link
  where that can be told: left out. Where the platform cannot count links, the rebuild
  replaces the name in the album folder only.

## Requirements *(mandatory)*

### Functional Requirements

**The rule and its consent**

- **FR-001**: The rule MUST be separate from the cleanup mode and from the
  release-confirmation rule, with its own consent, state and history.
- **FR-002**: Before activation the collector MUST be shown: which albums qualify, the image
  evidence, embedding in every track, the sidecar's name and location, where recovery
  information is kept and how its size is bounded, when lists are prepared, that nothing is
  written before an approval, and every reason an album is left out.
- **FR-003**: Activation MUST name the previewed rule by digest; a rule whose definition
  changed since is refused and previewed again.
- **FR-004**: The rule MUST be unavailable in Manual mode, and the consent MUST lapse on a
  database restore, a change of library folder, a change to Manual, or a change of the
  rule's definition.
- **FR-005**: Pause, resume and turn off MUST take effect before the next album.
- **FR-006**: The standing consent MUST NOT by itself cause any file write. It permits
  finding eligible albums, downloading and verifying images, and preparing lists.

**Eligibility**

- **FR-007**: An album qualifies only if all hold: it is Present; its match is chosen with a
  release id; the front image of that release is verified; every track is readable, is
  a plain file of a layout that can be rebuilt exactly, and carries no picture of any type;
  no cover, folder or front image file exists in the folder under any spelling; every track
  can be opened for writing; the album is not held by a save, conversion or batch; the
  checks that ran for it could all look at it (for a scan's list, the scan's checks have
  finished); recovery capacity is sufficient. Whether the folder accepts a new file is
  tested only at the album's approved turn, because the test itself writes.
- **FR-008**: Any unknown (a file that cannot be read, a failed request, free space that
  cannot be determined) MUST count as not qualifying.
- **FR-009**: The rule MUST never replace or remove existing art, and MUST never write any
  tag other than the picture it adds.
- **FR-010**: The image written MUST be exactly the verified image, converted to JPEG; if
  conversion fails nothing is written.

**Lists and approval**

- **FR-011**: With the rule active, a completed scan with new albums MUST lead to at most
  one prepared list for that scan (several lists, of different scans or requests, may wait at
  once); "Prepare now" MUST accept the library, a scan or chosen
  albums. Preparing writes nothing to the library.
- **FR-012**: A list MUST show, per album, its release, the image, the track count and the
  space needed, and per album left out its reason.
- **FR-013**: Approval MUST name the list by digest and MAY name a subset; an approval of a
  list that changed MUST be refused.
- **FR-014**: An approval MUST NOT outlive the process that received it: a list may wait
  across a restart, but is shown again before it can be approved, and an interrupted run is
  never continued without a new approval.

**Writing**

- **FR-015**: Before the first write to an album, recovery information for every track MUST
  be stored durably, read back and compared; if that fails, nothing of the album is written.
- **FR-016**: Immediately before each file's write, its identity (same file) and exact
  content MUST be compared with what was approved; a difference refuses that write. The few
  system calls between that comparison and the write are the only window left, and an edit
  landing there is detected afterwards: the file's recorded result will not match.
- **FR-017**: At each album's turn the consent, the album's presence, the destinations, the
  absence of art, the image digest and the capacity MUST be checked again.
- **FR-018**: Writes MUST go through the file services (an add-only write made for this
  rule, which always writes a new file and renames it into place), hold the album as its one
  writer, add the picture without altering any other block's bytes, and be read back. The
  digest of the file to be written MUST be recorded before it replaces the original.
- **FR-019**: Every outcome (written, left out with reason, partly done, restored) MUST be
  recorded outside the database so that a database restore does not lose it.
- **FR-020**: A run MUST work one album at a time, yield to scans and restores, wait when
  the library folder is absent, and publish the ordinary events for what it wrote with one
  library-wide refresh each time a run ends or has to stop.
- **FR-021**: After a crash, what was done MUST be read back from the files; no recorded
  write is carried out again.

**Restore**

- **FR-022**: Restore MUST rebuild a track only when its current content is exactly what the
  run left, and MUST remove `cover.jpg` only when it is still the file the run wrote.
  "As it was" means the file's bytes; modification times and hard links are not restored.
- **FR-023**: Restore MUST verify the recovery information before using it and the result
  after writing it; a track whose result does not match the recorded prior digest is
  reported.
- **FR-024**: Restore MUST leave intervening edits untouched and name them, MUST refuse
  Missing and held albums, and MUST publish the ordinary events.
- **FR-025**: The product MUST NOT claim that every change can be undone.

**Everything else**

- **FR-026**: The rule MUST NOT rename, merge, remove, change tags beyond the picture,
  confirm a release, accept a suggestion, contact an assistant or approve anything.
- **FR-027**: A scan MUST remain observational: preparing happens after the scan's record is
  saved, as separate work.
- **FR-028**: Albums left out MUST remain in Review exactly as without the rule.
- **FR-029**: Recovery information MUST be kept until the collector discards it or the album
  is restored, with its size shown; discarding needs a confirmation.
- **FR-030**: Every action MUST be an operation behind the operations surface, refreshed in
  the UI by events only; no assistant tool reaches the rule.
- **FR-031**: Existing single-album and batch cover approvals MUST behave as before.

### Key Entities

- **Cover rule consent**: state (off, active, paused, lapsed), the rule's digest, the library
  and database it belongs to, why it lapsed.
- **Cover list**: scope (scan, library, albums), state, a digest of its members, each member
  with release, image digest, per-track content digests and sizes, and each album left out
  with its reason.
- **Cover run**: the approved members of a list, in order, each with an outcome.
- **Recovery record**: per album and run, per track the prior leading bytes and whole-file
  digests before and after, the sidecar's digest, and whether it is intact, used or
  discarded.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In a six-album library with one qualifying album, approval changes exactly that
  album's tracks and adds one sidecar; every other file has the same bytes and modification
  time.
- **SC-002**: With any gate failing (embedded art on one track, an existing sidecar, a stale
  image, a read-only target, exhausted recovery storage, a replaced file, a Missing album,
  a lapsed consent), zero files are written for that album, in every one of the cases.
- **SC-003**: Restoring an untouched album yields, for every track, the digest recorded
  before the write, and no `cover.jpg`.
- **SC-004**: An edit made after the write survives restore in every tested case.
- **SC-005**: After a stop at each recorded point (after a track, after all tracks, after the
  sidecar), a restart reports each file's state correctly and repeats no write.
- **SC-006**: Before an approval, and with the rule paused, lapsed or off, zero library files
  change across all modes.
- **SC-007**: With 10,000 albums, turning the rule on, opening its status and opening Review
  stay as quick as before the feature (Review's read within 10% of its earlier time; measured
  by hand, recorded in the evidence).

## Assumptions

- The Cover Art Archive front image of a release is the source; no other image source is
  added.
- Generated music and invented catalog answers are used for all tests; no live request is
  made.
- Unattended writing is out of scope until the constitution says otherwise.
- A restore of an album whose recovery information was discarded is not possible, and the
  product says so before discarding.

## Out of Scope

- Writing files with no approval at that time.
- Replacing or improving existing art; choosing between several images.
- Any automatic tag, rename, merge or removal.
- A general undo for other kinds of saves.
