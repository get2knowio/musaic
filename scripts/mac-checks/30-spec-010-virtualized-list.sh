# Spec 010 (virtualize the album list and cover grid): what needs the real
# desktop app on a Mac. The steps refer to
# specs/010-virtualized-album-list/quickstart.md; without that file (the spec is
# not on this branch) the checks are skipped.
#
# The checks past the drawn range need a large collection. Generate it and point
# the app at it (from rust/, in the Python environment of CLAUDE.md, "Tests and
# test data"):
#
#   python3 ../scripts/bench/gen_bench_library.py --out ../work/bench/library
#   MUSAIC_CHECK_LIBRARY="$PWD/../work/bench/library" ../scripts/validate_on_mac.sh --only spec-010

if [ -f "$ROOT/specs/010-virtualized-album-list/quickstart.md" ]; then
  # The measurement needs two builds made as scripts/bench/README.md says.
  if [ -n "${MUSAIC_BENCH_BASELINE:-}" ] && [ -n "${MUSAIC_BENCH_CANDIDATE:-}" ] &&
    [ -d "$ROOT/work/bench/library" ]; then
    auto spec-010-measurement "The Library measurement in WKWebView (hours)" \
      python3 "$ROOT/scripts/bench/run_library_bench.py" \
      --baseline "$MUSAIC_BENCH_BASELINE" --candidate "$MUSAIC_BENCH_CANDIDATE" \
      --library "$ROOT/work/bench/library" --work "$ROOT/work/bench/run" --out "$OUT_DIR/spec-010-bench"
  else
    note "spec-010: not measured (set MUSAIC_BENCH_BASELINE and MUSAIC_BENCH_CANDIDATE and generate work/bench/library; see scripts/bench/README.md)."
  fi

  if [ -z "${MUSAIC_CHECK_LIBRARY:-}" ]; then
    note "spec-010: MUSAIC_CHECK_LIBRARY is not set; the app opens the small library, too small for most of these checks."
  fi

  USE_APP=1

  manual spec-010-voiceover "VoiceOver reads an album far down with its position" \
"   Turn VoiceOver on (Cmd+F5). Put focus on an album far down (End, then
   Shift+Tab a few times): it is read as a link with the album's name and its
   position among the results, such as \"9,500 of 10,000\"."

  manual spec-010-tab "Tab and Option+Tab past the drawn range, both ways" \
"   From the first album hold Tab (Option+Tab while System Settings, Keyboard,
   \"Keyboard navigation\" is off) well past one screen, then Shift+Tab back.
   Focus moves album by album, stays visible and never disappears. Do it once
   with keyboard navigation off and once with it on."

  manual spec-010-leaving "Leaving the list from a deep album" \
"   With keyboard navigation off, then again on: put focus on an album far down
   by opening it and pressing Escape. Plain Tab moves to the next album. Then
   each of these leaves the list with focus visible where it lands: \"/\"; End
   then Tab; Home then Shift+Tab; F6 with the panel open. \"?\" lists these
   keys."

  manual spec-010-paging "Home, End, Page Up and Page Down" \
"   On a focused album, in rows and in tiles: End goes to the last album and
   Home to the first; Page Down and Page Up move by one window of albums, the
   focused one always visible."

  manual spec-010-return "Focus back on the album after closing" \
"   Open an album far down with Enter, scroll the list to the top, press
   Escape: focus is back on that album, and it is in view."

  manual spec-010-place "The place while the panel docks and the window changes" \
"   Scroll far down, open an album, resize the window narrower and wider (past
   the width where the panel covers the list) and shorter, change the tile
   columns, switch rows and tiles, go to Review and back. The album you were at
   stays in view each time."

  manual spec-010-text-size "Enlarged text at 720 x 480 and 1280 x 860" \
"   Zoom with Cmd+Plus twice at each size, in rows and in tiles. End, Home,
   Enter and Escape: nothing overlaps, no gaps appear, the last album can be
   reached and focus stays visible."

  manual spec-010-scrolling "Fast scrolling shows no wrong cover" \
"   Drag the scrollbar quickly from top to bottom and back, then stop. Scrolling
   is smooth enough to use, blank stretches fill at once, covers match their
   album's number and albums without artwork show the placeholder."

  stop_app
else
  note "spec-010: specs/010-virtualized-album-list is not on this branch; its checks were skipped."
fi
