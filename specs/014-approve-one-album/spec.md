# Approve one album and recover interrupted changes

**Feature Branch**: `014-approve-one-album`
**Created**: 2026-12-24
**Status**: Draft
**Input**: Prompt 10 · Approve one album and recover interrupted changes

## Overview

The preview of spec 013 shows a collector exactly what choosing an edition would change on
one album, and writes nothing. This feature adds the other half: the collector approves the
changes they reviewed, and the app saves those changes and no others.

"Those changes and no others" is the whole promise. Between looking and approving, a file
can be replaced, a tag edited elsewhere, a naming template changed, the library switched or
a snapshot restored. A save that goes ahead anyway writes something the collector never
saw. So an approval names what was reviewed, the app checks it against the album as it is
now, and any difference stops the save before the first write.

A save takes time and can be interrupted: the app quits, the machine sleeps, a drive goes
away. Afterwards the collector must be able to see what was saved, what was not, and what
is unknown, and to carry on from there without writing anything twice and without writing
what they had unticked.

The feature also makes the collector's working style a lasting choice. **Assisted** is the
default: the app proposes and ticks the changes it trusts. **Manual** starts every preview
with nothing ticked and never offers to approve several albums at once.

The older desktop shortcuts that write to one album directly (apply corrections, set a
cover, fix file names) give way to the preview, so there is one place where an album's
changes are reviewed and approved.

## Clarifications

### Session 2026-12-24

The owner was not available; each question was settled with the most defensible answer and
is recorded here.

- Q: What does an approval bind to? → A: The album, the library it belongs to, the state
  of every file the save would touch (its identity and its content), the settings that
  shape the result (naming templates, numbering), the evidence the preview was built from,
  and the exact set of selected effects with their values. Any difference refuses the
  whole save.
- Q: The preview shows a small cover image. Which image is saved? → A: The full-size image
  of the same artwork, fetched when the collector approves. The preview says so. If it
  cannot be fetched, the cover is reported as failed and nothing depending on it is saved.
  An image the collector supplies themselves is saved as supplied.
- Q: Which older shortcuts move to the preview? → A: Every desktop control that writes one
  album's tags, cover, track file names or stored match without a preview of exact values:
  applying corrections from the stored match, setting a cover (from a file, a link or an
  edition), fixing track file names for one album, and the one-album quick fixes that write
  files. Listed under FR-026.
- Q: What stays separately authorized? → A: Duplicates, anything acting on several albums,
  moving or renaming an album's folder, multi-disc conversion, removal from the library,
  the collector's own tags, and every assistant decision.
- Q: Is the edition a collector approved protected from later automatic matching? → A:
  Yes. An approved match is marked as the collector's choice, and nothing replaces it
  without the collector's approval.
- Q: Does Manual change what an assistant may do? → A: No. Assistant permissions and
  decisions do not depend on the mode in either direction.
- Q: How long is a save's record kept? → A: An unresolved save stays until the collector
  resolves it. A resolved save stays in Activity for 90 days.
- Q: Can a save be undone from Activity? → A: Not in this feature. The record keeps what
  each file held before, so a later feature can offer it.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Approve exactly what was reviewed (Priority: P1)

A collector has picked an edition for Night Drive, read the preview, unticked the two
changes they disagree with, and approves. The app saves the ticked changes to that album
and nothing else, and tells them what happened to each.

**Why this priority**: It is the feature. Without it the preview is a report with no way
to act on it.

**Independent Test**: With a preview of five ticked and two unticked changes on a generated
album, approve; afterwards the album's files, cover file and catalog entry differ from
before in exactly the five ticked changes, and every other album is byte-for-byte unchanged.

**Acceptance Scenarios**:

1. **Given** a current preview with selected changes, **When** the collector approves,
   **Then** each selected change is saved, each unticked change is left alone, and the
   outcome lists every change with its result.
2. **Given** a preview, **When** the collector looks at the approval, **Then** the changes
   are grouped by what they affect: the catalog, tags in music files, file names, and files
   beside the music; and it says a catalog backup cannot undo changes to music files.
3. **Given** a save is running, **When** the collector closes the album panel, **Then** the
   save continues and its progress and result are in Activity.
4. **Given** a save is running or just approved, **When** the collector activates Approve
   again, by pointer or keyboard, **Then** no second save starts.
5. **Given** an album whose folder is Missing, **When** its preview is open, **Then**
   approval is unavailable and says why.
