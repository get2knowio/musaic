# Connect once and follow assistant work back to Review

**Feature Branch**: `017-follow-assistant-work`
**Created**: 2026-12-25
**Status**: Draft
**Input**: Prompt 13 · Connect once and follow assistant work back to Review

## Overview

A collector can already add an assistant in Settings and send it research requests. What
is missing is the path between the two, and the truth about what happens after sending.
Today a collector who presses "Research all" with no assistant sees "No assistant can take
work" and a link that leaves the dialog and loses the ticks. After sending, a request says
"queued" whether an assistant is about to pick it up or will never look until someone
types a prompt in another program. An answer that comes back from a batch appears in
Review, but the album it belongs to only links to the whole Review list, and nothing says
which assistant wrote it.

This feature closes those gaps without adding any new way for an assistant to act:

1. **Setup from the pending preview.** The preview offers to connect an assistant where
   the collector is. It reuses a pairing that can already take work, the existing
   installation flow for a supported host, and the existing delegation skill. It explains
   the two rights research needs (read the library, propose changes) apart from every
   other right. The collector's selection survives setup; the preview is asked for again
   and shown before anything is sent.
2. **Truthful waiting.** An assistant is shown as added, authenticated or recently
   listening; a request as queued, claimed, running or awaiting review. A request nobody
   is listening for says so, in words, with the instructions to copy beside it. Who holds
   a request is shown only once it is claimed.
3. **The answer on the album.** A returned suggestion is found from the album it is
   about, names who contributed it, shows the evidence, what is uncertain and exactly
   what approving would change, and is applied only by an approval made in the desktop
   app, in every cleanup mode.

Connecting never promises that a host wakes by itself. Musaic starts no assistant.

## Clarifications

### Session 2026-12-25

The collector was not available; each question was decided with the most defensible
option and is open to being overruled.

- Q: Does setup happen inside the preview or in Settings? → A: Inside the preview, as a
  step of the same dialog, using the same actions Settings uses. Settings keeps its page.
  Leaving the dialog for Settings is still possible and still loses nothing that was
  ticked in Review, because Review's selection is kept until the collector leaves Review.
- Q: A preview is tied to the assistants that could take work when it was made, so a
  preview made before setup is refused after it. What does the collector see? → A: After
  setup the app asks for a new preview of the same scope and the same ticks, shows it,
  and names every difference from the one before (albums no longer eligible, albums newly
  listed are not added to a selection). Nothing is sent until the collector confirms the
  new preview.
- Q: What is "recently listening"? → A: The assistant has an open wait for work now, or
  asked for work within the last 90 seconds (the rule Settings already uses). The time an
  assistant last listened is kept across restarts of the app, so "last listened
  yesterday" is not replaced by "never" after a restart.
- Q: When does a request "need a prompt"? → A: It is queued and no assistant that may take
  it is listening. An assistant that is listening but lacks either research right does not
  count. The wording is "Waiting for you to ask <assistant> to start", never "in
  progress".
- Q: What is "progress when available"? → A: Only what the app itself knows: which
  attempt this is, when it was claimed, when the claim was last renewed and when it runs
  out. An assistant is not asked for a percentage, and none is invented.
- Q: What happens to a reply that arrives after its claim ran out, its request was
  cancelled, or its album changed? → A: As today it is refused and not kept; the
  assistant is told why. The collector sees the request's real state (queued again,
  failed, or cancelled because the album changed) and never a suggestion built from the
  late reply.
- Q: "Explicit desktop approval in every cleanup mode": does this change what a pairing
  with a write right set to Allow may do through its own tools? → A: No. That is the
  direct agent policy and stays as it is. The requirement covers research results: no
  cleanup mode, present or future, applies a returned suggestion without the collector's
  approval in the desktop app, and a test pins it.
- Q: The prompt asks for a usability study with five collectors and for a real host
  observed picking up work unprompted. Can this change include them? → A: No. Both need
  people and a real host. The change ships the study script and a record sheet, and marks
  every host, version and platform "unverified" until someone observes it; nothing is
  recorded as unattended from a simulation.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Connect from the preview and keep my selection (Priority: P1)

