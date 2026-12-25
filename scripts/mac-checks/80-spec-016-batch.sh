# Spec 016 (approve a reviewed batch in Assisted mode): what needs the real
# desktop app on a Mac. The steps refer to
# specs/016-approve-reviewed-batch/quickstart.md; without that file (the spec is
# not on this branch) the checks are skipped.
#
# A batch holds catalog matches and missing covers. The offline app has stored
# matches only if the library was looked up before, and no covers, which come
# from a lookup of editions. For albums with both, write the invented fixture of
# this spec and run the server on its recorded answers, then use Safari (from
# rust/):
#
#   export MUSAIC_FIXTURE_DIR="$(mktemp -d)"
#   cargo test -p musaic-api --test batch_fixture write_the_fixture -- --ignored
#   cargo run -p musaic-api -- --config-dir "$MUSAIC_FIXTURE_DIR/config" \
#     --verification-memory-secrets --network replay \
#     --replay-dir "$MUSAIC_FIXTURE_DIR/replay"
#
# Set the library to $MUSAIC_FIXTURE_DIR/library, scan, stop the server, then
#   cargo test -p musaic-api --test batch_fixture store_the_matches -- --ignored
# start it again, and look up the editions of Night Drive, Sunday and Tides.
#
# The checks marked (fixture) need it.

if [ -f "$ROOT/specs/016-approve-reviewed-batch/quickstart.md" ]; then
  USE_APP=1

  manual spec-016-voiceover "VoiceOver on the ticks, the totals, progress and Activity" \
"   (fixture) With VoiceOver on (Cmd+F5), tick two album rows in Review and open
   Preview batch: each tick is read with the album's name. Untick a change: the
   new totals are announced once. Approve: the start and the end are announced
   once, and not every album in between. Activity reads the batch's state,
   counts and albums."

  manual spec-016-tab "Tab and Option+Tab reach every control of a batch" \
"   (fixture) With System Settings, Keyboard, \"Keyboard navigation\" off and then
   on: Tab (Option+Tab when off) reaches the entry and its menu, the scope and
   sort lists, the pages, every tick, Approve, Stop and Close. Focus is always
   visible, stays in the dialog, and returns to the control that opened it."

  manual spec-016-ime "An input method's Enter does not approve" \
"   (fixture) With a Japanese or Chinese input method, open the preview and
   commit an input with Enter on each list and tick, then press Enter again.
   Nothing is approved: no file changes and no batch appears in Activity."

  manual spec-016-force-quit "A force quit during a batch is accounted for" \
"   (fixture) On a copy of several albums, Approve and force quit at once
   (Cmd+Opt+Esc). Reopen. Activity shows the batch as interrupted, with each
   album as saved, unfinished or not reached; nothing further is written."

  manual spec-016-two-spellings "A folder known under two spellings on a case-insensitive volume" \
"   On a case-insensitive volume, have two album rows whose stored paths differ
   only in case and are one folder. Preview batch: neither is offered, and both
   are listed as sharing a folder."

  manual spec-016-text-size "Enlarged text at 720 x 480 and 1280 x 860" \
"   (fixture) Zoom with Cmd+Plus twice at each size. Nothing is cut off, the page
   does not scroll sideways, and Approve, Stop and Close stay reachable."

  stop_app
else
  note "spec-016: specs/016-approve-reviewed-batch is not on this branch; its checks were skipped."
fi
