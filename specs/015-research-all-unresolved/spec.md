# Research all unresolved albums without applying fixes

**Feature Branch**: `015-research-all-unresolved`
**Created**: 2026-12-24
**Status**: Draft
**Input**: Prompt 12 · Research all unresolved albums without applying fixes

## Overview

Some questions about an album the app cannot settle by itself: which of two releases this
is, what a track is really called, where a cover can be found. A collector who has added an
assistant can hand such questions over. Today the only way to hand over many at once is
"Fix all" with research switched on, which first changes the collection wherever it can and
only then asks about the rest. A collector who wants answers before anything changes has no
route.

This feature gives Review one action, **Research all unresolved albums**, that asks and
changes nothing. Before it sends anything it shows what would be asked, about which albums,
what is left out and why, what is shared, and who may pick the work up. The collector
confirms once. What is sent is never more than what was shown.

The same action exists for the albums a filter shows, for a selection, and for one album,
each with its own counts.

## Clarifications

### Session 2026-12-24

The owner was not available; each question was settled with the most defensible answer.

- Q: What is a "completed local attempt"? → A: The app's own lookup for the album has run
  against the album as it is now and ended with an answer (a match, no match, or several
  plausible releases). An attempt that failed for a passing reason (offline, a service
  error) is not completed. The app records each attempt; an album without a completed one
  is left out with that reason and nothing is looked up to fill the gap.
- Q: Where does an edition question come from? → A: From a completed attempt that found
  several plausible releases, or a stored match that names the work but no release. It is
  asked as an identification question.
- Q: The same album and kind already has a pending request with another hint. → A: It is
  reused and counted as already requested; its hint is not changed.
- Q: Is a finished "no match" from an assistant asked again? → A: No. While it awaits the
  collector's decision it is a suggestion awaiting approval; afterwards the question is
  settled until the album changes.
- Q: What are "personal preferences"? → A: Findings the collector chose to ignore and
  releases the collector rejected for an album.
- Q: What if the assistants that may claim work differ between preview and confirmation?
  → A: Nothing is sent; the collector is shown the present list and asked again.
- Q: With no assistant added? → A: The preview still shows what would be asked, cannot be
  confirmed, and offers the setup route and, for one album, the manual comparison.
- Q: Does the action look anything up or store anything besides requests? → A: No. It reads
  what the app already knows. Only an assistant's later work may contact outside services.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Ask about everything unresolved, change nothing (Priority: P1)

In unfiltered Review the collector chooses "Research all unresolved albums", reads the
preview and confirms. One request per open question is queued for an assistant. No tag,
cover, file name or stored match changes, and nothing is approved.

**Why this priority**: It is the feature.

**Independent Test**: A library with local suggestions not yet applied and Night Drive,
whose lookup found two plausible releases. Confirm: one identification request for Night
Drive is queued; files, covers, names, matches and decisions are identical before and
after.

**Acceptance Scenarios**:

1. **Given** unfiltered Review, **When** the collector opens the action, **Then** a preview
   lists the number of albums and of questions by kind, the albums, and what is left out
   with reasons, and nothing has been sent.
2. **Given** the preview, **When** the collector confirms, **Then** the listed questions
   are queued and a result reports queued, already requested, settled, blocked and failed.
3. **Given** an album with an open metadata question and an independent artwork question,
   **When** it is counted, **Then** it is one album and two requests.
4. **Given** an album whose edition is not identified and which has no cover, **When** it
   is counted, **Then** only the identification question is asked; the artwork question is
   listed as waiting for it.
5. **Given** suggestions the app can already make without help, **When** the preview is
   built, **Then** those albums' settled questions are left out as awaiting approval.

---

### User Story 2 - Know what is shared and with whom (Priority: P1)

Before confirming, the collector sees what an assistant will receive, which assistants may
pick the work up and what each is permitted, and that an assistant may consult outside
services.

**Why this priority**: Handing over information about a collection must be a decision.

**Independent Test**: The preview names the shared fields, lists each added assistant with
its permissions, and states that any of them may claim the work.

**Acceptance Scenarios**:

1. **Given** the preview, **Then** it says what is shared (album title, artist, track
   titles and file names, the hint) and that no folder location is shared.
2. **Given** two added assistants, **Then** both are listed with their permissions and the
   preview says either may claim pending work.
3. **Given** an optional hint, **When** it is typed and Enter is pressed, **Then** nothing
   is sent; the hint is sent only with confirmation, and a hint that is too long is
   refused rather than shortened unseen.
4. **Given** no assistant is added, **Then** confirmation is unavailable and the preview
   offers the setup route and manual comparison.
