# Contract: the scan status shown on the Library page

One status above the list, rendered by `components/ScanStatus.tsx` from `lib/scanStatus.ts`. Exactly one status is shown at a time. What is announced is a separate visually hidden region (`role="status"`, polite): each status of a scan once. Changing numbers (folders read, items to review, albums), a later check sweep and coming back to the page announce nothing.

Counts are written as "1 album" / "N albums". `<reason>` is the scan's own message. `<folder>` is the configured path.

| Status | When | Headline | Detail | Action | Dismiss |
| --- | --- | --- | --- | --- | --- |
| scanning | a scan is starting, running or being cancelled | "Scanning your music…" ("Cancelling…" once asked) | "N of M folders read. You can browse what is already here." | Cancel | no |
| checking | the scan saved; checks are running or waiting | "Scan complete: N albums in your library." | "Checks are running in the background; what they find is listed in Review." | Review findings, once there is something to review | yes |
| complete | the scan saved; nothing skipped; checks idle | "Scan complete: N albums in your library." | "Checks found K items to review." or "Checks found nothing to review." (only from findings read after the checks reported, and with no check whose last run failed) | Review findings, when K > 0 | yes |
| verified empty | the scan saved and the collection has no album; also, with no scan in this session, a stored collection that has a scan time and no album (one never scanned is not verified empty) | "No FLAC albums in this folder" | "Musaic read `<folder>` and found no folders with FLAC files. Each album should be a folder of .flac files somewhere inside it." | Choose another folder… (and a typed path) | no (it is the page's empty state) |
| partial | the scan saved and skipped items | "Scan saved: N albums. S items were skipped." | "Their names cannot be stored (not valid text). They are listed in the app's log. Everything else was read." | Review findings, when there is something to review | yes |
| cancelled | the collector stopped the scan | "Scan cancelled. Nothing was saved." | "The library still shows its previous scan (N albums)." when there is one | Scan again | no, until acted on or replaced |
| failed | the scan failed, or stopped without saving because too many albums seemed to have vanished or the music folder went away | "The scan failed. Nothing was saved." / "Scan stopped without saving." | "`<reason>` No album was marked missing. The library still shows its previous scan (N albums)." For the stopped case also: "Check that the drive is connected, then scan again." | Scan again | no, until acted on or replaced |
| lost contact | the connection to a running scan dropped and its state is not known | "Lost contact with the scan." | "It may still be running. Nothing is started to find out." | Check again (re-reads the state; starts nothing) | no, until resolved |

Rules:

- "complete" never appears for a scan that did not save, and never while items were skipped. `partial` wins over `checking`.
- Every text that reports an end says whether the collection was saved.
- "Review findings" is a link to `/review`. Nothing navigates by itself.
- "Scan again" calls `startScan("scan-again")`. "Check again" here calls only the re-read of [scan-start.md](./scan-start.md) rule 6.
- A dismissed status does not return for the same scan; a newer scan shows its own.
- The status applies to every scan of the session, not only the first scan of a newly chosen folder. For that first scan the complete and checking headlines may say "First scan complete".
- At 720 × 480 with enlarged text the region wraps (text above, actions below) and stays above the list; it never covers a list row or the album panel's footer.

## The page states around it (existing, reworded)

| State | Heading | Lead action | Second action |
| --- | --- | --- | --- |
| No folder chosen | "Where's your music?" | Choose music folder… (desktop) or the path field with Save (browser) | Enter a path manually (desktop) |
| Folder unreachable | "Can't reach your music folder" with the last path | Check again | Change folder… |
| Settings unreadable | "Couldn't load the library settings" | Retry | none |

First-run text, both sentences required: "Each album is a folder of FLAC files, anywhere inside the folder you choose." and "Scanning only reads your files. It never changes, moves or deletes them."

Folder-choice outcomes:

| Input | Saved | Scan | Shown | Focus |
| --- | --- | --- | --- | --- |
| chooser cancelled | no | none | nothing new | the chooser button |
| chooser could not open | no | none | the reason (toast, as today) and the path field | the path field |
| path missing or not a folder | no | none | "Not saved. There is no folder at `<path>`…" beside the field (`role="alert"`) | the field, text kept |
| path cannot be read | no | none | "Not saved. Musaic can't open `<path>`…" beside the field | the field, text kept |
| readable folder | yes | one, reason `folder-chosen` | the list and the scanning status | the list region |
