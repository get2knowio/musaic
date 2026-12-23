# Contract: keyboard and focus in the Library list

"Results" is the complete ordered list of matching albums. "Reveal" means: find the album in the results, draw its entry, bring it into view without animation, and only then touch the DOM.

## Keys on a focused album link

| Key | Effect |
| --- | --- |
| Tab | Focus the next album of the results, revealed first. On the last album: the browser's default (focus leaves the list forward). |
| Shift+Tab | Focus the previous album, revealed first. On the first album: the browser's default (focus leaves backward). |
| Home / End | Focus the first / the last album of the results. |
| Page Down / Page Up | Focus the album `pageRows × columns` further / back, stopping at the ends. `pageRows` is the number of rows that fit in the window beside the revealed entry's 8 px margin, at least 1. It is not `visibleRows`, which counts the rows cut at both edges: with that, the rows between two pages would never be shown. |
| Enter | Open the album (the link's own activation); focus moves to the panel's heading, as today. |
| Any other key | Not handled. No arrow keys. |

Option+Tab counts as Tab, and Shift+Option+Tab as Shift+Tab, because WebKit on macOS reaches links that way unless keyboard navigation is on. Ctrl or Meta with Tab, and any modifier with Home, End, Page Up or Page Down, is not handled.

With focus on the list region itself (not on a link), no key is handled: the browser's scrolling keys work as today.

The handler prevents the default only for the keys of this table, and for Tab and Shift+Tab only when there is a neighbour. Every other key reaches the page as before, in particular `/` (the search shortcut), `?`, `,`, F6 and Escape.

## One behaviour on every platform, and the way out

Tab on a focused album link moves to the next album on macOS, Windows and Linux alike, whatever the system's keyboard navigation setting. What differs by platform is only how focus gets onto a link in the first place, which this feature does not change: on macOS, WebKit skips links on plain Tab unless keyboard navigation is on, and reaches them with Option+Tab. Focus also arrives on a link without any Tab: by Home, End, Page Up and Page Down, by closing the panel, by Back and by F6. A collector on a Mac with keyboard navigation off can therefore stand on an album link where WebKit's own plain Tab would have skipped every link. The list must not hold them there.

From any album link, at any depth of the results, there is always a way out:

| Keys | Focus goes to | Key presses |
| --- | --- | --- |
| `/` | The search field (the existing shortcut; the list's handler leaves the key alone). | 1 |
| End, then Tab (or Option+Tab) | The control after the list: the browser's default from the last album. | 2 |
| Home, then Shift+Tab (or Shift+Option+Tab) | The control before the list: the browser's default from the first album. | 2 |
| F6, with a docked panel | The panel's heading. | 1 |

Tab on the last album and Shift+Tab on the first are never prevented, so the browser's own rule decides where focus lands (on macOS with keyboard navigation off: the next control that is not a link). The four rows above, and the keys of the first table, are listed in the Keyboard Shortcuts dialog under "Library" and in `docs/desktop.md`.

## Focus that comes into the list

| From | Lands on |
| --- | --- |
| Tab from the controls before the list | The first album link in page order: the first drawn entry, which the browser brings into view. On macOS with keyboard navigation off, plain Tab skips the links, as it does today, and Option+Tab lands here. |
| Shift+Tab from the controls after the list (the panel) | The last album link in page order. The same platform rule applies. |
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
- Page Down from album 1 lands `pageRows × columns` further; near the end it stops at the last album. Pressed repeatedly, it leaves no row out of view between one window and the next, and neither does Page Up.
- Album 9,500: End, then Shift+Tab to it or a deep link `/library/<id>`; Enter opens it and the panel's heading has focus; scroll the list to the start; Escape: the active element is album 9,500's link and it is in view.
- F6 with the open album's entry not drawn: the entry is drawn and focused. F6 again: the panel's heading.
- Close with the album filtered out: the active element is the list region.
- A snapshot without the focused album: the active element is the list region.
- The way out, from album 5,000 of 10,000 with the panel docked, in rows and in tiles: `/` puts focus on the search field; End then Tab puts focus inside the panel; Home then Shift+Tab puts focus on the last control before the list. The same with Alt held on the Tab. The list's handler did not prevent `/`, `?`, `,`, F6 or Escape.
- The Keyboard Shortcuts dialog lists, under "Library", Tab / Shift+Tab, Home / End, Page Up / Page Down and how to leave the list.
- At no step is `document.activeElement` the body.

## What a Mac must show (`scripts/mac-checks/30-spec-010-virtualized-list.sh`)

jsdom has no platform Tab rule, so the tests above prove the handler, not WebKit. On a Mac, with keyboard navigation off and again with it on: Option+Tab (and plain Tab when it is on) enters the list and travels past the drawn range in both directions; with focus on a deep album put there by closing the panel, plain Tab moves to the next album; `/`, End then Tab, Home then Shift+Tab and F6 each leave the list, and focus is visible where it lands.
