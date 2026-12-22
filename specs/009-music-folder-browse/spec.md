# Choose a music folder and browse without side effects

**Feature Branch**: `009-music-folder-browse`
**Created**: 2026-12-22
**Status**: Draft
**Input**: Prompt 7 · Choose a music folder and browse without side effects

## Overview

A collector's first collection should be usable from one decision: which folder holds the music. After that, a returning collector should be able to find an album and look at its tracks without the app starting any work on their behalf, and without losing their place in the list.

Much of this exists today, with gaps that this feature closes:

- The first screen is titled "Configure your library" and does not say that scanning leaves files alone. After the first scan a banner suggests setting up audio matching, before the collector has asked for it.
- The page that shows the album list starts a scan as a side effect of connecting to the scan's progress. A list that reconnects just after a scan ended starts a second scan nobody asked for.
- The scan's outcome is reported once, for a newly chosen folder only, and does not tell apart a folder verified to hold no albums, a scan that saved but skipped items, or a scan the app lost contact with.
- Opening an album looks the album up in the online catalog, and with audio matching set up it identifies tracks by audio, and stores the match it finds. The collector only opened an album.
- In the album panel the tracks come last, after corrections, findings, personal tags and analysis.
- A missing album's notice shows its last path but offers no way to check again, and the removal confirmation is offered without a way to see that the folder is really gone.

This feature changes onboarding copy, how a scan is started and followed, how its outcome is reported, what opening an album does, and the order and wording of the album panel. It keeps the existing matching rules and the existing navigation. The scanning engine is changed in one way only: a scan whose music folder goes away ends without saving instead of marking albums missing (FR-049).

Out of scope, each to be recorded as follow-up work: a history of past scans, and any automatic follow-up after a scan beyond what already runs today (checks and fingerprinting).

## Clarifications

### Session 2026-12-22

The collector was not available; each question was settled with the recommended option and encoded below.

- Q: What does "Check again" on a missing album actually check: that one album's folder, or the whole music folder? → A: The whole music folder, with the existing incremental scan, started once or joined if one is running. Its text says so. The album's presence changes only when that scan saves; a scan that ends without saving changes nothing and the panel says the check did not finish (FR-038, FR-047).
- Q: After the collector asked for a lookup, is its result shown again when the album is reopened, and is it ever refreshed without being asked? → A: It is shown again for the rest of the session while nothing about the album has changed since. Once the album changes, the result is withdrawn and the action is offered afresh. It is never fetched again without the collector's action (FR-025, FR-026).
- Q: After contact with a scan's progress is lost, does the app try to reconnect by itself? → A: Yes, by watching only: it re-reads the scan's state when contact is lost, when the Library is shown and when "Check again" is activated, and rejoins a running scan. None of these can start a scan. Only "Scan again" starts one (FR-011, FR-048).
- Q: Where is setting up audio matching offered once the suggestion after the first scan is gone? → A: In the result of a lookup the collector asked for, when no match was found by name, as "Match by audio"; and in Settings as today. The suggestion after a scan is removed and nothing replaces it on the Library page (FR-007, FR-008).
- Q: Which scan statuses can be dismissed, and which stay until dealt with? → A: Complete and checking can be dismissed. Cancelled, failed and lost contact stay until their action is taken or a newer scan replaces them; partial stays until dismissed or replaced and can be dismissed, since its text already says how many items were skipped and why. Verified empty is the page's own empty state and is not dismissible. Scanning is not dismissible (FR-018).

Decided by the owner the same day, after the plan and the tasks raised them:

