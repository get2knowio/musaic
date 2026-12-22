# Keep cleanup actions inside the visible selection

**Feature Branch**: `008-scoped-cleanup-actions`
**Created**: 2026-12-22
**Status**: Draft
**Input**: Prompt 6 · Keep cleanup actions inside the visible selection

## Overview

A collector looking at one album must never change the whole library by accident. Today several shortcuts in Review and in the album panel act on more than the screen shows, or act without saying what they will do:

- Review narrowed to one album still offers the check's bulk action, and that action runs over every open finding of the check in the library. Only a note and a tooltip say so. The same button is offered when the narrowed list is empty or the album in the link no longer exists.
- The album panel's "Bulk fix" link guesses which check the collector means and drops the album.
- Pressing Enter in the artist-sort field writes sort tags across a whole cluster of albums and moves on to the next finding.
- The fix dialog with a hint applies corrections, or sends a research request to the collector's assistant, as soon as it is submitted. Its button reads "Suggest fixes", and its explanation is wrong when a hint is typed.
- The bulk dialog does not say that it covers the library, what it writes to files, or that it may send work to an assistant.

This feature makes the scope and consequences of those existing actions truthful. It adds no new cleanup capability. A bulk action is offered only where its real target is what the collector can see and check; everywhere else it is withheld and the single-finding action stays. A consequential action is confirmed in a separate step that names what it covers, what it does to files, and what it sends to an assistant.

Navigation stays as it is. Preparing batches, onboarding an assistant and automation belong to later work.

## Clarifications

### Session 2026-12-22

The collector was not available; each question was settled with the recommended option and encoded below.

- Q: How does the app guarantee that a bulk run covers exactly what the collector confirmed, when the list can change between opening the confirmation and starting? → A: The bulk request states the scope (the whole check) and the number of findings the collector confirmed. The backend starts the run only when that number equals the check's open findings at that moment; otherwise it refuses and returns the current number, and the confirmation asks again (FR-004, FR-007).
- Q: Is the confirmation of a single-finding fix a second dialog or a step of the existing fix dialog? → A: A step of the same dialog. The collector types an optional hint, moves to a review step that states scope, file effects and delegation for that hint, and can go back to edit the hint. Only the review step's action applies or sends (FR-011, FR-036).
- Q: May a cluster fix (artist sort) opened from a narrowed view still write to albums outside that view? → A: Yes, because the cluster is one finding and cannot be split. Its confirmation lists every album written to and states how many are outside the current view; the collector can cancel (FR-012).
- Q: Where does an album title in a Review row lead, and where does a finding in the album panel lead? → A: A Review row's title opens the album panel with its findings section in view and that finding focused. A finding in the album panel opens Review narrowed to that album and check with that finding highlighted and focused (FR-024, FR-025).
- Q: What happens when the collector confirms a bulk action while another bulk run is in progress? → A: The confirmation states that a run is in progress and its start action is unavailable until that run ends or is stopped. A second run is never started alongside the first from the UI (FR-037).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A narrowed Review list cannot change albums outside it (Priority: P1)

A collector arrives in Review looking at one album: from a notification, from the album panel, or by choosing a check while an album filter is on. They see that album's findings. Nothing on that screen can change another album.

**Why this priority**: This is the accident the feature exists to prevent. One click today can rewrite tags or embed covers across the library while the screen shows a single album.

**Independent Test**: With three albums missing covers, open Review narrowed to one of them and exercise every control on the page. The other two albums' files, sidecars, catalog matches and research requests are unchanged, and no library-wide request leaves the app.

**Acceptance Scenarios**:

1. **Given** three albums with an open missing-cover finding and Review narrowed to one album and that check, **When** the page is shown, **Then** no bulk action is offered and the single finding's own fix action is available.
2. **Given** that same view, **When** the collector uses every control on the page by mouse and by keyboard, **Then** no request that targets all findings of the check is sent, and the other two albums' files, cover sidecars, catalog matches and research requests are identical before and after.
3. **Given** Review showing a whole check with no album filter, **When** the list shows fewer rows than the check has open findings (the list is capped), **Then** the bulk action's label and confirmation state the full number covered and that it includes findings not shown.
4. **Given** Review showing a whole check whose open-finding count cannot be stated exactly, **When** the page is shown, **Then** the bulk action is withheld and the single-finding actions remain.
5. **Given** a narrowed view whose list is empty, **When** the page is shown, **Then** no bulk action is offered.
6. **Given** a Resolve dialog opened from a narrowed view, **When** the collector finishes one finding and the dialog offers the next, **Then** the next finding is always one inside the narrowed view.