6. **Given** an approved edition, **When** a later lookup or automatic match would choose a
   different edition, **Then** the collector's choice stays.

---

### User Story 2 - A changed album stops the save (Priority: P1)

Between preview and approval something changed. The collector approves; the app notices,
saves nothing, says what changed and offers a fresh preview.

**Why this priority**: Saving stale effects is the failure this feature exists to prevent;
it is silent and it damages files.

**Independent Test**: Open a preview, then replace one track file with another at the same
path and approve: nothing is written, and the message names the changed file.

**Acceptance Scenarios**:

1. **Given** a preview, **When** a file it would touch is replaced by a different file at
   the same path, **Then** approval is refused and nothing is written.
2. **Given** a preview, **When** a tag of the album is edited by another route, a naming
   template is changed, or a cover appears in the folder, **Then** approval is refused and
   nothing is written.
3. **Given** a preview, **When** the library is switched or a snapshot is restored,
   **Then** approval is refused and nothing is written.
4. **Given** a refused approval, **When** the collector asks for a fresh preview, **Then**
   it is derived from the album as it is now and their earlier ticks are not carried over
   silently onto changes whose values differ.

---

### User Story 3 - An interrupted save can be understood and finished (Priority: P1)

The app stops in the middle of a save. On the next start the collector sees that Night
Drive's save did not finish, what was saved, what was not, and what could not be checked,
and can save the rest.

**Why this priority**: Without it a crash leaves an album half-changed with no account of
which half, and a retry may write changes twice or write what was declined.

**Independent Test**: Stop the app after the first track of a twelve-track save. Start it
again: the album shows an unfinished save with one change confirmed and the rest not saved;
a fresh preview offers only the rest, and never the changes that were unticked.

**Acceptance Scenarios**:

1. **Given** a save interrupted after one track, **When** the app starts, **Then** the save
   is listed as unfinished and each change is marked confirmed, not saved, or unverified
   from what the files hold now.
2. **Given** a save interrupted after the cover file beside the music was written, **When**
   the app starts, **Then** that file is recognised as saved and is not written again.
3. **Given** an unfinished save, **When** the collector opens the album's preview, **Then**
   the uncertain outcomes are reconciled first, and only then is a fresh preview of the
   outstanding changes offered.
4. **Given** a fresh preview after an interruption, **When** it is shown, **Then** it
   contains none of the changes already saved and none the collector had unticked as
   selected.
5. **Given** an interruption half-way through renaming files, **When** the app starts,
   **Then** no track is lost from the album: every file is found under its old or its new
   name.
6. **Given** an unfinished save, **When** a scan runs, **Then** the album is left as it is
   until the save is resolved.

---

### User Story 4 - The same request twice gives the same answer (Priority: P2)

A request to save is sent, and the answer is lost (the window reloads, the connection
drops). The same request arrives again. The collector gets the first outcome; nothing is
written a second time.

**Why this priority**: Retries happen without anyone choosing them; they must be harmless.

**Independent Test**: Send one approval twice: the second answer equals the first and no
file's content or modification time changes between them. Send the same request identity
with a different selection: it is refused.

**Acceptance Scenarios**:

1. **Given** a finished save, **When** the identical request is sent again, **Then** the
   recorded outcome is returned and nothing is written.
2. **Given** a running save, **When** the identical request is sent again, **Then** it
   reports the running save and starts no other.
3. **Given** a request identity already used, **When** a request with that identity and
   different content arrives, **Then** it is refused and nothing is written.

---

### User Story 5 - Manual is a lasting choice (Priority: P2)

A collector who wants to decide everything themselves picks Manual in Settings. From then
on, and after a restart, every preview opens with nothing ticked and no control offers to
approve several albums at once.

**Why this priority**: Collectors differ in how much they trust proposals; the app must
remember which kind it is working for.

**Independent Test**: Choose Manual, restart: previews open unticked, and the controls that
act on several albums at once are absent and refused if requested anyway.

**Acceptance Scenarios**:

1. **Given** a new library or an upgraded one, **When** the app starts, **Then** the mode
   is Assisted.
2. **Given** Manual, **When** a preview opens, **Then** no change is ticked.
3. **Given** Manual, **When** the collector looks for a way to approve or fix several
   albums at once, **Then** none is offered, and a request for one is refused.
4. **Given** selections not yet submitted, **When** the mode is switched, **Then** those
   selections are cleared, queued work is kept, and no permission is granted or removed.
