## Notes on this run

**Tiles, baseline: one launch per cover state, not five.** A baseline launch in
tiles took 26 to 30 minutes here (rows: about 13), so only one of each was run.
Rows have five launches per version and cover state; tiles have five for the
candidate. The baseline tiles numbers are single observations: no spread is
known. The baseline and the summary tasks (T018, T067) are therefore not complete for tiles, and
SC-003 (a lower median over at least five launches) and SC-009 are shown for rows only: for
tiles the one baseline launch per cover state points the same way and proves no median.

**Measured before the review fixes.** The candidate here is the implementation as
first written. The place-keeping, paging and focus fixes made in the review of it
are not in these numbers; the drawn range, covers and entries did not change.

**How it was run.** One container, one runner at a time, nothing else running.
The runner was stopped once between pairs and started again with `--views rows`
(the launch it had just begun was dropped, unrecorded). The baseline is the
tree at `f7109c8` with only the harness changes; the candidate is the same tree
plus the uncommitted work of spec 010 (the run does not commit). The two sets of
binaries are identical; only the built UI differs. Rows and tiles have the same
collection (digest in `environment.json`, equal to the committed one).

**What the probe does** (both versions, `scripts/bench/README.md`): it holds back
the scan the app would start by itself (which would be what got measured), and it
scrolls in 200 steps each way, so a frame time here is the time one large step
took, not a frame of smooth scrolling.

**Not measured:** macOS, Windows, and Linux on a real display; software
rendering under a virtual display says little about frame times on a real screen.
The optional browser set was not run.

**What got worse.**

- *Covers served in a launch with covers prepared* (rows: median 23, 0 to 46,
  against 0; tiles: 18 against 5). The candidate's unprepared launch before it
  only ever asked for the covers of albums it drew (841 served in rows, against
  9,000), and a request given up when its entry left the window is not in the
  webview's cache, so a few are asked for again. They are small local requests.
  For tiles the 5 is one launch.
- *Covers served versus finished* (unprepared, candidate: 841 served, 25
  finished as the page sees it). Entries are removed during the scripted scroll
  before their image has arrived. A request given up leaves no entry in the page's
  resource timing, which both `cover_requests_*` measures count from, so for the
  candidate `cover_requests_started` leaves those out too and must not be read as
  all that was asked for: `cover_requests_served` is. No pile-up was seen: the list at rest asks for
  a few dozen at most, so holding requests back while scrolling was not filed.

No other median got worse in rows; in tiles no other figure is worse than the single
baseline launch. N7: the app writes a report line for the first request
of each path in a selftest run; every version pays for it.
