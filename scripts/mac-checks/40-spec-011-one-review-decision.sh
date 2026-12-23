# Spec 011 (one row per album in Review): what needs the real desktop app on a
# Mac. The steps refer to specs/011-one-review-decision/quickstart.md; without
# that file (the spec is not on this branch) the checks are skipped.
#
# The checks past the drawn range need a large collection needing attention.
# Generate it and point the app at it (from rust/, in the Python environment of
# CLAUDE.md, "Tests and test data"):
#
#   python3 ../scripts/bench/gen_bench_library.py --out ../work/bench/library
#   MUSAIC_CHECK_LIBRARY="$PWD/../work/bench/library" ../scripts/validate_on_mac.sh --only spec-011

if [ -f "$ROOT/specs/011-one-review-decision/quickstart.md" ]; then
  if [ -z "${MUSAIC_CHECK_LIBRARY:-}" ]; then
    note "spec-011: MUSAIC_CHECK_LIBRARY is not set; the app opens the small library, too small for the checks past the drawn range."
  fi

  USE_APP=1

  manual spec-011-voiceover "VoiceOver reads a Review row and its status messages once" \
"   Turn VoiceOver on (Cmd+F5) and open Review. A row is read with its album,
   summary, next action and position (\"3 of 1,200\"); its More button says
   collapsed, then expanded. Skip a row, then have a focused row leave (fix its
   last finding) and, if an assistant is connected, let a result return: each is
   spoken once."

  manual spec-011-badge "The sidebar number is read as albums or requests" \
"   Move VoiceOver to Review in the sidebar. The number is read with its unit,
   albums or requests, never as a bare number."

  manual spec-011-tab "Tab and Option+Tab through rows past the drawn range" \
"   In Review hold Tab (Option+Tab while System Settings, Keyboard, \"Keyboard
   navigation\" is off) well past one screen, then Shift+Tab back; then End,
   Home, Page Down and Page Up from a row. Focus never disappears. Do it once
   with keyboard navigation off and once with it on."

  manual spec-011-menu "Show Review and Show Activity from the menu bar" \
"   In the packaged window: View, Show Review (Cmd+2) and Show Activity. Close
   Activity with Escape: focus is back where it was."

  manual spec-011-text-size "Enlarged text at 720 x 480 and 1280 x 860" \
"   Zoom with Cmd+Plus twice at each size. Closed rows keep one height with
   nothing cut off, an opened row leaves no gap, and every control stays
   reachable with visible focus."

  stop_app
else
  note "spec-011: specs/011-one-review-decision is not on this branch; its checks were skipped."
fi
