# Spec 020 (intelligent automation): what needs the real desktop app on a Mac.
# The steps refer to specs/020-intelligent-automation/quickstart.md; without that
# file (the spec is not on this branch) the checks are skipped.

if [ -f "$ROOT/specs/020-intelligent-automation/quickstart.md" ]; then
  USE_APP=1

  manual spec-020-activate "Activation and one run in the packaged window" \
"   Settings, Cleanup: choose Intelligent automation, Preview and activate, read
   the dialog, activate. Copy an album folder in and scan, online. Activity shows
   one run; each album says whether it was confirmed and why. No file's
   modification time changed."

  manual spec-020-restart "Quitting in the middle of a run" \
"   With the rule active, copy several album folders in, scan, and quit while
   Activity still says albums are to be looked at. Reopen: the run goes on, and
   no album is decided twice."

  manual spec-020-voiceover "VoiceOver says a finished run once" \
"   With VoiceOver on (Cmd+F5), let a run finish. It is said once, focus does not
   move, and reopening the window does not say it again."

  manual spec-020-keyboard "Activate, pause and Run now by keyboard" \
"   With \"Keyboard navigation\" off and then on, Tab (Option+Tab when off):
   activate, pause and resume from Activity, and Run now from Settings up to the
   list, then discard it. Focus is always visible; at 200% text at 720 x 480
   nothing is cut off."

  stop_app
else
  note "spec-020: specs/020-intelligent-automation is not on this branch; its checks were skipped."
fi
