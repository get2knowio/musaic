# Feature Specification: Intelligent automation for verified catalog matches

**Feature Branch**: `020-intelligent-automation`
**Created**: 2026-12-26
**Status**: Draft
**Input**: Prompt 16 · Enable Intelligent automation for verified catalog matches

## Summary

Musaic gains a third cleanup mode, **Intelligent automation**, beside Assisted (still the
default) and Manual. It starts with one deliberately narrow rule: when the evidence
supports exactly one specific release for an album, Musaic records that release as the
album's confirmed match in the catalog, by itself. It writes no file. Choosing the mode
does nothing until the collector has read a preview of the rule and activated it for the
library; from then on the rule runs after each scan started in the desktop app that
commits. Running it over albums already in the library is a separate, scoped approval.
Every automated decision is listed in Activity with its rule, time, evidence, album and
outcome, and the collector can pause at any moment.

## Clarifications

### Session 2026-12-26

The collector was not available; each question was settled with the most defensible
option, and the reasons are given.

- Q: What exactly counts as "one specific release supported by consistent artist, title,
  track count, order and durations"? → A: After a complete look at every release of the album's
  observed release group and of every group the name search finds whose artist and title
  agree (if the search has more such groups than it lists, the evidence is incomplete),
  exactly one release fits, where a fit means: the album artist
  and the album title agree with the files' own tags; the release has as many tracks as
  the album has files, disc by disc; every file is paired with one track in the same
  order; every paired track's title agrees; and every track has a known duration within
  the tolerance already used when editions are compared. A release that fits less
  strictly is not a fit. If two or more releases fit (for example two pressings with the
  same tracklist), none is confirmed and the album goes to Review. Reason: the prompt
  asks for "exactly one specific release" and lists "two plausible editions" as a case
  that must not change the catalog.
- Q: What makes the evidence incomplete? → A: Any of: the list of releases was cut short;
  a release's tracklist or a duration is unknown; a file's duration or number cannot be
  read; the lookup failed or the app is offline; a fingerprint or tag needed for the
  comparison is missing; the files name more discs than their folder holds. A release already ruled out by known facts (for example a
  different track count) does not make the evidence incomplete. Incomplete evidence never
  confirms. Reason: stated in the prompt.
- Q: What may never count as confirmation? → A: A stored release group, a stored release
  id written by an ordinary lookup, a match score of any height, an assistant's proposal
  or suggestion, a release named in a research request, or a release held from an earlier
  comparison that is no longer current. Only a fresh evaluation by the rule counts.
- Q: Which prior decisions keep the rule away from an album? → A: A match the collector
  chose; any rejected match ("wrong match") on the album; a discarded or declined
  suggestion about the album's identity, for as long as its record is kept (clearing
  finished research removes it); an ignored finding about its match; an
  unresolved research request or a suggestion awaiting approval for the album. Such an
  album is left exactly as it is and listed as excluded with its reason.
- Q: How is a confirmed release kept apart from an observed release group? → A: The
  catalog records, for each confirmed release, who confirmed it (the collector or a named
  rule), when, and from which evidence. A lookup's observation of a group or a release
  never carries that record. If the app cannot tell the two apart for an album (for
  example in a database written before this feature where a match is marked chosen with
  no record), the match counts as the collector's own and the rule leaves it alone.
- Q: Does a rule's confirmation rank with the collector's choice? → A: No. The collector
  can replace or reject it like any match, and a later choice by the collector always
  wins. The rule never replaces a confirmation, its own included: if the evidence later
  points elsewhere, the album goes to Review.
- Q: Where does consent live and when does it lapse? → A: Activation is per library and is
  kept outside the database, so a restored database never brings consent back. It lapses,
  and stays lapsed until the collector activates again, when the database is restored,
  the library folder changes, or the cleanup mode is changed away from Intelligent
  automation. Pausing is separate from lapsing: a pause is lifted by the collector with
  one action; a lapse needs the preview and activation again.
- Q: Does activation need the network? → A: The rule needs MusicBrainz lookups for each
  album it evaluates; it uses no fingerprint and no AcoustID request. The preview says
  so plainly. Offline, the rule evaluates nothing and waits; it never confirms from
  memory.
- Q: How do the rule and automatic research after scans (spec 019) relate? → A: They are
  independent choices: either can be on without the other, and neither turns the other
  on. When both apply to a scan, the rule finishes first, and research is asked only
  about the questions that remain. A confirmation must not cause a question that was
  already asked to be asked again.
