# Research: Choose a music folder and browse without side effects

Each entry records what the code does today (verified on this branch, or on `origin/008-scoped-cleanup-actions` where marked **008**), the decision, why, and what else was considered.

## What the prompt cites, checked against the code

| Cited | Where | Finding |
| --- | --- | --- |
| `useScanStream` | `frontend/src/hooks/useScanStream.ts` | Loads `GET /api/albums`, then opens `GET /api/scan/stream` (`start(force)`), merges `album` events into a local map. A module flag `_initialScanDone` makes later mounts read the cache only. `rescan()` posts `/api/scan/rescan`, then opens `/api/scan/stream?force=true`. A lost connection is shown as `error`. |
| `FirstScanReport` | `frontend/src/components/FirstScanReport.tsx` | Shown only for the first scan of a newly chosen folder (`lib/firstScan.ts`, `sessionStorage`). Knows done, cancelled, aborted, failed. Returns nothing for `lost`, for a done scan with no album, and for any later scan. |
| `DetailSheet` | `frontend/src/components/DetailSheet/index.tsx` (**008**) | A docked panel. Body order: hero, Missing notice, request banners, apply progress, corrections, Album info, Findings, My Tags, Audio analysis, Tracks. Calls `useAlbumResolution(album.id)` on every render. |
| `useAlbumResolution` | `frontend/src/hooks/useAlbumResolution.ts` | An enabled query on `GET /api/albums/{id}/resolution`, `staleTime: Infinity`, refetched when the event stream invalidates it. |
| Scan routes | `musaic-api/src/routes/library.rs`, `musaic-app/src/ops/scan.rs` | `status` → `scan.status`; `stream` → `scan.subscribe(force)`: **starts a scan unless one runs**, then replays from the first event; `follow` → `scan.follow()`: joins, or replays the last scan, or `idle`; never starts; `rescan` → drops the snapshot and starts a forced scan; `cancel`. `Scan::start(force)` exists as an operation with no route. |
| Folder chooser | `musaic-desktop/src/gate.rs` (`FOLDER_PATH = /__musaic/dialog/folder`, `pick_folder`), `lib.rs` | A shell route, not IPC. Answers `{"path": …}` or `{"path": null}` on cancel. The page marker `window.__musaicDesktop.folderPicker` says it exists. |
| Library folder setting | `musaic-app/src/ops/library.rs` `set_library_dir` → `library_ops::set_library_dir` | Takes the restore guard, refuses a path that is not a readable directory (`Rejected`: "Not a directory: …", "Cannot read folder: … (…)"), keeps a known spelling, drops the snapshot. `frontend/src/lib/folderRefusal.ts` turns the two reasons into plain words. |
| Anchor persisted on browse | `musaic-services/src/library_ops.rs` `album_resolution` → `sources.rs` `ResolveParts::resolve_checked` | The resolver searches MusicBrainz, and with an AcoustID key fingerprints and queries AcoustID; anchors written on the way are published as `AlbumMbAnchorSet`, fingerprints as `TrackFingerprinted`. The operation holds the work guard "although a read" (`docs/operations.md`). The panel triggers it by opening. |
| Remove from library | `DELETE /api/albums/{id}` → `library.remove_album` → `library_ops::delete_album` → `musaic_db::albums::delete_album` | Deletes the row; `track_fingerprints`, `fingerprint_rejects`, `track_tags` and `album_blocked_mb_release_groups` cascade. Publishes `AlbumDeleted`. The backend does not require the album to be Missing; the UI offers it only then. `RemoveAlbumDialog.tsx` already focuses Cancel first and returns focus. |
| Missing-album display | `DetailSheet/index.tsx` `MissingNotice`, `isMissing` (**008**) | Shows the path and the date, hides tracks, findings, My Tags and analysis, offers "Remove from library…" in the footer. No way to check again. |
| Library view state | `useRememberedLibraryUrl.ts`, `libraryLinks.ts`, `Library.tsx` `ScrollPersistedArea`, `DetailSheet/panelFocus.ts` (**008**) | The address holds collection, search, sort, view and open album; saved to `sessionStorage` on every `/library` visit; scroll saved per view; closing focuses the tile or `<main>`. |

## Contradictions between the prompt and the code

