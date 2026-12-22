# Contract: the Library's view state

Builds on the address contract of `frontend/src/lib/libraryLinks.ts` as changed by spec 008 (`finding` belongs to the open panel and is never remembered).

## What is kept, and where

| State | Held in | Survives closing the panel | Survives leaving the Library and returning | Survives an app restart |
| --- | --- | --- | --- | --- |
| Collection (`filter`) | address | yes | yes | not required |
| Search (`q`) | address | yes | yes | not required |
| Sort, view | address | yes | yes | not required |
| Open album | address (`/library/<id>`) | n/a | yes | not required |
| Scroll position, per view | `sessionStorage` | yes | yes | not required |
| Focused entry | derived | yes: the album's entry | the list region | not required |

## Rules

1. Closing the panel (Escape, the close button, Back) changes only the path segment: collection, search, sort and view are untouched, and `finding` is dropped.
2. After closing, focus is on the album's entry in the list. If that entry is not in the list any more (filtered out, removed), focus is on the list region, which is focusable and labelled. Focus is never left on `<body>`.
3. The scroll position of the list is the same after closing as before opening, also when the panel covered the list (narrow window).
4. Returning to the Library through the Sidebar restores the remembered address and then the scroll position, once the list has content. The list is drawn from the cached snapshot at once; it is not shown empty first.
5. An album opened from another page (Review, Settings, a notification) is not remembered as the Library's state, neither its address nor where it scrolls the list. Closing it returns to that page, as today.
6. A scan, a snapshot refresh or any event that updates the list does not close the open album, move focus or change the scroll position.
7. "All albums" remains the full reset (clears collection, search and the open album; keeps sort and view).

## What tests assert

- From `?filter=…&q=…&sort=…&view=list`, scrolled: Enter on an entry, Escape. The address without the album segment equals the address before, the scroll offset is equal, and `document.activeElement` is that entry.
- The same in tiles view, and with a row width that makes the panel cover the list.
- Library → Review → Library (Sidebar): the address, the open album and the scroll offset are restored.
- Review → an album → close: back on Review; then Sidebar → Library shows the Library's own earlier state.
- With an album open, a snapshot replacement leaves the panel open and `document.activeElement` unchanged.