A collector with no assistant ticks three albums in Review, presses Research selected, and
is offered setup in the same dialog. They connect an assistant, come back to a preview of
the same three albums, and confirm.

**Why this priority**: Without it the first use of research is a dead end.

**Independent Test**: With no pairing, open the preview for three ticked albums, complete
setup with a simulated host, and see a new preview of those three albums awaiting
confirmation; nothing was queued before the confirmation.

**Acceptance Scenarios**:

1. **Given** no assistant can take work, **When** the preview opens, **Then** it says so,
   offers "Connect an assistant" in the dialog, and keeps "Compare editions" for a single
   album as the way to do the work by hand.
2. **Given** a pairing exists that has both research rights, **When** setup opens,
   **Then** it offers that pairing first and does not create another.
3. **Given** a pairing exists that lacks a research right, **When** setup opens, **Then**
   it names the missing right and offers to grant exactly that right, apart from and
   without touching any other right.
4. **Given** setup finished, **When** the dialog returns, **Then** it shows a new preview
   of the same scope and ticks, lists what changed since the first one, and sends nothing
   until Send is pressed.
5. **Given** the collector cancels setup at any step, **Then** the first preview's state
   is back, nothing was queued, and a pairing already created stays listed in Settings
   where it can be revoked.
6. **Given** the host is not one the app can install into, **Then** setup says so, gives
   the manual steps and the command to copy, and never claims the host is connected.

---

### User Story 2 - Know whether anyone is going to do the work (Priority: P1)

After sending, the collector can tell at a glance whether an assistant is listening, has
taken the work, or is waiting to be asked.

**Why this priority**: "Queued" that never moves is the commonest way this feature fails.

**Independent Test**: Queue two requests with no listener: both say they wait for a
prompt, with instructions to copy. Start a simulated listener: they move to claimed with
the assistant's name, then running, then awaiting review, with no action by the collector
and without the focus moving.

**Acceptance Scenarios**:

1. **Given** an added assistant that never authenticated, **Then** it is shown as added,
   not as connected.
2. **Given** queued work and no eligible listener, **Then** each place that shows the
   work says it waits for a prompt and offers Copy instructions; the instructions tell
   the assistant to process what is pending and to keep listening.
3. **Given** a claimed request, **Then** its holder's name is shown; before the claim no
   holder is shown, even with one assistant.
4. **Given** a claim that ran out, **Then** the request is shown as queued again with the
   attempt number, or as failed once attempts are spent, with a way to send it again.
5. **Given** an assistant is revoked while it holds work, **Then** its work returns to
   the queue or is cancelled as the existing rules decide, and the collector is told which.
6. **Given** any change of state, **Then** it is announced politely and the keyboard
   focus stays where it was.

---

### User Story 3 - Find the answer on the album I asked about (Priority: P1)

The collector sends research, browses another part of the library, and later opens the
album: the returned suggestion is there, says who contributed it and why, and can be
approved or dismissed.

**Why this priority**: It is what "follow … back to Review" means.

**Independent Test**: Queue research for West from a batch, complete it with a simulated
assistant, open West from the Library: the suggestion is shown or one link leads to that
album's row in Review, with contributor, evidence, uncertainties and the exact changes.

**Acceptance Scenarios**:

1. **Given** an answer from a batch awaits review, **When** its album is opened from
   anywhere, **Then** the album shows it or links to that album in Review, never to the
   unfiltered list, and names the batch correctly (Research all or Fix all).
2. **Given** a suggestion, **Then** it shows the contributing assistant, its evidence,
   what it was unsure of, any disagreement with what is stored or on disk, and the exact
   changes approving would make.
3. **Given** any cleanup mode, **When** a suggestion arrives, **Then** nothing is written
   until the collector approves it in the desktop app.
4. **Given** a suggestion that is one indivisible proposal, **Then** it is approved or
   dismissed whole; a permission request stays a separate card with its own decision.
