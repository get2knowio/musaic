# Real app pass (T071)

Run on Linux with the server build and `frontend/dist`, offline, on a scratch config dir
with memory secrets and the invented fixture of `research_fixture.rs`. Chromium driven by
Playwright, by keyboard (Tab, Space, Enter, Escape). The assistant was a script calling the
bundled `musaic-cli`, with `events/poll` over `musaic-cli mcp` to stand for listening. It
is no real host; none is recorded as verified.

## Verified

- Three albums ticked in Review, **Research the 3 selected albums**, a hint typed, **Connect
  an assistant**, an assistant added, **Show the preview again**: the hint stayed, the change
  was said and focused, nothing was queued until **Send**.
- Escape in setup goes back to the preview, with the focus on the button; a second Escape
  closes the dialog.
- After sending with nobody listening, the result says who to ask. With the clipboard
  refusing, the instructions are shown selected.
- A poll, two claims and two answers moved Review from waiting to queued to in progress to
  answered, with changes announced; focus did not move in Review. In the album panel the
  focus was on **Cancel** when the answer arrived and moved to the banner.
- The panel's **Review the suggestion** opens Review on that album, its row open, "From
  Helper.", evidence and uncertainty; after **Preview changes** the differing value is
  counted and shown.
- Activity: the queued request, "An assistant is listening and has not taken it yet", and
  the batch's counts.
- After restarting the server, readiness said the assistant last listened at the time
  before the restart. (Memory secrets do not survive a restart, so the script could not
  authenticate again.)
- At 720 × 480 and 1280 × 860, 100% and 200% (root font size): setup, preview, Review and
  Activity showed no sideways scrolling or cut-off control in what this feature added.

Found and fixed here: the waiting notice read "Waiting: no assistant…" after a colon, and
the album panel said twice that a request with a card was waiting. The pass was not repeated
after the second fix, which a component test covers.

## Seen, not from this feature

The albums list behind the dialog and a group row's album links overflow sideways in
Review. At 200% the Library's header overlaps the list, and in the album panel an
**Ignore** button of a finding is cut off (1280 × 860), as is one unlabelled control
(720 × 480). Not compared against `main`.

## Not run

A real host picking up work unprompted; a screen reader; the packaged desktop window;
macOS and Windows beyond CI; the usability study (`../study/`).

The pass did not revoke an assistant that held work or edit an album with a queued request;
`cargo test -p musaic-app` covers those.

Screenshots (invented library): `sent-waiting.png`, `review-waiting.png`,
`panel-answered.png`, `review-preview.png`, `setup-720x480-200.png`.