- **"Lead with … 'Choose music folder…'. Offer manual path entry."** Already so (`NoLibraryConfigured`, `LibraryPathForm`). What is missing is the heading, the rule and the read-only statement.
- **"Defer AcoustID setup until the user asks to match by audio."** There is no "match by audio" action today. The resolver uses audio automatically whenever a key is set. The plan introduces the ask as part of the lookup result (clarification 4).
- **"Keep the normal startup scan independent of opening details."** The startup scan is not a backend behaviour: it happens because the Library page mounts and opens `/api/scan/stream`. A deep link to an album mounts the same page, so opening details and starting the scan are tied today.
- **"Partial".** The scan engine has no partial outcome. A saved scan can report `skipped_non_utf8_count`; folders the walk cannot list are skipped silently (`scan.rs` `walk`: `list(dir)` returning nothing is not counted). The plan defines partial as the first and defers the second.
- **"For missing folders show the last path and Check again."** There is no per-album check and the overflow menu (`MoreMenu.tsx`) is an empty placeholder for one. "Check again" is the library scan (clarification 1).
- **"Keep … backup reachable."** Backup is a Settings page, not a panel action; it is reachable from the Sidebar and stays there.
- **"no missing marks after an aborted scan"** already holds and is tested at the wire level (`musaic-api/tests/golden_scan.rs`, `scan_cancel.rs`). The plan adds an ops-level guard for the unreachable-root case and does not present it as a fix.

## R1. How a scan is started (OPEN-1 in plan.md)

**Today**: the only incremental start the UI has is the side effect of `GET /api/scan/stream`. Three paths can start a scan nobody asked for: (a) a Library mount that believes a scan is running (`isScanActive`) opens the stream after that scan ended; (b) `rescan()` opens `stream?force=true` after its POST, and if the forced scan has already ended the open starts another; (c) any future reconnect logic on that URL.

**Decision (recommended, planned for)**: add `POST /api/scan/start` over the existing operation `Scan::start(false)`. The UI starts only through it (and through `POST /api/scan/rescan`), and reads only through `GET /api/scan/follow`.

**Rationale**: a start becomes a request that can be counted in tests and in the server log; a watcher cannot start anything by construction; no operation, service, event or golden changes. The operation already exists with the right guard order (work guard, then library), so the route is a thin adapter.

**Alternatives**: keep the stream as the starter and discipline the UI (no backend change, but the property rests on UI care and the rescan race stays unless reworked); change `scan.subscribe` to never start (changes an operation recorded in goldens from the Python app).

## R2. Where the decision to start lives

**Decision**: one module, `lib/scanSession.ts`, and one hook mounted in `App`, `useStartupScan`. The startup decision uses `GET /api/scan/status`: `idle` means no scan has run since the app process started.

**Rationale**: `_initialScanDone` is a page-module flag; it is lost on a window reload and tied to the Library page. The server's status is the truth about "this session" and is already read once at startup by `useScanFollower.checkScanStatus`.