- Q: Today the app's only way to start a scan is the side effect of opening the scan's progress stream, which is how second scans get started by accident. How should a scan be started? → A: By a request of its own (`POST /api/scan/start`, a thin route over the existing start operation). The app watches a scan only through the stream that cannot start one (`GET /api/scan/follow`) (FR-009, FR-010, FR-048).
- Q: Opening an album calls the lookup, which searches the online catalog and can save a match just from browsing. What may the album panel read about a match when it opens? → A: Only what is already held: a new read (`GET /api/albums/{id}/resolution/stored`, operation `library.stored_resolution`) that sends nothing, identifies nothing and writes nothing. The lookup runs only when the collector asks for it (FR-024, FR-025, FR-026).
- Q: Reading the scan code showed two cases where a disconnected drive can still get albums marked missing: the folder goes away after the scan has found its albums, and a full rescan is asked for with the folder gone or empty. The feature was to keep the scanning engine as it is, yet requires that no album is marked missing when a drive disconnects. Is the engine fixed here? → A: Yes, with the smallest change that closes both cases: such a scan ends without saving. Tests that fail today come first. Nothing else about the scanning engine changes (FR-022, FR-049, SC-004).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - One folder choice makes the collection usable (Priority: P1)

A collector opens the app for the first time. The first screen asks "Where's your music?" and offers one primary action, "Choose music folder…", with typing a path as the alternative. It says how albums are recognised (each album is a folder of FLAC files) and that scanning only reads: no file is changed, moved or deleted. Nothing else is asked: no mode, no assistant, no audio-matching key.

**Why this priority**: Until a folder is chosen nothing else in the app works, and a collector who is unsure whether scanning is safe will not choose one.

**Independent Test**: Start with an empty configuration. Cancel the folder chooser, enter a path that cannot be read, then choose a valid generated library. The first two leave the app exactly as it was, with a reason for the second; the third leads to a list of albums with no further question.

**Acceptance Scenarios**:

1. **Given** no folder has been chosen, **When** the app opens, **Then** the page is headed "Where's your music?", its one primary action is "Choose music folder…", a typed path is offered as an alternative, and the text states the folder-per-album rule and that scanning leaves files alone.
2. **Given** that page, **When** the collector opens the folder chooser and cancels it, **Then** nothing is saved, no scan starts, no error is shown and focus returns to "Choose music folder…".
3. **Given** that page, **When** the collector enters a path that does not exist, is a file, or cannot be read, **Then** nothing is saved, no scan starts, the reason is stated next to the field in plain words, the entered path stays in the field for correction, and assistive technology is told.
4. **Given** that page, **When** the collector chooses a readable folder, **Then** the folder is saved, exactly one scan starts, and the album list appears and fills in without another step.
5. **Given** first launch through to the end of the first scan, **When** the collector has not asked to match by audio, **Then** no prompt, banner or step about an audio-matching key, a mode or an assistant is shown.
6. **Given** the app runs outside the desktop window (no folder chooser), **When** the page is shown, **Then** the path field is the primary way in and the same text and refusals apply.

---

### User Story 2 - Exactly one scan, and its outcome is told truthfully (Priority: P1)

Whatever the collector does while a scan runs (leaves the list, comes back, opens an album, loses the connection), there is one scan. The app says which of these is true: scanning, checking, complete, verified empty, partial, cancelled, failed, or lost contact. Each state that needs it offers a recovery action. The collector browses the last saved collection throughout, and Review is offered, never forced.

**Why this priority**: A second scan started by accident wastes minutes on a large collection, and a wrong outcome ("complete" after a scan that saved nothing) leads to wrong decisions such as removing albums that are only on a disconnected drive.

**Independent Test**: With a generated library, count scan starts while navigating away and back, opening albums, and breaking and restoring the progress connection during and just after a scan: the count stays at one. Drive each outcome and read the status against what was saved.

**Acceptance Scenarios**:

