# Browse a 10,000-album collection without losing one's place

**Feature Branch**: `010-virtualized-album-list`
**Created**: 2026-12-22
**Status**: Draft
**Input**: Prompt 18 · R1 — Virtualize the album list and cover grid

## Overview

Musaic's Library draws every album of the collection at once, as rows or as cover tiles. That is fine for a few hundred albums. With 10,000 the page takes long to appear, typing in the search field lags, and every change to the list redraws all of it.

This feature makes the Library draw only the albums near the part of the list the collector is looking at, while everything else about the Library stays true to the whole collection:

- The scrollbar spans all albums and every album stays reachable by mouse and by keyboard.
- Search, the collection counts, the filters, sorting and commands work on the complete matching collection, never on the drawn part.
- The collector keeps their place: the same album stays in view when the album panel docks, the window is resized, the number of columns changes or a running scan adds albums above it. Rows and tiles each remember their own position.
- Opening an album deep in the collection and closing it returns to that album, with focus on its entry.
- Covers are loaded only near the visible part, and a cover or a status badge that arrives late lands on the album it belongs to.

The feature also leaves a repeatable performance measurement behind: a generated 10,000-album collection, a procedure that measures the version before this change and the version after it in the same way, and the raw samples. Later interface decisions can be compared against it.

Nothing is paginated, truncated or capped. The backend, its API and the Review page are not changed. Browsing still starts no work.

## Clarifications

### Session 2026-12-22

The collector was not available for the first five questions; each was settled with the recommended option and encoded below. The last was decided by the owner.

- Q: How does a collector who uses only the keyboard travel past the album entries that are drawn? → A: Tab and Shift+Tab keep moving one album at a time through the complete results; when the next album's entry is not drawn it is found from the results' order, drawn, brought into view and focused. Home, End, Page Up and Page Down are added for long distances. Arrow keys are not added (FR-026, FR-027).
- Q: Which album is "the same album" that must stay in view when the layout changes? → A: One place marker per view: the focused album if its entry is in view, else the open album if its entry is in view, else the first album fully in view from the top of the window (FR-012, FR-013).
- Q: Where does the list land when the collector changes the search, the collection or the sort order? → A: At the start of the new results. If an album is open in the panel and is among the new results, its entry is brought into view instead. The position held before the change is not restored when the search is cleared (FR-019).
- Q: What is the limit on the number of album entries drawn at once? → A: What fits in three window heights of the list (the visible part plus at most one window height before and one after) plus the focused entry, independent of the size of the collection. The plan documents the actual, smaller margin and the tests assert it (FR-002, FR-003).
- Q: Must the desktop app's own window be measured on every supported platform before this ships? → A: No. It is measured on at least one supported platform with the documented procedure; every platform not measured is named in the report, and what can only be checked on a Mac is listed as a Mac check. Browser results are reported separately as diagnostics (FR-050, FR-059).
- Recorded during the cross-document analysis, not a new decision: the first answer stands on every platform, and the way out of the list is stated with it. From any album entry, `/` moves focus to the search field, End then Tab leaves the list forward, Home then Shift+Tab leaves it backward, and F6 moves to a docked panel. On macOS the webview reaches links with Option+Tab unless the system's keyboard navigation is on, so Option+Tab is treated as Tab (FR-026, FR-027).
- Q: How do measurement samples leave the desktop app's own window, which has no IPC and a strict content policy? → A: **Decided by the owner**: option A, a selftest control `POST /__musaic/selftest/bench-sample` in the desktop shell. It exists only in a run started with `--selftest-report`, its body is capped at 1 MiB, and it answers 404 otherwise. The alternatives are recorded in the plan (FR-045, FR-046, FR-050).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A large collection appears at once and all of it is reachable (Priority: P1)

A collector with 10,000 albums opens the Library. The first albums appear without a long wait, in rows or in tiles. The scrollbar reflects the whole collection, and the collector can scroll or jump to the last album and back to the first. Search, counts, filters and sorting cover all 10,000 albums.

