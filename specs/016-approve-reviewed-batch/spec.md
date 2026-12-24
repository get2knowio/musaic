# Approve a reviewed batch in Assisted mode

**Feature Branch**: `016-approve-reviewed-batch`
**Created**: 2026-12-24
**Status**: Draft
**Input**: Prompt 11 · Approve a reviewed batch in Assisted mode

## Overview

Spec 014 lets a collector approve the changes they reviewed on one album. A large collection
after its first scan has hundreds of albums whose only open decisions are plain ones: a
catalog match the app is confident of, a cover for an album that has none. Opening each is
slow, and the older check-wide "Fix all" cannot be limited to what the collector is looking
at.

This feature lets a collector in Assisted mode clean up in three primary actions after a
completed scan: open Review, preview a batch, approve once. The batch contains only changes
the app already holds a plain, non-conflicting suggestion for. The collector sees the
albums, the changes, and how many music files and cover files will be written, can leave
albums out, and approves the batch as shown. Each album is then saved by the same approved
save as a single album: checked against what was previewed, recorded, and recoverable.
Manual mode stays album by album.

Nothing here sends work to an assistant, and no rule runs unattended.

## Clarifications

### Session 2026-12-24

The collector was not available; each question was settled with the most defensible answer.

- Q: What is one "change" in a batch? → A: One of two kinds, counted per album: **a catalog
  match** (the match the app holds for the album is recorded as the collector's choice; no
  music file is written) and **a cover** (the held cover is added to an album that has
  none: embedded in each music file and written beside them as `cover.jpg`). An album can
  carry both.
- Q: When is a catalog match eligible? → A: When the stored match is in the highest
  confidence band, is not already the collector's choice, has no other edition among those
  looked up this run that the app cannot tell apart from it (when none was looked up the row
  says so), and the album has no assistant proposal waiting, no unfinished
  save and is not Missing. Anything less certain stays in Review for an album-by-album
  decision.
- Q: When is a cover eligible? → A: When the album has no embedded picture and no cover file
  (an addition, never a replacement), the app already holds the image for the album's
  matched release from an earlier lookup in this run, and the match is eligible or already
  the collector's choice. Preparing a batch contacts nobody.
- Q: What are the scopes? → A: **Category** (the Review filter in force), **page** (the
  rows of the current page of the list), **selection** (the rows the collector ticked) and
  **all matching** (every eligible album in the library). The dialog names the scope in
  words and the number of albums it covers. "All matching" is not offered while Review's
  results are incomplete (a scan or check run in progress, or a failed check).
- Q: What happens to an album that changed between the preview and its turn? → A: It is
  skipped, named in the result as changed since the preview, and stays in Review. The batch
  goes on with the next album.
- Q: Can a stopped batch be continued? → A: No. Stopping ends the batch after the album in
  hand. The albums not reached keep their decisions in Review, where a new batch can be
  prepared. A batch is never carried out again from its record.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Preview a batch and approve once (Priority: P1)

After a scan, a collector in Assisted mode opens Review and chooses "Preview batch". A dialog
lists the albums with eligible changes, grouped by album, each change ticked, each cover
shown as an image. Above the list are four totals: albums, changes, music files, cover files.
The collector approves; the albums are saved one after another; the albums whose findings
are all settled leave Review.

**Why this priority**: This is the feature.

**Independent Test**: With the five problem albums of the acceptance data, prepare a batch
for all matching, approve it, and compare every file and the catalog before and after.

**Acceptance Scenarios**:

1. **Given** Night Drive (uncertain edition, replacement cover, numbering, file names),
   Sunday (missing cover, year), Tides (match, missing cover), Burn Bright (match, file
   names), Horizon (match) and three clean albums, each of eight tracks, **When** the
   collector previews a batch for all matching, **Then** it shows five changes on four
   albums, 16 music files and two cover files: three catalog matches (Tides, Burn Bright,
   Horizon) and two covers (Sunday, Tides). Night Drive is not in it.
2. **Given** that preview, **When** the collector approves, **Then** exactly those changes
   are made, nothing else on any album changes, and Review then lists three albums (Night
   Drive, Sunday, Burn Bright). Horizon is in Review neither before nor after: an unconfirmed
   match alone makes no Review row, and the dialog says how many members Review does not list.