5. **Given** a newly added assistant, **Then** nothing is sent because of the pairing.

---

### User Story 3 - What is sent is what was shown (Priority: P1)

Between preview and confirmation things change: a scan finds more albums, an album goes
Missing, a pairing is revoked. Confirmation sends at most what the preview listed.

**Why this priority**: A preview that can widen is not a preview.

**Independent Test**: After the preview, add an eligible album, mark one listed album
Missing and revoke the only pairing; confirm in each case.

**Acceptance Scenarios**:

1. **Given** an album became eligible after the preview, **Then** it is not queued.
2. **Given** a listed album went Missing, **Then** it is reported as blocked and not queued.
3. **Given** a listed question was settled meanwhile, **Then** it is reported as settled.
4. **Given** the pairing was revoked, **Then** nothing is queued and the collector is told.
5. **Given** the same confirmation arrives twice at once, **Then** there is one pending
   request per album and kind.
6. **Given** the connection drops part-way, **When** the collector confirms again,
   **Then** what was queued is reported as already requested and the rest is queued.

---

### User Story 4 - Matching, selected, one album (Priority: P2)

With a filter on, the action reads "Research the N matching albums". With rows selected it
reads "Research the N selected albums". On one album it asks about that album.

**Why this priority**: Collectors work through a library in parts.

**Independent Test**: Filter to five albums, select two: each variant's preview counts
exactly its albums, and confirming touches no other album.

**Acceptance Scenarios**:

1. **Given** a filter, **Then** the action names the number of matching albums and its
   preview covers those albums only, whether or not they are on screen.
2. **Given** selected rows, **Then** the action names the selection; a selection survives
   scrolling and follows an album that is renamed; it is cleared when the filter changes.
3. **Given** one album, **Then** its panel and its row offer the same preview for it alone.
4. **Given** a link to a filter that no longer matches anything, **Then** no action is
   offered for an empty set.

---

### User Story 5 - Follow and cancel (Priority: P2)

The requests appear as one batch in Activity. The collector can cancel what is unfinished;
finished answers stay.

**Why this priority**: A large hand-over must be stoppable.

**Independent Test**: Queue ten, let three finish, cancel: seven are cancelled, three
results remain for review.

**Acceptance Scenarios**:

1. **Given** a confirmed action, **Then** Activity shows a batch named for it with its
   progress, and Review rows show their waiting state.
2. **Given** a batch with finished and unfinished items, **When** it is cancelled,
   **Then** only unfinished items stop.
3. **Given** a request that existed before and was reused, **Then** it stays in its
   earlier batch and cancelling the new batch does not stop it.

### Edge Cases

- Nothing is eligible: the preview says so with the reasons; nothing can be confirmed.
- Every album lacks a completed local attempt: all are left out with that reason, and the
  preview says how a lookup is started.
- The library is switched or a snapshot restored after the preview: confirmation is
  refused.
- An album is renamed after the preview: it is the same album and is queued under its new
  identity.
- An album is part of an unfinished multi-disc conversion or save: blocked.
- An earlier request for the album and kind failed: the question is eligible again.
- A cover request that ends without a cover quiets the missing-cover finding for a time,
  as today; the preview says an answer may be "none found".
- Thousands of albums: the preview counts all and lists them in a window; confirmation
  shows progress and can be cancelled.
- The collector's list is narrowed in the preview (an album unticked): only the rest is
  sent.

## Requirements *(mandatory)*

### Functional Requirements

**The action**

- **FR-001**: Unfiltered Review MUST offer one action to research all unresolved albums,
  separate from any action that applies changes.
- **FR-002**: Filtered Review, a selection and a single album MUST each offer the same
  action for their own scope, naming the number of albums.
- **FR-003**: Review MUST let the collector select albums, by pointer and keyboard; the
  selection MUST be kept by album, not by what is on screen.
- **FR-004**: The action MUST NOT apply a fix, write a tag, cover or file name, store or
  change a match, approve or decline anything, or contact an outside service.

**The preview**

- **FR-005**: Before anything is sent, a preview MUST show: the number of eligible albums;
  the number of questions by kind (identification, metadata, artwork); the albums; and
  every album or question left out, grouped by reason with counts.
- **FR-006**: The preview MUST state what is shared with an assistant and that no folder
  location is shared.
- **FR-007**: The preview MUST list each added assistant with its current permissions,
  say that any assistant permitted to take work may claim it, and say that an assistant
  may consult outside services.
- **FR-008**: The preview MUST accept an optional hint; the hint MUST be sent only on
  confirmation; a hint over the limit MUST be refused with the limit shown.