5. **Given** Settings, **When** the collector reads the modes, **Then** an automatic mode
   is shown as not available yet and cannot be chosen.
6. **Given** either mode, **When** an assistant asks for permission or a decision, **Then**
   it is handled exactly as before.

---

### User Story 6 - Activity tells what happened (Priority: P2)

The collector opens Activity and sees each album save: running, confirmed, partly saved,
failed, skipped or unverified, with the changes behind each.

**Why this priority**: A save that continues after the panel closes needs a place where its
result can be found.

**Independent Test**: Run a save in which one file cannot be written: Activity lists the
save as partly saved, the failed change with its reason, and the others as confirmed.

**Acceptance Scenarios**:

1. **Given** a finished save, **When** Activity is opened, **Then** it lists the album, the
   time, and a result for every change.
2. **Given** a save where some changes failed, **When** it is listed, **Then** it reads as
   partly saved and offers a fresh preview of what is outstanding.
3. **Given** a save whose result changes, **When** Activity is open, **Then** the list
   updates and the change is announced to assistive technology.
4. **Given** the app is restarted, **When** Activity is opened, **Then** earlier saves are
   still listed.

---

### User Story 7 - One place to change an album (Priority: P3)

The older controls that changed one album's tags, cover or file names directly now open the
preview for that album, with the change they stood for already proposed.

**Why this priority**: Two routes to the same write, one checked and one not, undo the
promise of the first.

**Independent Test**: From an album with proposed corrections, a missing cover and a file
name that does not match its template, each old control leads to the preview; none of them
writes on its own.

**Acceptance Scenarios**:

1. **Given** proposed corrections on an album, **When** the collector goes to apply them,
   **Then** the preview opens with those corrections listed, and nothing is written until
   approval.
2. **Given** a cover the collector supplies from a file or a link, **When** they choose it,
   **Then** it appears in the preview as a cover change and is saved only on approval.
3. **Given** track file names that differ from the template, **When** the collector goes to
   fix them, **Then** the preview lists each old and new name.
4. **Given** any of these routes, **When** it is used with a request made directly to the
   app, **Then** the direct write for a migrated flow is no longer available.

### Edge Cases

- The collector approves with nothing ticked: there is nothing to save, and no save is
  recorded.
- A selected change's prerequisite is unticked: the selection is refused as inconsistent,
  as the preview already prevents.
- A file cannot be written (read-only, in use): that change fails, independent changes
  continue, changes that depend on it are skipped, and the save reads as partly saved.
- A new file name already belongs to another file, by the filesystem's own answer and not
  by comparing spellings: the rename fails and the track keeps its old name.
- The cover image cannot be fetched at approval, or is not a public image: the cover change
  fails; tags and names are still saved if they do not depend on it.
- The app is offline: changes that need nothing from the network are saved; a cover that
  must be fetched fails with that reason.
- The drive goes away during a save: remaining changes fail; on return the save is
  reconciled like an interrupted one.
- The album is renamed, merged or removed by another route while its preview is open:
  approval is refused.
- A snapshot is restored after an interrupted save: the files still hold whatever was
  written, so the unfinished save is still found and reconciled against the files.
- The library is switched while a save is unfinished: the save is kept, shown as belonging
  to the other library, and nothing is reconciled or written until that library is current.
- A file was changed by something else after an interruption, so it matches neither its
  earlier nor its intended state: it is unverified, never overwritten on its own, and a
  fresh preview shows its present values.
- Two windows or two requests approve different selections for one album at once: one save
  runs; the other is refused.
- A scan, a multi-disc conversion or an assistant's change is working on the album: the
  approval waits or is refused with that reason; they never interleave on one album.
- The mode is switched while a save is running: the save finishes as approved.
- A preview held from before a restart: it cannot be approved; a fresh one is required.

## Requirements *(mandatory)*

### Functional Requirements

**Approving**

- **FR-001**: The preview MUST offer approval of the selected changes for the one album it
  shows, and only when the preview is current, at least one change is selected, and the
  album is present.
- **FR-002**: Before approval the collector MUST see the selected changes grouped by what
  they affect: catalog entries, tags written into music files, file names, and files beside
  the music; with a count for each group.
- **FR-003**: The approval MUST state that a catalog backup cannot undo changes to music
  files.
- **FR-004**: Approval MUST require a deliberate activation of its own control; typing,
  pressing Enter in a field, selecting an edition or ticking a change MUST NOT approve.
