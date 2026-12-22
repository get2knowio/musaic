# Quickstart: validating "Choose a music folder and browse without side effects"

Everything here runs on generated data, a scratch configuration directory, in-memory keys and no network. Never point a run at `~/.musaic` or at a real music library. A live MusicBrainz, AcoustID or Cover Art Archive request needs the owner's go-ahead each time and is not part of this guide.

Contracts: [scan-start](./contracts/scan-start.md), [scan-status](./contracts/scan-status.md), [album-panel-requests](./contracts/album-panel-requests.md), [action-effects](./contracts/action-effects.md), [library-view-state](./contracts/library-view-state.md).

## Prerequisites

```bash
# the UI build the desktop crate embeds
(cd frontend && npm ci && npm run build)

# the synthetic library (Python 3.10+, in a venv)
cd rust
pip install numpy==2.5.4 soundfile==0.14.0 mutagen==1.48.1 Pillow==13.0.0
python3 testdata/synthetic-library/gen_fixture_library.py
git checkout testdata/synthetic-library/library.manifest.json   # only its timestamp changed
```

A scratch copy of the library to browse and to break:

```bash
WORK="$(mktemp -d)"
cp -R rust/testdata/synthetic-library/library "$WORK/music"
```

## Automated checks

```bash
cd rust
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p musaic-app --test ops_scan --test ops_library
cargo test -p musaic-api --test scan_start_http --test browse_reads_only --test lookup_outcome_http --test inventory --test operations_inventory --test thin_handlers
cargo test -p musaic-db --test remove_album_records
cargo test -p musaic-services --test stored_resolution
cargo test --workspace

cd ../frontend
npm run lint && npm run typecheck && npm run typecheck:test
npm test -- scanSession useStartupScan rescanController scanStatus ScanStatus useScanStream firstRun libraryPathEntry albumPanel albumLookup LookupSection libraryFlow useRememberedLibraryUrl missingAlbum actionEffects panelActions
npm test && npm run build
```

Expected: all green. The tests named above are the ones written first and seen failing (one start; no start after stream loss; no album marked missing when the folder goes away after discovery or before a full rescan; a lookup that keeps its own result and says when the catalog was not reached; no request outside the allow-list from browsing; focus and list state after closing a filtered album; the eight statuses), plus guards that pass before the change and are kept to hold it (the existing read routes write nothing; two starts are one scan; a scan the sanity check aborts marks nobody missing).

## The real app

```bash
cd rust
cargo run -p musaic-desktop -- --config-dir "$WORK/config" --dev-memory-secrets --network offline
```

Run every scenario at 720 × 480 and at 1280 × 860, with the keyboard only, with text enlarged (the system's or the window's zoom at 200%), and with a screen reader or the accessibility inspector logging status announcements.

### 1. Choosing the folder (User Story 1)

1. First screen: heading "Where's your music?", the primary "Choose music folder…", "Enter a path manually", the two sentences about albums and about scanning only reading. No mention of AcoustID, a mode or an assistant.
2. Open the chooser and cancel it. Expect: nothing changes, no message, focus on "Choose music folder…".
3. Enter `"$WORK/does-not-exist"`. Expect: "Not saved…" beside the field, the text kept, announced, no scan.
4. `chmod 000` a scratch directory and enter it (skip on Windows). Expect: the "can't open" refusal. Restore the mode afterwards.
5. Choose `"$WORK/music"`. Expect: the list appears and fills; the status reads scanning, then complete or checking; no further question.

### 2. One scan (User Story 2)

With the server log open (`$WORK/config/server.log`) or the window's network inspector:

1. After step 1.5, count requests: one `POST /api/scan/start`, no `GET /api/scan/stream`.
2. While a scan runs (use Rescan on a larger generated library if it ends too fast): go to Review and back, open and close three albums. Expect: no further start.
3. Lost contact: in the inspector, block or throttle `/api/scan/follow` to drop it mid-scan. Expect: "Lost contact with the scan."; the next requests are `GET /api/scan/status` and `/api/scan/follow`; no start. "Check again" does the same.
4. Cancel a scan. Expect: "Scan cancelled. Nothing was saved." and "Scan again".
5. Verified empty: choose an empty scratch folder. Expect: "No FLAC albums in this folder", the folder named, "Choose another folder…".
6. Partial (Linux or macOS with a filesystem that allows it): add a folder whose name is not valid UTF-8 under a copy of the library and scan. Expect: "Scan saved: N albums. 1 item was skipped."
7. Checking, then complete: after a saved scan, the status mentions checks while they run and offers "Review findings" when there is something to review; the page does not navigate by itself.

### 3. A drive that goes away and comes back (User Story 6)

1. With the library scanned: `mv "$WORK/music" "$WORK/music-away"`.
2. Start a scan ("Scan again", then also the Rescan command, which is the full rescan). Expect: either "Can't reach your music folder" with the last path (no scan), or a scan that ends "stopped without saving"; in both cases no album is shown as missing. Repeat with the folder emptied instead of moved, and with the folder moved away while a scan is running.
3. Restart the app with the folder still away. Expect: the unreachable page with the last path and "Check again"; no scan in the log; the collection not shown as empty.
4. `mv "$WORK/music-away" "$WORK/music"`, activate "Check again". Expect: the list as before, one scan, nothing missing.
5. Remove one album's folder for real (`mv` it out of the library) and scan. Expect: that album shown as missing; its panel shows the last path, since when, last checked and "Check again".
6. "Check again" with the folder still away: "Still not found. Last checked …". Move it back, "Check again": the album is present with its tags.
7. Move it away again, scan, open the album, "Remove from library…". Expect: the confirmation with focus on Cancel; Enter, Escape and Cancel remove nothing and return focus; confirming while a scan runs is refused in the dialog with the reason; confirming otherwise removes the album from the list. The folder moved away is untouched. Move it back and scan: it is a new album, and what it has of its My Tags is what the confirmation said.

### 4. Opening an album (User Story 3)

1. With the network inspector recording, open ten albums by keyboard (arrow keys, Enter), switch between them, close with Escape. Expect only: tracks, cover images, the stored resolution read. No `…/resolution` without `/stored`, no `POST`.
2. The panel order: artwork, tracks, album details, then the rest.
3. Activate "Look up this album". Expect: one `GET …/resolution`; offline, the result says MusicBrainz could not be reached, not "no match". Close the panel, open another album, come back: the result is shown again without a request.
4. With the replayed answers of the automated tests the "no match" result offers "Match by audio"; without a key it explains the key and links to Settings.
5. Compare the database before and after step 1 (album anchors, fingerprints, research requests): unchanged. `sqlite3 "$WORK/config/library.db"` on a copy of the file, never the file in use.

### 5. Keeping one's place (User Story 4)

1. Choose a collection, type a search, change the sort, switch to rows, scroll half-way.
2. Enter on an album, Escape. Expect: same address apart from the album, same scroll position, focus ring on that album.
3. Go to Review, come back through the Sidebar. Expect: the same list, scroll position and open album.
4. At 720 × 480 (the panel covers the list): repeat step 2.
5. From Review open an album and close it: back on Review. Then Library in the Sidebar: the list of step 1, not that album.

### 6. Actions and their effects (User Story 5)

Tab through an open album: My Tags, the cover action, Show in file manager, Audio analysis are reachable with visible focus, and each shows its sentence from [action-effects](./contracts/action-effects.md). Settings → Backup shows its sentence. With enlarged text at 720 × 480 nothing covers the panel's footer.

## Reporting

Record the outcome of each numbered step in `specs/009-music-folder-browse/evidence/checks.md`, per window size. Anything not run (a platform, the non-UTF-8 name on a filesystem that refuses it, a screen reader that was not available) is listed there as not verified, with the reason.

## Cleaning up

```bash
rm -rf "$WORK"
```