3. **Given** the preview is open, **When** the collector presses Enter in the search field or
   ticks a row, **Then** nothing is saved; only the Approve button, pressed, starts the batch.
4. **Given** a batch was approved, **When** the same approval is sent again (a double click,
   a retry), **Then** the first batch's result is returned and nothing is saved twice.

---

### User Story 2 - Leave albums out and trust the totals (Priority: P1)

The collector unticks an album or a single change. The totals update before anything is
approved. The collector sorts the list or moves to another page; what they left out stays
out.

**Why this priority**: An approval is only informed if the totals describe exactly what will
be written.

**Independent Test**: Exclude Sunday and compare the totals; sort and page, then approve and
verify Sunday's files are untouched.

**Acceptance Scenarios**:

1. **Given** the batch of story 1, **When** the collector leaves out Sunday, **Then** the
   totals read four changes on three albums, eight music files and one cover file.
2. **Given** an album left out on page 1 of a batch of several pages, **When** the collector
   sorts by artist, visits page 3 and returns, **Then** the album is still left out and the
   totals are unchanged.
3. **Given** exclusions, **When** the collector approves, **Then** no file and no catalog
   value of an excluded album or change is written.
4. **Given** a batch with every change left out, **Then** Approve is not available and the
   dialog says nothing is selected.

---

### User Story 3 - The batch is what was previewed, and nothing joins it (Priority: P1)

The albums in a batch are fixed when it is prepared. A scan or a check run that finishes
while the dialog is open can add albums to Review, but not to the batch. An album that
changed since the preview is not saved.

**Why this priority**: The approval covers what was seen, on a library of any size.

**Independent Test**: Prepare a batch on a 10,000-album catalog, make another album eligible,
approve, and verify the late album is untouched; edit one member's file and verify it is
skipped.

**Acceptance Scenarios**:

1. **Given** a prepared batch, **When** another album becomes eligible, **Then** it is not
   in the batch, the totals do not change, and after approval it is unchanged and still in
   Review. The dialog says that Review has new items that are not part of this batch.
2. **Given** a prepared batch, **When** a member's music file, tag, cover or match changes
   before its turn, **Then** that album is skipped and named as changed since the preview,
   nothing of it is written, and the other albums are saved.
3. **Given** a prepared batch, **When** the collector changes the scope or the Review
   filter behind it, **Then** the batch is discarded and a new preview is prepared, with
   every eligible change ticked again; the dialog says the selection was reset.
4. **Given** an approval that names albums or changes the prepared batch does not contain,
   **Then** it is refused and nothing is written.
5. **Given** two members whose folders are the same folder, or one inside the other,
   **Then** both are left out when the batch is prepared, with the reason, and an approval
   cannot include them.

---

### User Story 4 - Stop, and see what happened (Priority: P2)

While a batch runs, the collector can stop it. The album in hand is finished; the rest are
not started. Activity shows the batch: how many albums were saved, partly saved, skipped and
not reached, each album with its own save's detail.

**Why this priority**: A long run must be interruptible without leaving anything in doubt.

**Independent Test**: Stop a batch while its second album is being saved; verify the second
is complete, the third untouched, and Activity says so. Kill the app during a batch and
verify the next start reports it the same way.

**Acceptance Scenarios**:

1. **Given** a running batch, **When** the collector presses Stop, **Then** the album being
   saved is completed, no further album is started, and the batch ends as stopped with the
   albums not reached listed.
2. **Given** a batch where one album's cover could not be fetched and another was skipped as
   changed, **Then** the batch ends as finished with problems; Activity lists both with
   their reasons; the saved albums are saved.
3. **Given** the app stopped during a batch, **When** it starts again, **Then** the album
   that was being saved is reconciled as any interrupted save is, the batch is shown as
   interrupted with the albums not reached, and nothing is carried out again.
4. **Given** a finished batch, **When** the collector returns to Review, **Then** the
   albums' remaining decisions are current without a manual refresh.

---

### User Story 5 - Honest scopes (Priority: P2)

The entry to a batch says what it will cover: this category, this page, these selected
albums, or all matching albums in the library. The whole-library scope is withheld while
results are incomplete.

