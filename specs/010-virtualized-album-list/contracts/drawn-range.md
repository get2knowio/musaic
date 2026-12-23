# Contract: what the Library draws

Applies to both views of the Library list: rows (`components/AlbumList.tsx`) and tiles (`components/TileGrid.tsx`), through `components/VirtualAlbums.tsx`.

## The limit

Let `visibleRows = ceil(windowHeight / rowPitch) + 1` (the extra row covers a row cut at both edges), `margin = min(visibleRows, max(minimum, ceil(visibleRows / 2)))` with `minimum` 3 in rows view and 1 in tiles, and `columns` 1 in rows view.

```text
drawn album links + drawn placeholders  ≤  (visibleRows + 2 × margin) × columns + 1
```

The `+ 1` is the entry that holds keyboard focus when it lies outside the drawn rows. The bound does not contain the number of albums. It is always inside the spec's limit of three window heights counted in whole rows, plus the focused entry (FR-002): `margin ≤ visibleRows`, so the drawn rows never exceed `3 × visibleRows`.

Numbers the tests assert, with the fake layout of `src/test/layout.ts` (entry heights fixed by the helper: 44 px rows, 280 px tiles, 16 px tile gap):

| View | Window | Columns | visibleRows | margin | Most links drawn (no outside focus) |
| --- | --- | --- | --- | --- | --- |
| rows | 1280 × 700 | 1 | 17 | 9 | 35 |
| rows | 720 × 300 | 1 | 8 | 4 | 16 |
| tiles | 1280 × 700 | 5 | 4 | 2 | 40 |
| tiles | 720 × 300 | 3 | 3 | 2 | 21 |

(The window heights are those of the list region, below the page's bars, not of the app window.) At the start and the end of the list fewer are drawn, because the margin is clamped. The implementation may tune the margin; if it does, this table and the tests change in the same commit.

## Rules

1. The number of album links in the page equals the number for 1,000 albums and for 10,000 albums at the same window, offset and view.
2. Nothing else holds albums in the page: no hidden entries, no zero-size entries, no off-screen copies, no serialized list in an attribute.
3. The list's scrollable height equals the height all results would have. The scrollbar is the browser's own.
4. Entries are keyed by album id. An element is never reused for another album.
5. Before layout is known, the first batch is drawn: 24 rows in rows view, 4 rows in tiles (with automatic columns not yet resolved, counted as 7 columns, the largest fixed count). A collection that fits the batch is drawn completely and behaves as before this change. In a browser the batch is replaced by the measured range in a layout effect, before the first paint, so no painted frame holds more than the limit; where layout is never known (jsdom without the fake layout) the batch is all that is drawn, plus an entry a reveal asked for.
6. Zero results draw nothing; the page's empty and no-results states are rendered outside the list, as today.
7. Scan placeholders follow the albums in the same range. They are not links, carry no position and are not counted in the set size.
8. While the scrolling element is inert (covered by the album panel) the range is not recomputed.
9. Recomputing the range causes no request other than the covers of newly drawn entries.

## Semantics

```text
scrolling element   (existing; labelled region, tabIndex -1, inert while covered)
└── list            role="list"
    ├── list item   role="listitem" aria-posinset="9500" aria-setsize="10000"
    │   └── link    <a data-album-id href="/library/<id>…" aria-current?>  name: the album
    └── …
```

- `aria-setsize` is the number of albums in the results (after collection and search).
- `aria-posinset` is the album's 1-based index in the results' order.
- The rows view's column header stays outside the list element.
- In tiles the list item is the grid child and the link fills it.

## Covers and markings

- An `<img>` exists only inside a drawn entry; its `src` is `coverUrl(album)`.
- A failed load shows the placeholder for that album and that address. A new address (the cover was replaced) is tried again.
- An entry's height does not depend on its cover's state or on its markings.
- No cover store is added in the UI.

## What tests assert

- `lib/virtualRange.test.ts`: for 0, 1, 7, 1,000 and 10,000 entries, columns 1 and 3 to 7, offsets at the start, the middle, the end and beyond the end: the rows, the indexes, the paddings, the count against the formula, the partial last row, the pinned index.
- `lib/virtualRange.test.ts`, for the limit at every moment of a scroll: with 10,000 entries the offset is stepped from 0 to the end in thirds of a row pitch, for each row of the table, and the count never exceeds the table's number; for every index the reveal offset puts its row fully inside the window and inside the drawn rows.
- `pages/libraryLarge.test.tsx`: at the same window and the same scroll offset (offset 0, and the offset of album 500, which both collections have) the count for 1,000 and for 10,000 albums is equal; away from both ends it is exactly the table's number, and at the ends it is the smaller number `virtualRange` gives, because the margin is clamped. For 10,000 albums also at album 5,000 and at the end. With focus on an entry outside the range: count + 1. Rule 2 by counting every element that carries an album id or an album title in the page.
- 0, 1 and 5 albums: all drawn, `scrollHeight` not above the window, the empty states unchanged.
