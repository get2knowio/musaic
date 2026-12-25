# Quickstart: validating spec 018

Scratch config dir, memory secrets, a COPY of the generated library, `--network offline`.

1. Scan; make an older backlog (remove a cover, break a tag) and scan again.
2. Copy in three album folders (one without a cover), edit an album-level tag (such as
   the genre) in an existing album,
   move two folders out, scan (they go Missing), move them back.
3. Scan. Expect "3 new albums · 1 needs review · 1 changed · 2 folders returned" (offline
   the count reads "at least 1", because "tags out of sync" needs the network; the final
   state is tested with the replay transport) and "Review 1 new album", which opens exactly one album; "Show everything" shows the
   backlog; the navigation's number is the total.
4. Add another album, scan: the first scan's link still lists one album.
5. Restore a snapshot; change the library folder: the old link asks for a reset.
6. Cancel a scan mid-way; unmount-style abort: no record, no summary, nothing Missing.
7. Forced Rescan of an unchanged library: nothing new, nothing changed. Respell a folder
   (case), Rescan: not new, not missing.
8. Compare files, catalog decisions and the research queue before and after: identical.
9. Keyboard at 720 × 480 and 1280 × 860, 100% and 200% text.

Tests: `cargo test -p musaic-db --test scan_commits`, `-p musaic-services --test
scan_record`, `-p musaic-app --test ops_scan_records`, `-p musaic-api --test
scan_records_http`; `npx vitest run src/lib/scanStatus.test.ts src/components/ScanStatus.test.tsx src/lib/reviewScope.test.ts`.