- Q: What does "Run now" cover? → A: A scope the collector names (the whole library, the
  albums a scan found new, or the albums selected in Review). Musaic first evaluates the
  scope and shows the albums the rule would confirm and those it would not, with reasons.
  Nothing changes until the collector approves that list, and each album is checked again
  just before its confirmation.
- Q: What happens to a scan that completes while the rule is paused? → A: It is recorded
  as skipped, as research after scans does for a paused preference; resuming does not go
  back to it, and Run now can cover its albums. A run already under way when the pause
  arrives stops before its next album and continues on resume.
- Q: Can an automated confirmation be withdrawn? → A: With the means that exist: the
  collector can choose another match or reject the match. Activity links each decision to
  its album. A one-step withdrawal that leaves no rejection behind is left for later.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Choose the mode and activate it knowingly (Priority: P1)

The collector opens Settings → Cleanup, sees Assisted, Manual and Intelligent
automation, and chooses the third. Nothing happens yet. Musaic shows the rule: which
albums are eligible, which are excluded and why, when the rule runs, what it changes in
the catalog, what it never changes, that catalog services are queried without a button
press, and what stops it. Only after the collector activates it for this library does the
rule apply, and only to scans that complete afterwards.

**Why this priority**: Nothing automatic may happen without informed, explicit consent.

**Independent Test**: Choose the mode and stop: no album changes, no lookup is made, at
once or after a scan. Activate: still no album changes at once; a later scan with a
uniquely evidenced new album confirms it.

**Acceptance Scenarios**:

1. **Given** a new installation, **When** the collector opens cleanup settings, **Then**
   Assisted is selected and all three modes can be chosen.
2. **Given** the collector chooses Intelligent automation, **When** they do not activate
   the rule, **Then** the app behaves as in Assisted, and a scan confirms nothing.
3. **Given** the preview is open, **When** the collector reads it, **Then** it names the
   rule, the eligible albums and the exclusions with counts for this library, the timing,
   the catalog effect, the list of things never done, the lookups made and the conditions
   that stop the rule.
4. **Given** the collector activates the rule, **When** activation completes, **Then** no
   album is evaluated or changed until a later scan started in the desktop app commits.
5. **Given** a text field or a search has focus, **When** the collector presses Enter,
   **Then** nothing is activated; activation needs its own named control.

---

### User Story 2 - Only the verified case changes the catalog (Priority: P1)

After an activated scan, Musaic evaluates the scan's new albums. An album with exactly
one fitting release gets that release recorded as confirmed. Every other album is left
unchanged and routed to Review as before.

**Why this priority**: This is the rule; a wrong confirmation is the harm to avoid.

**Independent Test**: Scan six new albums: a unique release; two plausible editions;
missing durations; a rejected release; a release group known but no release evidenced; a
folder that goes missing. Only the first album's catalog entry changes. Every music and
artwork file is byte-for-byte unchanged.

**Acceptance Scenarios**:

1. **Given** an album whose evidence fits exactly one release, **When** the rule runs,
   **Then** that release is recorded as confirmed by the rule, with time and evidence.
2. **Given** two releases fit equally, **When** the rule runs, **Then** nothing is
   confirmed and the album is in Review.
3. **Given** a track duration is unknown, **When** the rule runs, **Then** nothing is
   confirmed and the reason "evidence incomplete" is recorded.
4. **Given** the collector rejected the release's group earlier, **When** the rule runs,
   **Then** nothing is confirmed and the rejection stands.
5. **Given** only a release group is stored, with a high score, **When** the rule cannot
   evidence one release, **Then** nothing is confirmed.
6. **Given** the album's folder is missing, **When** the rule runs, **Then** the album is
   skipped.
7. **Given** any outcome, **When** files are compared before and after, **Then** no music
   file, artwork file, folder or file name has changed.
8. **Given** the collector already chose a match, **When** the rule runs, **Then** the
   album is not evaluated and the choice is unchanged.

---

### User Story 3 - Pause, stop and lapse (Priority: P1)

The collector can pause the rule at any time; the item in progress finishes or is
abandoned without effect, and the next item does not start. Changing the mode, restoring
the database or changing the library folder ends consent, and the rule does nothing until
activated again.

**Why this priority**: The collector must stay in control of anything unattended.

**Independent Test**: Start a run over several albums, pause after the first; no further
album changes. Resume; the rest are handled once. Restore a backup; the rule is inactive
and says why. Report the same scan completion twice; nothing is confirmed twice.

**Acceptance Scenarios**:

1. **Given** a run is under way, **When** the collector pauses, **Then** no later album
   is confirmed, and Activity shows the run as paused with what was done.
