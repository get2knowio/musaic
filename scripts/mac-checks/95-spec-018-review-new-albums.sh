# Spec 018 (review only new albums after a rescan): what needs the real desktop
# app on a Mac. The steps refer to specs/018-review-new-albums/quickstart.md;
# without that file (the spec is not on this branch) the checks are skipped.

if [ -f "$ROOT/specs/018-review-new-albums/quickstart.md" ]; then
  USE_APP=1

  manual spec-018-summary "The summary and the limited view in the packaged window" \
"   Scan, copy in two album folders (one without a cover), scan again. The status
   above the Library names what was found; Review N new albums opens only them;
   Show everything shows the backlog. Quit and reopen: the same summary."

  manual spec-018-voiceover "VoiceOver reads the summary once" \
"   With VoiceOver on (Cmd+F5), scan. The summary is read once when the scan ends
   and once when its count becomes final, not again as findings change, and focus
   does not move."

  manual spec-018-keyboard "The summary and the limited view by keyboard" \
"   With \"Keyboard navigation\" off and then on, Tab (Option+Tab when off) reaches
   Review new, Review everything, Retry and Dismiss, and in Review Show
   everything; focus is always visible. At 200% text at 720 x 480 nothing is cut
   off or out of reach."

  manual spec-018-case "A folder respelled by case is not new" \
"   On the default (case-insensitive) volume, change the case of one album
   folder's name in Finder. Scan, then Rescan: each time the summary counts it
   neither as new nor as missing."

  stop_app
else
  note "spec-018: specs/018-review-new-albums is not on this branch; its checks were skipped."
fi