**Alternatives**: have the backend start the scan at launch (changes startup, the restore gate interplay and the desktop shell; out of the prompt's bounds); keep the flag in `sessionStorage` (survives reload but still cannot see a scan an agent started).

## R3. Reading progress and losing contact

**Decision**: every reader uses `/api/scan/follow`. On a lost connection the record goes to `lost`, one `GET /api/scan/status` is read, and the reader rejoins by `follow` if the scan runs or replays its end if it has ended. The same sequence runs when the Library is shown with a `lost` record and on "Check again".

**Rationale**: `follow` replays the whole current or last scan from its first event, so a rejoining reader rebuilds the list and the counts without special cases. `noteScanStatus` already resolves a `lost` record. No polling is added (the existing rule: nothing is polled).

**Alternatives**: let `EventSource` reconnect by itself (it would reconnect to whatever URL it had; with `follow` this is safe, but `openScanStream` closes on error on purpose so that an ended stream is not reported as an error; keeping one explicit re-read is simpler to test).

## R4. What opening an album may read (OPEN-2 in plan.md)

**Today**: `library.resolution` on open. It is the only request on the open path that can send or write. `GET …/tracks` reads the files' tags (`library_ops::panel_track_rows`), the cover route reads the image or a cached thumbnail, the rest are app-wide cached lists.

**Decision (recommended, planned for)**: on open, read `library.stored_resolution`, a new operation over the existing `library_ops::stored_album_resolution` (used by the agent's read tool: no guard, no network, no fingerprinting, no write; returns the resolver's memo entry for the album's current content, else nothing). The resolving operation runs only from "Look up this album".

**Rationale**: the collector still sees what the app already knows (for example corrections the background checks derived this session) without causing a lookup. The stored read is already written and tested (`musaic-services/tests/stored_resolution.rs`); only its operation and route are new.

**Alternatives**: UI only, showing the album record's stored match and nothing else until a lookup (no Rust change; hides results already held and makes every "show me" a real lookup); making the resolving operation non-persisting (it would still search on open).

**Note on the memo**: it lives in memory. After a restart the stored read answers nothing until a check run or a lookup fills it. The album record's `mb_release_group_mbid` is in the database and is shown regardless.

## R5. The lookup result in the UI cache

**Decision**: the lookup is a TanStack query that is never enabled; `lookup()` calls its `refetch`. The event stream keeps invalidating `["album-resolution", id]`; for a disabled query that marks the data invalidated and does not refetch. The panel shows the lookup result only while it is not invalidated.

**Rationale**: meets "never fetched again without the collector's action" and "withdrawn once the album changes" (clarification 2) with the existing invalidation map, and keeps rule 5: no mutation handler invalidates anything.

**Alternatives**: component state (lost when the panel closes, so reopening could not show the result); removing the invalidation (a stale result would propose corrections against tags that have changed).

## R6. The shown scan status

**Decision**: a pure function over the scan record, the saved album count, the sweep status and the Review count; see `contracts/scan-status.md`. `aborted` is shown as failed with its own wording. `verified-empty` is `done` with zero saved albums. `partial` is `done` with `skipped > 0`. `checking` is `done` while the sweep is `running` or `waiting`.

**Rationale**: `FirstScanReport` already derives most of it inline; a pure function makes the eight states testable and lets the component be a renderer. The scan record (`lib/scanActivity.ts`) is app-wide, so a scan that ended while another page was open is still reported.

**Alternatives**: a status computed by the backend (a new field on `ScanState`; mixes checks and Review counts into the scan service, which does not know them).

## R7. First-run wording and the AcoustID suggestion

**Decision**: change `NoLibraryConfigured`'s copy; stop rendering `AcoustidPrompt` on the Library page; reuse its explanation inside the lookup result. Leave `settings.acoustid_prompt` and `settings.dismiss_acoustid_prompt` in place.

**Rationale**: removing routes and a setting is a separate change with inventory and golden consequences; unused routes do no harm. Filed as follow-up.

## R8. Panel order

**Decision**: hero, Missing notice, Tracks, Album info, then apply progress, request banners, the lookup section with corrections, Findings, My Tags, Audio analysis. New content that results from the collector's action (a lookup result, apply progress) is scrolled into view.

**Rationale**: the spec's order with one adjustment: a Missing album has no tracks, so its notice takes their place. Corrections no longer appear unasked in most cases, so moving them down does not hide the panel's main offer; the footer still carries Apply.

**Risk**: 008's `focusFindingId` scroll target moves further down; its test must keep passing.

## R9. Keeping one's place

**Findings**: (a) `ScrollPersistedArea` restores on the first frame after mount, when `useScanStream` has not fetched yet, so the restore is clamped to an empty list; it works today only where the page stays mounted. (b) `useTrackLibraryUrl` saves album addresses opened from Review, so the Sidebar's Library link then returns to that album instead of the collector's own list. (c) `refreshFromCache` sets a loading state before its fetch.

**Decision**: seed the album map from the `["albums-snapshot"]` cache; restore scroll when the content first has height; do not save an address whose history entry is recorded in `albumOpenedFrom`; fall back to the list region for focus.

**Alternatives**: virtualised list with its own scroll restoration (a larger change to `TileGrid` and `AlbumList`).

## R10. Effect statements and the removal confirmation

**Decision**: `lib/actionEffects.ts`, shaped like 008's `fixConsequences.ts` and sharing its `FileEffect` type. `RemoveAlbumDialog` builds its text from the `remove-album` row. A database test states what the delete removes and what it leaves; the row's list follows it.

**Rationale**: 008 established "one table, every confirmation reads it, a test fails when the table and the backend disagree". Catalog removal is not a check fix, so it gets a sibling table and does not overload `CONSEQUENCES`.

**To confirm during implementation**: what remains for a removed album's findings and research history (no foreign key was found for them). The dialog must say what the test shows.

## R11. Tests and data

- Frontend: the existing `MockEventSource` in `useScanStream.test.tsx` and `vi.stubGlobal("fetch")`; every test records URLs so forbidden requests can be asserted.
- Rust: `musaic-app/tests/common` scratch apps over the synthetic library; the replay transport for zero-request assertions; the scan's listing seam (`discover_album_dirs_with`) or a removed scratch directory for the unreachable root. No private data, no golden change.
- Real app: `cargo run -p musaic-desktop -- --config-dir "$(mktemp -d)/config" --dev-memory-secrets --network offline` against a copy of the synthetic library. The drive test uses a directory that is renamed away and back.
