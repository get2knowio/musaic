# Feature Specification: Opt in to automatic research after scans

**Feature Branch**: `019-auto-research-after-scans`
**Created**: 2026-12-25
**Status**: Draft
**Input**: Prompt 15 · Opt in to automatic research after scans

## Summary

A collector who has connected an assistant may choose, once, that after each future
successful scan started from the desktop app, the albums that scan found new and that
Musaic could not settle by itself are sent to the research queue. The choice is off until
made, is separate from the cleanup mode, and never applies anything: every answer that
comes back still waits for the collector's approval in Review.

## Clarifications

### Session 2026-12-25

The collector was not available; each question took the most defensible option.

- Q: Which albums does a scan's automatic research cover? → A: Only the albums that
  scan's record lists as new, and of those only the ones with an unresolved question at
  the time of dispatch. The rest of the backlog stays with "Research all unresolved
  albums".
- Q: When exactly does it run? → A: Once per committed scan, after the checks for that
  scan's new albums have reached a final state. A scan whose checks could not finish is
  not dispatched until a retry makes them final; nothing is dispatched from a partial
  answer.
- Q: What does "any authorized cleanup settles" mean today? → A: No automatic cleanup
  exists yet. The dispatch waits for no save, batch or conversion of the scan's new albums
  to be running; a later feature that applies changes automatically must finish first.
- Q: Which scans count? → A: Scans started in the desktop app (at launch, by Scan or by
  Rescan). A scan an assistant starts through its tools is never followed by automatic
  research.
- Q: What makes consent lapse? → A: Any change to who may take research work compared
  with the set the collector agreed to (an assistant revoked, added, or its research
  rights changed), a restored database, or a different library folder. The preference
  then shows as paused and nothing is dispatched until the collector agrees again.
- Q: What counts as "equivalent" work that must not be asked again? → A: The same
  question about the same album made from the same research inputs, whatever became of
  it (waiting, taken, answered, approved, rejected, ignored, cancelled, inconclusive or
  failed). Only a change in those inputs, or the collector's own retry, asks again. A
  timestamp alone is never an input. A request the collector has since cleared or removed
  from the lists no longer exists and is not remembered.
- Q: A new album Musaic has not yet looked up in the public catalogs cannot be asked
  about. Does the feature look it up itself? → A (the collector, 2026-12-25): Yes. Once
  opted in, Musaic looks up a scan's new albums in MusicBrainz and AcoustID, paced and in
  the background, before deciding what to send; the confirmation says that these catalog
  requests are made without a button press. Offline, the scan waits.
- Q: Is there a limit on how much one scan may send? → A: No separate limit; the
  collector is told the number sent in Activity and can cancel those requests there in
  one action.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Turn it on, knowingly (Priority: P1)

A collector with an assistant connected is offered the choice in two places: at the end
of the "Research all" preview and in Settings → Cleanup. The offer says what will be
shared in future (the same album facts a research request carries today), which
assistants may take the work, that an assistant which does not listen must be asked to
pick the work up, and how to turn it off. Agreeing sends nothing by itself.

**Why this priority**: Without informed consent nothing else may happen.

**Independent Test**: With no assistant, the choice is not offered. After pairing one
with research rights, it is offered; turning it on records the choice and the queue is
unchanged.

**Acceptance Scenarios**:

1. **Given** a new or an upgraded library, **When** the app starts, **Then** the
   preference is off and no scan sends research.
2. **Given** no assistant that may take research work, **When** the collector opens
   Settings → Cleanup or the research preview, **Then** the choice is not offered as
   something to switch on; Settings says an assistant must be connected first.
3. **Given** an eligible assistant, **When** the collector turns the preference on and
   confirms, **Then** the choice is recorded with the assistants it was made for, and no
   request is queued for any album already in the library.
4. **Given** the preference is on, **When** the collector changes the cleanup mode,
   **Then** the preference is unchanged, and the reverse.
5. **Given** the preference is on, **When** the collector turns it off, **Then** no later
   scan sends research; requests already queued stay, and a separate action offers to
   cancel the ones that were sent automatically and are still waiting.

---

### User Story 2 - One dispatch per scan, nothing twice (Priority: P1)

After a desktop scan commits and its new albums have been checked, Musaic queues one
research request per unresolved question about those albums, as one group named for the
scan, and says so in Activity. Doing the same scan again, restarting the app at any
moment, or replaying the end of the scan sends nothing more.

**Why this priority**: This is the feature; duplicates or missed scans would make it
untrustworthy.

**Independent Test**: With the preference on, add three albums of which two cannot be
settled offline; scan; exactly two requests appear, in one group marked as following that
scan. Scan again with no change: none. Restart between the scan's commit and the
dispatch: still exactly two.

**Acceptance Scenarios**:

1. **Given** the preference is on, **When** a desktop scan commits with new albums and
   their checks become final, **Then** one request per unresolved question of those
   albums is queued, in one group whose origin is "after scan", and existing albums get
   none.