**Why this priority**: This is the feature. Without it a large collection is slow to open and slow to search, and nothing else in this specification matters.

**Independent Test**: Load a generated collection of 10,000 albums in a window of fixed size. Count the album entries drawn, scroll to the last album and back, search for a title that only the last album has. The number drawn stays within the stated limit and equals the number drawn for 1,000 albums, and the last album is found, shown and can be opened.

**Acceptance Scenarios**:

1. **Given** a collection of 10,000 albums and a window of fixed size, **When** the Library is shown in rows, **Then** the album entries drawn are those in view plus a bounded margin before and after, their number is within the stated limit, and it equals the number drawn for a collection of 1,000 albums in the same window.
2. **Given** the same collection in tiles, with automatic columns and with a fixed number of columns, **When** the Library is shown, **Then** the same limit holds and the last row of tiles may be partly filled.
3. **Given** the Library at its start, **When** the collector moves to the end of the list, **Then** album 10,000 is drawn and can be opened, and moving back to the start shows album 1 again.
4. **Given** 10,000 albums, **When** the collector types a search that only the last album matches, **Then** that album is the single result, the shown count says one of 10,000, and clearing the search shows the whole collection again from its start.
5. **Given** a collection and an active filter, search and sort order, **When** the list is shown, **Then** the collection counts, the shown count and the order are those of the complete matching collection, exactly as before this change.
6. **Given** a collection with no album, with one album, or with fewer albums than fit in the window, **When** the Library is shown, **Then** it looks and behaves as before this change (FR-011 names the only differences allowed): every album is drawn, nothing can be scrolled into empty space, and the empty states are unchanged.
7. **Given** the settings are loading, no folder is chosen, the folder cannot be reached, or a scan found nothing, **When** the Library is shown, **Then** the loading, setup, recovery and empty states are shown as before this change.
8. **Given** a first scan of a large folder in progress, **When** albums arrive, **Then** the placeholders for albums not yet read are bounded in the same way as album entries, and the scrollbar still reflects the expected size.

---

### User Story 2 - The collector keeps their place (Priority: P1)

A collector who has scrolled deep into the collection opens an album, reads it, and closes it. They resize the window, change the number of tile columns, or switch between rows and tiles. A scan adds albums. Through all of it the album they were looking at stays where they can see it, and each view comes back to where it was left.

**Why this priority**: Drawing only part of the list makes position fragile: the height of the list is no longer what the browser measured from real content. If the place is lost, a collector 9,000 albums into the collection has to find it again by hand. That would make the feature worse than what it replaces.

**Independent Test**: In a 10,000-album collection scroll to album 9,500, open it, dock the panel, resize the window, change the tile columns, close the panel. After each step album 9,500 is in view, and at the end focus is on its entry.

**Acceptance Scenarios**:

1. **Given** the list scrolled so album 9,500 is in view, **When** the album panel docks beside the list and the list becomes narrower, **Then** the album that was the place marker before docking is still in view.
2. **Given** the same position, **When** the window is resized, wider or narrower, including across the width at which rows stack album and artist in one column, **Then** the place marker is still in view.
3. **Given** the tiles view at some position, **When** the number of columns changes (by the collector's choice or because the width changed), **Then** the row that holds the place marker is in view.
4. **Given** a scan in progress and the list scrolled away from its start, **When** new albums arrive that sort before the place marker, **Then** the place marker stays at the same place in the window; the list does not jump.
5. **Given** rows scrolled to one position and tiles to another, **When** the collector switches between the views, **Then** each view is shown at the position it was left at.
6. **Given** a position deep in the list, **When** the collector goes to another page and returns to the Library, or opens and closes an album, **Then** the list is at the same position.
7. **Given** a position deep in the list, **When** the collector changes the search, the collection or the sort order, **Then** the list shows the start of the new results; if an album is open in the panel and is among the results, its entry is brought into view instead.
8. **Given** a position deep in the list, **When** the results shrink (a search, a filter, a removal, a scan that marks nothing new), **Then** the window shows albums, never empty space below the last one.
9. **Given** a window so narrow that the album panel covers the list, **When** the panel is closed, **Then** the list is where it was before the album was opened.

---

### User Story 3 - The whole collection by keyboard and with a screen reader (Priority: P1)

A collector who does not use a mouse moves through the collection with the keyboard. Moving past the last entry drawn continues with the next album of the collection, in both directions. Each entry is still a link with its name, and it says which position it has and how many albums the results hold. Opening an album and closing it puts focus back on that album's entry, even when that entry had been dropped from the drawn part meanwhile.

**Why this priority**: The project requires every control to be operable by keyboard and announced correctly. Drawing only part of a list is the classic way to break both: focus disappears with an entry that is no longer drawn, and a screen reader counts only what is drawn.

**Independent Test**: With the keyboard only, move from album 1 to album 10,000 and back, open album 9,500, close it. Focus is always visible, always on the expected album, and never on the page body. Each focused entry reports its position and the size of the results.

**Acceptance Scenarios**:

1. **Given** focus on the last album entry currently drawn, **When** the collector presses Tab, **Then** focus moves to the next album in the results' order, which is brought into view; Shift+Tab does the same toward the start.
2. **Given** focus on the last album of the results, **When** the collector presses Tab, **Then** focus leaves the list for the next control of the page, as before; Shift+Tab on the first album leaves toward the controls before the list.
3. **Given** focus on any album entry, **When** the collector presses End or Home, **Then** focus moves to the last or the first album of the results; Page Down and Page Up move focus by about one window of albums.
4. **Given** focus on an album entry, **When** the collector scrolls the list with the mouse until that entry is far out of view, **Then** focus is not lost, and the next Tab moves to the album after the focused one, which is brought into view.
5. **Given** focus on an album entry, **When** the collector presses Enter, **Then** the album opens in the panel and focus moves to the panel's heading, as before.
6. **Given** an open album whose entry is not currently drawn, **When** the panel is closed with Escape, its close button or browser Back, **Then** the entry is drawn again, brought into view and focused.
7. **Given** an open album that is no longer among the results, **When** the panel is closed, **Then** focus goes to the Library's existing fallback for that case (the labelled list region), never to the page body.
8. **Given** an open album and a docked panel, **When** the collector presses F6, **Then** focus moves between the panel and the album's entry in the list, also when that entry had to be drawn first.
9. **Given** a direct link to album 9,500, **When** it is opened, **Then** the panel shows that album and its entry is in view in the list beside it.
10. **Given** any album entry, **When** a screen reader reads it, **Then** it is announced as a link with the album's name, its position among the results and the number of results (for example 9,500 of 10,000), and the entry of the open album is marked as current.
11. **Given** a window so narrow that the panel covers the list, **When** the panel is open, **Then** nothing in the list can be focused or read, as before.
12. **Given** the focused album leaves the results (removed, or filtered out by a change that arrives from elsewhere), **When** the list updates, **Then** focus moves to the list region and is never left on the page body.
13. **Given** focus on an album entry deep in 10,000 results, on any platform and with the system's keyboard navigation setting on or off, **When** the collector presses `/`, or End and then Tab, or Home and then Shift+Tab, **Then** focus leaves the list: to the search field, to the control after the list, or to the control before it. The list never holds focus captive.

---

### User Story 4 - Covers and badges land on the right album (Priority: P2)

A collector drags the scrollbar quickly through the collection. Covers appear for the albums that come to rest in view. A cover that arrives late, an album without artwork and a research badge that changes while scrolling each belong to the album they are shown on. Nothing shifts once drawn, and focus is not disturbed.

**Why this priority**: A wrong cover on an album is a visible data error in an app whose purpose is correct metadata. It is ranked after the first three stories because it only matters once the list is fast and navigable.

**Independent Test**: With covers answered after a delay, scroll quickly through several thousand albums and stop. Every cover shown belongs to its album, albums without artwork show the placeholder, and no cover request was made for an album far from any position the window rested on.

**Acceptance Scenarios**:

1. **Given** a 10,000-album collection, **When** the Library is shown, **Then** covers are requested only for albums in or near the window, not for the collection.
2. **Given** covers that answer slowly, **When** the collector scrolls past albums before their covers arrive, **Then** no cover is ever shown on an album other than its own.
3. **Given** an album whose cover could not be loaded, **When** its entry is scrolled away and back, **Then** it shows the placeholder, and a neighbouring album that has a cover shows its cover.
4. **Given** an album whose cover is replaced while its entry is in view or out of view, **When** the entry is next shown, **Then** it shows the new cover.
5. **Given** an album with a research request in progress, **When** its status changes while the collector scrolls, **Then** the badge is on that album's entry, and entries do not change height or position because of it.
6. **Given** focus on an album entry, **When** a cover arrives, a badge changes or a scan result arrives, **Then** focus stays on that entry.
7. **Given** any amount of scrolling, **When** entries are drawn and dropped, **Then** the only requests made are for covers of entries being drawn; no scan, matching, analysis or research is started and nothing is written to the library.

---

### User Story 5 - A measurement that can be repeated (Priority: P2)

A maintainer deciding on a later interface change wants to know whether it makes the Library faster or slower. They run the documented measurement on the version before the change and on the version after it and compare.

**Why this priority**: Without a measurement the claim "responsive with 10,000 albums" cannot be checked, and the next change cannot be judged. It comes after the stories that deliver the behaviour because it measures them.

**Independent Test**: Follow the documented procedure on a clean machine: generate the collection, build both versions the same way, run the measurement. It produces raw sample files and a summary for both versions and both views, and the summary shows bounded drawing and the comparison of medians.

**Acceptance Scenarios**:

1. **Given** the repository at the candidate version, **When** the maintainer follows the procedure, **Then** an ordered collection of 10,000 generated albums is produced, the same every time.
2. **Given** the version before this change and the candidate, **When** both are measured, **Then** both are built as release builds in the same way and measured on the same machine, in the same window size, with the same collection, by the same procedure.
3. **Given** a measured configuration (version, view, covers not yet prepared or already prepared), **When** it is measured, **Then** at least five repetitions are recorded for the time from the collection being available to the first albums being visible, the largest number of album entries drawn at once, the frame times while scrolling, and the highest memory use; and at least 100 search interactions are recorded for the time from a keystroke to the updated list being painted.
4. **Given** the measurement finished, **When** the maintainer reads the result, **Then** the raw samples are kept, the summary gives the median and the spread of each measure and the 95th percentile of the search time, and it names the operating system, the webview and its version, and the platforms that were not measured.
5. **Given** results taken in a browser and results taken in the desktop app's own window, **When** they are reported, **Then** they are kept apart and labelled, and a browser result is never presented as a result for the desktop app.
6. **Given** the comparison, **When** it is read, **Then** it shows that the number of entries drawn is bounded and that the median time to the first visible albums is lower than before for rows and for tiles; any measure that got worse (scrolling, typing, a small collection) is named and explained.
7. **Given** the project's automated checks, **When** they run, **Then** none of them passes or fails on a time measured on the machine that runs them.

---

### Edge Cases

- **Enlarged text.** With the text enlarged, rows and tile captions are taller. The list still has no overlap and no gaps, the end of the list is reachable, and the place marker holds.
- **Stacked rows.** Below a certain width the rows show album and artist in one column and are a different height. Crossing that width in either direction keeps the place marker in view.
- **Partial final row of tiles.** The last row may hold fewer tiles than there are columns. Moving to the last album lands on a real album.
- **Results shrink below the position.** After a search or filter the list is shorter than the remembered position. The window shows the end of the results, not empty space.
- **The remembered position's album is gone.** The album a view remembered as its place has left the results. The view falls back to the nearest position it can show.
- **The open album is not in the results.** The panel stays open, as today. Nothing is scrolled, and closing uses the focus fallback.
- **A deep link before the collection has loaded.** The album's entry is brought into view once the collection is available, not before.
- **Focus inside the list while the results are replaced.** A refresh of the collection (an event, the end of a scan) keeps focus on the same album if it is still a result.
- **A covered list.** While the panel covers the list, the list keeps its position and draws nothing new that can be focused or read.
- **Very fast scrolling.** Dragging the scrollbar from top to bottom may briefly show placeholders where entries are not yet drawn. It never shows a wrong album, and it settles on correct entries when scrolling stops.
- **A window too small for one full row.** At 720 × 480 with enlarged text and the status area above the list, at least one entry is drawn and the list scrolls.
- **Albums with a missing folder.** Their entries keep the "Folder missing" marking and can be opened, as today. Drawing or dropping an entry touches no file.
- **Zoom or text size changes while the Library is open.** The list adapts without a reload and keeps the place marker.
- **Motion sensitivity.** Bringing an entry into view by keyboard does not animate when the system asks for reduced motion.

## Requirements *(mandatory)*

### Functional Requirements

**Bounded drawing**

- **FR-001**: In rows and in tiles, the Library MUST draw only the album entries that are in the visible part of the list plus a bounded margin before and after it.
- **FR-002**: The number of album entries drawn at once MUST NOT exceed the number that fits in three window heights of the list (the visible part plus at most one window height before and one after, counted in whole rows, a partly visible row counting as visible), plus the one entry that holds keyboard focus. This limit MUST be written down with the actual margin used, and MUST NOT depend on the size of the collection.
- **FR-003**: The entry that holds keyboard focus MUST stay drawn while it holds focus, wherever the list is scrolled, and MUST be counted within the limit of FR-002.
- **FR-004**: Placeholders shown for albums a running scan has not read yet MUST be bounded by the same rule.
- **FR-005**: The collection MUST NOT be present in the page in any hidden form (hidden entries, zero-size entries, entries moved off-screen). Only the drawn entries exist.
- **FR-006**: The scrollbar MUST represent the complete results, and every album of the results MUST be reachable by scrolling, by dragging the scrollbar, and by keyboard.
- **FR-007**: The list MUST NOT be paginated, truncated or capped at any number of albums.

**The whole collection**

- **FR-008**: Search, the collection counts, the shown count, the filters and sorting MUST be computed over the complete collection, and MUST give the same results and the same order as before this change.
- **FR-009**: Commands and links that act on or lead to an album MUST work for every album of the collection, whether or not its entry is drawn.
- **FR-010**: The loading state, the first-run state, the unreachable-folder state, the settings-unreadable state, the empty-collection state and the no-results state with its ways out MUST be preserved.
- **FR-011**: A collection that fits in the window MUST be drawn completely and MUST look and behave as before this change. The only differences allowed are the ones this specification asks for: entry heights made exactly uniform (FR-041 and the "Uniform entries" assumption: a few pixels on a tile without year and track count, on a placeholder and on a stacked row with a badge), the position and size each entry exposes (FR-025), and the keys of FR-027. No text, badge or marking may be cut off or removed to reach a uniform height.

**Keeping one's place**

- **FR-012**: Each view MUST have a place marker: one album of the results, chosen by FR-013, and where its entry sits in the window.
- **FR-013**: The place marker MUST be the album whose entry holds keyboard focus if that entry is at least partly in view; otherwise the open album if its entry is at least partly in view; otherwise the first album whose entry is fully in view from the top of the window.
- **FR-014**: When the list's width changes (the album panel docks or undocks, the window is resized, the panel is resized), the place marker MUST still be in view afterwards.
- **FR-015**: When the number of tile columns changes, by the collector's choice or by a width change, the row holding the place marker MUST be in view afterwards.
- **FR-016**: When the rows change between the side-by-side and the stacked layout, or the text size changes, the place marker MUST still be in view afterwards.
- **FR-017**: When albums are added to or removed from the results before the place marker by something other than the collector's own change of search, collection or sort (a running scan, a refresh after an event, a removal), the place marker MUST stay at the same place in the window.
- **FR-018**: Rows and tiles MUST each remember their own position, and each MUST be restored when the collector returns to that view, returns to the Library from another page, or closes an album, for as long as the app session lasts. The remembered position MUST name the album, so that it holds when the layout differs on return.
- **FR-019**: When the collector changes the search, the collection or the sort order, the list MUST show the start of the new results. If an album is open in the panel and is among the new results, its entry MUST be brought into view instead. Clearing a search is such a change: the position held before the search is not restored.
- **FR-020**: When the results become shorter than the current position, the list MUST show the end of the results. The window MUST never show empty space below the last album while albums exist above it.
- **FR-021**: When the remembered place marker is no longer among the results, the view MUST fall back to the nearest position that can be shown, and MUST NOT show empty space.
- **FR-022**: While the album panel covers the list, the list MUST keep its position, and closing the panel MUST show the list where it was.
- **FR-023**: A refresh of the collection that changes nothing in the results MUST NOT move the list or the focus.

**Keyboard and assistive technology**

- **FR-024**: Every album entry MUST remain a link to that album with the album's name as its accessible name, MUST show visible focus, and MUST mark the open album as current.
- **FR-025**: Every album entry MUST expose its position among the results and the number of results. The number MUST be that of the complete results, not of the entries drawn. Placeholders are not counted.
- **FR-026**: Tab and Shift+Tab on an album entry MUST move to the next or previous album in the results' order. When that album's entry is not drawn, it MUST be determined from the results' order, drawn, brought into view and then focused. On the last or first album they MUST leave the list as before. This holds on every platform; where the webview reaches links with Option+Tab (macOS, unless the system's keyboard navigation is on), Option+Tab and Shift+Option+Tab MUST behave the same way. The list MUST never hold keyboard focus captive: from any album entry, End followed by Tab MUST leave the list forward and Home followed by Shift+Tab MUST leave it backward, and the existing search shortcut (`/`) and F6 (with a docked panel) MUST keep working from a focused entry.
- **FR-027**: With focus on an album entry, Home and End MUST move focus to the first and last album of the results, and Page Up and Page Down MUST move focus by about one window of albums. No other new key is added. The keys of FR-026 and of this requirement, with the ways out of the list, MUST be listed in the app's Keyboard Shortcuts help.
- **FR-028**: Enter on an album entry MUST open the album and move focus to the panel's heading, as before.
- **FR-029**: Closing the album panel (Escape, the close button, browser Back) MUST return focus to that album's entry, identified by the album's identity, after the entry has been drawn and brought into view if needed.
- **FR-030**: When the album to return to is not among the results, focus MUST go to the Library's existing accessible fallback (the labelled list region, as set by the "keeping one's place" rules of the music-folder feature), and MUST never be left on the page body.
- **FR-031**: F6 MUST move focus between the docked panel and the open album's entry, drawing the entry first if needed. When the open album is not among the results, F6 MUST move to the first entry in view or, with no entry, to the list region.
- **FR-032**: A direct link to an album MUST open the panel for it and bring its entry into view, wherever in the collection it is.
- **FR-033**: While the album panel covers the list, the list MUST be inert: nothing in it can be focused or is exposed to assistive technology.
- **FR-034**: When the album whose entry holds focus leaves the results, focus MUST move to the list region.
- **FR-035**: Drawing and dropping entries while scrolling MUST NOT move keyboard focus, MUST NOT change what a screen reader has announced as the focused entry, and MUST NOT be announced.
- **FR-036**: Bringing an entry into view in response to a key MUST NOT animate when the system asks for reduced motion.