---

### User Story 2 - A consequential action says what it will do before it does it (Priority: P1)

Before a bulk action, a single-finding fix that writes files, or anything that sends work to an assistant, the collector sees a separate confirmation. It names the albums or findings covered, what happens to their files, and whether work is sent to an assistant. Cancelling it changes nothing.

**Why this priority**: Scope alone is not enough. A collector who knows the action covers one album still needs to know it will rewrite tags, embed a cover, rename files or send a request before they agree.

**Independent Test**: Trigger each legacy action and read its confirmation against what the action then does to a generated library: the albums touched, the kinds of file change and the research requests created match the confirmation exactly; cancelling leaves everything as it was.

**Acceptance Scenarios**:

1. **Given** a whole-check view, **When** the collector chooses the bulk action, **Then** a confirmation states that it covers every open finding of that check in the library, the number, the kind of change made to files for that check, and whether unsettled albums are sent to the assistant.
2. **Given** that confirmation with sending to the assistant turned on, **When** the collector reads it, **Then** the delegation is stated in the confirmation's own text, not only as a ticked option.
3. **Given** a bulk confirmation that is open, **When** the set of open findings changes before the collector confirms, **Then** the run does not start with the old number: the confirmation shows the new number and asks again.
4. **Given** a single finding whose fix writes files, **When** the collector asks for the fix with an empty hint, **Then** a confirmation names the album, states that available corrections are applied to its files and what kind, and states that what cannot be settled is sent to the assistant.
5. **Given** the same finding, **When** the collector asks for the fix with a typed hint, **Then** the confirmation states that the hint and the album are sent to the assistant as a research request and that no file is changed now.
6. **Given** any confirmation, **When** the collector cancels by button or by Escape, **Then** no file, sidecar, catalog match or research request changes, and focus returns to the control that opened it.
7. **Given** an action whose file effects or delegation cannot be determined for the finding in front of the collector, **When** the page is shown, **Then** the shortcut is withheld and the collector is pointed to the album, where the change can be reviewed.

---

### User Story 3 - Typing and Enter never apply a change (Priority: P1)

A collector types in a search field, a hint field or a value field and presses Enter. Nothing is written to their files and nothing is sent to an assistant until they activate a clearly labelled action and confirm it.

**Why this priority**: Enter is pressed by habit. Today it can rewrite sort tags across many albums.

