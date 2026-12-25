# Review only new albums after a rescan

**Feature Branch**: `018-review-new-albums`
**Created**: 2026-12-25
**Status**: Draft
**Input**: Prompt 14 · Review only new albums after a rescan

## Overview

A collector who adds three albums and rescans wants to deal with those three, not with a
backlog of two hundred older items. Today the sentence after a scan counts everything in
Review, its link opens the whole list, and nothing the scan knew about which albums were
new survives the scan: the list of inserted rows is used once and dropped, there is no
identity for a scan, and "new or updated" in Activity is counted from events as they
arrive.

This feature makes each committed scan leave a small durable record of exactly what it
found: which albums are new, which existing ones changed, which folders returned, and
which went missing. The sentence after a scan reads from that record ("3 new albums · 1
needs review · 2 folders returned"), and "Review 1 new album" opens Review limited to
exactly those albums. The whole backlog stays one step away. The limited view is a fixed
list from one scan: a later scan, a restored snapshot, a changed library folder or an old
link can never make it larger.

Nothing here writes to music files, applies a fix or asks an assistant anything. A scan
observes; the collector decides.

## Clarifications

### Session 2026-12-25

The collector was not available; each question was decided with the most defensible
option and is open to being overruled.

- Q: What is a "new" album? → A: An album folder the library has never had a row for, in
  the scan that first recorded it. A folder that was Missing and is back is "returned",
  not new. A folder that was only respelled (case, Unicode form), and that the scan can
  show is the same folder, is neither: it keeps its row. A folder renamed or moved
  outside Musaic cannot be recognised: it is recorded as one missing and one new (a
  known limit).
- Q: What is a "changed" album? → A: An album that already had a row and for which what
  the catalog records about the album (its album-level tags, track count and numbers,
  per-track artists, cover, audio format, length) differs after this scan from what was
  recorded before it. A forced Rescan re-reads everything; re-reading without a
  difference is not a change. An edit the catalog does not record (a track's title only,
  or a cover replaced by one of the same shape) is not noticed (a known limit).
- Q: How long is a scan's record kept, and which one does the summary show? → A: The
  summary shows the most recent committed scan of the current library that listed at
  least one album, and says so when a later scan found nothing: the scan the app runs at
  every launch usually finds nothing, and it must not hide what the one before found.
  Activity still offers "Review new" for earlier scans. Kept are the
  newest record and the 20 newest that list at least one album, so launches that find
  nothing never push out a scan that found something; older ones are removed and their
  links ask for a reset.
- Q: When may the summary say "1 needs review"? → A: When the checks that run after a
  scan have finished for the new albums. Until then it says checks are still running;
  if any could not run it says so, gives the count so far as "at least", and offers Retry.
- Q: The navigation, the sentence after a scan and Review must show one number. How does
  "1 needs review" fit? → A: It is the same answer, limited to the scan's new albums and
  always worded with "new". The total is still shown, unchanged, next to it.
- Q: What does dismissing the summary do? → A: It hides the summary for that scan, on
  this computer, and nothing else. The scan's record, Review's items and every decision
  stay. The limited view is still reachable from Activity.
- Q: Is research part of this? → A: Only as a scope that can be carried: "Research all"
  and "Preview batch" opened from the limited view are limited to the same albums. Nothing
  is sent or prepared automatically.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See what the scan found, by kind (Priority: P1)

After a scan the collector reads one line that separates new albums, changed albums,
returned folders and missing folders.

**Why this priority**: It is the truthful summary everything else hangs on.

**Independent Test**: With an older backlog, add three albums, change one existing album
and bring back two Missing folders; scan. The summary reads 3 new, 1 changed, 2 returned,
0 missing, and the backlog's total is unchanged beside it.

**Acceptance Scenarios**:

1. **Given** a committed scan, **Then** the summary counts new, changed, returned and
   missing separately, and omits a kind whose count is zero.
2. **Given** a scan that found nothing new or different, **Then** the summary says so and
   offers no "Review new" action.
3. **Given** a scan that was aborted, cancelled or failed, **Then** there is no summary
   for it, no folder is marked Missing by it, and nothing follows it.
4. **Given** the app restarts, **Then** the summary of the last committed scan that found
   something is the same, also after the scan run at launch has found nothing.

---

### User Story 2 - Review only the new albums that need attention (Priority: P1)

"Review 1 new album" opens Review showing exactly the new albums of that scan that have
something to review.

**Why this priority**: It is the feature.

**Independent Test**: In the scenario above, one of the three new albums has an issue.
The action opens Review with exactly that one album; none of the backlog is listed; one
activation returns to the whole backlog.

**Acceptance Scenarios**:

1. **Given** the limited view, **Then** it lists only albums that are new in that scan
   and have items, names the scan it comes from, and offers "Show everything".
2. **Given** the limited view, **When** the collector filters, opens an album, previews a
   batch, opens Research all, and comes back, **Then** each step stays limited to the same
   albums and the way back returns to the limited view.
3. **Given** a new album is renamed or merged, **Then** it stays in the limited view
   under its new identity; a removed album leaves it.
4. **Given** checks are still running for the new albums, **Then** the count is labelled
   as not final; **Given** some could not run, **Then** it says so and Retry runs them
   again for those albums only.

---

### User Story 3 - An old scope never grows (Priority: P1)

A link or an open view from one scan is never widened by anything that happens later.

**Why this priority**: A scope that can grow turns "these three" into "everything".

**Independent Test**: Open the limited view of scan A; add an album and scan again (B).
The open view still lists only A's albums; the summary now offers B's. Restore a
snapshot, or change the library folder: A's link lists nothing and asks for a reset.

**Acceptance Scenarios**:

1. **Given** a later scan, **Then** an earlier scan's limited view is unchanged, and an
   album new in the later scan never appears in it.
2. **Given** a restored snapshot or a changed library folder, **Then** links to scans
   made before it list nothing and ask for a reset.
3. **Given** a link to a scan whose record is gone, **Then** it lists nothing and asks
   for a reset; it never falls back to the whole backlog silently.
4. **Given** the same scan completion is reported twice (a replay, a reconnect, a retry),
   **Then** there is one record and no album is counted twice.
5. **Given** the event stream is lost during a scan, **Then** after reconnecting the
   summary is that of the committed scan, not a count of events seen.

---

### User Story 4 - Dismiss without losing anything (Priority: P2)

**Acceptance Scenarios**:

1. **Given** the summary is dismissed, **Then** every item and decision in Review is as
   before, and the scan's limited view is still reachable from Activity.
2. **Given** a new scan commits, **Then** its summary is shown even if the previous one
   was dismissed.

### Edge Cases

- A forced Rescan of an unchanged library: nothing new, nothing changed.
- A folder respelled (case, Unicode form) between scans, found by a normal scan and by a
  forced Rescan: not new, not missing.
- A new album held by an unfinished save or conversion during the scan.
- A new album removed, or gone Missing, before it is reviewed.
- A scan that marks many folders Missing and is aborted as untrustworthy.
- Offline: checks that need the network have not run for the new albums.
- 10,000 albums all new (first scan of a library): the summary and the limited view stay
  responsive; the limited view is not offered as "new" for a library's first scan.
- Two windows; the summary dismissed in one.
- Text enlarged to 200% at 720 × 480.

## Requirements *(mandatory)*

### Functional Requirements

**The record of a scan**

- **FR-001**: Each committed scan MUST leave a durable record with its own identity, the
  library it belongs to, when it committed, and the exact lists of albums that are new,
  changed, returned and newly missing in it.
- **FR-002**: The record MUST be written in the same commit as the scan's results: a scan
  that does not commit leaves no record.
- **FR-003**: Newness MUST come from that commit and from nothing else: not from the
  arrival of events, timestamps, path text or what is on screen.
- **FR-004**: An album whose folder was only respelled, where the filesystem shows it is
  the same folder, MUST NOT be recorded as new or as missing, on a normal scan and on a
  forced Rescan.
- **FR-005**: A change MUST be recorded only when what is recorded about the album
  differs after the scan.
- **FR-006**: Records MUST be kept for a library's newest committed scan and its 20
  newest committed scans that list at least one album, and removed beyond that. A record
  MUST follow a rename or merge of its albums.
- **FR-007**: A library's first scan MUST be recorded but MUST NOT be offered as "new
  albums to review".

**The summary**

- **FR-008**: The summary MUST read from the record of the most recent committed scan of
  the current library that listed an album (the most recent one when none did), MUST say
  when a later scan found nothing new or changed, and MUST be the same after a restart.
- **FR-009**: It MUST show new, changed, returned and missing counts separately, and the
  number of new albums needing review, always worded as "new".
- **FR-010**: The total number of items in Review MUST remain shown and MUST be the same
  number shown in the navigation and in Review.
- **FR-011**: The count of new albums needing review MUST be labelled not final while the
  checks that follow a scan have not finished for those albums, and MUST say when some
  could not run, with a Retry limited to those albums.
- **FR-012**: Dismissing the summary MUST hide it for that scan only and MUST change
  nothing else.

**The limited view**

- **FR-013**: "Review N new albums" MUST open Review limited to the scan's new albums
  that have items, by the scan's identity.
- **FR-014**: The limit MUST carry through filtering, opening an album, batch preview,
  Research all and return navigation; an operation given the limit MUST refuse albums
  outside it.
- **FR-015**: A limited view MUST never list an album that is not in that scan's record,
  whatever happens later.
- **FR-016**: A link to a scan that is unknown, removed, or from before a restore or a
  change of library folder MUST list nothing and ask for a reset.
- **FR-017**: The whole backlog MUST be one activation away from the limited view and
  from the summary.

**Boundaries kept**

- **FR-018**: Nothing in this feature writes to a music file, applies a fix, prepares a
  batch or sends a research request by itself.
- **FR-019**: An interrupted scan MUST mark no folder Missing and start no follow-up.
- **FR-020**: Reporting a scan's completion more than once MUST NOT create a second
  record or count an album twice.
- **FR-021**: The record is readable by later features through one operation (identity,
  library, lists), so follow-up work can name a scan instead of guessing.

### Key Entities

- **Scan record**: identity, library, commit time, lists of new / changed / returned /
  newly missing albums, whether it was the library's first.
- **Scan summary**: counts from a record plus, from Review's one answer, how many of its
  new albums have items and whether their checks have finished.
- **Limited view**: Review restricted to a record's new albums.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In the acceptance library (an older backlog; three albums added, one with
  an issue; one existing album changed; two folders returned) the summary reads 3 new,
  1 needs review, 1 changed, 2 returned, and the action opens exactly one album.
- **SC-002**: After a second scan, a restore, a library change and a replayed completion,
  the first scan's view contains 0 albums that were not in its record.
- **SC-003**: An aborted, cancelled or failed scan leaves 0 records, 0 folders marked
  Missing and 0 follow-up runs.
- **SC-004**: The files, the catalog's decisions and the research queue are identical
  before and after viewing the summary and using the limited view.
- **SC-005**: On 10,000 albums the summary appears within 1 second of the scan's end and
  the limited view opens within 1 second.
- **SC-006**: Every state is readable by text alone and operable by keyboard at
  720 × 480 and 1280 × 860, at 100% and 200% text, with status changes announced.

## Assumptions

- "Checks relevant to a scan" are those that already run after a scan plus the
  background sweep's checks for those albums.
- Scheduling scans, cleaning up automatically and a history report of scans are out of
  scope; the record is what they would build on.
- The summary stays on the Library page where the sentence after a scan is today, and
  Activity lists recent scans.
