# Compare editions and preview exact changes

**Feature Branch**: `013-edition-compare-preview`
**Created**: 2026-12-23
**Status**: Draft
**Input**: Prompt 9 · Compare editions and preview exact changes

## Overview

An album was often released more than once: an original with eight tracks, a reissue with
ten, a remaster with other artwork. The catalog can say which work an album is and still
not know which of its editions is on the collector's disk. Today the collector meets that
uncertainty as a proposed correction to accept or leave, with no way to put two editions
side by side and no complete account of what accepting would do to the files.

This feature gives the collector two read-only things. The first is a comparison that
leads with the question "Which edition do you own?" and sets the candidate editions beside
what is on disk: dates, track counts, titles, durations, artwork and the gaps nobody can
explain. The second is a preview of exactly what choosing one would change: every old and
proposed value with where it came from, the effect on the catalog, the artwork, the FLAC
files and sidecars touched, and the paths before and after. Changes that depend on another
are shown as depending on it, and disappear with it.

Nothing is written while the collector compares and previews. No file, no confirmed match,
no approval and no request to an assistant changes. The collector can always leave. The
ways of confirming a change that exist today stay where they are; the new operation that
applies a preview, and approval of several albums at once, come in later features, which
reuse this preview.

## Clarifications

### Session 2026-12-23

Chosen without the collector present; each is the recommended or most defensible option.

- Q: The preview applies nothing. What does the collector do after looking at it? → A:
  They leave by "Done" or "Skip", or go on to one of the confirmations that already exist
  for that album, which stay separate and unchanged. The preview itself has no control
  that writes. A later feature adds "Apply these changes".
- Q: May comparing editions contact the catalog service? → A: Only when the collector asks,
  by an explicit "Look up editions". Opening the comparison shows what is already held.
  A lookup keeps what it observed (the editions it saw, their tracks and artwork) for as
  long as the app runs, so the comparison reopens without asking again, but it never
  records that the collector's album is one of them. After a restart nothing is held and
  the comparison offers the lookup again.
- Q: The collector picks an edition here, but nothing records that pick, and later
  automatic matching may prefer another edition. Is that in scope? → A: No. Recording the
  collector's edition so that nothing overrides it belongs with the later apply feature;
  this feature states the gap and leaves the stored match exactly as it finds it.
- Q: What does a selection in the preview outlive? → A: Nothing beyond the open
  comparison. The chosen edition and the ticked changes are not saved; closing and
  reopening starts from the stored state. Saving a selection belongs with the later apply.
- Q: When is a preview stale? → A: When, after it was derived, the album's files, tags,
  cover, path, stored match or held editions changed, or the album went Missing. A stale
  preview is marked, its values are not trusted, and "Refresh" derives it again. It is
  never refreshed silently while the collector is reading it, because rows would move
  under them.
- Q: What counts as evidence an edition is "unknown" on? → A: Any compared attribute the
  held observation does not have (no durations, no artwork, no date). It is shown as
  "Unknown", never as a match and never as a difference.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Which edition do you own? (Priority: P1)

A collector opens an album whose edition is uncertain and sees the candidate editions next
to their own files, so they can tell which one they have.

**Why this priority**: It is the question every later step depends on; a preview of the
wrong edition is a preview of the wrong changes.

**Independent Test**: With Night Drive on disk as eight tracks and two held editions (an
eight-track original and a ten-track reissue), open the comparison and read off, per
edition, date, track count, title and duration differences, artwork and gaps.

**Acceptance Scenarios**:

1. **Given** an album with more than one held edition, **When** the collector opens the
   comparison, **Then** it is headed "Which edition do you own?" and shows each edition
   beside the album on disk with its date, track count, titles, durations and artwork.
2. **Given** an edition with two tracks the disk does not have, **When** it is compared,
   **Then** those tracks are listed as not on disk, and the comparison says whether the
   disk looks like an incomplete copy of this edition or like another edition, and why.
3. **Given** an attribute the held observation lacks, **When** it is compared, **Then** it
   reads "Unknown" and counts neither for nor against the edition.
4. **Given** the comparison, **When** the collector does not want to decide, **Then**
   "Skip" leaves with nothing changed and the album still in Review.
5. **Given** an album whose match names only the work and not an edition, **When** the
   comparison opens, **Then** no edition is shown as the one owned.
6. **Given** no held editions, **When** the comparison opens, **Then** it says so and
   offers "Look up editions", an assistant's help where one is already available, and
   "Skip"; it contacts nobody by itself.