- **FR-005**: An approval MUST save exactly the selected changes with the values shown, to
  exactly the files shown. A file or field the preview did not list MUST NOT be written.
- **FR-006**: The preview and the save MUST agree on what counts as a difference, so a
  value shown as unchanged is never rewritten.
- **FR-007**: A cover taken from an edition MUST be saved from the full-size image of the
  artwork shown, and the preview MUST say that the image is fetched on approval. A cover
  the collector supplied MUST be saved as supplied.
- **FR-008**: Approving an edition MUST store it as the album's match and mark it as the
  collector's choice. No automatic match, lookup or fix may replace a collector's choice.

**Checking before writing**

- **FR-009**: An approval MUST be bound to: the album; the library it was previewed in; the
  identity and content of every file it would touch; the settings that shape the result;
  the evidence the preview was derived from; and the selected changes with their values.
- **FR-010**: Before the first write the app MUST derive the changes again from the present
  state and compare them with the approval. On any difference it MUST write nothing and say
  which kind of thing changed.
- **FR-011**: A file replaced by a different file at the same path MUST be detected even
  when its name, size and time are unchanged.
- **FR-012**: A switch of library or a restore of a snapshot MUST invalidate every preview
  made before it.
- **FR-013**: An approval for a Missing album MUST be refused.
- **FR-014**: Immediately before each file is written, the app MUST confirm that file is
  still the one checked; if not, that change fails and the file is left alone.

**One save at a time, and retries**

- **FR-015**: At most one save, or other operation that writes an album's files, may run on
  an album at a time. A second MUST be refused or wait, never interleave.
- **FR-016**: Every approval MUST carry an identity chosen when the collector approves. The
  same identity with the same content MUST return the first outcome without writing. The
  same identity with different content MUST be refused.
- **FR-017**: The approval control MUST prevent a second submission while one is pending.

**Recording and recovering**

- **FR-018**: Before the first write, the app MUST record durably what the save will do:
  the album, the library, each change, what each file held before and what it is to hold
  after.
- **FR-019**: After each change the record MUST say what happened to it, so that a stop at
  any moment leaves at most one change in doubt.
- **FR-020**: Each change MUST end as one of: **confirmed** (the file was read back and
  holds the intended value), **skipped** (not attempted because something it depends on did
  not succeed), **failed** (attempted and not saved, with a reason), or **unverified** (the
  result could not be established). A save with a mixture reads as **partly saved**.
- **FR-021**: On start, and when an album with an unfinished save is opened, the app MUST
  reconcile every change in doubt by reading the files: holding the intended value is
  confirmed; holding the earlier value is not saved; anything else is unverified.
- **FR-022**: Reconciling MUST NOT write to music files, except to complete or reverse a
  file rename that was caught half-way so that no track is lost.
- **FR-023**: While an album has an unfinished save, the app MUST NOT offer a fresh preview
  for it until the changes in doubt are reconciled.
- **FR-024**: A preview offered after a partial or interrupted save MUST contain only the
  outstanding changes; changes the collector unticked MUST NOT come back selected.
- **FR-025**: A scan MUST leave an album with an unfinished save as it is: no refresh, not
  marked Missing, no new entry for its files.

**The older shortcuts**

- **FR-026**: These one-album controls MUST open the preview and MUST NOT write by
  themselves: applying corrections from the stored match; setting a cover from a file, a
  link or an edition; fixing track file names; and the one-album quick fixes that write
  tags, covers or numbering.
- **FR-027**: The preview MUST accept, besides a chosen edition, the corrections proposed
  for the stored match, a cover the collector supplies, and file names derived from the
  naming template, each as changes with exact old and new values.
- **FR-028**: The direct write of a migrated flow MUST be withdrawn from the desktop, so it
  cannot be reached by another route. Flows that stay separate (duplicates, several albums,
  folder moves, multi-disc conversion, removal, the collector's own tags, assistant
  decisions) MUST keep their own authorization unchanged.
- **FR-029**: A lookup the collector asks for keeps its present behaviour, except that it
  MUST NOT replace a match marked as the collector's choice. Whether a lookup should stop
  storing a match altogether is left to a follow-up.

**The mode**

- **FR-030**: The app MUST keep one cleanup mode, Assisted or Manual, across restarts. New
  and upgraded libraries start in Assisted.
