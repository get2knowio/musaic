# Spec 013 (compare editions, preview exact changes): what needs the real
# desktop app on a Mac. The steps refer to
# specs/013-edition-compare-preview/quickstart.md; without that file (the spec
# is not on this branch) the checks are skipped.
#
# The app these checks open runs offline: a lookup of editions says it cannot
# look up. The checks marked (editions) need editions held, which the offline
# app cannot fetch. For those, write the invented fixture and run the server on
# its recorded answers, then use Safari (from rust/):
#
#   export MUSAIC_FIXTURE_DIR="$(mktemp -d)"
#   cargo test -p musaic-api --test editions_fixture -- --ignored --nocapture
#   cargo run -p musaic-api -- --config-dir "$MUSAIC_FIXTURE_DIR/config" \
#     --verification-memory-secrets --network replay \
#     --replay-dir "$MUSAIC_FIXTURE_DIR/replay"

if [ -f "$ROOT/specs/013-edition-compare-preview/quickstart.md" ]; then
  USE_APP=1

  manual spec-013-voiceover "VoiceOver reads the comparison and its status once" \
"   (editions) Open Compare editions with VoiceOver on (Cmd+F5). The table's
   cells are read with their row (the edition) and column headers, at a wide
   and a narrow window. Choose an edition: the preview is announced once.
   Change a tag of the album elsewhere: out of date is announced once. Ask for
   an edition that cannot be worked out: the failure is announced once."

  manual spec-013-tab "Tab and Option+Tab reach every control" \
"   (editions) In the dialog, with System Settings, Keyboard, \"Keyboard
   navigation\" off and then on: Tab (Option+Tab when off) reaches every button,
   tick, disclosure and field, the scroll area scrolls by the arrow keys, and
   focus is always visible."

  manual spec-013-ime "An input method's Enter in the hint sends nothing" \
"   With a Japanese or Chinese input method, type in the hint and commit with
   Enter, then press Enter again. Nothing is looked up: no \"Looking up…\" and
   no offline message until Look up editions is pressed."

  manual spec-013-cover "A cover dropped and pasted is shown, not written yet" \
"   In the packaged window, drop an image file on \"Artwork of your own\", then
   copy an image and paste there. Each is shown as supplied by you. The album's
   folder is unchanged."

  manual spec-013-text-size "Enlarged text at 720 x 480 and 1280 x 860" \
"   (editions) Zoom with Cmd+Plus twice at each size. Nothing is cut off or out
   of reach, the page does not scroll sideways, and Skip and Done stay
   visible."

  manual spec-013-escape "Escape closes only the dialog" \
"   Open an album, then Compare editions from its panel, and press Escape. The
   dialog closes, the panel stays, and focus is back on Compare editions."

  stop_app
else
  note "spec-013: specs/013-edition-compare-preview is not on this branch; its checks were skipped."
fi
