# Spec 014 (approve one album, recover interrupted changes): what needs the
# real desktop app on a Mac. The steps refer to
# specs/014-approve-one-album/quickstart.md; without that file (the spec is not
# on this branch) the checks are skipped.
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

if [ -f "$ROOT/specs/014-approve-one-album/quickstart.md" ]; then
  USE_APP=1

  manual spec-014-voiceover "VoiceOver on Approve, the outcome and Activity" \
"   (editions) With VoiceOver on (Cmd+F5), choose an edition and Approve. The
   approval, the end of the save and a partly saved result are each announced
   once. Activity lists the save with its state, and it can be opened and
   dismissed."

  manual spec-014-tab "Tab and Option+Tab reach Approve and the outcome" \
"   (editions) With System Settings, Keyboard, \"Keyboard navigation\" off and
   then on: Tab (Option+Tab when off) reaches every tick, Approve, Close and the
   outcome's buttons; focus is always visible and returns where it was."

  manual spec-014-ime "An input method's Enter does not approve" \
"   With a Japanese or Chinese input method, type in a field of the dialog and
   commit with Enter, then press Enter again. Nothing is approved: no file
   changes and no save appears in Activity."

  manual spec-014-force-quit "A force quit during a save is accounted for" \
"   (editions) On a copy of an album, Approve and force quit at once (Cmd+Opt+Esc).
   Reopen. The album says a save did not finish; each change is listed as saved
   or not saved, nothing is written again, and the preview offers only the rest."

  manual spec-014-case-rename "A case-only rename on a case-insensitive volume" \
"   (editions) Approve a change that only alters the case of a file name. The
   file has the new spelling in Finder, the album shows the same tracks, and a
   rescan marks nothing Missing."

  manual spec-014-text-size "Enlarged text at 720 x 480 and 1280 x 860" \
"   (editions) Zoom with Cmd+Plus twice at each size. Nothing is cut off, the
   page does not scroll sideways, and Approve and Close stay reachable."

  stop_app
else
  note "spec-014: specs/014-approve-one-album is not on this branch; its checks were skipped."
fi
