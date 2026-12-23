# One Review decision per album

**Feature Branch**: `011-one-review-decision`
**Created**: 2026-12-23
**Status**: Draft
**Input**: Prompt 8 · Show one Review decision per album

## Overview

Review today lists one row per thing: a finding of a health check, a research request, a
permission request from an assistant. An album with a missing cover, two tag findings and a
returned research result appears four times, in four places of the list, and the number
beside "Review" in the sidebar counts all four. Research requests are also listed a second
time below the list, and finished ones a third time in Activity. A collector cannot tell
from any of these numbers how many albums need them.

This feature makes the album the unit of Review. Each album that needs the collector
appears once, with one next action chosen by a fixed order of urgency, and everything else
about that album one step away. The number in the navigation, the sentence after a scan
and the heading of Review all answer the same question, "Which albums need me?", from the
same data. Work that is only waiting on something else is not a decision and lives in
Activity.

The collector has two destinations: Library, which opens an album at its tracks, and
Review, which opens an album at its decision.

Nothing here adds a new kind of work. No new bulk action, no new research queue, no change
to the specialist dialogs that compare duplicates, artist spellings, disc layouts or file
names, and no change to who may do what.

## Clarifications

### Session 2026-12-23

Chosen without the collector present; each is the recommended or most defensible option.

- Q: Some findings concern several albums at once (one artist spelled two ways across
  albums; the discs of one set in several folders). Which albums does such a finding count
  for? → A: It is one decision and stays one row of its own, a group row, named for what
  it is about and listing its member albums. It counts as one in the total and is not
  folded into any member album's row. A member album that has other things to decide still
  has its own row.
- Q: Where do permission requests from an assistant go, which may name no album? → A: They
  keep their own rows at the top of Review, outside the album rows, with their time limit.
  They are counted separately ("1 request") and never as albums.
- Q: Is an album whose folder is missing "actionable"? → A: Its row is shown and counted,
  marked as missing, and its next action is to open it and decide (find the folder or
  remove the album). No fix or research can be started from it, as today.
- Q: The prompt's order names "an edition conflict", which the app has no notion of yet.
  What takes that place? → A: A research result that came back as a question the collector
  must answer. Edition comparison is a later prompt and will take the same place.
- Q: Does a research request the collector cancelled need a decision? → A: No. A cancelled
  request is history, shown in Activity, and does not make its album actionable.
- Q: Old failed research records that belong to no current request are listed in Review
  today. Where do they go? → A: To Activity's history, with their Remove. They are history,
  not a decision.
- Q: Is every disc-layout finding a group? → A: No. Only one that names more than one
  album; a finding about one folder belongs to that album's row.
- Q: What does "Skip for now" last for? → A: Until the collector leaves Review, reloads, or
  chooses "Show skipped". It is never stored, hides the row only from the current pass, and
  does not change any count outside Review.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - One row per album, one next action (Priority: P1)

A collector opens Review after a scan. Five of eight albums have something wrong, eleven
findings in all. Review shows five rows. Each names the album, says in a few words what is
there ("No cover · 2 tag problems"), and offers one action. Opening a row shows every
finding, request and suggestion of that album, each with the actions it has today.

**Why this priority**: This is the feature. Every other story counts, filters or moves
around these rows.

**Independent Test**: Load eight albums with eleven findings on five of them. Review shows
exactly five album rows; the summary of each row adds up to its findings; opening each
shows all of them with their own actions.

**Acceptance Scenarios**:

1. **Given** an album with three findings from two checks, **When** Review is opened,
   **Then** the album appears once, its row states how many things of which kind it holds,
   and its one action is the action of the most urgent of them.
2. **Given** an album with a failed research request, a returned suggestion and two
   findings, **When** its row is shown, **Then** the next action addresses the failure, and
   the suggestion and the findings are listed as further choices that can be reached from
   the row without leaving Review.
3. **Given** an album whose only finding is of a kind with a specialist comparison,
   **When** its next action is used, **Then** the same comparison opens as today.
4. **Given** the same album opened from Library and from Review, **When** it opens,
   **Then** from Library it shows its tracks first and from Review its decision first.