**Covers and live updates**

- **FR-037**: Covers MUST be requested only for album entries that are drawn. No cover is requested for the rest of the collection.
- **FR-038**: A cover, a missing-artwork placeholder, a failed-cover state, a "Folder missing" marking and a research status badge MUST always be shown on the album they belong to, including during fast scrolling and when an answer arrives after its entry was dropped and drawn again.
- **FR-039**: A cover that could not be loaded MUST show the placeholder for that album only, and MUST be tried again when that album's cover is replaced.
- **FR-040**: A replaced cover MUST be shown the next time the album's entry is drawn or, if it is drawn, without the collector doing anything, through the existing event-driven refresh.
- **FR-041**: An entry MUST have the same height whether its cover has arrived, failed or is absent, and whether or not it carries a badge. Late arrivals MUST NOT shift entries.
- **FR-042**: If any store of covers is added in the interface, it MUST have a stated upper bound and MUST honour cover replacement. Without such a store, the browser's own cache is used as today.
- **FR-043**: Scrolling, drawing and dropping entries MUST NOT start a scan, a lookup, matching, analysis or research, and MUST NOT write to the library or the catalog. The only requests they may cause are reads of covers.

**Measurement**

- **FR-044**: The repository MUST contain a generator for an ordered collection of 10,000 albums that produces the same collection every time, from generated data only.
- **FR-045**: The repository MUST contain a documented procedure that measures the version this change is based on and the candidate in the same way: release builds made identically, the same machine, the same window size, the same collection.
- **FR-046**: For each version, each view, and both with covers not yet prepared and with covers prepared, the procedure MUST record: the time from the collection being available to the first album entries being visible; the largest number of album entries drawn at once; frame times during a fixed scroll through the collection; the highest memory use.
- **FR-047**: For each version and view the procedure MUST record the time from a search keystroke to the updated list being painted, for at least 100 interactions, and report its 95th percentile.
- **FR-048**: Each of the measures of FR-046 MUST be repeated at least five times per view and configuration.
- **FR-049**: The raw samples MUST be kept with the feature's evidence, and a summary MUST give medians and a measure of spread.
- **FR-050**: The summary MUST name the operating system, the webview or browser and its version, the hardware, and the platforms that were not measured, and MUST label each result as taken in a browser or in the desktop app's own window. The desktop app's own window MUST be measured on at least one supported platform.
- **FR-051**: The comparison MUST measure the unmodified earlier version with all albums navigable. A version limited to a first part of the collection is not a valid baseline.
- **FR-052**: The evidence MUST show that drawing is bounded and that the median time to the first visible albums improved for rows and for tiles. Any measure that got worse MUST be investigated and reported.
- **FR-053**: Automated checks MUST assert counts and identities, never a duration measured on the machine that runs them.