### User Story 2 - See exactly what would change (Priority: P1)

Having picked an edition, the collector sees every change that choosing it implies, before
anything is written.

**Why this priority**: Collectors refuse changes they cannot inspect; a truthful preview is
what makes any later approval safe.

**Independent Test**: Pick the reissue for Night Drive; the preview lists each tag with
old and proposed value and source, the catalog effect, the artwork, the files and sidecars
touched and each path before and after; files and database are identical before and after.

**Acceptance Scenarios**:

1. **Given** a chosen edition, **When** the preview is shown, **Then** each change gives
   the old value, the proposed value, where the proposed value comes from and how certain
   it is.
2. **Given** a change that replaces an existing value, renames a file or folder, or
   replaces artwork, **When** it is shown, **Then** it is marked as an overwrite, a rename
   or a replacement, with the path before and after.
3. **Given** changes that cannot be made separately (a track title that the file's new
   name is built from), **When** they are shown, **Then** they are presented as one choice
   and say why.
4. **Given** the preview, **When** it lists changes, **Then** verified suggestions,
   conflicts needing the collector, and things left out (with the reason) are three
   separate groups.
5. **Given** a proposed rename whose target already exists, **When** the preview is
   derived, **Then** the collision is shown on that row and the rename is in the conflicts.
6. **Given** artwork that cannot be fetched or is refused, **When** the preview is derived,
   **Then** the artwork row says it is unavailable and why, and the rest of the preview
   stands.
7. **Given** any amount of comparing and previewing, **When** the collector leaves,
   **Then** no file, sidecar, confirmed match, approval or assistant request has changed.

### User Story 3 - Changes that depend on each other (Priority: P1)

When the collector changes the edition or unticks a change, everything that depended on it
is worked out again, and they are told why something went.

**Why this priority**: A preview that keeps showing a cover for a match the collector just
declined is a false preview.

**Independent Test**: In the preview for Tides, untick the match; the cover that came from
it disappears with a sentence saying why; tick the match again and the cover is offered but
not ticked.

**Acceptance Scenarios**:

1. **Given** a preview for one edition, **When** the collector picks another, **Then**
   every change is derived again for it and no value from the first edition remains.
2. **Given** a change others depend on, **When** it is unticked, **Then** its dependents
   leave the preview and a line names what was removed and which change it needed.
3. **Given** dependents removed that way, **When** the prerequisite is ticked again,
   **Then** the dependents are offered again, unticked; nothing is added back silently.
4. **Given** a preview limited to some albums and kinds of change, **When** it is derived,
   **Then** it holds only those albums and kinds, and never grows on its own.

### User Story 4 - Bring your own evidence (Priority: P2)

The collector adds what they know: asks for a lookup, types a hint, or supplies artwork.

**Why this priority**: The collector often holds the sleeve; without a way in, the
comparison stops at what the catalog happened to return.

**Independent Test**: Type a catalog number as a hint and press Enter: nothing is sent.
Press "Look up editions": one lookup runs, the editions it finds join the comparison, and
the album's confirmed match is unchanged. Add a cover from a file: it appears in the
preview and no file on disk changes.

**Acceptance Scenarios**:

1. **Given** a typed hint, **When** the collector presses Enter or leaves the field,
   **Then** nothing is looked up or sent; only the explicit lookup uses the hint.
2. **Given** an explicit lookup, **When** it returns, **Then** the editions seen are added
   to the comparison and none is recorded as the album's match.
3. **Given** the app is offline, **When** a lookup is asked for, **Then** it says it
   cannot look up now and the held editions stay usable.
4. **Given** artwork from a file or a web address, **When** it is supplied, **Then** it is
   shown as a candidate with its source; an address that is not a public secure one is
   refused with the reason; nothing is written to the album.
5. **Given** an assistant is already connected and able to help, **When** the comparison
   offers its help, **Then** asking is a separate, named action that says what is sent;
   where no assistant is available, the offer is absent.

### User Story 5 - A stale preview says so (Priority: P2)

If the album changes while a preview is open, the preview stops claiming to be exact.

**Why this priority**: "Exact" is the promise; a preview derived before a rescan or another
change must not be read as current.

**Independent Test**: Open a preview, change a tag of the album by another route; the
preview is marked stale with "Refresh"; refreshing derives it again from the current state.

**Acceptance Scenarios**:

1. **Given** an open preview, **When** the album's files, tags, cover, path, stored match
   or held editions change, **Then** the preview is marked stale, says what to do, and is
   not replaced under the reader.
2. **Given** a stale preview, **When** the collector presses "Refresh", **Then** it is
   derived again and their edition choice is kept if that edition is still held.
3. **Given** an open preview, **When** the album goes Missing, **Then** the preview says
   the album's folder is not there and offers no changes.

### Edge Cases

- The disk has more tracks than any held edition: extra files are listed as not on any
  edition, and are never proposed for removal.
- Two held editions are indistinguishable on every compared attribute: the comparison says
  so instead of ranking them.
- Durations differ by a little on every track (another mastering or speed): shown as a
  difference of duration, not as different tracks.
- A multi-disc edition against a single folder, or against a set kept in several folders:
  the comparison counts tracks per disc and points to the existing disc-layout decision;
  it does not merge or convert anything.
- A research proposal from an assistant is waiting for the same album: it stays its own
  protected decision; the comparison may show that one exists and does not fold its values
  into the preview as if verified.
- The album is Missing: comparison of held editions is readable; no preview of file
  changes is offered.
- A proposed name differs from the current one only in case or in the form of accented
  letters: it is one file, shown as a rename and not as a collision.
- The same lookup asked twice quickly: one request, and the catalog's pacing is respected.
- Very long titles, 60-track editions, enlarged text and a 720 × 480 window: the
  comparison stays readable and operable by keyboard.

## Requirements *(mandatory)*

### Functional Requirements

**Comparing editions**

- **FR-001**: For an album with held editions, the system MUST show a comparison headed
  "Which edition do you own?" that sets each edition beside the album on disk.
- **FR-002**: The comparison MUST cover release date, track count, track titles, track
  durations, artwork and unexplained gaps (tracks of the edition not on disk, files on
  disk not on the edition).
- **FR-003**: Any compared attribute the held observation lacks MUST be shown as
  "Unknown" and MUST NOT count as agreement or disagreement.
- **FR-004**: The comparison MUST say, per edition, whether the disk looks like an
  incomplete copy of it or like a different edition, with the evidence for that reading,
  and MUST say when it cannot tell.
- **FR-005**: A match that identifies only the work MUST NOT be presented as identifying an
  edition.
- **FR-006**: The comparison MUST offer: comparing editions, an assistant's help where one
  is already available, and "Skip". "Skip" MUST change nothing.
- **FR-007**: Opening the comparison MUST show only what is already held and MUST NOT
  contact any outside service.

**Evidence the collector adds**

- **FR-008**: An explicit "Look up editions" MUST be the only thing that contacts the
  catalog service from this flow. It MAY keep what it observed. It MUST NOT record or
  change the album's confirmed match.
- **FR-009**: A typed hint MUST be used only by the explicit lookup. Typing, pressing Enter
  in the field or leaving it MUST NOT look anything up, apply anything or send work.
- **FR-010**: The collector MUST be able to supply artwork from a file or from a web
  address as a candidate for the preview. A web address MUST pass the existing rule for
  remote images. Supplied artwork MUST NOT be written to the album by this feature.
- **FR-011**: Lookups MUST respect the existing pacing, MUST say so when the app is
  offline, and MUST leave held editions usable when they fail.
- **FR-012**: Asking an assistant MUST remain a separate named action that states what is
  sent. This feature MUST NOT create, change or approve assistant work by itself.

**The preview**

- **FR-013**: For a chosen edition the system MUST derive a preview that lists every
  change choosing it implies: tag values, the catalog effect, artwork, the FLAC files and
  sidecars touched, and file and folder paths before and after.
- **FR-014**: Each change MUST show the old value, the proposed value, the source of the
  proposed value and its certainty.
- **FR-015**: Overwrites, renames and artwork replacements MUST be marked as such.
- **FR-016**: Changes that cannot be made separately MUST be presented as one choice with
  the reason.
- **FR-017**: The preview MUST separate verified suggestions, conflicts that need the
  collector, and exclusions with their reasons.
- **FR-018**: A rename whose target exists as another file MUST be shown as a collision.
  Whether two names are the same file MUST be decided by the filesystem, not by comparing
  spellings.
- **FR-019**: Artwork that cannot be obtained MUST be reported on its own row without
  failing the rest of the preview.
- **FR-020**: Deriving, re-deriving and leaving a preview MUST NOT change any file,
  sidecar, confirmed match, approval or assistant request.