1. **Given** a folder was just chosen, **When** the scan is running and the collector leaves the list, returns, opens and closes albums, **Then** the same scan is followed and no further scan starts.
2. **Given** a scan is running, **When** contact with its progress is lost, **Then** the status says contact was lost and that the scan may still be running, no scan is started to find out, and "Check again" re-reads the scan's state.
3. **Given** contact was lost and the scan has since ended, **When** the collector checks again or returns to the list, **Then** the scan's real outcome is shown and no new scan is started.
4. **Given** a scan saved its result and checks are still running, **When** the list is shown, **Then** the status says the scan is complete with the number of albums and that checks are still running, and the albums are fully browsable meanwhile.
5. **Given** a scan saved its result and checks have finished with something to review, **When** the list is shown, **Then** the status offers "Review findings" as an action and the collector stays where they are unless they activate it.
6. **Given** a scan completed in a readable folder and found no album, **When** the list is shown, **Then** the status says the folder was read and holds no FLAC albums, names the folder, restates the folder-per-album rule and offers choosing another folder.
7. **Given** a scan saved its result but skipped items it could not record, **When** the list is shown, **Then** the status says the collection was saved and how many items were skipped and why, and never just "complete".
8. **Given** the collector cancelled a scan, **When** it ends, **Then** the status says it was cancelled, that nothing was saved, what the list still shows, and offers "Scan again".
9. **Given** a scan was stopped because too many albums seemed to have vanished at once, **When** it ends, **Then** the status says the scan stopped without saving and why, no album is marked missing, and it offers "Scan again" after checking the drive.
10. **Given** a scan failed, **When** it ends, **Then** the status says so with the reason, says nothing was saved, and offers "Scan again".
11. **Given** any scan status, **When** it changes, **Then** the change is announced to assistive technology once, without moving focus.
12. **Given** a scan is running, **When** the collector activates "Scan again" or the rescan command anywhere, **Then** no second scan starts alongside it.

---

### User Story 3 - Opening an album only shows it (Priority: P1)

A collector selects an album. The panel opens with its artwork, its tracks and its details, in that order. Nothing is looked up, analysed, scanned, sent or written because the album was opened, closed, or because another album was selected. A catalog lookup happens when the collector asks for one.

**Why this priority**: The constitution promises that browsing never starts work. Today opening an album can contact outside services and store a match; a collector exploring their collection changes its records without knowing.

**Independent Test**: With a generated library and recorded offline answers, open, switch between and close albums by mouse and by keyboard while recording every request and every change to the database and the files: only reads of what is already stored occur. Then use the explicit lookup action once and observe exactly one lookup.

**Acceptance Scenarios**:

1. **Given** the album list, **When** the collector opens an album, **Then** the panel shows artwork first, then the track list, then album details, ahead of findings, personal tags and analysis.
2. **Given** an album with no stored catalog match, **When** it is opened and closed any number of times, **Then** no catalog lookup, audio identification, analysis, scan, research request or write is made, and no catalog match is stored for it.
3. **Given** an album with a stored catalog match, **When** it is opened, **Then** the stored match is shown as stored and nothing is fetched to refresh it.
4. **Given** an open album, **When** the collector activates the lookup action, **Then** one lookup runs for that album, its progress and result are shown in the panel, and the action's label and description say beforehand that it contacts the online catalog and may save the match it finds.
5. **Given** a lookup found corrections, **When** they are shown, **Then** no file changes until the collector applies them (as today).
6. **Given** a lookup the collector asked for found no match by name, **When** its result is shown, **Then** it offers "Match by audio"; choosing it without a key explains what the key is for and where to add one in Settings, and choosing it with a key runs the audio match for that album.
7. **Given** an album is opened during the session's startup scan, **When** the panel opens or closes, **Then** the scan neither restarts nor stops, and the startup scan runs the same whether or not any album is ever opened.
8. **Given** the library changes in the background while an album is open, **When** the open album's data is refreshed, **Then** the refresh reads stored data only and makes no lookup.
9. **Given** a lookup result shown earlier in the session, **When** the album is reopened unchanged, **Then** the same result is shown without a new lookup; **When** the album has changed since, **Then** the result is gone and the lookup action is offered again.

---

### User Story 4 - Coming back to where you were (Priority: P2)

A collector narrows the list (a collection, a search, a sort, tiles or rows), scrolls, opens an album by keyboard and closes it. They are back on the same album in the same list at the same scroll position, with focus visibly on it. Leaving for Review or Settings and returning restores the same.

**Why this priority**: Losing one's place turns inspecting several albums into repeated searching. Most of this works today; the story fixes it as a guarantee and closes the remaining gaps.

**Independent Test**: With a filtered, searched, sorted and scrolled list in each view, open an album with Enter and close it with Escape; go to Review and back. Compare collection, filter, search, view, sort, scroll offset and focused element before and after.

**Acceptance Scenarios**:

1. **Given** a filtered and searched list scrolled part-way, **When** the collector opens an album with the keyboard and closes it with Escape, **Then** collection, filter, search, view, sort and scroll position are unchanged and focus is visibly on that album's entry.
2. **Given** that state, **When** the collector goes to Review or Settings and comes back to the Library, **Then** the same collection, filter, search, view, sort, open album (if one was open) and scroll position are restored.
3. **Given** the window is too narrow to show list and panel side by side, **When** the panel is closed, **Then** the list underneath is at the scroll position it had and focus is on the album's entry.
4. **Given** the open album no longer matches the filter or search when the panel closes, **When** it closes, **Then** focus goes to the list region, not to the top of the page or nowhere.
5. **Given** an album opened from another page, **When** the panel is closed, **Then** the collector returns to that page as today, and the Library's own remembered state is not overwritten by that visit.
6. **Given** a scan or a background refresh replaces the list while an album is open, **When** the list updates, **Then** the open album stays open, the scroll position holds, and focus is not moved.

---

### User Story 5 - Everyday actions stay within reach and say what they write (Priority: P2)

From an open album the collector can still reach personal tags, artwork, showing the folder in the file manager, and analysis; backup stays reachable from the app's navigation. Each action that writes says, before it runs, what it writes and where.

**Why this priority**: Making browsing passive must not bury the actions a collector uses, and a collector who was just told that scanning leaves files alone needs to know which actions do not.

**Independent Test**: From an open album, reach each of the five actions by keyboard alone and read its description against what it does to a generated library.

**Acceptance Scenarios**:

1. **Given** an open album whose folder is present, **When** the collector tabs through the panel, **Then** personal tags, artwork, show in file manager and analysis are reachable and operable by keyboard with visible focus.
2. **Given** each of those actions, **When** it is shown, **Then** its text says what it writes: personal tags are saved in the app and in a small file in the album's folder, and no music file changes; artwork is embedded in every track and written as the album's cover file; analysis writes tempo and loudness tags into the album's tracks; showing the folder writes nothing.
3. **Given** the app's navigation, **When** the collector looks for backup, **Then** it is reachable in no more steps than today, and its description says that it copies the app's records and does not copy or change music files.
4. **Given** the window at 720 × 480 with enlarged text, **When** the panel is open, **Then** no action is hidden behind another element and the panel's primary action stays visible.

---

### User Story 6 - A missing folder is checked before anything is removed (Priority: P2)

An album whose folder was not found is shown as missing with the last path it was seen at and "Check again". If the whole music folder is unreachable, the app says so with its last path and "Check again", and keeps everything it knows. Removing an album from the catalog is a separate, confirmed step that describes what is lost, with Cancel focused first.

**Why this priority**: A disconnected drive is the common cause of missing folders. Removing records because of it is the loss this app must never cause by default.

**Independent Test**: Make a generated library unreachable, start a scan, restore it and check again: no album is marked missing by the aborted scan, and after reconnection everything is as before. Remove one album's folder for real, see it marked missing with its last path, cancel the removal confirmation (nothing changes), then confirm it.

**Acceptance Scenarios**:

1. **Given** an album marked missing, **When** it is opened, **Then** the panel shows the last path, since when it has been missing, what is kept, and a "Check again" action.
2. **Given** that panel, **When** the collector activates "Check again", **Then** the app scans the music folder again (its text says the whole folder is checked) without starting a second scan alongside a running one, reports progress, and afterwards the album is either back with everything recorded about it or still missing with the time it was last checked; if that scan ends without saving, the album stays as it was and the panel says the check did not finish.
3. **Given** the music folder itself is unreachable, **When** the Library is shown, **Then** it states that the folder cannot be reached, shows its last path, says that albums, tags and findings are kept, and offers "Check again" first and choosing another folder second.
4. **Given** the music folder becomes unreachable while a scan runs, **When** the scan ends, **Then** no album is marked missing, the status says the scan stopped without saving, and after the drive is reconnected "Check again" or "Scan again" restores the normal state.
5. **Given** a missing album, **When** the collector chooses "Remove from library…", **Then** a separate confirmation opens that names the album, lists the records that will be lost, states that no music file or folder is touched, states what happens if the folder comes back, and has focus on Cancel.
6. **Given** that confirmation, **When** the collector presses Enter immediately, presses Escape or activates Cancel, **Then** nothing is removed and focus returns to the control that opened it.
7. **Given** that confirmation, **When** the collector confirms, **Then** only that album's records are removed, the panel closes, and the list no longer shows it.
8. **Given** an album whose folder is present, **When** its panel is shown, **Then** no catalog-removal action is offered.

