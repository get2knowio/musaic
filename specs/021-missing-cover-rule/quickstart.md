# Quickstart: verifying the cover rule

Generated music, a scratch config dir, `--verification-memory-secrets`, and invented catalog
and image answers (`--network replay`); never a real library, never a live request.

1. Six albums: one confirmed with no art; one with a picture in its third track only; one
   with `Folder.JPG`; one unconfirmed; one read-only; one confirmed whose image answer is not
   an image. Hash every file.
2. Settings → the rule → read the preview → activate. Hashes unchanged.
3. Scan. The scan sentence and Activity say one album is ready for a cover and five are left
   out, each with its reason. Hashes unchanged.
4. Open the list, approve. The one album's tracks carry the picture, `cover.jpg` exists,
   audio digests are unchanged, other tags are unchanged; the five others have the same
   bytes and modification times.
5. Activity → the run → Restore. Every track's hash equals step 1's; no `cover.jpg`.
6. Approve a new list; edit a tag in one track with another tool; Restore: that track is
   left with its edit and named; the others match step 1.
7. Pause during a 20-album list: no later album starts. Kill the process after a track:
   restart shows the album partly done with each file's state; nothing is written again.
8. Set the recovery space reading to zero (test seam, automated tests only): nothing is
   written.
9. Manual mode: the rule is unavailable; Assisted cover approval for one album works as
   before.
10. Keyboard only, visible focus, 200% text, status announcements, at 720 × 480 and
    1280 × 860.