- **FR-009**: With no assistant that may take work, the preview MUST NOT be confirmable and
  MUST offer the route to add one and, for a single album, the manual comparison.
- **FR-010**: The collector MAY remove albums from the preview before confirming.

**Eligibility**

- **FR-011**: A question is eligible only after a completed local attempt for the album as
  it is now.
- **FR-012**: Eligible questions are: identification (no match, or the work is known and
  the release is not, or several releases are plausible); metadata the app could not
  settle; and artwork the app could not find.
- **FR-013**: While an album's identification is open, its artwork question MUST NOT be
  asked and MUST be listed as waiting for identification.
- **FR-014**: These MUST be left out, each with its reason: a suggestion awaiting the
  collector's approval; an ignored finding or a rejected release; a Missing album; a local
  attempt that failed for a passing reason; no completed local attempt; duplicates; issues
  of layout or naming only; an album held by an unfinished conversion or save; a question
  already settled.
- **FR-015**: One rule MUST decide eligibility for the preview and for confirmation.
- **FR-016**: The app MUST record each local attempt for an album: what it was made
  against, when, and whether it ended with an answer or failed for a passing reason.

**Confirmation**

- **FR-017**: One confirmation MUST queue the previewed questions; no further prompt.
- **FR-018**: At confirmation eligibility MUST be checked again; the set sent MUST be a
  subset of the set previewed.
- **FR-019**: A pending request for the same album and kind MUST be reused, keep its batch
  and its hint, and count as already requested.
- **FR-020**: Distinct questions about one album MUST stay distinct requests.
- **FR-021**: Two confirmations at the same time MUST NOT create two pending requests for
  one album and kind.
- **FR-022**: Confirmation MUST be refused, sending nothing, when the library changed, or
  when the assistants that may take work differ from those previewed.
- **FR-023**: The result MUST report totals for queued, already requested, settled,
  blocked and failed, and which albums fall under blocked and failed.
- **FR-024**: A confirmation repeated after a partial one MUST complete it without
  duplicates.

**Following and cancelling**

- **FR-025**: The requests of one confirmation MUST form one batch, named for this action,
  visible in Activity with its progress.
- **FR-026**: Cancelling the batch MUST stop only its unfinished requests and keep every
  finished result.
- **FR-027**: Adding or pairing an assistant MUST NOT queue or send anything.

**Boundaries kept**

- **FR-028**: Preparing and queueing research MUST be separate operations from quick fixes
  and from every operation that changes the collection. "Fix all" keeps its present
  behaviour.
- **FR-029**: The agent tool contracts MUST NOT change.
- **FR-030**: Requests MUST use the existing durable work store, history, event delivery
  and approval path; an answer still needs the collector's approval before anything is
  applied.
- **FR-031**: The current manual pickup MUST remain available.
- **FR-032**: Automatic research and new assistant diagnostics are out of scope.

### Key Entities

- **Question**: An album and a kind (identification, metadata, artwork) that the app could
  not settle.
- **Local attempt**: The record that the app's own lookup ran for an album, against what,
  when, and how it ended.
- **Exclusion**: An album or question left out, with a reason.
- **Research preview**: Scope, eligible questions, exclusions, assistants and what is
  shared, as shown to the collector.
- **Research batch**: The requests one confirmation queued.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: After a confirmation, every tag, cover, file name, stored match and decision
  in the library is unchanged, in 100% of tested libraries.
- **SC-002**: With unapplied local suggestions and one album with two plausible releases,
  exactly one request is queued: that album's identification.
- **SC-003**: The set of requests queued is always a subset of the previewed set.
- **SC-004**: Concurrent and repeated confirmations leave exactly one pending request per
  eligible album and kind.
- **SC-005**: A revoked pairing or a newly Missing album results in zero requests for the
  affected scope and a stated reason.
- **SC-006**: An album with two independent questions is counted as one album and two
  requests everywhere a count is shown.
- **SC-007**: The preview for 10,000 albums appears within two seconds and its counts
  equal the result's totals when nothing changed in between.
- **SC-008**: Preview, confirmation, result and cancellation are fully usable by keyboard
  with visible focus and announced status at 720 × 480 and 1280 × 860 with enlarged text.

## Assumptions

- An earlier decision (spec 006) not to have a separate research-all operation is
  reversed by this feature, because research is no longer tied to fixing.
- Assistants keep claiming work as today; the order they take it in is theirs.
- Recording local attempts changes stored data; it builds on the schema of spec 014.
- Albums whose lookup has never run are not looked up by this feature; a bulk lookup is a
  separate matter.