2. **Given** that dispatch happened, **When** the same library is scanned again,
   **Then** nothing is queued.
3. **Given** the app stops after the scan committed and before or during the dispatch,
   **When** it starts again, **Then** the dispatch is completed exactly once: no question
   is asked twice and none is left out.
4. **Given** a scan was cancelled, aborted or failed, **Then** nothing is dispatched.
5. **Given** a scan's checks could not finish, **Then** nothing is dispatched for it
   until a retry makes them final, and Activity says why.
6. **Given** a scan an assistant started through its tools, **Then** nothing is
   dispatched for it.
7. **Given** a question whose equivalent request was answered, rejected, ignored,
   cancelled, inconclusive or is still waiting, **Then** it is not asked again; **When**
   the album's research inputs later change (for example a different edition is held),
   **Then** it is eligible again for a dispatch that covers the album. A scan covers only
   the albums it found new, so that happens only for an album removed and added again;
   otherwise "Research all unresolved albums" and the collector's own "Send to assistant
   again" are the ways to ask, and both always work.
8. **Given** only a timestamp differs, **Then** nothing is asked again.
9. **Given** an album of the scan goes Missing, is held by an unfinished save or
   conversion, or is settled by the time of dispatch, **Then** it gets no request.
10. **Then** no dispatch writes a music file, approves a change, prepares a batch or
    contacts an assistant; a queued request is described as waiting, never as being
    worked on.

---

### User Story 3 - It pauses when what was agreed no longer holds (Priority: P1)

If an assistant is revoked, a new one is connected, research rights change, the database
is restored or the library folder changes, the preference pauses. The collector sees why
and what agreeing again would cover; until then no scan sends research.

**Why this priority**: Consent given for one set of recipients and one library must not
silently extend to another.

**Independent Test**: Turn it on with assistant A; pair assistant B; scan with new
unresolved albums: nothing is queued and Settings shows "paused: the assistants changed".
Agree again: the next scan dispatches; the paused scan is not sent retroactively.

**Acceptance Scenarios**:

1. **Given** the preference is on for assistant A, **When** A is revoked, another
   assistant becomes eligible, or A's research rights change, **Then** the preference is
   paused with that reason, and nothing is dispatched.
2. **Given** the preference is on, **When** the database is restored or the library
   folder changes, **Then** it is paused with that reason, whatever the restored database
   says.
3. **Given** it is paused, **When** the collector agrees again, **Then** later scans
   dispatch; scans that committed while it was off or paused are never dispatched
   afterwards.
4. **Given** it is paused during a dispatch, **Then** the dispatch stops after the
   request in hand, and what was queued stays.

---

### User Story 4 - See and undo what was sent (Priority: P2)

Activity shows, per scan, how many requests were sent automatically, with a link to them
in the work list and one action to cancel those still waiting. The scan's summary says
that research was sent, or why it was not.

**Independent Test**: After a dispatch of two, Activity shows "2 sent to research after
this scan"; "Cancel waiting requests" cancels both and leaves answered ones alone.

**Acceptance Scenarios**:

1. **Given** a dispatch, **Then** Activity names the scan, the number queued, the number
   left out and why (already asked, settled, Missing, held).
2. **Given** waiting requests of that group, **When** the collector cancels them,
   **Then** only requests of that group still waiting are cancelled.
3. **Given** a screen reader, **Then** the dispatch and a pause are announced once each.

### Edge Cases

- The preference is turned on while a scan is running or its checks are pending: that
  scan is not dispatched (no retroactive dispatch); the next one is.
- Two scans commit before the first one's checks are final: each is dispatched once, in
  order, each for its own new albums.
- A scan's record is pruned (more than 20 scans later) before its dispatch: nothing is
  sent and nothing is left pending.
- The first scan of a library: its albums are all new; it is dispatched like any other
  scan only if the preference was already on, which requires an assistant paired before
  any scan. The confirmation says so when no scan has happened yet.
- No assistant listens: requests wait, and the existing "waiting for you to ask" wording
  applies.
- The network is off: a check that needs the network cannot become final; the scan is
  not dispatched and Activity says checks have not finished.
- An album is renamed or merged between commit and dispatch: the request names the album
  as it is at dispatch.
- The collector presses Scan while a scan an assistant started is running: they join that
  scan, it stays the assistant's, and nothing is sent for it.
- A question about a scan's new album that only opens after that scan's dispatch (for
  example once the album is identified) is not sent by itself.
- No library folder is chosen: there is nothing to consent for, and the preference cannot
  be turned on.
- The database file is replaced by hand, outside the app: this is not noticed, and the
  preference is not paused for it.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The preference MUST be off for a new library, for an upgraded one, and
  after any event that makes consent lapse (FR-012), until the collector turns it on.
- **FR-002**: The choice MUST be offered only when at least one assistant may take
  research work, in the research preview and in Settings → Cleanup, and nowhere may
  pairing an assistant turn it on.
- **FR-003**: The offer MUST state what will be shared, the assistants eligible now,
  that work waits until an assistant picks it up, and how to turn it off; turning it on
  MUST be a separate, explicit confirmation.
