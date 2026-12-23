# Contract: keeping one's place in the Library list

Builds on spec 009's `contracts/library-view-state.md`. That contract says what is kept (address, scroll per view, focus); this one says how the place survives when the list's layout or content changes, now that a scroll offset alone no longer names an album.

Where spec 009's rules 3 and 6 say "the scroll position does not change", they mean what the collector sees. With a windowed list that is the place marker's position in the window: when albums arrive above the marker, the scroll offset in pixels grows so that the marker does not move. When nothing above the marker changes, the offset in pixels is equal too, which is what spec 009's tests assert.

## The place marker

One album per view and where its row sits in the window:

1. the album whose entry holds keyboard focus, if that entry is at least partly in view;
2. else the open album, if its entry is at least partly in view;
3. else the first album whose entry is fully in view from the top of the window.

Once chosen, the marker is held through every change below, until the collector scrolls, moves focus, or opens or closes an album. (Chosen anew at each change it would wander: in tiles one album more moves an album a slot along its row, and another then comes first.)

With neither 1 nor 2 there is no marker at the very start of the list, or where only a scan's placeholders are in view: the scroll offset is kept, so a list nobody scrolled stays at its start while a scan fills it.

## What each change does

| Change | Result |
| --- | --- |
| The album panel docks, undocks or is resized | The marker's row is at the same offset from the top of the window (or as near as the ends of the list allow). Where a shorter window or an entry of another height would show less of the album there than before, it is brought in whole instead: the marker stays in view (spec FR-014, FR-016, SC-004). The offset itself is not forgotten: when the window grows back, so does it. |
| The window is resized; the scan status area above the list appears, changes height or goes | The same. |
| Rows switch between side-by-side and stacked; text size or zoom changes | The same. |
| Tile columns change (the collector's choice, or the width) | The row that now holds the marker is at the same offset. |
| Albums arrive or leave before the marker (a scan, a refresh after an event, a removal) | The marker stays at the same offset. Nothing visibly jumps. |
| A refresh that changes nothing | No scroll, no focus change, no write to storage. |
| The marker's album leaves the results (not by the collector's own change) | The scroll offset is kept, clamped to the results. |
| The collector changes search, collection or sort | The list is at its start. If an album is open and among the results, its entry is brought into view instead. |
| The results become shorter than the current offset | The window shows the end of the results. Never empty space below the last row while rows exist above. |
| The panel covers the list (narrow window) | Nothing is chosen, stored or moved while covered. On uncovering, the list is where it was; if the width differs, the marker rule above applies. |
| Switching between rows and tiles | Each view shows its own remembered position. If the search, collection or sort changed since it was left, the view is at its start, as for a change made in it. The same on returning from another page to other results. |
| A key, F6 or closing the panel (also by Back) takes the collector to an album | That is the view's remembered position from then on. |
| Leaving the Library and returning; opening and closing an album | The view's remembered position is restored (spec 009 rules 3 and 4). |
| Closing a panel that covered the list since before the list could be measured (a direct link in a narrow window) | The album's entry is brought into view and focused; the list does not go to its start. |
| A direct link to an album | Once the results are available, the album's entry is brought into view (nearest). It does not become the view's remembered position until the collector scrolls or the panel closes. |

## The remembered position

- Key: `mm.library.scroll.<view>` in `sessionStorage` (unchanged).
- Value: `{"v":1,"id":"<album id>","offset":<px>,"below":<px>,"top":<px>,"results":"<search, collection and sort>"}`; `below` is the space from the album's row to the bottom of the window, negative when it was cut off there; `id`, `offset` and `below` are left out without a marker. A bare number (written by the code before this change) is read as `top`.
- Restore: only into the results it was left in (`results`; a value without it is always restored): by `id` and `offset` when the album is in the results (in view, as above, when the window is shorter now); else by `top`; clamped either way. Once per mount of the view, when the results and the geometry are known.
- Not written while the list is empty, covered, or before the first restore.
- While the geometry is not known (`known` false, as in jsdom without the fake layout): `id` and `offset` are left out and only `top` is written; `top` is restored as it is, not clamped; no marker is re-applied; and a reveal draws and focuses the entry without setting a scroll offset. This is what keeps spec 009's tests valid without a change to them.

## What tests assert (`pages/libraryPlace.test.tsx`, rows and tiles)

- At album 9,500: dock the panel (row narrower), narrow until the panel covers, widen, resize the window height, close. After each step album 9,500's link is drawn and its row's computed offset in the window equals the offset before the step (or the clamped value at the ends).
- Tiles: columns automatic → 3 → 7 → automatic at album 9,500; the same assertion per step.
- Rows: across 460 px (stacked) in both directions.
- A scan `album` event that sorts before the marker: `scrollTop` grows by exactly one row pitch when it starts a new row above (rows view: always), and the marker's offset is unchanged.
- Two views: scroll rows to album 3,000 and tiles to album 7,000; switch twice; each returns to its album.
- Search for the last album's title: one result, `scrollTop` 0. Clear it: `scrollTop` 0, the first album drawn.
- A filter that leaves 12 albums while at album 9,500: `scrollTop` 0 and no space below the last row.
- With an album open that matches the new search: its entry is drawn and in view.
- The tests of spec 009 for this contract's base (`pages/libraryFlow.test.tsx`) pass unchanged.