---

### Edge Cases

- The folder chooser cannot be opened: the reason is stated and typing a path remains possible.
- The chosen folder is the one already in use: no state is lost and at most one scan starts.
- The chosen folder is readable but its contents are not albums (loose FLAC files at the top level, other formats only): reported as verified empty with the folder-per-album rule restated.
- A scan is already running when a folder is chosen from Settings: the collector is told a scan is running; the new folder's scan starts only once, after the running one has ended or been cancelled.
- The app starts while the configured folder is unreachable: no scan starts, nothing is marked missing, and the last saved collection is not shown as empty.
- The app starts and a scan from an agent or another window is already running: it is joined, not restarted.
- Contact is lost and the app was closed and reopened: the new session reads the scan's state before deciding anything, and starts at most one scan.
- A restore or another exclusive operation is running when a scan is asked for: the refusal is stated with what is running, and no scan is queued silently.
- An album is opened by a direct link while no scan has run this session: the panel shows stored data; opening it does not decide whether the startup scan runs.
- An album shown from a scan that has not saved yet is opened, then the scan is cancelled: the panel closes or says the album is not in the saved collection; nothing is written.
- The lookup action is used while offline: the result says the catalog could not be reached, never "no match".
- A lookup is running when the collector switches albums or closes the panel: the panel shows the new album without waiting; the lookup's result is not shown for the wrong album.
- A missing album returns under a different spelling of the same path: it is recognised as the same album as today and "Check again" reports it back.
- "Check again" is activated repeatedly: one check runs.
- The removal is confirmed while a scan is running or the album has unresolved research: the app's window refuses it, states the reason in the confirmation, and removes nothing. This refusal is made by the window only. The removal operation itself does not refuse in these two cases, so another client is not covered; making the operation refuse is deferred and recorded as follow-up work.
- A full rescan is asked for while the music folder is gone or emptied, or the folder goes away after a scan has found its albums: the scan ends without saving and no album is marked missing (FR-049; for an emptied folder, under the same too-many-vanished judgment as any other scan).
- Enlarged text at 720 × 480: the scan status, its action and its dismissal wrap without covering the list's first row or the panel's primary action.

## Requirements *(mandatory)*

### Functional Requirements

**Choosing the folder**

- **FR-001**: With no folder chosen, the Library MUST be headed "Where's your music?" and offer "Choose music folder…" as its one primary action wherever a folder chooser is available.
- **FR-002**: Typing or pasting a path MUST always be offered: as a secondary alternative where a folder chooser exists, and as the primary way in where none exists.
- **FR-003**: That page MUST state that each album is a folder containing FLAC files, found anywhere inside the chosen folder, and that scanning only reads and never changes, moves or deletes files.
- **FR-004**: Cancelling the folder chooser MUST save nothing, start nothing, show no error and return focus to the control that opened it.
- **FR-005**: A path that is missing, is not a folder or cannot be read MUST be refused before anything is saved, with a plain-language reason beside the field, the entered text kept, and the refusal announced to assistive technology. The folder in use, if any, stays in use.
- **FR-006**: Saving a readable folder MUST lead directly to the album list and start exactly one scan of it, with no further question.
- **FR-007**: From first launch until the collector asks to match by audio, the app MUST NOT show any prompt, banner or step about an audio-matching key. First launch MUST NOT ask for a mode or an assistant.
- **FR-008**: Setting up audio matching MUST be offered in the result of a lookup the collector asked for that found no match by name, as "Match by audio", and remain available in Settings. The suggestion shown after a scan is removed and nothing replaces it on the Library page.

**One scan**