5. **Given** a finding about several albums, **When** Review is opened, **Then** it is one
   group row that names its member albums, and it is not repeated under each of them.
6. **Given** updates for the same finding or request arriving twice, or in the wrong
   order, **When** they are applied, **Then** the rows are the same as if each had arrived
   once in order: five albums, five rows.

---

### User Story 2 - The same number everywhere (Priority: P1)

The sidebar says "Review 5". The sentence after the scan says five albums need a look. The
heading of Review says five albums. Filtering Review to missing covers says "3 of 5
albums". The collector never sees eleven where five is meant, and where the eleven is
useful (how many findings a check has) it is labelled as findings.

**Why this priority**: A count the collector cannot trust is worse than none; it is the
complaint the prompt starts from.

**Independent Test**: With the eight-album data, read the number in the navigation, the
scan summary and Review's heading; they are equal. Apply each filter; the heading shows
the filtered and the total number, and the per-category numbers are labelled and may add
up to more than the total.

**Acceptance Scenarios**:

1. **Given** five albums with eleven findings, **When** the collector looks at the
   navigation, the scan summary and Review, **Then** each says five albums.
2. **Given** Review filtered to one check that three albums have, **When** the heading is
   read, **Then** it says three of five albums and names the filter.
3. **Given** categories that overlap, **When** their counts are shown, **Then** each is
   labelled with what it counts, and nothing presents their sum as a number of albums.
4. **Given** one source of Review's data failed to load, **When** counts are shown,
   **Then** each is marked as "at least" and Review says which part is missing.
5. **Given** a permission request that names no album and no album needing anything,
   **When** the navigation is read, **Then** it shows that something waits, and Review
   says "1 request" and zero albums, never an all-clear.
6. **Given** a bulk action offered for a whole check, **When** its confirmation is shown,
   **Then** it still states and confirms the number of findings, as before.

---

### User Story 3 - Waiting is not a decision (Priority: P2)

The collector asked for research on an album. Until something comes back there is nothing
to decide, so the album is not in Review for that reason; the request is in Activity,
which opens over whatever screen the collector is on. If the same album also has a tag
finding, it is in Review for the finding, and its row mentions that research is under way.
When the suggestion returns, the album's row appears or changes in place, and focus stays
where the collector was.

**Why this priority**: Without it the count includes things nobody can act on, which is
the second way the number is wrong today.

**Independent Test**: Queue research for an album with nothing else: it is absent from
Review and present in Activity. Add an unrelated finding: it appears in Review with the
finding as its action. Return a result while focus is on another row: the row updates, the
count changes, focus does not move.

**Acceptance Scenarios**:

1. **Given** an album whose only item is research that is queued or running, **When**
   Review is opened, **Then** the album is not listed or counted, and Activity lists the
   request.
2. **Given** that album also has an unrelated finding, **When** Review is opened, **Then**
   it is listed for the finding, and its row says research is in progress.
3. **Given** the collector is working on one row, **When** a suggestion returns for
   another album, **Then** that album's row appears or updates, a status message says so,
   and focus and scroll position do not change.
4. **Given** Activity is opened from Review or Library, **When** it is closed, **Then**
   the screen underneath is as it was and focus returns to where it was opened from.
5. **Given** research the collector cancelled, **When** Review is opened, **Then** it does
   not make the album actionable, and Activity shows it as cancelled.

---

### User Story 4 - An honest empty state (Priority: P2)

When Review has no rows the collector is told why: nothing matched the filter; work is
still running; part of the data could not be loaded; or every check has run on the current
library and found nothing. Only the last is called all clear.

**Why this priority**: "Nothing to review" shown while a check failed or a scan is running
teaches the collector to distrust the page.

**Independent Test**: Produce each of the four situations and read the empty state; the
four texts differ, and the all-clear text appears only in the fourth.

**Acceptance Scenarios**:

1. **Given** a filter that matches no album while others need attention, **When** Review
   is shown, **Then** it says nothing matches this filter and offers to clear it.
2. **Given** no rows while a scan, a check run or research is in progress, **When** Review
   is shown, **Then** it says work is in progress and links to Activity.