**Verification**

- **FR-054**: Automated tests MUST cover a generated collection of 10,000 albums and compare it with 1,000 albums in a window of fixed size, counting the album entries drawn. No test may require all 10,000 entries to exist at once.
- **FR-055**: Automated tests MUST cover an empty collection, a single album, and a collection smaller than the window.
- **FR-056**: Automated tests MUST cover, in both views: reaching album 10,000 and returning to the first; opening album 9,500 by keyboard and by direct link; resizing with the panel open; changing columns; closing the panel; and after each the expected album, position and focus.
- **FR-057**: Automated tests MUST cover: a search that only the last album matches and clearing it; a filter and a search together; a change of sort order; a cover that arrives late; a scan result that arrives above the place marker; and the removal of the focused album.
- **FR-058**: The changed flow MUST be verified in the real app with the keyboard only, visible focus, enlarged text and announced status updates, at 720 × 480 and at 1280 × 860. Whatever could not be verified MUST be reported as not verified.
- **FR-059**: Whatever can only be verified on a Mac (measurements in the desktop app's window there, position announcements by its screen reader, keyboard travel in its webview and leaving the list with the system's keyboard navigation on and off) MUST be listed as checks in the repository's Mac validation script.

### Key Entities

- **Results**: the albums that match the current collection, search and sort order, in order. Everything the list shows and every keyboard move is derived from this, never from the entries drawn.
- **Window**: the part of the list the collector sees, with its width and height.
- **Drawn range**: the album entries that exist at a moment: those in the window, a margin on both sides, and the focused entry.
- **Place marker**: the album a view holds on to (FR-013) and where its entry sits in the window.
- **Remembered position**: one per view (rows, tiles), kept for the session: the place marker's album and offset.
- **Album entry**: one album's link in the list, a row or a tile, with its cover, its markings and its position among the results.
- **Generated collection**: 10,000 albums produced by the generator, the same every time, used by the tests (as data) and by the measurement (as a folder of files).
- **Measurement run**: one version, one view, one cover state, on one machine: its raw samples and its environment description.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In a window of fixed size, the number of album entries drawn for 10,000 albums equals the number drawn for 1,000 albums, in rows and in tiles, and is within the documented limit at every moment of a scroll from the first album to the last.
- **SC-002**: Every one of 10,000 albums can be reached and opened by keyboard alone and by mouse alone.
- **SC-003**: The median time from the collection being available to the first albums being visible is lower than on the version before this change, for rows and for tiles, measured on the same machine with at least five repetitions each.
- **SC-004**: Across the documented sequence (dock the panel, resize, change columns, switch views, leave and return, close the panel), the place marker is in view after every step, in 100% of the automated runs.
- **SC-005**: After opening album 9,500 and closing it, keyboard focus is on album 9,500's entry. Focus is never on the page body at any step of the keyboard scenarios.
- **SC-006**: Every focused album entry reports its position and the size of the results; album 9,500 of 10,000 reports exactly that.
- **SC-007**: With delayed covers and fast scrolling, zero entries show a cover that belongs to another album, and no cover is requested for an album whose entry was never drawn.
- **SC-008**: A scroll through all 10,000 albums causes no request other than cover reads, and no change to any file, catalog record or research request.
- **SC-009**: The measurement can be reproduced from the written procedure alone, and its evidence holds raw samples for both versions, both views and both cover states, with at least five repetitions each and at least 100 search interactions per configuration.
- **SC-010**: Collections of 0, 1 and a few albums show no visible or behavioural difference from the version before this change, apart from the differences FR-011 allows.
- **SC-011**: No automated check depends on a duration measured on the machine that runs it.