5. **Given** an approved suggestion that supports undo, **Then** undo is offered as today.
6. **Given** "no match" or "needs input", **Then** the album says so in words and offers
   the next step (compare by hand, answer the question), not an empty suggestion.

---

### User Story 4 - Follow and cancel a batch in Activity (Priority: P2)

Activity shows each batch's totals by state and lets the collector cancel what is not
finished.

**Independent Test**: A batch of ten with three awaiting review, two claimed and five
queued shows those totals; cancelling leaves the three, cancels seven, and says so.

**Acceptance Scenarios**:

1. **Given** a batch, **Then** Activity shows how many are queued, waiting for a prompt,
   claimed, running, awaiting review, finished, failed and cancelled.
2. **Given** unfinished requests, **When** the collector cancels, **Then** only unfinished
   ones are cancelled, answers already returned stay, and a reply arriving afterwards is
   refused.
3. **Given** waiting work in a batch, **Then** Copy instructions is beside it.

---

### User Story 5 - An assistant that listens misses nothing (Priority: P2)

A host that follows the delegation skill picks up every request once, including one made
while it was starting to listen.

**Independent Test**: A simulated listener lists pending work, a request is queued, the
listener then obtains its first cursor: the request is still taken, once.

**Acceptance Scenarios**:

1. **Given** a request arrives between a host's listing and its first cursor, **Then**
   the host takes it without waiting for another event.
2. **Given** the same event delivered twice, **Then** the work is claimed once.
3. **Given** two hosts claiming the same request, **Then** one holds it.
4. **Given** 26 pending requests, **Then** one claim takes 25 and the 26th is taken by a
   later claim; each is completed separately.
5. **Given** a reconnect or a truncated history, **Then** the host lists pending work
   again.

### Edge Cases

- The app restarts during setup, or while work is claimed.
- The assistant chosen in setup is revoked before confirmation.
- A second window or a second preview is open during setup.
- The library folder changes, a snapshot is restored, or an album is renamed, merged,
  removed or marked Missing while its request waits or after its answer returned.
- An assistant authenticates but never listens; an assistant listens but has no right.
- Two assistants are eligible; one listens.
- The clipboard is unavailable when Copy instructions is pressed.
- A batch mixes applied, dismissed, failed, no-match, needs-input and cancelled results.
- Text enlarged to 200% at 720 × 480.

## Requirements *(mandatory)*

### Functional Requirements

**Setup from the preview**

- **FR-001**: The preview MUST offer setup in place when no assistant can take the work,
  and MUST keep a way to do the work by hand.
- **FR-002**: Setup MUST offer an existing pairing that can take work before offering to
  create one, and MUST NOT create a pairing without the collector asking.
- **FR-003**: Setup MUST explain the right to read the library and the right to propose
  changes separately from all other rights, and MUST grant or change no other right.
- **FR-004**: Setup MUST use the existing installation flow for a supported host and the
  existing delegation skill; for any other host it MUST give manual steps and say the
  host is not verified.
- **FR-005**: The scope and ticks of the preview MUST survive setup. After setup the app
  MUST obtain and show a new preview and MUST send nothing until it is confirmed.
- **FR-006**: The new preview MUST state what differs from the earlier one and MUST NOT
  add albums to a selection.
- **FR-007**: Cancelling setup at any step MUST queue nothing and MUST leave any pairing
  it created visible and revocable in Settings.
- **FR-008**: Setup MUST NOT say or imply that connecting starts the host or that work
  will begin without a prompt, unless that assistant is listening at that moment.

**States**

- **FR-009**: An assistant MUST be shown as exactly one of: added, authenticated,
  listening now, or last listened at a stated time. The last-listened time MUST survive a
  restart of the app.
- **FR-010**: A request MUST be shown as queued, claimed, running or awaiting review (and
  its end states), and a queued request with no eligible listener MUST be shown as waiting
  for a prompt.
- **FR-011**: The holder of a request MUST be shown only after it is claimed.
- **FR-012**: Progress shown MUST be only what the app knows (attempt, claimed at, last
  renewed, runs out at).