3. **Given** no rows while a source failed or a check's last run failed, **When** Review
   is shown, **Then** it says the result is incomplete and names what is missing.
4. **Given** every source loaded, no work in progress and every check completed on the
   current library, **When** there are no rows, **Then** Review says all clear.

---

### User Story 5 - Skip, ignore, dismiss and cancel are different things (Priority: P2)

Going through Review, the collector can put an album aside for this pass, ignore one
finding for good and restore it later, dismiss a suggestion they do not want, and cancel
research that is still running. Each is named for what it does and none stands in for
another.

**Why this priority**: These exist today in part, under overlapping names. Folding rows
makes it necessary to say which of an album's items an action applies to.

**Independent Test**: On an album with two findings and a suggestion: skip it and see it
leave the pass and return on "Show skipped"; ignore one finding and see the row remain for
the other; dismiss the suggestion and see the findings untouched; restore the ignored
finding from the ignored list.

**Acceptance Scenarios**:

1. **Given** a row, **When** the collector chooses Skip for now, **Then** the row leaves
   the current pass, focus moves to the next row, nothing is stored, and counts outside
   Review do not change.
2. **Given** an album with two findings, **When** one is ignored, **Then** the album stays
   in Review for the other and its summary changes; when its last open item is ignored,
   the album leaves Review.
3. **Given** an ignored finding, **When** Restore is used in the ignored list, **Then** the
   album returns to Review if it was absent.
4. **Given** a returned suggestion, **When** it is dismissed, **Then** only the suggestion
   goes; the album's findings and its other requests are unchanged.
5. **Given** research still in progress on an album in Review, **When** it is cancelled
   from the row or from Activity, **Then** only that request stops.

---

### User Story 6 - Old links, commands and the keyboard still arrive (Priority: P3)

Links from notifications, the scan summary, the album inspector and older versions of the
app still open Review at the right place: at the album's row, with the named finding or
request shown and focused. Menu commands work as before. A collector using only the
keyboard can go through the rows, open one, come back, and be on the same row.

**Why this priority**: These work today; the feature must not break them, and a link to a
finding now has to land inside an album's row.

**Independent Test**: Follow a link to a finding, to a request and to a check; each opens
Review with the right row in view and focused. Open the album from the row and go back;
focus is on that row. Use the Review and Activity menu commands.

**Acceptance Scenarios**:

1. **Given** a link naming a finding, **When** it is followed, **Then** Review shows the
   album's row with that finding shown and focused, and announces it once.
2. **Given** a link naming something that no longer exists, **When** it is followed,
   **Then** Review says so and offers to reset, as today, and is never shown as empty.
3. **Given** a row opened into the album, **When** the collector goes back, **Then** focus
   is on that row and the list is where it was.
4. **Given** a library of 10,000 albums with several thousand needing attention, **When**
   Review is opened and scrolled, **Then** it stays responsive and no request is made per
   row merely because the row is shown.

### Edge Cases

- An album has a finding and a returned suggestion of the same kind (no cover; a cover
  suggested). It is one row; the suggestion is the next action and the finding is listed
  under it.
- An album's request holds two parts in different states (tags returned, cover still
  running). The row's next action is the returned part; the row says the other is in
  progress.
- An album becomes Missing while its row is open. Its actions are withdrawn, the row says
  the folder is missing, and nothing that was started is lost.
- A permission request expires while shown. Its buttons are withdrawn at that moment, not
  when the next update arrives.
- The album a row is about is renamed or merged into another. The row follows the album;
  focus on it is kept where the album still exists, and otherwise moves to the next row.
- More findings or requests exist than the app loads at once. Counts are shown as "at
  least", and Review says so.
- A row the collector is focused on leaves Review because another window, an assistant or
  a rerun resolved it. Focus moves to the next row and a status message says what
  happened.
- Skipped rows and a filter together: "Show skipped" shows only skipped rows that match
  the filter.
- A group row's member album is removed from the library. The group row stays while the
  finding does and no longer lists that album.

## Requirements *(mandatory)*

### Functional Requirements