## Assumptions

- **Dependency.** The music-folder feature (spec `009-music-folder-browse`) is merged first. Its rules for keeping one's place are the base this feature builds on: the list is filled from the collection already held when the collector returns, the scroll position is restored once the list has content, focus falls back to the labelled list region, and an update to the list does not close the album, move focus or scroll. Its scan status area sits above the list and is not part of the list.
- **Uniform entries.** Within one view, at one width and one text size, all album entries have the same height: names are cut with an ellipsis and never wrap. This is nearly so today (a tile without year and track count, a placeholder and a stacked row with a badge can differ by a few pixels); this feature makes it exact.
- **Keys.** Tab and Shift+Tab move album by album, as today. Home, End, Page Up and Page Down are the only new keys. Arrow-key movement inside the list is not added; if wanted later it is separate work. Whether plain Tab reaches a link at all is the platform's rule and is not changed: on macOS the webview skips links on Tab unless the system's keyboard navigation is on, and reaches them with Option+Tab. Once an album entry has focus (by Option+Tab, by a key of FR-027, or because closing the panel or F6 put it there), Tab moves album by album on every platform, and the ways out of FR-026 apply.
- **The count announced.** The size announced with each entry is the number of albums in the current results (after collection and search), which is the number the page already shows.
- **The session.** Remembered positions last for the app session, as today. Restoring them after a restart of the app is not required.
- **Covers.** No store of covers is added in the interface; the webview's cache and the existing cover address (which changes when the cover changes) are used. Covers for the margin entries are loaded too; that is what "near the visible part" means.
- **Measurement scope.** The measurement is run by a person or an agent on one machine and reported with that machine's description. The desktop app's own window is measured on at least one platform; the platforms not measured are named. Browser measurements are diagnostics.
- **What counts as before.** The version before this change is the commit of the main branch this work is based on, built without modification.
- **Out of scope.** The Review page, the album panel's contents, the Activity panel and any other list are not changed. No backend, database or API change. No change to how search matches or how albums sort. The speed of merging scan results into the collection during a scan is measured if it shows up, and otherwise left to separate work.
- **Generated data only.** The tests and the measurement use generated albums, a scratch configuration folder and no network. No real library and no recorded third-party data is used.