- **FR-013**: Copy instructions MUST be offered beside waiting work wherever that work is
  shown (preview result, Review, the album, Activity), and MUST report a failed copy.
- **FR-014**: A state change MUST be announced without moving focus.
- **FR-015**: Claim expiry, revocation, failure, no match, needs input, stale context and
  a late reply MUST each end in a stated, truthful state with the next step available.

**The answer**

- **FR-016**: An album with an answer awaiting review MUST show it or link to that album
  in Review.
- **FR-017**: A suggestion MUST show its contributor, evidence, uncertainties, conflicts
  with stored or on-disk values, and the exact effects of approving.
- **FR-018**: No research result may be applied without the collector's approval in the
  desktop app, in every cleanup mode.
- **FR-019**: An indivisible proposal MUST be decided whole; permission requests MUST
  stay separate; supported undo MUST be preserved.

**Activity**

- **FR-020**: Activity MUST show each batch's totals by state and offer Cancel unfinished
  research, which cancels only unfinished requests.

**Listening hosts**

- **FR-021**: The delegation skill and the documentation MUST tell a host to reconcile
  the pending list after establishing a fresh cursor, on reconnect and on truncation,
  and to ignore an event id it has already handled.
- **FR-022**: The claim cap of 25 and per-item completion MUST be unchanged.
- **FR-023**: Events MUST carry references only.
- **FR-024**: A change to the skill's guidance MUST come with a new skill version, lock
  and catalog.

**Boundaries kept**

- **FR-025**: No new agent runtime, no new right, no automatic launch of a host, and no
  change to what a pairing may do through its own tools.
- **FR-026**: Every new action is an operation with an inventory row; the UI refreshes
  from events only; Missing albums are never offered.
- **FR-027**: The record of which hosts work unattended MUST list a host, version and
  platform as verified only after an observed idle pickup and returned result without a
  prompt; everything else is listed unverified.

### Key Entities

- **Assistant (pairing)**: a named connection with rights; has a setup state and a last
  time it listened.
- **Research request**: one question about one album; has a state, attempts, and after a
  claim a holder and a claim that runs out.
- **Batch**: requests sent together; has totals by state.
- **Suggestion**: a returned answer with contributor, evidence, uncertainties, conflicts
  and effects; decided whole.
- **Pending preview**: the scope and ticks awaiting confirmation; survives setup.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From a preview with no assistant, a collector reaches a confirmed send of
  the same selection without leaving the dialog and without re-ticking anything.
- **SC-002**: In every tested arrangement, no request is queued before the confirmation
  that follows setup.
- **SC-003**: With no listener, every place showing a waiting request says it waits for a
  prompt; none says it is in progress.
- **SC-004**: A request made during a host's start of listening is taken within one
  listening cycle, once (0 missed and 0 duplicated in the tests named in acceptance).
- **SC-005**: From any album with a returned answer, the suggestion is at most one
  activation away.
- **SC-006**: In every cleanup mode, 0 files and 0 catalog values change before approval.
- **SC-007**: All states are distinguishable by text alone at 720 × 480 and 1280 × 860,
  at 100% and 200% text, by keyboard, with focus never moved by a background change.
- **SC-008**: The usability study (five collectors: apply the sample batch while
  withholding Sunday's cover, browse West while research proceeds, find the returned
  suggestion) has a script and record sheet; its targets are four unaided completions and
  five accurate predictions about writes and sharing. It is reported as not run until
  people have done it.

## Assumptions

- Prompt 12 (Research all) is on `main`; its preview, confirmation and batches are the
  starting point.
- The sample batch of SC-008 comes from "Approve a reviewed batch", which is not on
  `main` yet; the study needs both and is run after both.
- "Recently listening" uses the 90 seconds the app already uses.
- The simulated listener and the manual host of the acceptance tests are test code and a
  person following the copied instructions; neither counts as a verified host.
- The collector's selection in Review lasts until they leave Review, as today.