2. **Given** a pause, **When** the collector resumes, **Then** remaining albums are
   evaluated once each and none already decided is decided again.
3. **Given** the mode is changed to Assisted or Manual during a run, **When** the next
   album would start, **Then** it does not, and consent has lapsed.
4. **Given** a database restore or a change of library folder, **When** the app next
   looks, **Then** consent has lapsed and the settings page says what happened and that
   activation is needed again.
5. **Given** the app is closed during a run, **When** it starts again, **Then** the run
   continues from stored state without repeating a decision, if consent still holds.
6. **Given** a scan completion is reported twice, **When** the rule looks, **Then** it is
   one scan and one run.
7. **Given** the rule is paused, **When** a scan commits, **Then** it is recorded as
   skipped because of the pause; resuming does not go back to it, and Run now can cover
   its albums.
8. **Given** an album's files, tags or stored match changed between evaluation and
   effect, **When** the effect would happen, **Then** it does not, and the album is
   evaluated again or left for Review.

---

### User Story 4 - Inspect every automated decision (Priority: P2)

Activity lists each run and, within it, each album with the rule, the time, the evidence
in plain words, and the outcome (confirmed, or not confirmed with the reason).

**Why this priority**: Trust in the rule depends on being able to check it afterwards.

**Independent Test**: After the six-album scan, Activity shows one run with one confirmed
album and five not confirmed, each with its reason, and each row opens its album.

**Acceptance Scenarios**:

1. **Given** a finished run, **When** the collector opens Activity, **Then** the run
   shows the rule's name, when it ran, and counts by outcome.
2. **Given** a run's details, **When** a row is read, **Then** it names the album, the
   release confirmed (title, date, country, label where known), what agreed (artist,
   title, track count, order, durations), and the outcome.
3. **Given** a row, **When** it is activated by keyboard or pointer, **Then** the album
   opens.
4. **Given** a screen reader, **When** a run ends or pauses, **Then** one status
   announcement says so; refreshing does not repeat it.

---

### User Story 5 - Run now, for a scope the collector approves (Priority: P2)

With the rule activated, the collector can ask Musaic to evaluate albums already in the
library. Musaic evaluates the named scope, shows what it would confirm and what it would
not, and waits. Only approval of that list changes anything.

**Why this priority**: Useful for an existing library, but not needed for the rule to be
safe and valuable on new albums.

**Independent Test**: Ask for Run now over the library; cancel at the list: nothing
changed. Ask again and approve: only the listed albums that still qualify are confirmed.

**Acceptance Scenarios**:

1. **Given** the rule is not activated, **When** the collector looks for Run now,
   **Then** it is not offered.
2. **Given** an evaluated scope, **When** the list is shown, **Then** it names each album
   to confirm with its release, and the albums left out with reasons, and the totals.
3. **Given** the list, **When** the collector cancels or closes it, **Then** nothing has
   changed.
4. **Given** approval, **When** an album changed since evaluation, **Then** it is not
   confirmed and is reported as changed.
5. **Given** Manual mode or Assisted mode, **When** the collector looks for Run now,
   **Then** it is not offered.

---

### User Story 6 - Independent of automatic research (Priority: P2)

Automatic research after scans can be on or off in any mode. When both it and the rule
apply to a scan, the rule goes first and research is asked only about what remains.

**Independent Test**: Run the six-album scan in each of the three modes with automatic
research off and on (six runs). The catalog changes only in Intelligent automation, in
the same way with research on or off; with research on, no request concerns a question
the rule settled, and no question is asked twice.

**Acceptance Scenarios**:

1. **Given** research after scans is on and the rule is not activated, **When** a scan
   completes, **Then** research behaves exactly as before this feature.
2. **Given** both are on, **When** a scan completes, **Then** the rule's decisions are
   finished before any request is queued, and no request asks to identify an album the
   rule confirmed.
3. **Given** the rule is paused or its consent has lapsed, **When** a scan completes,
   **Then** research is not held back by it.
4. **Given** the rule is activated and research is off, **When** a scan completes,
   **Then** the rule runs and no request is queued.

### Edge Cases

- The app is offline: the rule evaluates nothing, confirms nothing and waits; research
  after scans is not held back for longer than its own waiting rules allow.
- The library folder is absent (an unmounted drive): the rule waits.
- An album is held by an unfinished save or a multi-disc conversion: it is looked at
  last; if it is still held, it is recorded as excluded, and Run now can cover it later.