**One row per album**

- **FR-001**: Review MUST show at most one row for an album of the current library,
  whatever the number of findings, research requests and returned suggestions it has.
- **FR-002**: A row MUST be identified by the album's stable identity, so that a refresh,
  a repeated update or updates out of order neither duplicate nor reorder it.
- **FR-003**: Each row MUST state the album, a short summary of what it holds by kind, and
  exactly one next action.
- **FR-004**: The next action MUST be chosen by this order: a failure that needs the
  collector; a research result that asks the collector a question; a returned suggestion;
  a finding of a check, the most severe first. Within one level the existing order of
  checks applies.
- **FR-005**: Every other item of the album MUST be reachable from its row, within Review,
  with the actions it has today.
- **FR-006**: A finding that concerns several albums MUST be one group row naming its
  members. It MUST NOT be repeated in, or counted for, its members' rows.
- **FR-007**: Permission requests from an assistant MUST keep their own rows, with their
  time limit, apart from album rows. An expired request MUST stop offering its actions at
  the moment it expires.
- **FR-008**: An album whose folder is missing MUST be shown as such. No fix and no
  research may be started from its row; its next action opens the album.
- **FR-009**: Opening an album from Review MUST show its decision first; opening it from
  Library MUST show its tracks first.
- **FR-010**: A research request MUST appear in one place in Review, in its album's row,
  and not also in a second list on the same page.

**Counts**

- **FR-011**: The navigation, the scan summary and Review's heading MUST state the number
  of distinct albums that need the collector, computed from the same data at the same
  moment, plus group rows.
- **FR-012**: Permission requests MUST be counted and labelled separately from albums. The
  navigation MUST show that something waits when only requests do.
- **FR-013**: A filtered view MUST state both the number of albums it shows and the total,
  and name the filter.
- **FR-014**: Counts by category (per check, suggestions, failures) MUST be labelled with
  what they count. No sum of categories may be presented as a number of albums.
- **FR-015**: When any source is unavailable, stale or cut off at a limit, every count that
  depends on it MUST be marked as a lower bound and Review MUST name what is missing. This
  includes the list of research requests, which today can fail unnoticed.
- **FR-016**: The number a bulk action confirms MUST remain the number of findings, and the
  conditions under which a bulk action is offered or withheld MUST be unchanged.

**Waiting work and Activity**

- **FR-017**: Work that only waits (queued or running research, a running check, a scan)
  MUST NOT make an album actionable. It is listed in Activity.
- **FR-018**: An album that is in Review for another reason MUST show on its row that work
  on it is in progress.
- **FR-019**: A cancelled request MUST NOT make its album actionable.
- **FR-020**: Activity MUST be openable over the current screen from anywhere it is today,
  and closing it MUST return focus to where it was opened from.
- **FR-021**: A suggestion that returns MUST update its album's row, or add it, without
  moving focus or the scroll position, and MUST be announced by a status message.

**Empty states**

- **FR-022**: With no rows, Review MUST distinguish: no album matches the filter; work is
  in progress; the data is incomplete; all clear.
- **FR-023**: All clear MUST be stated only when every source loaded completely, no scan,
  check run or research is in progress, and every check's last run completed on the
  current library. The scan summary and Review MUST apply the same conditions.

**Distinct actions**

- **FR-024**: Skip for now MUST hide a row for the current pass only, store nothing, and
  leave every count outside Review unchanged. Review MUST say how many rows are skipped
  and offer to show them.
- **FR-025**: Ignore MUST apply to one finding and Restore MUST bring it back. Ignoring an
  album's last open item removes its row; restoring returns it.
- **FR-026**: Dismissing a suggestion MUST affect only that suggestion.
- **FR-027**: Cancelling research MUST affect only that request.
- **FR-028**: These four actions MUST be named distinctly and none may be triggered by
  another.

**Continuity**

- **FR-029**: Existing links into Review, including those that name a check, a kind, an
  album, a finding or a request, and the redirects from older addresses, MUST open Review
  with the matching rows and the named item shown and focused.