**Independent Test**: In every text field reachable from Library, Review and the album panel, type and press Enter (and the dialog's submit shortcut where one exists); no write to files and no research request results without a confirmation step.

**Acceptance Scenarios**:

1. **Given** the artist-sort Resolve dialog with its value field focused, **When** the collector presses Enter, **Then** no tag is written; the dialog shows which albums the value would be written to and waits for an explicit confirmation.
2. **Given** the fix dialog's hint field, **When** the collector presses Enter, **Then** a new line is added, and the dialog's submit shortcut leads to the confirmation of User Story 2, never straight to a fix or a request.
3. **Given** the Library search field, **When** the collector types and presses Enter, **Then** only the list is filtered.
4. **Given** the cover dialog's address field, **When** the collector presses Enter, **Then** no cover is written.
5. **Given** the personal-tags picker with nothing typed, **When** the collector presses Enter, **Then** no tag is added.
6. **Given** a text field in a dialog while text is still being composed with an input method, **When** the collector presses Enter to accept the composition, **Then** nothing is submitted.

---

### User Story 4 - Links lead to the finding they name, and stale links say so (Priority: P2)

Album titles in Review are links a keyboard user can reach and activate. The album panel links each of its findings straight to that finding in Review instead of guessing a check. A link to an album, check or request that no longer exists says so and offers a reset.

**Why this priority**: Wrong or guessed links are how a collector ends up on a wider screen than they meant. It is ranked below the three stories that stop writes.

**Independent Test**: Follow every link between the album panel, notifications and Review with the keyboard only; each lands on the named finding, narrowed to its album. Open links that name a removed album, an unknown check and an expired request; each shows a message and a reset.

**Acceptance Scenarios**:

1. **Given** a finding row in Review, **When** the collector tabs to the album title and activates it, **Then** the album panel opens with its findings in view and that finding focused, and going back returns focus to the same title.
2. **Given** the album panel listing findings of several checks, **When** the collector activates a finding's link to Review, **Then** Review opens narrowed to that album and that check with that finding highlighted and focused.
3. **Given** the album panel, **When** it is shown, **Then** it has no link that leads to a library-wide bulk action.
4. **Given** a link naming an album that is no longer in the library, a check that does not exist, or a request that has expired, **When** it is opened, **Then** Review states which of those no longer exists, offers no bulk action, and offers one control that resets to the unfiltered Review.
5. **Given** a stale link, **When** the collector activates the reset, **Then** the filters are cleared and the message is gone.

---

### User Story 5 - Failed requests are readable and reachable by keyboard (Priority: P3)

A collector reviewing research requests that failed can read the whole error and hint at any supported window size, reach every row and its actions by keyboard, and lands on the right row when a notification brings them there.

**Why this priority**: It is a repair to existing rows, with no risk of unintended writes.

**Independent Test**: With failed requests carrying long errors, view the list at 720 × 480 and at 1280 × 860 with enlarged text; all text is readable without a pointer, every row and action is reachable by keyboard with visible focus, and a link to one request focuses that row.

**Acceptance Scenarios**:

1. **Given** a failed request with a long error and a long hint, **When** the list is shown at 720 × 480 with enlarged text, **Then** the text wraps inside the row and nothing is cut off or overlaps.
2. **Given** the failed list, **When** the collector moves through it by keyboard, **Then** each row's album link and actions receive visible focus in reading order.
3. **Given** a link to one failed request, **When** it is opened, **Then** that row is scrolled into view, highlighted and focused, and its presence is announced.

---

### Edge Cases

- The album in a narrowed view is marked Missing: its fix action is unavailable and says why; no bulk action is offered.
- The narrowed album has findings beyond the list's row cap: the cap applies inside the narrowed view only, and "show all" reveals only that album's rows.
- A check has exactly one open finding in the library: the bulk action is offered only in the whole-check view and its confirmation names that one album.
- A finding belongs to a cluster of albums (artist sort): an action from a narrowed view still writes to every album in the cluster, so its confirmation lists those albums and says how many lie outside the narrowed view.
- A bulk run is already in progress when a second one is confirmed: the confirmation says a run is in progress and its start action is unavailable until that run ends or is stopped.
- The app is offline: a confirmation that would send work to an assistant or look up the catalog still describes its effects truthfully and the action reports that it could not proceed.
- The collector clears the album filter while a bulk confirmation could be open: the confirmation always reflects the view it was opened from, and a view change closes it.
- A link names both a valid album and an unknown check: the message names the unknown part and the reset clears both.
- "Clear failed" removes records that are not listed: its confirmation states the real number and that it includes records not shown.
- A research request is retried: retrying sends the same request again and is labelled as sending to the assistant; it is not triggered by Enter in any text field.

## Requirements *(mandatory)*

### Functional Requirements

**Scope of bulk actions**

- **FR-001**: Review MUST offer a check's bulk action only in a view whose list is exactly the action's target: the whole check, with no album filter and no other narrowing.
- **FR-002**: In any narrowed view (album filter, a link to one finding, an empty or stale result), Review MUST NOT render a bulk action, in any state: enabled, disabled or behind a menu.
- **FR-003**: From a narrowed view, the app MUST NOT send any request that targets all findings of a check, whatever control the collector uses.
- **FR-004**: The backend MUST refuse a bulk run that is asked to act on fewer findings than a whole check when it cannot enforce that subset, and MUST NOT fall back to the whole check. A request carrying a scope it does not understand is refused, never widened.
- **FR-005**: Where a whole-check view shows fewer rows than the action covers, the bulk action's label and its confirmation MUST state the full number and that it includes findings not shown.
- **FR-006**: Where the number of findings a bulk action would cover cannot be stated exactly, the bulk action MUST be withheld.
- **FR-007**: A bulk run MUST start only for the set the collector confirmed. The bulk request states the number of findings confirmed; if the open findings of the check differ from that number when the run is about to start, the backend MUST refuse, report the current number and change nothing, and the collector is shown the new number and asked again. A bulk request that states no confirmed number is refused.
- **FR-008**: A Resolve dialog that moves from one finding to the next MUST stay inside the view it was opened from.
- **FR-009**: Every narrowed view MUST keep the single-finding action for each finding it shows, subject to the existing rules for Missing albums.
- **FR-010**: "Clear failed" MUST state the real number of records it removes and that the number can include records not listed; where that number is unknown it MUST be withheld.

**Confirmation of consequences**

- **FR-011**: Every bulk action, every single-finding fix that can write to files, and every action that sends work to an assistant MUST be preceded by a separate confirmation step that the collector has to activate explicitly. The one exception is retrying a request the collector already sent: it stays a single action whose label says that it sends to the assistant.
- **FR-012**: A confirmation MUST name its scope: the album for a single finding; for a cluster, the albums written to and how many lie outside the current view; for a bulk action, the check, "the whole library" and the number of findings.
- **FR-013**: A confirmation MUST name the file effects of the action for that check in plain language, covering every kind of change the action can make: tags, an embedded cover, a cover sidecar file, track numbers, renamed files, or "no files are changed" when only the catalog match is saved.
- **FR-014**: A confirmation MUST state, in its own text, whether work is sent to an assistant, and what is sent (the album and any typed hint). When nothing is sent it says so only if the action could otherwise send.
- **FR-015**: The fix dialog's explanation MUST be true for the hint as typed: an empty hint applies available corrections and sends the remainder; a typed hint sends a research request and changes no file now.
- **FR-016**: The labels of actions that apply changes MUST say that they apply them. A label that reads as a suggestion or a preview MUST NOT write to files.
- **FR-017**: Cancelling a confirmation MUST leave files, sidecars, catalog matches and research requests unchanged and MUST return focus to the control that opened it.
- **FR-018**: Where the scope, the file effects or the delegation of a shortcut cannot be determined, the shortcut MUST be withheld, with a short reason and a route to the album where the change can be reviewed.
- **FR-019**: The cover dialog MUST state, beside its apply action, that the cover is embedded in the album's files and written as the album's sidecar, replacing an existing cover.

**Typing and Enter**

- **FR-020**: Enter in a text field MUST NOT write to files, apply a correction or send work to an assistant. This covers the artist-sort value field, the hint field, the Library search field, the cover address field and the personal-tags picker.
- **FR-021**: A dialog's submit shortcut MUST lead to the confirmation step and never past it, MUST be ignored while a submission is already pending, and MUST be ignored while text is being composed with an input method.
- **FR-022**: The personal-tags picker MUST add a tag on Enter only when the collector has typed or highlighted a choice; Enter with nothing typed does nothing.
- **FR-023**: Searching and filtering MUST have no side effect beyond changing what is listed.

**Links**

- **FR-024**: The album title in every Review row MUST be a link reachable and operable by keyboard that opens the album with that finding in view. Returning from the album MUST restore focus to the same title.
- **FR-025**: A link to a finding MUST identify the finding, its check and its album, and opening it MUST show Review narrowed to that album and check with that finding highlighted and focused.
- **FR-026**: The album panel MUST replace its guessed "Bulk fix" link with a direct link to each finding it lists, and MUST NOT contain a link to a library-wide bulk action. Its check labels MUST keep the album when they link to Review.
- **FR-027**: A link that names an album no longer in the library, an unknown check, a finding that is no longer open, or a request that no longer exists MUST show a message naming what no longer exists, MUST offer no bulk action, and MUST offer a single reset that clears every filter. A link to a request that is in progress or finished is not stale: it opens Activity at that request, as today. A list that could not be loaded proves nothing: the view is then neither stale nor offered a bulk action, and says that the list is unavailable.
- **FR-028**: A stale link MUST NOT be silently treated as an empty list or as an unfiltered list.

**Failed-request rows**

- **FR-029**: Failed-request rows MUST show their error and hint in full by wrapping, with no text cut off or overlapping, from 720 × 480 upward and with enlarged text.
- **FR-030**: Every failed-request row and each of its actions MUST be reachable by keyboard in reading order with visible focus. A row that responds to a pointer MUST respond to the keyboard in the same way.
- **FR-031**: Opening a link to one request MUST scroll that row into view, highlight it, move focus to it and announce it.

**Preserved behaviour**

- **FR-032**: Actions on Missing albums stay unavailable, and bulk runs continue to skip them.
- **FR-033**: Lists and counts continue to refresh from the app's change events; no action refreshes them directly.
- **FR-034**: Every confirmation, withheld-action notice and stale-link message MUST be announced to assistive technology, operable by keyboard alone and show visible focus.
- **FR-035**: The current navigation (Library, Review, the album panel, Activity) is unchanged: no page is added, removed or renamed.
- **FR-036**: The single-finding fix dialog MUST have two steps: the hint, then a review step that states scope, file effects and delegation for the hint as typed. The collector can go back from the review step to edit the hint, and only the review step's action applies a correction or sends a request.
- **FR-037**: While a bulk run is in progress, a bulk confirmation MUST say so and MUST NOT offer to start another run.

### Key Entities

- **View scope**: what the Review list currently shows, made of the chosen check or kind, an optional album and an optional single finding or request. It decides which actions may be offered.
- **Action target**: the set of findings an action will really act on. An action is offered only when its target equals the view scope or lies wholly inside it.
- **Consequence statement**: what a confirmation says an action will do: the albums covered, the kinds of file change, and what is sent to an assistant. It is derived per check and per action, and from the hint for a single fix.
- **Finding link**: a reference to one finding, with its check and album, that Review can open, highlight and focus, or report as stale.
- **Stale link**: a link whose album, check, finding or request no longer exists.
- **Research request**: work sent to the collector's assistant for one album. Creating one is a consequence that must be confirmed.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Starting from three albums with missing covers and Review narrowed to one of them, no sequence of actions available on that screen changes the files, cover sidecars, catalog matches or research requests of the other two: zero differences before and after.
- **SC-002**: From any narrowed view, the number of library-wide requests sent is zero, across mouse and keyboard use of every control.
- **SC-003**: For every legacy action that writes files or sends work, the confirmation's stated albums, kinds of file change and delegation match what the action then does, in 100% of the audited actions.
- **SC-004**: In every text field reachable from Library, Review and the album panel, pressing Enter results in zero file writes and zero research requests.
- **SC-005**: Cancelling any confirmation leaves zero differences in files, sidecars, catalog matches and research requests.
- **SC-006**: Every stale link (removed album, unknown check, closed finding, expired request) shows a message and a reset; none shows a bulk action.
- **SC-007**: Every changed flow can be completed with the keyboard alone, with focus always visible, at 720 × 480 and at 1280 × 860, including with enlarged text.
- **SC-008**: A collector can tell from a confirmation alone, without opening another screen, how many albums an action covers and whether their files change.

## Assumptions

- "Narrowed" means any view other than a whole check: an album filter, a link to one finding or request, or a stale or empty result. The whole-check view is the only one whose list equals a bulk action's target.
- A bulk action for a subset of albums is not added here. The existing bulk request covers a whole check and cannot enforce a subset, so narrowed views withhold it. Preparing and approving batches is later work.
- "Notification" means the app's own in-app notices and the links they carry; the app sends no operating-system notifications today.
- The option to send unsettled albums to an assistant in the bulk confirmation keeps its current default (on when an assistant has been added). What changes is that the confirmation states the delegation in its text.
- Retrying a failed research request stays a single explicit action: the collector already sent that request, and the control is labelled as sending to the assistant.
- Settings forms that save on Enter (templates, keys, the library folder) are outside this feature: they change settings, not albums, and choosing the music folder is covered by later work.
- Ignoring a finding and undoing it stay as they are: they change no file and send no work.
- The file effects of each check's fix are fixed per check and known to the app: tags for out-of-sync tags; track numbers, and file names that follow them, for track gaps; an embedded cover and a sidecar for missing covers; a saved catalog match with no file change for unidentified albums; sort tags across a cluster for artist sort.
- A check whose open-finding count reaches the list's upper limit is treated as "cannot be stated exactly".
- Evidence is gathered with generated albums, an isolated configuration and offline answers. Behaviour that could not be verified in the running app is reported as unverified.

## Dependencies

- No earlier cleanup work is required. The feature starts from the current Review page, album panel, fix dialogs and bulk dialog.
- It relies on existing behaviour that is re-verified against the code before use: single-finding fixes, the whole-check bulk run, Missing-album protection, and refresh from change events.