**Why this priority**: Spec 008 withheld every bulk action whose real target could not be
shown; this gives the subset its own action.

**Acceptance Scenarios**:

1. **Given** Review filtered to a category, **When** the collector previews a batch for the
   category, **Then** only albums in that category are members, and the dialog's heading
   names the category and the number of albums.
2. **Given** rows ticked in Review, **When** the collector previews a batch for the
   selection, **Then** only those albums are members; ticked rows with no eligible change
   are listed as "nothing to approve here" with the reason.
3. **Given** a scan or check run in progress, or a failed check, **Then** "all matching" is
   not offered and the reason is given; category, page and selection remain.
4. **Given** Manual mode, **Then** no batch is offered anywhere, and a request to prepare or
   approve one is refused.
5. **Given** a subset scope, **Then** the check-wide quick fix is never called for it.

### Edge Cases

- A member is Missing, gets an unfinished save, or is being written by something else when
  its turn comes: skipped with the reason, stays in Review.
- The network is offline when the batch runs: catalog matches are saved; each cover is
  reported as not fetched; those albums stay in Review.
- The image held for a cover is no longer held when the batch is prepared: the cover is not
  eligible; the album's match can still be.
- A batch of thousands of albums: the preview is read a page at a time and images load only
  for rows on screen.
- The library folder changes, or a database restore happens: an open batch is discarded.
  While a batch runs both are refused as busy, as during any other long work; the collector
  presses Stop first.
- A scan starts while a batch runs: the batch waits between albums until the scan ends.
  Approval is refused while a scan runs.
- Two batches at once: a second cannot be approved while one runs.
- The collector closes the dialog without approving: nothing is kept.
- Mode changes to Manual while a batch runs: the running batch finishes.
- An album in the batch is opened and saved on its own before its turn: it is skipped as
  changed.

## Requirements *(mandatory)*

### Functional Requirements

**Eligibility**

- **FR-001**: A batch MUST contain only catalog-match and cover-addition changes as defined
  in Clarifications. It MUST NOT contain an uncertain edition, a replacement of existing
  artwork, a rename of a file or folder, any tag change, an assistant's proposal, a group
  decision or a permission request.
- **FR-002**: Eligibility MUST be decided by the app when the batch is prepared, from the
  catalog and what this run already holds, without any outside request.
- **FR-003**: Missing albums, albums with an unfinished save and albums with an assistant
  proposal waiting MUST NOT be members.
- **FR-004**: Every eligible change MUST start ticked; nothing else is offered in the batch.

**Scope and membership**

- **FR-005**: A batch MUST be prepared for one stated scope: category, page, selection or
  all matching. The dialog MUST state the scope in words with the number of member albums.
- **FR-006**: "All matching" MUST NOT be offered or accepted while Review's results are
  incomplete; the reason MUST be shown.
- **FR-007**: Membership MUST be fixed when the batch is prepared. Later arrivals MUST NOT
  join; the dialog MUST say when Review holds items that are not part of the batch.
- **FR-008**: Exclusions MUST survive sorting and paging. Changing the scope MUST discard the
  batch and say that the selection was reset.
- **FR-009**: Members whose folders are the same folder or lie one inside the other
  (decided by the filesystem, not by comparing path text) MUST be left out at preparation
  with the reason, and MUST be refused at approval.
- **FR-010**: Review MUST let the collector tick album rows by keyboard and pointer for the
  selection scope; ticking writes nothing.

**Preview**

- **FR-011**: The preview MUST group changes by album and show, for a cover, the image.
- **FR-012**: The preview MUST show four totals: distinct albums, changes, music files that
  will be written, and cover files that will be written. They MUST update on every
  exclusion or inclusion before approval, and MUST be computed by the app, not the page.
- **FR-013**: A large preview MUST be read in pages, and images MUST be loaded only for rows
  being shown.
- **FR-014**: Preparing, paging, sorting and excluding MUST write nothing to any music
  file, cover file or catalog decision, and MUST send nothing to any assistant.

**Approval**

- **FR-015**: Approval MUST name the batch and carry the totals the collector saw. The app
  MUST refuse it when the batch is unknown, its included set differs from what the app
  holds, the totals differ, or it names an album or change outside the batch.
