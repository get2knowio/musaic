# Spec 015 (research all unresolved albums): what needs the real desktop app on a
# Mac. The steps refer to specs/015-research-all-unresolved/quickstart.md;
# without that file (the spec is not on this branch) the checks are skipped.
#
# The app these checks open runs offline, so no album has a completed lookup and
# a preview of the whole library lists none to send. For albums to send, write
# the invented fixture and run the server on it, pair an assistant in Settings,
# then use Safari (from rust/):
#
#   export MUSAIC_FIXTURE_DIR="$(mktemp -d)"
#   cargo test -p musaic-api --test research_fixture -- --ignored --nocapture
#   cargo run -p musaic-api -- --config-dir "$MUSAIC_FIXTURE_DIR/config" \
#     --verification-memory-secrets --network offline

if [ -f "$ROOT/specs/015-research-all-unresolved/quickstart.md" ]; then
  USE_APP=1

  manual spec-015-voiceover "VoiceOver reads the counts, the rows and each status once" \
"   (fixture) With VoiceOver on (Cmd+F5), open Review and arrow to a row: its
   checkbox is read with the album's name. Open Research all: the counts and
   each album's checkbox are read. \"Preview ready\" is announced once. Confirm:
   \"Finished\" and the number queued are announced once."

  manual spec-015-tab "Tab and Option+Tab reach every control" \
"   (fixture) With System Settings, Keyboard, \"Keyboard navigation\" off and then
   on: Tab (Option+Tab when off) reaches the header action, the selection
   buttons, every checkbox, the hint, Send, Stop and Close, and focus is always
   visible."

  manual spec-015-ime "An input method's Enter in the hint sends nothing" \
"   (fixture) With a Japanese or Chinese input method, type in the hint and
   commit with Enter, then press Enter again. Nothing is queued: Activity lists
   no new batch."

  manual spec-015-text-size "Enlarged text at 720 x 480 and 1280 x 860" \
"   (fixture) Zoom with Cmd+Plus twice at each size. In Review and in the dialog
   nothing is cut off or out of reach, the page does not scroll sideways, and
   Cancel and Send stay visible."

  manual spec-015-escape "Escape closes only the dialog" \
"   Open an album, then \"Research this album…\" from its panel, and press
   Escape. The dialog closes, the panel stays, and focus is back on the button."

  stop_app
else
  note "spec-015: specs/015-research-all-unresolved is not on this branch; its checks were skipped."
fi
