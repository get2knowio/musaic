# Contract: the Review page

## Rows

- Permission requests first, then album rows and group rows in the snapshot's order.
- An album row: title (link, opens the album decision first), summary by kind
  ("No cover · 2 tag problems · suggestion ready"), a note when work is in progress or the
  folder is missing, one next-action control, "More" to expand, "Skip for now".
- The next action of a request (failed, question, suggestion) expands its row at that
  request, where today's controls are; its details load then. A finding with no fix offers
  "Open the album".
- The row of a Missing album lists its items without fix, Preview, Apply or Send again;
  Ignore, Discard and Cancel stay.
- Expanded: every item on its own line with the controls it has today (fix or Resolve,
  Ignore; Preview, Apply, Dismiss, Send again, Cancel, Undo). Request details load on
  expansion.
- One collapsed height for every row; expanded rows are measured. Rows are drawn a window
  at a time.

## Heading and filters

- Heading: "N albums need you", with "at least" when `incomplete` is not empty; filtered:
  "M of N albums · <filter>". Requests: "K requests" beside it.
- Filter rail as today (All, Assistant requests, Suggestions, Failed research, each check,
  Ignored), each number labelled with its unit; a check's number is findings.
- Bulk action: offered exactly where `bulkOffer` offers it today, confirming findings.

## Empty states (exactly one)

Before these: the first read still loading, and the stale-link message. A permission
request waiting with no album is "No albums need you" beside "1 request", and every
matching row skipped offers "Show skipped"; neither is all clear.

1. Filter matches nothing → "No album matches this filter." + Clear filter.
2. Work in progress → "Still working." + Open Activity.
3. `incomplete` or `checks_failed` not empty → "This list may be incomplete." + what.
4. Otherwise → "All clear."

The scan summary uses the same four conditions through one shared function.

## Focus and announcements

- A linked finding or request: its row is scrolled to and expanded, the item focused,
  announced once.
- A row that leaves while focused: focus to the next row, else the heading; polite status
  message.
- A refresh never moves focus or scroll. A returned suggestion is announced politely.
- Skip moves focus to the next row. "Show skipped (n)" brings them back.
- Back from an album opened from a row restores the row's focus and the list's position.

## Links kept

`check`, `kind`, `album`, `finding`, `job`, `show=ignored`, `ignored=1`, `all=1`, the
redirects from `/attention`, `/health`, `/jobs`, and the stale-link message with Reset.
