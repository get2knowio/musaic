# Data model: Browse a 10,000-album collection without losing one's place

Nothing here is stored in the database. All of it is derived in the UI on each render, except the remembered position (`sessionStorage`) and the measurement files (the evidence directory).

## Results

The albums that match the current collection, search and sort order, in order. Computed in `pages/Library.tsx` as today (`applyFilter`, `filterAlbums`, `sortAlbums`).

| Field | Meaning |
| --- | --- |
| `albums` | The ordered array of albums. |
| `indexOf` | Album id → index, built once per results array. Every "where is this album" question is answered here, never by a DOM query. |
| `key` | The triple (`q`, `filter`, `sort`) from the address. A change of the key is the collector's own change. |
| `placeholders` | Number of scan placeholders after the albums (0 when a search or a collection is active). |

Rules: the set size announced is `albums.length`. Placeholders are entries of the range but not members of the set.

## Geometry

What `lib/listGeometry.ts` reads from layout for one view.

| Field | Meaning |
| --- | --- |
| `windowHeight`, `windowWidth` | The scrolling element's client size. |
| `entryHeight` | Height of one entry (a row, or a tile), measured from a drawn entry. |
| `gap` | Space between rows (0 in rows view, the grid gap in tiles). |
| `padTop` | Space above the first row inside the scrolling element (padding and, in rows view, the column header). |
| `columns` | 1 in rows view; the fixed count or the resolved automatic count in tiles. |
| `known` | False until the first measurement; the first batch is drawn meanwhile. |

Derived: `rowPitch = entryHeight + gap`; `rows = ceil((albums + placeholders) / columns)`; `totalHeight = padTop + rows × rowPitch − gap + padBottom`.

## Drawn range

Output of `lib/virtualRange.ts`.

| Field | Meaning |
| --- | --- |
| `firstRow`, `lastRow` | Rows drawn, inclusive: the visible rows plus the margin on each side, clamped to the results. |
| `firstIndex`, `lastIndex` | The entries those rows hold. The last row may be partly filled. |
| `padBefore`, `padAfter` | Heights standing in for the rows not drawn. |
| `pinned` | The index of the focused entry when it lies outside the rows drawn; otherwise none. |

Rules: `margin = min(visibleRows, max(minimum, ceil(visibleRows / 2)))`, minimum 3 (rows) or 1 (tiles). Drawn entries ≤ `(visibleRows + 2 × margin) × columns + 1`. With `known = false` the range is the first batch. With zero results the range is empty.

## Place marker

Output of `lib/placeMarker.ts` for the current window.

| Field | Meaning |
| --- | --- |
| `id` | The album held on to: the focused entry's if in view, else the open album's if in view, else the first entry fully in view. |
| `offset` | Distance from the top of the window to the top of that entry's row. |

Transitions:

| Event | Effect |
| --- | --- |
| Geometry changes (width, height, columns, entry height) | New scroll offset = row top of `id` − `offset`, clamped to `[0, totalHeight − windowHeight]`. |
| Results change, key unchanged | The same; if `id` left the results, keep the previous scroll offset, clamped. |
| Results change, key changed | Scroll to 0; or reveal the open album when it is in the results. |
| The collector scrolls | The marker is chosen anew. |
| The list is covered (inert) | Nothing is chosen, stored or moved. |

## Remembered position

One per view, in `sessionStorage` under the existing keys `mm.library.scroll.list` and `mm.library.scroll.tiles`.

| Field | Meaning |
| --- | --- |
| `id` | The place marker's album. |
| `offset` | Its offset in the window. |
| `below` | From its row to the bottom of the window, negative when cut off there: tells whether a shorter window shows less of it. |
| `top` | The scroll offset at the time, used when `id` is not in the results. |
| `results` | The search, collection and sort it was left in. In other results the view starts at the start. |

Rules: written after scrolling settles (one write per frame at most) and never while covered or while the list is empty. A stored bare number is read as `top`. Restored once per mount of the view, when the results and the geometry are known (spec 009's rule). While the geometry is not known, only `top` is written and it is restored unclamped.

## Album entry

One album's presence in the page.

| Attribute | Source |
| --- | --- |
| key | The album id (never the slot's index). |
| link target, name, `aria-current`, `data-album-id` | As today. |
| `aria-posinset` | Index in the results + 1. |
| `aria-setsize` | `albums.length`. |
| cover | `coverUrl(album)`; failure state keyed by that address. |
| markings | "Folder missing", "no art", the research status from the active-jobs map: as today. |

## Reveal request

What a caller asks of the list (`revealAlbum`).

| Field | Meaning |
| --- | --- |
| `id` | The album. |
| `focus` | Whether to focus its link after it is drawn. |
| `align` | `nearest` (default: no scroll when fully in view) or `start`. |
| result | `shown`, or `absent` when the album is not in the results (the caller then uses the fallback). |

While the geometry is not known a reveal draws the entry (pinned if it is outside the first batch) and focuses it, and sets no scroll offset.

## Measurement

Files, written by the runner. See [contracts/benchmark.md](./contracts/benchmark.md).

| Entity | Fields |
| --- | --- |
| Environment | date, machine model, CPU, memory, operating system and version, webview or browser and version, display or virtual display, rendering (hardware or software), window size, the two commits, fixture digest, tool versions. |
| Configuration | version (`baseline`, `candidate`), surface (`native`, `browser`), view (`rows`, `tiles`), covers (`unprepared`, `prepared`). |
| Sample | configuration, repetition number, measure name, value or array of values, unit. |
| Summary row | configuration, measure, number of samples, median, minimum, maximum, interquartile range; for search-to-paint also the 95th percentile. |