- An album is renamed, merged or removed between the scan and the rule: a renamed album
  is evaluated under its new identity; a merged or removed one is recorded as gone.
- A multi-disc set kept in several folders: each folder alone has fewer tracks than the
  release, so the set does not fit. Another release may hold one of its discs alone; where
  the files name more discs than their folder holds, the evidence is incomplete, so that
  one is not confirmed either.
- A scan started by an assistant, or a scan that committed before activation: never
  evaluated by the after-scan rule.
- A database from before this feature with matches marked chosen: they count as the
  collector's own.
- Catalog lookups keep failing for an album: after a small number of tries it is recorded
  as "could not be evaluated" and the run ends without it.
- The consent record cannot be read: the rule is inactive and the settings page says so.
- The same release is found through two candidate groups: it is one release.
- Text is enlarged or the window is 720 × 480: the preview, the list and Activity remain
  readable and operable by keyboard with visible focus.

## Requirements *(mandatory)*

### Functional Requirements

**Mode and consent**

- **FR-001**: Cleanup settings MUST offer three modes: Assisted (default), Manual and
  Intelligent automation. This replaces the earlier requirement that an automatic mode
  cannot be selected or stored.
- **FR-002**: Choosing Intelligent automation alone MUST change no behaviour beyond what
  Assisted does. In particular it makes no lookup and confirms nothing.
- **FR-003**: Before activation Musaic MUST show a preview of the rule naming: eligible
  albums and exclusions with counts for the current library, timing, the catalog effect,
  what is never done, the catalog services queried without a button press, and the
  conditions that stop it. Building the preview MUST make no lookup and change nothing.
- **FR-004**: Activation MUST be an explicit action distinct from choosing the mode, MUST
  apply to the current library only, and MUST apply only to scans started in the desktop
  app that complete after it.
- **FR-005**: Activation MUST NOT evaluate or change any album at once.
- **FR-006**: Consent MUST lapse, and stay lapsed until the collector activates again
  after seeing the preview, when the database is restored, the library folder changes or
  the mode is changed away from Intelligent automation. A restored database MUST NOT
  bring consent back.
- **FR-007**: The collector MUST be able to pause and resume the rule with one action
  each, from settings and from Activity. A pause MUST survive a restart.
- **FR-008**: Reading the rule's status MUST change nothing.
- **FR-009**: Assistants MUST gain no permission from any mode; nothing an assistant
  proposes is accepted automatically.

**The rule**

- **FR-010**: The rule MUST confirm a release only when a complete, current evaluation
  (of the groups named in Clarifications) finds exactly one release that fits: agreeing album artist
  and title, equal track counts per disc, every file paired in order, agreeing track
  titles and every duration known and within tolerance.
- **FR-011**: Incomplete evidence, a failed lookup, a cut-short list of releases or two or
  more fitting releases MUST leave the album unchanged.
- **FR-012**: A stored release group, a stored release id from a lookup, a score, an
  assistant's proposal and evidence from an earlier evaluation MUST NOT count as
  confirmation.
- **FR-013**: The rule MUST NOT evaluate an album with a prior decision as listed in
  Clarifications, a Missing album, or an album held by unfinished work; it records the
  exclusion with its reason.
- **FR-014**: The rule MUST NOT replace or clear any confirmation or rejection, its own
  earlier confirmations included.
- **FR-015**: The only change the rule makes is to record the album's confirmed release
  in the catalog. It MUST NOT write, rename, move or delete any file, change artwork,
  overwrite tags, edit tracks, merge albums, run analysis, or accept a suggestion.
- **FR-016**: Albums the rule does not confirm MUST appear in Review exactly as they would
  without the rule.

**Identity**

- **FR-017**: The catalog MUST record for each confirmed release who confirmed it (the
  collector, or the rule by name), when, and a reference to the evidence, separately from
  any observed release group or release. A match with no such record that is marked as
  chosen counts as the collector's.
- **FR-018**: A lookup MUST NOT overwrite a confirmed release, whoever confirmed it. The
  collector MUST be able to replace or reject a rule's confirmation with the existing
  actions, and that decision is recorded as the collector's.

**Running**

- **FR-019**: Before each effect the rule MUST check again that consent holds and is not
  paused, that the mode is Intelligent automation, that the library and database are
  those consent was given for, and that the album's inputs are those evaluated. If any
  check fails, the effect does not happen.
- **FR-020**: A pause, a mode change or lost consent MUST stop the next item; an item
  never starts after it.
- **FR-021**: Each scan MUST be handled once. A completion reported again, a restart or a
  crash at any point MUST neither repeat a decision nor lose a scan that is owed.
