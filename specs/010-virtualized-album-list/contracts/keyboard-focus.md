# Contract: keyboard and focus in the Library list

"Results" is the complete ordered list of matching albums. "Reveal" means: find the album in the results, draw its entry, bring it into view without animation, and only then touch the DOM.

## Keys on a focused album link

| Key | Effect |
| --- | --- |
| Tab | Focus the next album of the results, revealed first. On the last album: the browser's default (focus leaves the list forward). |
| Shift+Tab | Focus the previous album, revealed first. On the first album: the browser's default (focus leaves backward). |
| Home / End | Focus the first / the last album of the results. |
| Page Down / Page Up | Focus the album `visibleRows × columns` further / back, stopping at the ends. |
| Enter | Open the album (the link's own activation); focus moves to the panel's heading, as today. |
| Any other key | Not handled. No arrow keys. |

Option+Tab counts as Tab, because WebKit on macOS reaches links that way unless keyboard navigation is on. Ctrl or Meta with any of these keys is not handled.

With focus on the list region itself (not on a link), no key is handled: the browser's scrolling keys work as today.

## Focus that comes into the list

| From | Lands on |
| --- | --- |
| Tab from the controls before the list | The first album link in page order: the first drawn entry, which the browser brings into view. |
| Shift+Tab from the controls after the list (the panel) | The last album link in page order. |
| F6 from the docked panel | The open album's entry, revealed. If the open album is not in the results: the first entry in view; with no entry, the list region. |
| Closing the panel (Escape, the close button) | The album's entry, revealed. If it is not in the results: the labelled list region, then `<main>` (spec 009's order). Never `<body>`. |
| Browser Back that closes the panel while the panel had focus | The same. |
| An album opened from another page and closed | Back to that page, as today; the list is not touched. |

## Focus that would be lost

| Event | Focus |
| --- | --- |
| The focused entry scrolls out of the drawn rows | Stays: the entry remains drawn while it has focus. |
| The focused album leaves the results (a refresh, a removal, a filter change arriving from the address) | The list region. |
| The panel covers the list while an entry has focus | The panel's heading, as today (`DetailSheet` moves it); the list is inert. |
| Entries are drawn or dropped by scrolling, a cover loads, a badge changes, scan results arrive | Unchanged. Nothing is announced. |

## Rules

1. No focus hand-off asks the DOM for an album's link before the album was looked up in the results and revealed.
2. A reveal for focus uses `focus({ preventScroll: true })` after the scroll offset was set, so the browser does not scroll a second time.
3. Reveals never animate.
4. Every album link is a Tab stop, as today. There is no roving tab stop and no `aria-activedescendant`.
5. The visible focus ring and the `aria-current` marking of the open album are unchanged.
6. While the list is inert, none of the above applies: nothing in it can be focused.

## What tests assert (`pages/libraryKeyboard.test.tsx`, rows and tiles, 10,000 albums)

- End: `document.activeElement` is album 10,000's link, its position reads 10000 of 10000. Home: album 1.
- From the last drawn link, Tab: the active element is the next album by index, and it is inside the window. Repeated across the range edge 100 times in each direction, the active element's index advances by exactly one each time.
- Focus album 3, scroll (by `scrollTop`) to the end, Tab: the active element is album 4.
- Tab on album 10,000 and Shift+Tab on album 1 are not prevented.
- Page Down from album 1 lands `visibleRows × columns` further; near the end it stops at the last album.
- Album 9,500: End, then Shift+Tab to it or a deep link `/library/<id>`; Enter opens it and the panel's heading has focus; scroll the list to the start; Escape: the active element is album 9,500's link and it is in view.
- F6 with the open album's entry not drawn: the entry is drawn and focused. F6 again: the panel's heading.
- Close with the album filtered out: the active element is the list region.
- A snapshot without the focused album: the active element is the list region.
- At no step is `document.activeElement` the body.
