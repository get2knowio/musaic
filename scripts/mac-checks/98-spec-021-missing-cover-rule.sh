# Spec 021 (add missing covers with verified recovery): what needs the real
# desktop app on a Mac. The steps refer to
# specs/021-missing-cover-rule/quickstart.md; without that file (the spec is not
# on this branch) the checks are skipped.

if [ -f "$ROOT/specs/021-missing-cover-rule/quickstart.md" ]; then
  USE_APP=1

  manual spec-021-approve "A list approved in the packaged window" \
"   Settings, Cleanup: preview and turn on the cover rule. Online, with a few
   albums whose release you confirmed and that have no art, Prepare a list now
   and approve it. Before approving no file's modification time changed; after,
   each listed track carries the picture and its folder has cover.jpg."

  manual spec-021-quit "Quitting in the middle of a run" \
"   Approve a list of 20 or more albums and quit while it writes. Reopen: the run
   is shown as it stands, a partly done album names each file, and nothing is
   written again."

  manual spec-021-restore "A restore" \
"   From Activity, restore one written album. Its tracks are the bytes they were
   (compare with shasum from a copy taken before) and cover.jpg is gone. Edit a
   tag of one track of another written album, restore it: that file is left and
   named."

  manual spec-021-case "cover.jpg on a case-insensitive volume" \
"   On the default (case-insensitive) volume, give one confirmed album a
   COVER.JPG or Folder.JPG and prepare a list: it is left out and the file is
   unchanged."

  manual spec-021-voiceover "VoiceOver and the cover rule" \
"   With VoiceOver on (Cmd+F5), prepare and approve a list. That the list is
   ready and that the run finished are each said once, and focus does not move."

  manual spec-021-keyboard "The cover rule by keyboard" \
"   With \"Keyboard navigation\" off and then on, Tab (Option+Tab when off): turn
   the rule on, prepare, untick, approve, restore, and discard from Activity.
   Focus is always visible; at 200% text at 720 x 480 nothing is cut off."

  stop_app
else
  note "spec-021: specs/021-missing-cover-rule is not on this branch; its checks were skipped."
fi