- **FR-004**: Turning the preference on MUST queue nothing for scans that already
  committed.
- **FR-005**: The preference MUST be independent of the cleanup mode in both directions.
- **FR-006**: Consent MUST be recorded durably with when it was given, the set of
  assistants and research rights it was given for, and the library it was given for.
- **FR-007**: For each committed desktop scan while the preference is in force, the
  system MUST dispatch at most once, after the checks covering that scan's new albums
  are final and no save, batch or conversion of those albums is running.
- **FR-008**: A dispatch MUST re-evaluate, at the time it runs, which of the scan's new
  albums have an unresolved question, against the current files, catalog and rights, and
  queue one research request per such question through the same path a deliberate
  research request takes.
- **FR-009**: A dispatch MUST NOT queue a request equivalent (same album, same question,
  same research inputs) to one that exists in any state; a difference in time alone is
  not a difference in inputs. The research inputs are the album facts a request carries,
  the rejected release groups, and the match stored for the album (release group,
  edition, and whether the collector chose it). Requests the collector has cleared or
  removed no longer exist.
- **FR-010**: A changed research input MUST make the question eligible again for any
  dispatch that covers the album; no dispatch is made for the change itself. The
  collector's explicit retry and "Research all unresolved albums" MUST always be
  available.
- **FR-011**: The trigger MUST be durable: it MUST survive a restart at any point, MUST
  NOT depend on the UI being open, on the order events are delivered, on a timestamp
  alone or on a check rerun happening, and replaying a scan's completion MUST NOT
  dispatch again.
- **FR-012**: The preference MUST pause, and require renewed consent, when the set of
  assistants that may take research work or their research rights differ from those
  consented to, when the database is restored through the app, or when the library folder
  changes. An assistant that loses a research right leaves that set; a change to its
  other rights does not pause.
- **FR-013**: Turning the preference off MUST stop new dispatches at once and MUST leave
  queued requests alone; cancelling the automatically sent requests still waiting MUST be
  a separate action.
- **FR-014**: Scans that are cancelled, aborted, failed, or started by an assistant MUST
  never be dispatched.
- **FR-015**: Albums that are Missing, held by an unfinished save or conversion, or no
  longer unresolved at dispatch MUST get no request.
- **FR-016**: Requests sent this way MUST be one group per scan, marked with an origin
  distinct from "Research all" and from Fix all, and visible as such in the work list.
- **FR-017**: A dispatch MUST NOT write to a music file, approve or apply anything,
  prepare a batch, or contact an assistant; answers remain subject to explicit approval.
- **FR-018**: Activity MUST show, per scan, whether research was sent, how many requests,
  how many were left out and why, or why nothing was sent (off, paused, checks not
  final, nothing unresolved).
- **FR-019**: The preference's state (off, on, paused with reason) and each dispatch MUST
  be exposed through the operations surface, refreshed by events, usable by keyboard and
  announced to assistive technology.
- **FR-020**: "Research all unresolved albums" MUST remain, unchanged, for the backlog.
- **FR-021**: Wording MUST say a request is waiting for an assistant, never that it is
  being worked on, unless it has been taken.

### Key Entities

- **Research-after-scan consent**: on/off, when given, the assistants and rights it
  covers, the library it covers, and, when paused, why.
- **Scan dispatch**: per committed scan, whether automatic research is owed, was done
  (with counts and the group it made), or was not done and why.
- **Research inputs**: what of an album a request was made from; equality of these
  decides equivalence.

## Success Criteria *(mandatory)*

- **SC-001**: With the preference off, 0 requests are queued by any number of scans.
- **SC-002**: With it on, each eligible question of a scan's new albums has exactly 1
  request after any sequence of repeated scans, restarts and replayed completions, as
  long as the collector has not cleared or removed that request.
- **SC-003**: After consent lapses, 0 requests are queued until the collector agrees
  again, and 0 are queued retroactively.
- **SC-004**: Across every scenario, 0 approvals and 0 music-file writes are caused by
  this feature.
- **SC-005**: A collector can turn the preference on, and later off, using only the
  keyboard, in under one minute each, at 720 × 480 and 1280 × 860 and with enlarged text.
- **SC-006**: On a 10,000-album library where a scan adds 100 new albums, the dispatch
  completes within 10 seconds of the last thing it waits for ending (the checks, and any
  work on those albums, including anything paced by an outside catalog) and does not
  block the UI.

## Assumptions

- Cleanup modes Manual and Assisted exist; Intelligent automation does not yet, and is
  tested when it does.
- The research request's content is unchanged; this feature only decides when one is
  made.
- "Unresolved" means what "Research all" already treats as a question for an assistant.
- A scan record older than the retained 20 is not dispatched.
- The collector is the only user of the desktop app.

## Out of Scope

- Applying, approving or batching anything automatically.
- New cleanup rules or modes.
- Research for albums that were already in the library, or for scans before consent.
- Scans started by an assistant.
- Any limit or schedule on how much is sent.
