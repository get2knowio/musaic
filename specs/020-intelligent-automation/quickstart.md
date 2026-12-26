# Quickstart: checking spec 020

Scratch config dir, memory secrets, never a real library. `--network offline` answers no
lookup, so the steps that evaluate (4 to 9) need `--network replay --replay-dir <dir>` with
synthetic answers in the replay transport's layout, written by an ignored test under a temp
dir and never committed.

1. Start the server on an empty config dir. Settings → Cleanup shows three modes,
   Assisted selected.
2. Choose Intelligent automation. Status is "not activated". Scan a library: nothing is
   confirmed, no lookup is made by the rule.
3. Open the preview: counts, timing, effects, the never list, lookups, stops. Activate.
   Nothing changes at once.
4. Add the six acceptance albums (unique release; two plausible editions; missing
   durations; rejected release; group only; folder that goes missing) and scan. One album
   is confirmed; Activity shows one run, one confirmed, five not, each with its reason.
   Hash every file before and after: identical.
5. Pause during a run of several albums: no further confirmation. Resume: the rest once.
6. Report the completion again, restart mid-run: nothing twice, nothing lost.
7. Restore a backup, then change the library folder, then change the mode: each lapses
   consent and says so.
8. Run now over the library: cancel at the list (nothing changed); approve (only listed
   albums that still qualify).
9. Repeat step 4 in each mode with research after scans off and on: six runs.
10. Keyboard only, enlarged text, 720 × 480 and 1280 × 860.
