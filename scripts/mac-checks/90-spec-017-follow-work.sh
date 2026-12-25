# Spec 017 (connect once and follow assistant work): what needs the real desktop
# app on a Mac. The steps refer to specs/017-follow-assistant-work/quickstart.md;
# without that file (the spec is not on this branch) the checks are skipped.
#
# The app these checks open runs offline, so no album has a completed lookup and
# a preview of the whole library lists none to send. For albums to send, write
# the invented fixture and run the server on it (from rust/):
#
#   export MUSAIC_FIXTURE_DIR="$(mktemp -d)"
#   cargo test -p musaic-api --test research_fixture -- --ignored --nocapture
#   cargo run -p musaic-api -- --config-dir "$MUSAIC_FIXTURE_DIR/config" \
#     --verification-memory-secrets --network offline

if [ -f "$ROOT/specs/017-follow-assistant-work/quickstart.md" ]; then
  USE_APP=1

  manual spec-017-voiceover "VoiceOver reads each state and each change once" \
"   (fixture) With VoiceOver on (Cmd+F5), send research, then claim and complete a
   request with musaic-cli. Review's rows, the album panel and Activity each read
   the request's state once; each change is announced once, and focus does not
   move."

  manual spec-017-tab "Tab and Option+Tab through setup" \
"   In Research all with no assistant, choose Connect an assistant. With
   \"Keyboard navigation\" off and then on, Tab (Option+Tab when off) reaches
   every button and field of setup, focus is always visible, and Show the
   preview again brings it to what changed."

  manual spec-017-claude-step "The Claude Desktop step in the packaged window" \
"   In the packaged app, setup shows Connect Claude Desktop inside the dialog;
   its confirmation opens above it and Cancel returns there. \"Claude Code, or
   another program\" opens with the keyboard."

  manual spec-017-copy "Copy instructions in the packaged webview" \
"   With a request waiting, press Copy instructions in Review, then paste into a
   text editor: the whole sentence arrives. If the app says it could not copy,
   record that: the text must be shown selected."

  manual spec-017-escape "Escape in setup goes back one step" \
"   In setup inside the dialog, Escape returns to the preview with the ticks and
   hint kept; a second Escape closes the dialog."

  manual spec-017-text-size "Text at 200% at 720 x 480 and 1280 x 860" \
"   (fixture) Zoom to 200% at each size. In setup, Review, the album panel and
   Activity nothing is cut off or out of reach and nothing scrolls sideways."

  stop_app
else
  note "spec-017: specs/017-follow-assistant-work is not on this branch; its checks were skipped."
fi