- **FR-009**: At most one scan MUST run at a time, and every request to scan while one runs MUST join the running scan instead of starting another.
- **FR-010**: Watching a scan's progress MUST never start a scan. Starting a scan MUST be a distinct, deliberate request made for one of: a folder was chosen, the session's startup scan, or an explicit collector action ("Scan again", "Check again", the rescan command).
- **FR-011**: After contact with a scan's progress is lost, the app MUST NOT start a scan to recover. It MUST re-read the scan's state (when contact is lost, when the Library is next shown, and on "Check again") and either rejoin the running scan by watching it or show the outcome of the one that ended.
- **FR-012**: The session's startup scan MUST be decided once per session and independently of which page is open and of whether any album is opened, selected or closed.
- **FR-013**: A scan request refused because another exclusive operation is running MUST say what is running and MUST NOT be retried or queued without the collector.

**Telling the outcome**

- **FR-014**: The Library MUST show the scan's state, whenever it shows one, as exactly one of: scanning, checking, complete, verified empty, partial, cancelled, failed, lost contact. Stopped-without-saving (too many albums seemed to have vanished) is reported as a failed scan with its own reason and never as complete.
- **FR-015**: Each state's text MUST say whether the collection was saved, and what the list currently shows.
- **FR-016**: Recovery actions MUST be: scanning → Cancel; verified empty → choose another folder; partial → no recovery action beyond the explanation (how many items were skipped, why, and that their names are in the app's log); cancelled and failed → Scan again; lost contact → Check again; checking, complete and partial (each a saved scan) → Review findings when there is something to review.
- **FR-017**: "Complete" MUST be shown only for a scan that saved its result with nothing skipped; "verified empty" only for a scan that read the folder and saved a result with no album.
- **FR-018**: The status MUST apply to every scan the collector can see the effect of in this session (first scan, startup scan, Scan again, Check again), not only to the first scan of a newly chosen folder. Complete and checking can be dismissed and do not return for the same scan. Cancelled, failed and lost contact stay until their action is taken or a newer scan replaces them. Partial stays until it is dismissed or a newer scan replaces it. Scanning and verified empty cannot be dismissed.
- **FR-019**: While a scan runs and while checks settle, the collector MUST be able to browse, search, filter, sort and open albums of the last saved collection; albums read by a scan that has not saved are removed from the list if that scan ends without saving.
- **FR-020**: Review MUST be offered as an action and MUST NOT be navigated to automatically.
- **FR-021**: Every change of scan state MUST be announced to assistive technology once, without taking focus; progress counts MUST NOT be announced on every change.
- **FR-022**: A scan that ends without saving MUST leave every album's presence as it was: none marked missing, none returned.
- **FR-049**: A scan MUST end without saving, and so mark no album missing, whenever the music folder itself can no longer be read, including when it goes away after the scan has found its albums and when a full rescan is asked for while it is gone. The existing judgment that too many albums vanished at once MUST also apply to a full rescan (today it applies to none), so one run against an emptied folder ends without saving wherever that judgment applies, and MUST count a folder the scan found but could not read as vanished. This is the only change to the scanning engine.

**Opening an album**

- **FR-023**: The album panel MUST present, in this order: artwork with the album's heading, the track list, album details; then status notices, findings, personal tags and analysis.
- **FR-024**: Opening, switching and closing albums MUST make no catalog lookup, no audio identification, no analysis, no scan, no research request and no write to the database's catalog matches, fingerprints or to any file.
- **FR-025**: A stored catalog match MUST be shown from what is stored. A background refresh of an open album MUST read stored data only, and MUST NOT repeat a lookup the collector asked for earlier.
- **FR-026**: The panel MUST offer one explicit lookup action. Its label and description MUST say that it contacts the online catalog and may save the match it finds. It runs once per activation, for the open album only. Its result is shown again when the album is reopened in the same session while nothing about the album has changed since; after a change it is withdrawn and the action is offered afresh. The match and the audio fingerprints the lookup itself stored do not count as a change: a lookup never withdraws its own result.
- **FR-027**: A lookup result MUST distinguish: match found (with any proposed corrections), no match, and catalog not reachable. A lookup during which the catalog could not be reached MUST never be reported as "no match". Proposed corrections are applied only by the collector's own action.
- **FR-028**: A lookup still running when the collector moves to another album MUST NOT block the panel and MUST NOT show its result on another album.
- **FR-029**: Per-track audio-match indicators MUST be shown from stored data only; where nothing is stored they are absent, not shown as "no match".

**Keeping one's place**

- **FR-030**: Closing the album panel MUST leave collection, filter, search, view, sort and scroll position unchanged and put visible focus on the album's entry, or on the list region when that entry is no longer listed.
- **FR-031**: Returning to the Library from another area MUST restore collection, filter, search, view, sort, the open album and the scroll position of the session's last Library visit.
- **FR-032**: List updates from a scan or a background refresh MUST NOT close the open album, move focus, or change the scroll position.
- **FR-033**: The whole open-inspect-close path MUST be operable by keyboard alone, with visible focus at every step.

**Actions and their effects**

- **FR-034**: Personal tags, artwork, show in file manager and analysis MUST remain reachable from the panel of an album whose folder is present; backup MUST remain reachable from the app's navigation.
- **FR-035**: Each of those actions MUST state what it writes and where before it runs (the statements of User Story 5, scenario 2), using one shared set of statements so the same action is described the same way everywhere.
- **FR-036**: No action that writes MUST be offered for a missing album, as today.

**Missing folders and removal**

- **FR-037**: A missing album's panel MUST show its last known path, since when it is missing, what is kept, and a "Check again" action.
- **FR-038**: "Check again" MUST look for the folder by scanning the whole music folder with the existing incremental scan, obeying FR-009, and MUST say so in its text. It reports the result for that album: back, or still missing with when it was last checked (the time of the last scan that saved).
- **FR-039**: An unreachable music folder MUST be reported with its last path, a statement that nothing recorded is lost, "Check again" as the leading action and choosing another folder as a separate, secondary one. No scan starts and nothing is marked missing while it is unreachable.
- **FR-040**: Removing an album from the catalog MUST be offered only for a missing album and MUST require a separate confirmation that names the album, lists the records lost (album details, catalog match and rejected matches, audio fingerprints, personal tags, and any other record tied to the album), states that no music file or folder is touched, and states what happens if the folder returns.
- **FR-041**: That confirmation MUST open with focus on Cancel; Enter pressed immediately, Escape and Cancel MUST remove nothing and return focus to the control that opened it.
- **FR-042**: The confirmation MUST follow the conventions of the existing consequence confirmations (scope, file effects and lost records stated in its own text; one shared source for the statements).
- **FR-043**: A refused removal MUST say why and leave everything as it was. While a scan is running or the album has unresolved research, the app's window MUST refuse the removal before sending it; a refusal by the removal operation itself in those cases is deferred (see Edge Cases).

- **FR-047**: A "Check again" whose scan ends without saving MUST change no album's presence and MUST say in the panel that the check did not finish, with the scan's reason.
- **FR-048**: "Scan again", "Check again" on a missing album or an unreachable folder, the rescan command, a folder choice and the session's startup are the only things that can start a scan. "Check again" on a lost-contact status only re-reads state.

**Evidence**

- **FR-044**: Automated regression tests MUST exist, written to fail before the change, for: one scan start per deliberate request; no start after progress contact is lost; no album marked missing after a scan that ends without saving, including the two cases of FR-049; no lookup, analysis, scan, research request or write from opening, switching and closing albums; and focus and list state after closing a filtered album by keyboard.
- **FR-045**: Those tests MUST use generated data, an isolated configuration and offline responses.
- **FR-046**: The changed flows MUST be verified in the running app by keyboard, with visible focus, enlarged text and assistive status announcements, at 720 × 480 and 1280 × 860, and anything not verified MUST be reported as such.

### Key Entities

- **Music folder**: The one folder the collector chose. Has a path as stored, and is either reachable or not at any moment. Its last path is kept while unreachable.
- **Scan**: One pass over the music folder. At most one runs. Ends in exactly one outcome: saved, cancelled, stopped without saving, or failed. Reports counts of albums read, new or changed, marked missing, and items skipped.
- **Scan status (as shown)**: What the collector is told: scanning, checking, complete, verified empty, partial, cancelled, failed, lost contact. Derived from the scan's outcome, the saved collection and whether checks are running; it is not stored.
- **Saved collection**: The albums recorded by the last scan that saved. What the list shows whenever no scan is contributing.
- **Album**: A folder of FLAC files with its recorded details, artwork, tracks, personal tags, findings, and optionally a stored catalog match. Present or missing; a missing album keeps its last path and the time it went missing.
- **Catalog match**: The stored link between an album and an entry in the online catalog, with matches the collector rejected. Created by a lookup the collector asked for, a fix, or background checks; never by opening an album.
- **Lookup result**: What a lookup the collector asked for returned: found (with any corrections), no match, or catalog not reachable. Kept for the session and shown again while the album is as the lookup saw it, apart from the match the lookup itself stored; never fetched again unasked.
- **Library view state**: Collection, filter, search, view, sort, open album, scroll position and focused entry, kept for the session.
- **Removal confirmation**: The statement of what removing one missing album from the catalog loses.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A first-time collector reaches a browsable list of their albums after exactly one decision (the folder), with no other question asked before the list appears.
- **SC-002**: In every tested sequence of navigation, album opening, connection loss and reconnection during and after a scan, the number of scans started equals the number of deliberate requests (one per folder choice, one per session start, one per explicit action).
- **SC-003**: Opening, switching between and closing 100 albums produces zero catalog lookups, zero audio identifications, zero analyses, zero scans, zero research requests and zero changes to files or to stored matches.
- **SC-004**: After a scan that ends without saving, zero albums change presence, in every tested case including a music folder that became unreachable mid-scan.
- **SC-005**: After opening and closing an album from a filtered, searched, sorted and scrolled list, 100% of collection, filter, search, view, sort, scroll position and focused entry are as before, in both views and at both reference window sizes.
- **SC-006**: Each of the eight scan statuses can be produced with generated data and reads correctly against what was saved; none of the non-saved outcomes ever reads as complete.
- **SC-007**: Every control added or changed is reachable and operable by keyboard with visible focus, and every status change is announced once, at 720 × 480 and 1280 × 860 with enlarged text.
- **SC-008**: A collector can tell from the screen alone, before acting, which of personal tags, artwork, analysis, lookup, backup and catalog removal write to their music files, and which do not.
- **SC-009**: Cancelling the folder chooser, entering an unreadable path, and cancelling the removal confirmation each leave configuration, database and files byte-for-byte unchanged.

## Assumptions

- The work this depends on (keeping cleanup actions inside the visible selection) is merged first; its confirmation conventions and its shared consequence statements are reused here.
- "The session's startup scan" is today's behaviour: one incremental scan per app session when the music folder is reachable. This feature keeps that and only makes it independent of what is open.
- "Partial" means what the existing scan can report: a saved scan that skipped files or folders whose names cannot be recorded. Reporting other kinds of unreadable content needs a further change to the scanning engine and is out of scope; the only engine change here is FR-049.
- "Stopped without saving" (too many albums seemed to have vanished) is shown under the failed status with its own wording, since nothing was saved and the recovery is the same.
- "Check again" on a missing album or an unreachable folder reuses the existing incremental library scan; a check limited to one album would need a new engine capability and is out of scope.
- Background work that already follows a saved scan (checks, fingerprinting) is unchanged. It is not caused by browsing and may itself store catalog matches.
- While a scan runs, the list keeps showing the albums the scan has read so far alongside the saved collection, as today, so a first scan fills in visibly.
- View state is kept for the app session, as today; restoring it across restarts is not required.
- Scroll position is kept per view (tiles, rows), as today.
- Catalog removal stays limited to missing albums; removing a present album is not introduced.
- A history of past scans, new automatic follow-up after a scan, listing the skipped items of a partial scan on screen, and a refusal by the removal operation itself while a scan runs or research is unresolved are deferred and recorded as follow-up work.
- Verification uses generated libraries, an isolated configuration directory, in-memory keys and offline responses; no live catalog request is made without the owner's go-ahead.