- **FR-031**: In Manual every preview MUST open with no change selected.
- **FR-032**: In Manual no control may offer approval or fixing of several albums at once,
  and a request for one MUST be refused where it is carried out, not only hidden.
- **FR-033**: Switching mode MUST clear selections not yet submitted, MUST keep queued and
  running work, and MUST NOT grant or remove any permission.
- **FR-034**: An automatic mode MUST be shown as unavailable and MUST NOT be selectable or
  accepted as a stored value.
- **FR-035**: Assistant permissions and decisions MUST behave identically in both modes.

**Activity**

- **FR-036**: Activity MUST list album saves, each with its album, time, overall result and
  the result of every change, and MUST keep them across restarts.
- **FR-037**: A save MUST continue when the album panel or the preview is closed.
- **FR-038**: Changes in a save's state MUST reach Activity and the album without a manual
  refresh and MUST be announced to assistive technology.
- **FR-039**: A resolved save MUST stay listed for 90 days; an unresolved one until the
  collector resolves it.

**Boundaries kept**

- **FR-040**: Every new action MUST be an operation behind the application's operations
  boundary, with file writes through the existing file services and events published where
  the change happens.
- **FR-041**: Whether two paths are the same file MUST be decided by the filesystem, and
  names recorded after a rename MUST be the ones the filesystem lists.
- **FR-042**: The feature covers one album per approval. Nothing is written automatically.
- **FR-043**: If stored data changes shape, upgrading from the previous version, backup and
  restore MUST be tested, and the upgrade MUST keep a copy of the database first.
- **FR-044**: Cover images MUST come only from public secure addresses, by the existing
  rule, and MUST be normalised as covers are today.

### Key Entities

- **Approval**: The collector's request to save: its identity, the album and library, the
  selected changes with their values, and what the preview was derived from.
- **Album save**: The durable account of one approval: each change, what the file held
  before, what it is to hold, and the outcome of each; its overall state (running,
  confirmed, partly saved, failed, unfinished).
- **Change outcome**: confirmed, skipped, failed or unverified, with a reason where there
  is one.
- **Effect group**: catalog, tags in music files, file names, files beside the music.
- **Cleanup mode**: Assisted or Manual; automatic reserved and unavailable.
- **Collector's choice**: The mark on an album's match saying the collector approved it.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: After an approval, the album differs from before in exactly the selected
  changes, and every other album's files and catalog entries are unchanged, in 100% of
  tested selections.
- **SC-002**: For each of these changes made between preview and approval, the save is
  refused and no file is modified: a file replaced at the same path, an edited tag, a
  changed template, a new cover in the folder, a library switch, a snapshot restore.
- **SC-003**: An identical request sent twice yields the same outcome and leaves every
  file's content and modification time unchanged by the second; a changed request under the
  same identity is refused, every time.
- **SC-004**: After a stop following the first track, and after a stop following the cover
  file, the next start accounts for 100% of the save's changes as confirmed, not saved or
  unverified, and no track of the album is missing.
- **SC-005**: A retry after an interruption writes none of the already saved changes and
  none of the unticked ones.
- **SC-006**: In Manual, 0 changes are selected when a preview opens and 0 controls offer a
  several-album approval; the choice survives a restart.
- **SC-007**: Every album save of the last 90 days can be found in Activity with a result
  for each of its changes.
- **SC-008**: No desktop control writes one album's tags, cover, track file names or match
  without passing through the preview's approval, for the flows listed in FR-026.
- **SC-009**: Approval, its outcome and Activity are fully usable by keyboard, with visible
  focus and announced status, at 720 × 480 and 1280 × 860 with enlarged text.
- **SC-010**: Approving a twelve-track album's tag changes gives its first visible progress
  within one second and finishes within ten seconds on a local disk.

## Assumptions

- Spec 013's preview, its change list with dependencies, and its staleness mark are the
  starting point; its rule that the preview has no control that writes is replaced by this
  feature's approval, and its "nothing is written by looking" guarantee stays for every
  step before approval.
- Held editions are still kept only while the app runs (issue #446), so recovery works from
  the save's own record and never from re-deriving the earlier preview.
- Undo of a desktop save, saving several albums, and the automatic mode are later work.
- Fetching the full-size cover at approval is a live request the collector asked for by
  approving; tests use recorded answers and the app's offline mode.
- "Upgraded libraries start in Assisted" means the mode is absent from older data and reads
  as Assisted; nothing is rewritten on upgrade for it.
- Remembering the collector's choice of edition closes issue #445.