- **FR-021**: The preview MUST contain no control that writes. The confirmations that exist
  today MUST remain available separately and unchanged.

**Dependencies and scope**

- **FR-022**: The preview MUST be limited to the albums and kinds of change it was asked
  for and MUST NOT add others.
- **FR-023**: Choosing another edition MUST derive every change again; no value from the
  previous edition may remain.
- **FR-024**: Unticking a change MUST remove the changes that depend on it and MUST name
  what was removed and which change it needed.
- **FR-025**: Ticking a prerequisite again MUST offer its dependents again unticked. The
  system MUST NOT add a removed change back without the collector's action.
- **FR-026**: The preview MUST be usable for one album now and MUST be the same
  description of changes a later approval of several albums will show.

**Staleness and presence**

- **FR-027**: A preview MUST be marked stale when the album's files, tags, cover, path,
  stored match or held editions change after it was derived, MUST explain how to refresh,
  and MUST NOT be replaced while it is being read.
- **FR-028**: "Refresh" MUST derive the preview again from the current state and keep the
  collector's edition choice when that edition is still held.
- **FR-029**: For a Missing album the system MUST NOT offer a preview of file changes.

**Boundaries kept**

- **FR-030**: Decisions about several albums at once (duplicate tracks, artist spellings,
  disc layouts) and research proposals awaiting review MUST stay their own decisions and
  MUST NOT be folded into this preview.
- **FR-031**: The flow MUST be operable by keyboard with visible focus, announce derived,
  stale and failed states to assistive technology, and stay usable with enlarged text at
  720 × 480 and 1280 × 860.

### Key Entities

- **Edition**: one release of a work as the catalog describes it: date, tracks with titles
  and durations, artwork; any of these may be unknown.
- **Held observation**: what the app has kept about an edition from an earlier lookup. It
  is evidence, never a decision.
- **Confirmed match**: the collector's (or an earlier accepted) decision that the album is
  a given work or edition. This feature reads it and never writes it.
- **Comparison**: the album on disk set beside each held edition, with a reading
  (incomplete copy, different edition, cannot tell) and its evidence.
- **Preview**: the list of changes choosing one edition implies, each with old value,
  proposed value, source, certainty, kind (overwrite, rename, replacement), group
  (verified, conflict, excluded) and what it depends on; and the moment and state it was
  derived from.
- **Selection**: the edition chosen and the changes ticked while a preview is open; not
  saved.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For Night Drive (eight tracks on disk; an eight-track original and a
  ten-track reissue held), a collector can say which edition they own, and name the two
  tracks the reissue adds, from the comparison alone.
- **SC-002**: After any sequence of opening, comparing, switching edition, ticking,
  unticking, refreshing and leaving, the album's files, sidecars, confirmed match,
  approvals and assistant requests are byte-for-byte and row-for-row what they were.
- **SC-003**: After switching edition, zero rows of the preview carry a value from the
  edition left.
- **SC-004**: Unticking the Tides match removes its dependent cover, with a stated reason,
  in the same step; ticking it again does not tick the cover.
- **SC-005**: An unavailable image, a rename collision and a track correction tied to a
  rename each appear in the preview as described, without hiding other rows.
- **SC-006**: Opening the comparison sends no request to any outside service; a lookup
  happens only on the explicit action, once per press.
- **SC-007**: A change made to the album by another route marks an open preview stale
  within two seconds, and never rewrites it without the collector pressing "Refresh".
- **SC-008**: Every control in the flow is reachable and operable by keyboard, with visible
  focus, at 720 × 480 and at 1280 × 860 with enlarged text.
- **SC-009**: A preview for one album is derived and shown within one second on the
  generated 10,000-album collection, when no artwork has to be fetched.

## Assumptions

- The app keeps no candidate editions today, only the accepted match. "Held editions" are
  what an explicit lookup in this feature observed, kept in memory while the app runs.
- The assistant's help is offered only through what already exists (a research request the
  collector starts); this feature adds no new way of delegating.
- Artwork from a file or address is held only for the open preview and discarded on
  leaving.
- The later apply feature will take the preview's description as its input; this feature
  fixes that description and not how it is applied.
- Acceptance uses generated albums and recorded catalog answers made for the tests; no
  live lookups are needed.
- The comparison is reached from the album's row in Review and from the album's detail
  view; navigation otherwise stays as it is.
