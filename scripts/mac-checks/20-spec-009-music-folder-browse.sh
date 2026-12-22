# Spec 009 (choose a music folder and browse without side effects): what its
# pull request lists as not verified, because it needs the real desktop app on
# a Mac. The steps refer to specs/009-music-folder-browse/quickstart.md;
# without that file (the spec is not on this branch) the checks are skipped.

if [ -f "$ROOT/specs/009-music-folder-browse/quickstart.md" ]; then
  USE_APP=1

  manual spec-009-chooser "The native folder chooser, and cancelling it" \
"   On the first screen (\"Where's your music?\") press \"Choose music folder…\"
   and cancel the chooser: nothing changes, no message appears and focus is
   back on the button. Open it again and choose the music folder printed
   above: the list fills, the status reads scanning and then complete or
   checking, and no further question is asked."

  manual spec-009-one-scan "One scan, and none from looking around" \
"   While the status still shows a scan (use Rescan if it ended), go to Review
   and back and open and close three albums. In the config folder's
   server.log there is one POST /api/scan/start per scan you asked for and no
   GET /api/scan/stream."

  manual spec-009-unreadable "A folder that cannot be opened" \
"   In Terminal: mkdir a scratch folder and chmod 000 it. Use \"Enter a path
   manually\" with that path: the refusal says the folder can't be opened, the
   text is kept and no scan starts. Restore the mode (chmod 755) afterwards."

  manual spec-009-folder-away "The folder goes away and comes back" \
"   Quickstart section 3, steps 1 to 4: rename the music folder, then use
   \"Scan again\" and Rescan. Either \"Can't reach your music folder\" is shown
   or the scan stops without saving; no album is shown as missing. Quit and
   reopen with the folder still away: the unreachable page, no scan. Rename
   it back and press \"Check again\": the list as before, nothing missing."

  manual spec-009-missing-album "A missing album, Check again and removal" \
"   Quickstart section 3, steps 5 to 7: move one album's folder out and scan.
   Its panel shows the last path, since when and \"Check again\". \"Remove from
   library…\" opens with focus on Cancel; Escape and Cancel remove nothing and
   return focus. Move the folder back while the dialog is open: the dialog
   closes and the album is present."

  manual spec-009-reveal "Show in file manager" \
"   Open an album and press \"Show in file manager\": Finder opens with the
   album's folder selected, and nothing in the album changes."

  manual spec-009-lookup "Look up this album, offline" \
"   Open an album and press \"Look up this album\": the result says MusicBrainz
   could not be reached, not that there is no match. Close the panel, open
   another album and come back: the same result is shown. \"Match by audio\"
   without a key explains the key and links to Settings. (A real match by
   audio needs a key and the network; skip it unless you mean to make live
   requests.)"

  manual spec-009-place "Keeping one's place" \
"   Quickstart section 5: search, change the sort, scroll half-way, open an
   album with Enter and close it with Escape. The scroll position is the same
   and the focus ring is on that album. Go to Review and back: the same list.
   Open an album from Review and close it: back on Review, and Library still
   has its own scroll position."

  manual spec-009-keyboard "Keyboard only, with visible focus" \
"   Tab through an open album (Option+Tab reaches links unless Keyboard
   navigation is on in System Settings > Keyboard): My Tags, the cover
   action, Show in file manager and Audio analysis are reachable, each shows
   where focus is and each shows its sentence about what it changes. After
   removing an album focus is on the list, not lost."

  manual spec-009-voiceover "VoiceOver announces each scan status once" \
"   Turn VoiceOver on (Cmd+F5) and run a scan: scanning, then complete or
   checking, are each announced once. The status is not read again every time
   the number of findings changes or a background check pass ends. A refused
   path and \"Still not found\" after Check again are announced."

  manual spec-009-text-size "Enlarged text at 720 x 480 and 1280 x 860" \
"   Resize the window to about 720 x 480, then 1280 x 860, and zoom with
   Cmd+Plus twice at each. The scan status never squeezes the album list to
   nothing. Known and tracked separately: at 720 x 480 the open album's
   footer button can be partly off screen; note how much of it is reachable."

  stop_app
else
  note "spec-009: specs/009-music-folder-browse is not on this branch; its checks were skipped."
fi