- **FR-022**: Runs MUST be serial: one album at a time, never alongside a scan, a restore
  or another writer of the same album.
- **FR-023**: Offline, or with the library folder absent, the rule MUST wait and decide
  nothing.
- **FR-024**: Run now MUST be offered only while the rule is activated, MUST name its
  scope, MUST show the evaluated list before any change, and MUST change only albums on
  the approved list that still qualify when their turn comes.
- **FR-025**: A run over many albums MUST cause one library-wide refresh of checks at its
  end, not one per album.

**With automatic research**

- **FR-026**: The rule and automatic research after scans MUST be independent settings;
  neither enables, disables or requires the other.
- **FR-027**: When both apply to a scan, research requests MUST be decided only after the
  rule has finished with that scan, and only for questions that remain.
- **FR-028**: A confirmation MUST NOT cause a question already asked from the same
  evidence to be asked again, and MUST NOT leave a queued request unusable.
- **FR-029**: A paused or lapsed rule MUST NOT hold research back.

**Seeing it**

- **FR-030**: Activity MUST list each run with rule, time, state and counts, and each
  album in it with outcome, reason and the evidence in plain words, and MUST open the
  album from its row. The history MUST survive a restart.
- **FR-031**: The scan status and its announcements MUST say what the rule did for the
  scan in one sentence, with true counts, without repeating an announcement on refresh.
- **FR-032**: Every new control MUST be operable by keyboard with visible focus, readable
  with enlarged text, and usable at 720 × 480 and 1280 × 860.
- **FR-033**: If confirmed and observed identity cannot be told apart reliably for the
  current database, the rule MUST be unavailable and the settings page MUST explain why.

### Key Entities

- **Cleanup mode**: Assisted, Manual or Intelligent automation; one per installation.
- **Automation consent**: for one library and database; active, paused or lapsed, with
  the reason for a lapse; kept outside the database.
- **Rule**: a named, versioned condition and its single catalog effect. One exists:
  "confirm a uniquely evidenced release".
- **Evaluation**: what was found for one album at one time: fits, the reason when none or
  several, and a digest of the inputs it read.
- **Confirmation record**: release, who confirmed, when, evidence reference.
- **Run**: the albums of one scan or one approved scope, with a decision per album.

## Success Criteria *(mandatory)*

- **SC-001**: In the six-case acceptance library, exactly one album's catalog entry
  changes; every file is byte-for-byte identical before and after.
- **SC-002**: Across the three modes with automatic research off and on, the catalog
  changes only in Intelligent automation after activation, and identically with research
  on or off.
- **SC-003**: Choosing the mode, opening the preview and activating change no album and
  make no lookup; this holds until a later scan completes.
- **SC-004**: After a pause, no further album is confirmed; after a restore, a folder
  change or a mode change, none is confirmed until activation is given again.
- **SC-005**: Reporting a completion twice, restarting mid-run and crashing mid-run each
  leave every album decided at most once and no owed scan forgotten.
- **SC-006**: Every automated confirmation can be found in Activity with rule, time,
  evidence, album and outcome after a restart, for as long as run history is kept (the
  scan records kept, and 90 days for Run now). The confirmation's own record of who
  confirmed, when and from what stays with the album.
- **SC-007**: With 10,000 albums, opening the preview takes under two seconds and the
  rule's idle cost is not noticeable in Review's response time.

## Assumptions

- The tolerance for durations is the one already used when editions are compared. The
  pairing of files to tracks is the rule's own and strict (by disc and number only).
  "Agree" for names uses the app's existing comparison of names, except that a name in
  which that comparison would drop a letter or digit is compared case-folded with its
  whitespace collapsed; no minority of differences is tolerated.
- The rule is narrow on purpose: many albums with several pressings of one tracklist
  will not be confirmed. Telling pressings apart by other evidence is left for later.
- Catalog lookups go through the app's paced background path; an activated rule adds
  lookups after scans, as the preview states.
- Development and tests use generated data, isolated configuration and recorded offline
  answers; no live catalog request is made without the collector's go-ahead.
- Decisions are kept for as long as other run history is kept.

## Out of Scope

- Any automatic file write, artwork change, overwrite, rename, track edit, deletion,
  merge, analysis or acceptance of an assistant's suggestion.
- More than one rule, or rules the collector writes.
- A one-step withdrawal of an automated confirmation that leaves no rejection.
- Telling apart pressings with identical tracklists.
- Changing what Assisted and Manual do today.