- **FR-030**: A link to something that no longer exists MUST be reported with an offer to
  reset, and MUST NOT be shown as an empty Review.
- **FR-031**: The specialist comparisons and the existing review step before any write or
  send MUST be unchanged. Enter in a text field MUST NOT apply or send anything.
- **FR-032**: The menu commands for Review and Activity MUST work as before.
- **FR-033**: Returning from an album opened from a row MUST restore focus to that row and
  the list's position.
- **FR-034**: When a focused row leaves Review, focus MUST move to the next row, or to the
  heading when none is left, and a status message MUST say why.

**Scale and safety**

- **FR-035**: Showing a row MUST NOT by itself cause a request for that row. Details of a
  request are fetched when the collector opens them.
- **FR-036**: Review MUST stay responsive with a library of 10,000 albums of which several
  thousand need attention; the number of rows drawn MUST be bounded by the window, not by
  the number of albums.
- **FR-037**: Review MUST refresh from the app's events only; no action handler refreshes
  it directly.
- **FR-038**: Who may approve, apply, dismiss or cancel MUST be unchanged. No new bulk
  action, research queue or batch is introduced.

**Verification**

- **FR-039**: Regression tests MUST be written first and fail before the change, covering:
  eight albums with eleven findings on five giving five rows; duplicate and out-of-order
  updates keeping five rows; a filter to three missing covers; a failed source giving a
  lower bound; a waiting-only album; an unrelated finding on that album; a returned
  result; and requests with zero albums.
- **FR-040**: The changed flow MUST be checked in the running app by keyboard, with
  visible focus, enlarged text and status messages, at 720 × 480 and 1280 × 860, on
  generated data, an isolated configuration and offline. What could not be checked MUST be
  reported.

### Key Entities

- **Review row**: what Review shows once for an album: the album, a summary of its items
  by kind, one next action, a note of work in progress, and whether the folder is missing.
- **Item**: one thing about an album: a finding, a research request in a given state, or
  a returned suggestion. Keeps its own identity and its own actions.
- **Group row**: one finding that concerns several albums, with its members.
- **Permission request**: an assistant's request with a time limit; may name no album.
- **Review snapshot**: the rows, group rows, requests and counts taken from one state of
  the data, with a mark for each part that is missing or cut off.
- **Pass**: one visit to Review; holds the set of skipped rows and nothing else.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With eight albums and eleven findings on five of them, Review shows five
  album rows, and the navigation, the scan summary and Review's heading all say five.
- **SC-002**: Replaying every update twice and in reverse order leaves the same five rows
  in the same order.
- **SC-003**: No album appears in more than one album row in any view, and no research
  request appears in more than one place on the Review page.
- **SC-004**: Filtering to missing covers on that data shows three rows and states three
  of five.
- **SC-005**: With one source failed, every affected count is marked as a lower bound and
  the all-clear text is never shown.
- **SC-006**: An album whose only item is waiting research is absent from Review and from
  its count, and present in Activity.
- **SC-007**: When a suggestion returns for another album, the focused element and the
  scroll position are the same before and after.
- **SC-008**: Opening Review on a generated library of 10,000 albums with 3,000 needing
  attention makes no request per row, and the number of rows drawn is the same as for 300.
- **SC-009**: Every existing link form into Review lands on a row with the named item
  focused, or on the stale-link message.
- **SC-010**: Every action available on a finding, request or suggestion before the change
  is still available, reachable from its album's row in at most two steps.

## Assumptions

- "Library" in "group by library" means the current music folder: items recorded for
  another folder are not shown or counted.
- "Local changes" in the prompt's order of urgency means the findings of the health
  checks, which describe the state of the collector's own files.
- "Edition conflict" has no counterpart in the app yet; a research result that asks the
  collector a question takes its place in the order until a later prompt adds editions.
- Settings stays where it is; "two destinations" refers to where the collector works with
  albums, and Activity remains a panel, not a page.
- The summary of a row uses the checks' existing names; no new wording for checks.
- Review's rows are drawn a window at a time in the manner of the Library list; the
  50-row cap with "Show all" is no longer needed.
- Skipped rows are kept for the visit only and are not shared between windows.