- **FR-016**: Each member MUST be saved through the single-album approved save: derived
  again at its turn, compared with what the batch previewed, recorded before its first
  write, the one writer of its album, and recoverable in the same way.
- **FR-017**: A member that differs from its preview, or cannot be saved at its turn
  (Missing, busy, unfinished save), MUST be skipped with a stated reason and left in Review;
  the batch MUST continue.
- **FR-018**: A repeated approval with the same request identity MUST return the first
  result and write nothing; the same identity with different content MUST be refused.
- **FR-019**: Only one batch may run at a time.
- **FR-020**: Approving MUST NOT send any research request, and MUST NOT call the check-wide
  quick fix.
- **FR-021**: In Manual mode, preparing and approving a batch MUST be refused by the app and
  no batch MUST be offered. A batch already running when the mode changes finishes.

**Stopping and results**

- **FR-022**: A running batch MUST be stoppable. Stopping completes the album in hand and
  starts no other. App shutdown stops it the same way. A library folder change and a restore
  are refused while a batch runs.
- **FR-023**: A batch MUST keep a record outside the catalog database of its scope, members,
  exclusions, and each member's outcome: saved, partly saved, failed, skipped (with reason)
  or not reached.
- **FR-024**: A batch interrupted by the app stopping MUST be shown as interrupted at the
  next start, with its album in hand reconciled as a single save is; it MUST NOT be carried
  out again.
- **FR-025**: A batch MUST be dismissable once it has ended and none of its saves is open.
  Activity MUST show each batch as one entry with counts per outcome, and its
  albums beneath it with each save's own detail; partial and unconfirmed results stay
  visible until dismissed as single saves are.
- **FR-026**: After a batch, Review's remaining decisions MUST be current through the app's
  ordinary events, without a refresh by the collector.
- **FR-027**: Progress MUST be announced to assistive technology at the start, at the end,
  and at a readable rate between (not once per album on a large batch).

**Boundaries**

- **FR-028**: Every batch action MUST be an operation behind the operations surface, listed
  in the operations inventory; routes only parse, call one operation and render.
- **FR-029**: No answer and no record sent to the page MUST contain an absolute path.
- **FR-030**: The dialog MUST work by keyboard alone, with visible focus, at 720 × 480 and
  1280 × 860 and with enlarged text.

### Key Entities

- **Batch**: a scope, the member albums fixed at preparation with each one's eligible
  changes and effects, the exclusions, and the totals. Held by the running app until
  approved or discarded.
- **Batch change**: a catalog match or a cover addition on one album.
- **Batch run**: an approved batch being carried out; its record lists each member's outcome
  and links each saved album to its save.
- **Scope**: category, page, selection or all matching.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With the acceptance data, a collector goes from a completed scan to all five
  plain changes saved in three primary actions: open Review, preview batch, approve.
- **SC-002**: The preview's totals for the acceptance data are five changes, four albums, 16
  music files, two cover files; with Sunday left out, four, three, eight and one.
- **SC-003**: After approving all five, Review lists exactly three albums.
- **SC-004**: In every tested case, the bytes of every file and every catalog decision
  outside the approved changes are identical before and after.
- **SC-005**: On a 10,000-album catalog, an album that becomes eligible after preparation is
  unchanged after approval, in 100% of runs.
- **SC-006**: A stopped or killed batch leaves no album half-saved without a record, and
  every album not reached is byte-identical to before.
- **SC-007**: A double-clicked approval produces one batch run.
- **SC-008**: On a 10,000-album catalog, the first page of an all-matching preview is shown
  within three seconds, and no more images are requested than rows shown.
- **SC-009**: In Manual mode no batch can be prepared or approved by any route.

## Assumptions

- Spec 014's single-album save, its record, reconciliation and Activity section are in
  place, and its cleanup mode setting decides Assisted or Manual.
- A cover's image is held only after a lookup in this run; this feature starts no lookup.
  Covers whose image is not held stay in Review. Holding evidence across restarts is
  separate work.
- Year, numbering and other tag corrections are not batch changes in this feature; they stay
  album by album.
- A batch preview lives only in the running app; restarting discards an unapproved one.
- Undo of a batch, unattended rules and sending unresolved albums to an assistant are later
  work.
