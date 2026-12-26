# Spec 019 (research after scans, opt in): what needs the real desktop app on a
# Mac. The steps refer to specs/019-auto-research-after-scans/quickstart.md;
# without that file (the spec is not on this branch) the checks are skipped.

if [ -f "$ROOT/specs/019-auto-research-after-scans/quickstart.md" ]; then
  USE_APP=1

  manual spec-019-dispatch "Turning it on and one dispatch in the packaged window" \
"   Add an assistant that may take research (Settings, Assistants). Settings,
   Cleanup, Research after scans: Turn on, read the confirmation, Turn on. Copy
   two album folders in and scan, online. Activity says how many were sent to
   research after the scan; the group is titled \"sent after a scan\"."

  manual spec-019-restart "Quitting between the scan and the dispatch" \
"   With it on and the network off, copy an album folder in, scan, and quit while
   Activity still says it is not sent yet. Turn the network on and reopen: it is
   sent once, and only once after another restart."

  manual spec-019-voiceover "VoiceOver says a dispatch and a pause once" \
"   With VoiceOver on (Cmd+F5), let a scan's requests be sent, then add a second
   assistant. Each is said once, focus does not move, and reopening the window
   says neither again."

  manual spec-019-keyboard "On, agree again, cancel and off by keyboard" \
"   With \"Keyboard navigation\" off and then on, Tab (Option+Tab when off): turn it
   on, agree again after a pause, cancel waiting requests, turn it off. Focus is
   always visible; at 200% text at 720 x 480 nothing is cut off."

  stop_app
else
  note "spec-019: specs/019-auto-research-after-scans is not on this branch; its checks were skipped."
fi
