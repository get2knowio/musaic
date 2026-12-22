# Spec 008 (scoped cleanup actions): what its pull request lists as not
# verified, because it needs the real desktop app on a Mac. The steps refer to
# specs/008-scoped-cleanup-actions/quickstart.md; without that file (the spec
# is not on this branch) the checks are skipped.

if [ -f "$ROOT/specs/008-scoped-cleanup-actions/quickstart.md" ]; then
  USE_APP=1

  manual spec-008-shell "The desktop shell opens and scans the folder" \
"   In the app, choose the music folder printed above. The scan should finish
   and Library should list the synthetic albums. Later checks use this window."

  manual spec-008-quickstart "Quickstart steps in the packaged window" \
"   Follow specs/008-scoped-cleanup-actions/quickstart.md in this window. In
   particular: Review narrowed to one album offers no bulk Fix all and says
   why; individual fixes still work; a stale link asks for a reset."

  manual spec-008-keyboard "Keyboard only, with visible focus" \
"   Repeat the Review steps without the mouse. Note: WebKit moves focus to
   links only with Option+Tab unless Keyboard navigation is on in System
   Settings > Keyboard. Every control reached must show where focus is, and
   closing a dialog must return focus to what opened it."

  manual spec-008-cmd-enter "Cmd+Enter never applies" \
"   Open a hint dialog (Suggest a fix on a finding), type a hint and press
   Cmd+Enter: it may move to the confirmation step, but nothing is written or
   sent until the confirmation's own button is pressed. Cancel leaves the
   album unchanged."

  manual spec-008-ime "Enter that accepts input-method text does not submit" \
"   Switch to an input method that composes (Japanese, Pinyin). In the hint
   field, the artist-sort field and a My Tags field, type and press Enter to
   accept the candidate: the text is accepted and nothing is applied or added."

  manual spec-008-voiceover "VoiceOver announces status changes" \
"   Turn VoiceOver on (Cmd+F5). In Review: the stale-link notice, the reason
   no bulk action is offered, and a failed-request row are each announced when
   they appear, and the bulk confirmation reads its scope and file effects."

  manual spec-008-text-size "Enlarged text at 720 x 480 and 1280 x 860" \
"   Resize the window to about 720 x 480, then 1280 x 860, and zoom with
   Cmd+Plus twice at each. Dialogs stay within the window, their buttons stay
   reachable, and failed-request rows wrap instead of overflowing."

  stop_app
else
  note "spec-008: specs/008-scoped-cleanup-actions is not on this branch; its checks were skipped."
fi
