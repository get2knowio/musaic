# Implementation Plan: Choose a music folder and browse without side effects

**Branch**: `009-music-folder-browse` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/009-music-folder-browse/spec.md`

## Summary

A first collection becomes usable from one folder choice, and a returning collector can open an album without the app starting work or losing their place. Most of the pieces exist; the plan closes the gaps the code shows today:

1. **Starting a scan becomes a request of its own.** Today the UI starts a scan by connecting to `GET /api/scan/stream`, which starts one whenever none runs. A reader that connects just after a scan ended starts a second one. The plan adds `POST /api/scan/start` over the existing operation `scan.start`, and the UI reads progress only through `GET /api/scan/follow`, which never starts anything.
2. **One place in the UI decides to start.** A small module (`lib/scanSession.ts`) owns every start: a folder choice, the session's startup scan, "Scan again", "Check again" and the rescan command. The startup decision is made once in `App`, from `GET /api/scan/status`, not by mounting the Library page.
3. **The scan's outcome is told as one of eight statuses**, derived by one pure function and shown by one component that replaces `FirstScanReport`.
4. **First-run copy** ("Where's your music?", the folder-per-album rule, scanning only reads). The AcoustID suggestion after a scan is removed.
5. **Opening an album reads stored data only.** Neither the album panel nor the badge in its heading (`ResolutionBadge.tsx`) calls `GET /api/albums/{id}/resolution` on open any more; that call runs when the collector activates "Look up this album", and its answer says when the catalog could not be reached. The panel is reordered: artwork, tracks, details first.
6. **Returning restores the list**: the list is seeded from the cached snapshot so scroll can be restored, and an album opened from another page no longer overwrites the remembered Library address.
7. **Write effects and missing folders**: one table of statements for the panel's actions and for catalog removal, "Check again" on a missing album and on an unreachable folder, and the removal confirmation brought to the conventions of spec 008.
8. **A scan whose folder goes away ends without saving.** Two cases mark albums Missing today: the folder vanishes after discovery, and a forced rescan runs with the folder gone or empty. A minimal fix in the scan service closes both, tests first.

No schema change, no new event, no change to the resolver's rules. The scanning engine is changed in one way only (item 8; "Backend: a scan whose folder goes away"). Two new routes, both thin, and one optional key (`incomplete`) on the lookup's answer. The three points that were open are decided (see "Decisions").

## Dependency on spec 008 (not yet on `main`)

Spec `008-scoped-cleanup-actions` is an open pull request on `origin/008-scoped-cleanup-actions`. This plan was written against that branch's version of the files below, read with `git show origin/008-scoped-cleanup-actions:<path>`. **Re-check each anchor after that branch merges and before implementation starts** (task T001, a gate that blocks every other task).

| File (008 version) | Anchor this plan relies on |
| --- | --- |
| `frontend/src/pages/Library.tsx` | `findingId` from `?finding=`; `closePanel` navigates to `/library${withoutFinding(location.search)}`; `AlbumPanel` takes `focusFindingId`; `ScrollPersistedArea` with `storageKey = mm.library.scroll.<view>`; `NoLibraryConfigured`, `LibraryFolderUnreachable`, `EmptyLibrary`; `<FirstScanReport>` and `<AcoustidPrompt>` rendered above the grid |
| `frontend/src/hooks/useRememberedLibraryUrl.ts` | `useTrackLibraryUrl` saves `pathname + withoutFinding(search)` for every `/library` visit; `albumOpenedFrom(location.key)`; the PUSH/REPLACE classification |
| `frontend/src/lib/libraryLinks.ts` | `withoutFinding`, `allAlbumsUrl`, `clearSearchUrl`, `clearFilterUrl`; `finding` is never remembered |
| `frontend/src/lib/reviewLinks.ts` | `findingUrl`, `reviewViewName` (used for "Back to …") |
| `frontend/src/lib/fixConsequences.ts` | `FileEffect` vocabulary; one table of sentences that every confirmation reads; a test that fails for a check without a row |
| `frontend/src/lib/reviewScope.ts` | Not changed by this plan; named so the scan status's "Review findings" link stays a plain `/review` link (a whole view, never a narrowed one) |
| `frontend/src/components/DetailSheet/index.tsx` | `AlbumPanelProps.focusFindingId`; section order (hero, notices, corrections, album info, findings, My Tags, analysis, tracks); `useAlbumResolution(album.id)` called on render; `MissingNotice`; `RemoveAlbumDialog` wiring |
| `frontend/src/components/DetailSheet/FindingsSection.tsx` | Takes `focusFindingId`, scrolls to and focuses that finding. The reorder must keep this working |
| `frontend/src/components/DetailSheet/HintDialog.tsx` | The two-step pattern (state the consequence, then act) reused for the lookup description |
| `frontend/src/components/DetailSheet/CoverUploadDialog.tsx`, `MyTagsSection.tsx` | Already carry 008's effect sentence and Enter guard; their text moves to the shared table |
| `frontend/src/pages/Review.tsx` | Not edited. Read to confirm it has no scan start of its own (it uses `triggerRescan` through the Titlebar only) |
| `frontend/src/pages/libraryFlow.test.tsx` | Extended, not rewritten |

Anchors verified on this branch (`main`): everything under `rust/`, `frontend/src/hooks/useScanStream.ts`, `useScanFollower.ts`, `useAlbumResolution.ts`, `lib/scanActivity.ts`, `lib/rescanController.ts`, `lib/firstScan.ts`, `lib/sse.ts`, `lib/desktop.ts`, `lib/folderRefusal.ts`, `components/FirstScanReport.tsx`, `components/LibraryPathForm.tsx`, `components/AcoustidPrompt.tsx`, `components/DetailSheet/RemoveAlbumDialog.tsx`, `hooks/useLibraryEventsStream.ts`, `docs/operations.md`.

## Technical Context

**Language/Version**: Rust 1.99.1 (edition 2024, `unsafe` forbidden); TypeScript with React (versions as pinned in `frontend/package.json`)

**Primary Dependencies**: axum (HTTP face), TanStack Query, React Router, Radix dialogs, Tailwind v4, `EventSource`

**Storage**: SQLite (`library.db`), unchanged. No migration; schema stays v24. `sessionStorage` for the view state, as today.

**Testing**: `cargo test` (ops tests in `musaic-app/tests`, route and inventory tests in `musaic-api/tests`); Vitest + Testing Library + jsdom with a mock `EventSource` and `vi.stubGlobal("fetch", …)`; the real app through the `run` skill on a scratch config dir, offline

**Target Platform**: desktop (macOS, Windows, Linux) through the Tauri shell; the same UI against `musaic-api` in development

**Project Type**: desktop app: Rust workspace `rust/` plus React UI `frontend/`

**Performance Goals**: no new work on the hot path. Opening an album makes fewer requests than today. A reader that joins a scan replays its buffer once (as `follow` already does).

**Constraints**: layouts from 720 × 480; keyboard-only operation with visible focus; status changes announced once; offline tests; UI caches refreshed only by events (rule 5); routes stay thin (rule 7); the resolver's rules are not changed; the scan engine is changed only so that a scan whose folder goes away ends without saving (FR-049)

**Scale/Scope**: about 25 UI files and their tests; 4 Rust crates (`musaic-services` for the scan fix and the lookup's failure flag, `musaic-app` for one read operation and the typed flag, `musaic-api` for two routes and the rendered flag, `musaic-db` for one test) and their tests; 4 docs (`docs/operations.md` with its counts, `docs/desktop.md`, `CLAUDE.md`, `CHANGELOG.md`)

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status | How this plan meets it |
| --- | --- | --- |
| I. The Library Is the User's | Pass | Nothing new writes to files. A scan that ends without saving marks nobody Missing, and the two cases where a vanished folder is saved as Missing today (after discovery; a forced rescan) are closed in the scan service, tests first. Removal stays the user's confirmed action and still touches no file. "Check again" is the existing scan; a Missing album changes only when a scan saves (rule 6). The unreachable-folder path starts no scan. |
| II. Local-First, Secure by Default | Pass | Both new routes are under `/api`, behind the Host/Origin check and the launch cookie like their neighbours. `POST /api/scan/start` returns the scan state only (no path beyond what `GET /api/scan/status` already returns); the stored read returns what `GET …/resolution` already returns, or `null`. The folder chooser stays `POST /__musaic/dialog/folder` in the shell; no IPC. Fewer outbound requests: browsing no longer contacts MusicBrainz or AcoustID. No key handling changes. |
| III. One Operations Surface, Events for Fan-Out | Pass | `POST /api/scan/start` parses nothing, calls the existing `ops().scan().start(false)` and renders `ScanState`: a thin adapter with an inventory row, an `EXTRA_ROUTES` entry and an ops test. `GET /api/albums/{id}/resolution/stored` calls one new read operation, `library.stored_resolution`, with its own row and ops test. Both are decided (option A of OPEN-1 and of OPEN-2, see "Decisions"). The lookup's failure flag is returned typed by the operation `library.resolution` and only rendered by the route. The guard, the library check and the bus events stay in the operation and the scan service. Both routes join the pinned list in `musaic-api/tests/inventory.rs`. No UI mutation handler calls `invalidateQueries` (the one that does today, in `useSetLibraryDir`, is removed by slice 2). One rule lives in the UI only for now: removal is refused in the window while a scan runs or research is unresolved, and the same refusal in `library.remove_album` is deferred work (see Deferred). |
| IV. Derive From Current State | Pass | The shown scan status is derived, never stored. Lost contact is shown as lost, never as ended. A lookup that could not reach the catalog says so, never "no match". A stored match is shown from the album record; a lookup result is compared with the album record and withdrawn once the album is no longer what the lookup saw. The removal confirmation lists what the delete really cascades (pinned by a database test). |
| V. Test-Backed, Deterministic Changes | Pass | Each slice starts with a failing test. Tests use the synthetic library, scratch config dirs, the replay transport and a mock `EventSource`; no timing by deadline. The scan stream's wire format and `GET /api/scan/stream`'s start-on-connect are untouched. Two changes may touch a golden, each a deliberate behaviour change edited in the same change with its reason: the scan fix (a recorded scan that saved a vanished folder as Missing) and the `incomplete` key (a recorded failed lookup, if `rust/testdata/golden/api/cases.json` holds one). The usual lookup body is unchanged because the key is added only when set. |
| VI. Plain, Accessible Interface | Pass | "Browsing never starts work" is the point of slice 5 and is enforced by a request-trace test. Statuses use `role="status"` and announce once. Every new control is a button or link with visible focus. The rescan command keeps one definition in the command registry and goes through the same start path. |

Post-design re-check: unchanged, all pass. No entry in Complexity Tracking.

## Decisions

Three points had more than one defensible answer. The owner decided all three on 2026-12-22; the slices below are written for these decisions and nothing in this plan is conditional on them any more. Evidence: [research.md](./research.md) R1, R4 and R12. The options not taken are kept below as a record.

### OPEN-1 (decided: option A): how a scan is started without a watcher being able to start one

Today `GET /api/scan/stream` starts a scan when none runs and is the only way the UI starts an incremental scan.

**Decided**: add `POST /api/scan/start` over the existing operation `scan.start(false)`; the UI watches only through `GET /api/scan/follow`. One thin handler, one `EXTRA_ROUTES` entry, one inventory row, the pinned route list, two test files, `docs/operations.md`. No operation, service or event changes for it; `GET /api/scan/stream` keeps its behaviour and its goldens. A start is a countable request and a watch cannot start anything.

Alternatives considered and not taken:

- B, no backend change: the UI would open `GET /api/scan/stream` only at the moments it means to start. A start would remain a side effect of a `GET` on a stream, "one start" could only be shown by counting stream opens, and the forced rescan would keep today's race.
- C, change `GET /api/scan/stream` so it never starts: changes the meaning of `scan.subscribe` and goldens recorded from the Python app, and breaks any other client that relies on the start.

### OPEN-2 (decided: option A): what the album panel may show about a match without looking one up

The panel must stop calling `GET /api/albums/{id}/resolution` on open: that operation searches MusicBrainz, can fingerprint and query AcoustID, and stores the anchor (`musaic-services/src/sources.rs` `resolve_checked`).

**Decided**: add a read `GET /api/albums/{id}/resolution/stored` over a new operation `library.stored_resolution`, which wraps the existing service function `library_ops::stored_album_resolution` (no guard, no network, no fingerprinting, no write; already used by the agent read tool). On open the panel shows the stored match from the album record, plus whatever the resolver already holds for the album's current content (for example from a background check run). One operation, one thin route, one inventory row, the pinned route list, one ops test, one route test. The resolver's memo lives in memory, so after a restart, and after any event that drops the album's memo entry, it is empty until checks or a lookup fill it; the panel then shows the stored match only, which is correct, not empty.

Alternatives considered and not taken:

- B, UI only: nothing about a resolution is read on open. Results the app already holds would be hidden until the collector asks again, each ask a real lookup; FR-029 would be met only in its weak form.
- C, make `library.resolution` itself non-persisting on a plain read: changes an operation that checks, fixes and agents rely on, and the resolver's network use on open would remain.

The explicit lookup is the existing operation `library.resolution` (a `GET` that takes the work guard and may store an anchor), now called only on request. Turning it into a non-`GET` request is listed under Deferred.

### Scan engine (decided: fix it in this spec)

Reading `musaic-services/src/scan.rs` `scan_body` showed two cases where a disconnected drive still gets albums marked Missing, against User Story 6 scenario 4 and SC-004:

- A folder that discovery found but that cannot be read any more (`scan_album` returns nothing) is neither collected nor counted as vanished, so the sanity check does not see it and the save marks it Missing.
- A forced scan starts from an empty cache, so its count of Present albums is zero and the sanity check never applies; `scan.rescan` does not require the folder to be there.

**Decided**: a minimal fix in the scan service, failing tests first (tasks T008 and T012). See "Backend: a scan whose folder goes away". Nothing else about the scanning engine changes.

Alternative considered and not taken: leave the engine alone, keep only the guard for the case that already aborts, and file the two cases as an issue. Declined because the feature's own promise (no Missing marks when a drive disconnects) would not hold.

## Project Structure

### Documentation (this feature)

```text
specs/009-music-folder-browse/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── scan-start.md
│   ├── scan-status.md
│   ├── album-panel-requests.md
│   ├── action-effects.md
│   └── library-view-state.md
├── checklists/requirements.md
└── tasks.md                      # written by /speckit-tasks
```

### Source Code (repository root)

```text
rust/crates/
├── musaic-services/src/scan.rs             # scan_body: a scan whose folder goes away ends without saving (the only engine change); module docs
├── musaic-services/src/library_ops.rs      # album_resolution returns resolve_checked's failure flag
├── musaic-app/src/ops/library.rs           # stored_resolution(id): wraps library_ops::stored_album_resolution; resolution returns the flag typed
├── musaic-app/tests/ops_library.rs         # stored_resolution: no guard, no request, no write; None when nothing is held; set_library_dir refusals; removal and return
├── musaic-api/src/routes/library.rs        # scan_start: POST /api/scan/start → ops().scan().start(false); get_stored_resolution
├── musaic-api/src/lib.rs                   # SCAN_START_ROUTE, STORED_RESOLUTION_ROUTE, EXTRA_ROUTES entries, .route(...)
├── musaic-api/src/render/library.rs        # reuse render::scan_state and render::resolution (null when nothing is held); "incomplete": true only when set
├── musaic-api/tests/lookup_outcome_http.rs # NEW: a failed lookup says incomplete; nothing found and found do not
├── musaic-api/tests/scan_start_http.rs     # NEW: start, start-while-running, 409s, no start from follow
├── musaic-api/tests/browse_reads_only.rs   # NEW: album, tracks, cover, findings reads write nothing and send nothing
├── musaic-api/tests/inventory.rs           # the pinned list the_extra_route_list_is_exactly_this gains both routes, by hand, in EXTRA_ROUTES order
├── musaic-api/tests/operations_inventory.rs, thin_handlers.rs   # pick the routes up
├── musaic-app/tests/ops_scan.rs            # start twice = one scan; a folder that goes away (three cases) marks nobody Missing
└── musaic-db/tests/remove_album_records.rs # NEW: what deleting an album row removes and what it leaves

frontend/src/
├── lib/scanSession.ts                      # NEW: the only starter; startup decision; in-flight dedupe
├── lib/scanStatus.ts                       # NEW: shown status (pure) + copy + actions
├── lib/actionEffects.ts                    # NEW: what each album action writes; what removal loses
├── lib/fixConsequences.ts                  # FileEffect gains the kind folder-sidecar (the My Tags file); no check uses it
├── lib/scanActivity.ts                     # skipped count; "lost" handling; no change to ownership rules
├── lib/api.ts                              # startScan()
├── lib/sse.ts                              # openScanStream used with /api/scan/follow only
├── lib/rescanController.ts                 # goes through scanSession
├── lib/firstScan.ts                        # kept for "this folder was just chosen" wording only
├── lib/folderRefusal.ts                    # plain words for the "work is running" refusal
├── lib/fingerprintStatus.ts                # shouldShowAcoustidPrompt removed
├── hooks/useScanStream.ts                  # reads follow; no start; seeds from the snapshot cache; "lost"
├── hooks/useScanFollower.ts                # re-read state after loss, rejoin by follow
├── hooks/useStartupScan.ts                 # NEW: mounted once in App
├── hooks/useAlbumResolution.ts             # useStoredResolution (read) and useAlbumLookup (on request, its own key)
├── hooks/useAcoustidPrompt.ts              # removed
├── hooks/useLibraryEventsStream.ts         # the prompt's key removed; the event map in its comment
├── hooks/useLibraryConfig.ts               # no invalidateQueries in the mutation handler
├── hooks/useRememberedLibraryUrl.ts        # an album opened from elsewhere does not overwrite the saved address
├── components/ScanStatus.tsx               # NEW: replaces FirstScanReport.tsx (deleted)
├── components/LibraryPathForm.tsx          # focus return, start through scanSession
├── components/AcoustidPrompt.tsx           # not rendered on the Library; NOT deleted: its explanation of the key is reused in the lookup result and it exports ACOUSTID_KEY_HASH, which pages/Settings.tsx imports; its dismissal goes
├── components/DetailSheet/index.tsx        # order; lookup on request; Missing notice with Check again; removal refused in the window
├── components/DetailSheet/ResolutionBadge.tsx  # drawn by AlbumHero.tsx; no lookup on render, no retry of its own
├── components/DetailSheet/panelFocus.ts    # focus falls back to the list region
├── components/DetailSheet/TrackList.tsx    # indicators from stored data
├── components/DetailSheet/LookupSection.tsx  # NEW: the action, its description, progress, result, Match by audio
├── components/DetailSheet/RemoveAlbumDialog.tsx  # text from actionEffects; 008 conventions
├── components/DetailSheet/MyTagsSection.tsx, AudioAnalysis.tsx, CoverUploadDialog.tsx, AlbumHero.tsx, PropTable.tsx  # effect sentences from the table
├── pages/Library.tsx                       # first-run copy; unreachable copy; ScanStatus; scroll restore
├── pages/SettingsBackup.tsx                # the backup effect sentence
├── App.tsx                                 # useStartupScan()
└── (tests beside each file; pages/firstRun.test.tsx, libraryPathEntry.test.tsx, libraryFlow.test.tsx, albumPanel.test.tsx, hooks/useScanStream.test.tsx, hooks/albumLookup.test.tsx)

docs/
├── operations.md                           # rows for POST /api/scan/start and GET …/resolution/stored; the counts above the table (all rows, EXTRA_ROUTES, operation-bearing) raised by one per route; the library.resolution row; who starts and who watches
└── desktop.md                              # first run and the startup scan

CLAUDE.md                                   # rule 5 (the lookup's key; scanSession is the only starter), rule 6 (the scan routes; the scan fix), crate map rows that are no longer true
CHANGELOG.md                                # what changes for the user
```

**Structure Decision**: The existing two-part layout is kept. Three new pure modules under `frontend/src/lib/` hold the start decision, the status derivation and the effect statements so they are tested without rendering. Two new routes in the existing `library` routes file. The scan fix stays inside `scan_body`. No new crate or page.

## Design

### Backend: `POST /api/scan/start`

Contract: [contracts/scan-start.md](./contracts/scan-start.md).

- `Scan::start(force)` already exists in `musaic-app/src/ops/scan.rs`: work guard, library check, then `App::start_scan`, which returns the running state unchanged when a scan runs. The route is `ok_ordered(&render::scan_state(&st.ops().scan().start(false)?))` on a blocking thread, as `rescan` is.
- It takes no body and no query. `Busy` (a restore runs) is 409, `NoLibrary` is 409, as for `scan.subscribe`.
- `GET /api/scan/stream` keeps its behaviour and its golden tests; the UI stops calling it. Retiring it is follow-up work (see Deferred).
- `GET /api/scan/follow`, `GET /api/scan/status`, `POST /api/scan/rescan` and `POST /api/scan/cancel` are unchanged.
- `docs/operations.md` gains the row and a sentence in the scan notes: watchers use `follow`, starters use `start` or `rescan`.

### Backend: a scan whose folder goes away

The one change to the scanning engine (decided, see "Decisions"; FR-049, FR-022, SC-004). In `musaic-services/src/scan.rs` `scan_body`, before `enter_save`, so nothing has been written when it applies:

- Every Present row that the save would mark Missing counts as vanished for the sanity check, including a folder that discovery found and that could not be read afterwards.
- A forced scan takes its Present rows for the sanity check from the stored snapshot, not from the empty cache it re-reads into. (`drop_snapshot` keeps the rows; it only clears the scan time and the folder times.)
- A scan ends without saving when the library folder itself can no longer be listed, whatever the number of albums. (An emptied folder that can still be listed stays under the sanity check's existing thresholds, for a forced scan as for any other.)

The scan ends in the existing `aborted` state and publishes the existing `LibraryScanStopped`; no state, event kind or stream event is added, and the status shown is the existing "stopped without saving". Held albums and adoptions keep their rules. The module docs say what changed. `golden_scan.rs`, `scan_cancel.rs` and `scan_adopt.rs` keep passing; a golden that differs is edited deliberately, with the reason, in the same change.

Tests (T008) cannot use the listing seam `discover_album_dirs_with`: it is a function of `musaic-services` with no way in from `App`, which the ops tests drive. They rename directories instead: the album folders moved out before an incremental scan (already aborts; a guard), the root renamed away while the scan is parked in its first album, and the root gone or emptied when `rescan()` is called (both fail today).

### UI: who starts a scan

Contract: [contracts/scan-start.md](./contracts/scan-start.md) (client rules). Entities: [data-model.md](./data-model.md).

`lib/scanSession.ts` exports:

- `startScan(reason)`: `reason` is `folder-chosen | startup | scan-again | check-again` (`rescanAll()` below records the fifth reason, `rescan`). It posts `POST /api/scan/start`, records the returned state with `noteScanStatus`, and asks for a follow (`requestScanFollow`). Calls made while one is in flight, or while `isScanActive(getScanActivity().phase)`, return the same promise or resolve to "joined" without a request.
- `rescanAll()`: `POST /api/scan/rescan`, then the same follow. Used by the rescan command (`rescanController.triggerRescan`), which today opens `/api/scan/stream?force=true` after the POST and can start a second forced scan when the first ended quickly.
- `decideStartupScan(config, status)`: pure. Start when the folder exists and the server's scan status is `idle` (no scan since the app process started); join when it is `running` or `cancelling`; nothing otherwise. Using the server's status instead of a module flag makes the decision survive a reload of the window.

`hooks/useStartupScan.ts` is mounted once in `App.tsx`. It waits for the config query and one `GET /api/scan/status`, then calls `decideStartupScan` once. It does not look at the route, so a session that opens on Review, on Settings or on `/library/<id>` behaves the same.

`useScanStream` loses `start(force)`, `_initialScanDone` and `requestScanOnNextLoad`. It loads the snapshot, and while the scan record is active it reads `/api/scan/follow` as the stream's owner to merge `album` events into the list, exactly as it does today from `/api/scan/stream`. `LibraryPathForm.save` calls `markFirstScan()` and, on success, `startScan("folder-chosen")`.

### UI: losing contact

- `openScanStream` already reports a dropped connection as `error` with `lost`. `useScanStream` maps it to a `lost` state (today it shows `error`), detaches as owner, and calls `checkScanStatus()`.
- `checkScanStatus()` (in `useScanFollower.ts`) reads `GET /api/scan/status`. `noteScanStatus` already turns a `lost` record into the server's answer and sets the follow flag when the scan still runs. When it has ended, the reader opens `follow` once to replay the last scan to its terminal event, so the counts and the reason are the real ones.
- The same re-read runs when the Library is shown with a `lost` record and on the status's "Check again". None of the three calls `startScan`.

### UI: the scan status

Contract: [contracts/scan-status.md](./contracts/scan-status.md).

`lib/scanStatus.ts` exports `shownStatus(input)` over the scan record (`scanActivity`), the saved album count, the check sweep status, the Review count and whether this is the first scan of a newly chosen folder. It returns one of `scanning | checking | complete | verified-empty | partial | cancelled | failed | lost-contact | none` with a headline, a detail, an action and whether it can be dismissed. `reduceScan` gains `skipped` from `done.skipped_non_utf8_count`.

`components/ScanStatus.tsx` replaces `FirstScanReport.tsx`: `role="status"`, `aria-live="polite"`, one region whose headline changes only when the status changes (progress numbers sit in an element marked `aria-live="off"`). Dismissal is kept per scan (keyed by the scan's end time) in `sessionStorage`. `verified-empty` renders the page's empty state (`EmptyLibrary`) rather than a bar. The Activity panel keeps its own scan row.

### UI: first run

- `NoLibraryConfigured`: heading "Where's your music?", the primary "Choose music folder…", "Enter a path manually", and two sentences: each album is a folder of FLAC files anywhere inside the folder you choose; scanning only reads your files and never changes, moves or deletes them.
- `LibraryPathForm`: after a cancelled chooser, focus returns to the chooser button (today it stays wherever the shell left it); a refusal keeps the text and focuses the field; the reason uses `folderRefusalText` as today.
- `AcoustidPrompt` is no longer rendered on the Library page. The file is not deleted: its explanation of the key is reused in the lookup result (slice 5), and it exports `ACOUSTID_KEY_HASH`, which `pages/Settings.tsx` imports. Its dismissal, the `scannedAt` rule (`shouldShowAcoustidPrompt`), `hooks/useAcoustidPrompt.ts` and the two client functions go. The server's dismissal routes (`/api/prompts/acoustid…`) and setting stay; removing them is follow-up work.
- `LibraryFolderUnreachable`: "Try again" becomes "Check again"; on success, if no scan has run this session, it calls `startScan("check-again")`.

### UI: the album panel reads stored data only

Contract: [contracts/album-panel-requests.md](./contracts/album-panel-requests.md).

- `useAlbumResolution(id)` is split in two. `useStoredResolution(id)` is an ordinary query (key under `["album-resolution", id]`, `staleTime: Infinity`, refreshed by the event stream) on `GET /api/albums/{id}/resolution/stored`: what the resolver already holds for the album as it is now, or nothing. `useAlbumLookup(album)` never fetches on its own; `lookup({ force })` fetches `GET /api/albums/{id}/resolution` once per activation, and a second activation while one runs sends nothing.
- **The lookup result has a key of its own** (`["album-lookup", id]`), outside the event stream's invalidation map, with `staleTime: Infinity` and `gcTime: Infinity`, and a comment that says why. The reason: a lookup that stores a match publishes `AlbumMbAnchorSet` (and `TrackFingerprinted` when it fingerprints). That event drops the resolver's memo entry for the album (`_resolver_invalidate`, every album-scoped event) and makes the event stream invalidate `["album-resolution", id]`. Under that key a successful lookup would erase its own result, and the stored read would answer nothing as well. `gcTime: Infinity` because the default drops an unobserved result five minutes after the panel closes, which would break "shown again for the session". No event causes a request to the lookup route (rule 5 holds: no handler invalidates, and this key is deliberately not in the map).
- **The lookup result is current while the album record is still what the lookup saw**: the same `dir_mtime`, path and presence, and a `mb_release_group_mbid` equal to the one before the lookup or to the one the lookup found. Otherwise it is withdrawn and the action is offered afresh. So the lookup's own events, a scan that changes nothing and a reconnect keep it; a tag write, a cover change, a rename or a cleared match withdraw it. The panel uses the lookup result when it has a current one, else the stored one.
- **"Not reachable" is part of the answer.** `ResolveParts::resolve_checked` knows that a request failed, but `library_ops::album_resolution` calls `resolve` and drops the flag, so today the UI cannot tell "no match" from "not reachable" (FR-027). `album_resolution` returns the flag, the operation `library.resolution` returns it typed, and the renderer adds `"incomplete": true` only when it is set, so the usual body is unchanged. No resolver rule changes. A recorded golden that covers a failed lookup, if there is one, is edited in the same change with the reason. The `library.resolution` row of `docs/operations.md` is updated.
- `ResolutionBadge.tsx`, drawn by `AlbumHero.tsx`, is the second caller of `useAlbumResolution` on open and retries it on click. It shows the stored match from the album record and the held or looked-up resolution, has no retry of its own, and says nothing rather than "Not identified" when nothing is held.
- The stored read is the service function the agent's read tool already uses: it checks the album is a row of the library, then returns the resolver's memo entry for the album's current content hash. It takes no guard and cannot write or send. A new operation `library.stored_resolution` wraps it; the route renders it with `render::resolution`, or `null`.
- `LookupSection.tsx` holds the action "Look up this album", its description (contacts MusicBrainz; with an AcoustID key set, may identify tracks by audio; saves the match it finds; changes no file), progress, and the result: match found, no match, or catalog not reachable (`incomplete` with nothing to propose; `incomplete` with something to propose is found, with a note that part of the catalog could not be reached). On "no match" it offers "Match by audio": without a key it shows what the key is for and a link to `/settings#acoustid-key`; with a key it calls `lookup({ force: true })`.
- The stored match is shown from the album record (`mb_release_group_mbid`, `mb_last_checked_at`), with no request.
- `useCorrections` receives the lookup result, else the stored one. "MusicBrainz corrections" therefore appear on open only when the app already holds them, and otherwise after a lookup. A finished research job's proposal is unchanged (it is stored data).
- `TrackList` draws its per-track chip from the same value (`TrackResolution.fingerprinted`, `recording_mbid`); with neither a stored nor a lookup result the chip is absent, never "no match".
- Order in the panel body: hero; Missing notice (a Missing album has no tracks); Tracks (open); Album info with Reveal; apply progress and request banners; the lookup section and corrections; Findings; My Tags; Audio analysis. When a lookup result or apply progress appears it is scrolled into view; the footer keeps the primary action.
- The requests a panel makes on open are then: `GET /api/albums/{id}/tracks`, `GET /api/albums/{id}/resolution/stored`, the cover image, and lists already cached app-wide (jobs, delegated work, findings).

### UI: keeping one's place

Contract: [contracts/library-view-state.md](./contracts/library-view-state.md).

What exists and is kept: the address holds collection, filter, search, sort, view and the open album; `useTrackLibraryUrl` remembers it; `ScrollPersistedArea` stores scroll per view; `closePanel` focuses the album's tile or `<main>`.

Gaps closed:

- **Scroll on return.** `ScrollPersistedArea` restores once, one frame after mount, when the list is still empty (the hook starts from an empty map and fetches). `useScanStream` seeds its map from the `["albums-snapshot"]` query cache when it has data, and the area restores when its content first has height, not on a fixed frame.
- **Remembered address.** `useTrackLibraryUrl` saves every `/library` visit, so an album opened from Review replaces the Library's own state. An album entry recorded in `albumOpenedFrom` is not saved.
- **List updates.** `refreshFromCache` and the snapshot sync replace the map without touching focus or scroll (pinned by a test); the "loading-cache" state no longer empties the grid when a seed exists.
- **Focus when the entry is gone.** `focusAlbumTileOrMain` falls back to the list region (`gridRef`, already `tabIndex=-1`) before `<main>`.

### UI: effects, missing folders and removal

Contract: [contracts/action-effects.md](./contracts/action-effects.md).

- `lib/actionEffects.ts` follows `fixConsequences.ts`: one row per action (`my-tags`, `artwork`, `analysis`, `reveal`, `lookup`, `backup`, `remove-album`) with the `FileEffect` kinds (imported from `fixConsequences.ts`, which gains the kind `folder-sidecar` for the My Tags file in the album's folder; no check uses it), a sentence, and for `remove-album` the list of records lost. The sections and dialogs read their sentence from it.
- `MissingNotice` gains the last-checked time (the library's `scanned_at`) and "Check again", which calls `startScan("check-again")` and shows the scan record's progress in place. Its description says the whole music folder is checked. When the scan saves and the album is back, the event stream refreshes the snapshot and the panel shows a Present album. When the scan ends without saving, the notice says the check did not finish and why.
- `RemoveAlbumDialog` keeps Cancel focused first and return focus (it has both). Its text is built from `actionEffects`: the album named in the title, scope ("this album only"), file effects ("no music file or folder is touched"), the records lost, and what happens if the folder returns. A database test pins the list against what `DELETE FROM albums` cascades (`track_fingerprints`, `fingerprint_rejects`, `track_tags`, `album_blocked_mb_release_groups`, and the album row's own match) and what it leaves (findings, research history); the sentences follow the test's result. What the dialog says about a folder that returns follows a second test (T071): a scan imports the tag file in the album's folder for a row it inserts (`scan.rs`, the sidecar import), so a returning album may get its My Tags back, and "without its previous My Tags" may be wrong. The sentence and `contracts/action-effects.md` follow that test in the same change.
- The backend's `library.remove_album` is not changed. It does not itself refuse a Present album; the UI offers removal only for Missing albums, as today. It also takes only the work guard, which a running scan does not refuse, and does not look at research. So the refusal of a removal while a scan runs or while the album has unresolved research is made **in the UI only**: before sending, the dialog reads the scan's state once (`checkScanStatus`, so a scan an assistant started is seen) and the album's unresolved research, and refuses inside the dialog with the reason. The same refusal in the operation, which would cover every face, is deferred work filed as an issue (T079).

## Slices

Each slice leaves `cargo test --workspace`, clippy, fmt, lint, both typechecks, Vitest and the build green.

| # | Slice | Contains | Stories |
| --- | --- | --- | --- |
| 1 | A request that starts a scan | `POST /api/scan/start` (route, `EXTRA_ROUTES`, the pinned list in `inventory.rs`, inventory row and counts in `docs/operations.md`), `scan_start_http.rs`, ops tests: two starts are one scan, a folder that goes away marks nobody Missing (three cases, two failing today); the scan fix in `scan.rs`; `api.startScan()` | US2 (1, 9, 12), US6 (4), FR-009, FR-010, FR-022, FR-049 |
| 2 | One starter in the UI | `scanSession.ts`, `useStartupScan`, `useScanStream` on `follow`, `rescanController` and `LibraryPathForm` through it, loss handling and re-read, `useLibraryConfig` without `invalidateQueries`; tests: one start per request, none after stream loss, none from opening an album | US2 (1–3, 12), US3 (7), FR-006, FR-009–FR-013, FR-048 |
| 3 | The scan status | `scanStatus.ts`, `ScanStatus.tsx` replacing `FirstScanReport.tsx`, `skipped` in the scan record, verified empty, dismissal rules, announcements | US2 (4–11), FR-014–FR-021 |
| 4 | First run | "Where's your music?" copy, focus after a cancelled chooser, refusal handling, AcoustID suggestion removed from the Library (`AcoustidPrompt.tsx` kept for its explanation and `ACOUSTID_KEY_HASH`), unreachable folder with "Check again" | US1, US6 (3, 4), FR-001–FR-008, FR-039 |
| 5 | A panel that only shows | `library.stored_resolution` and its route, inventory row, pinned list, counts and tests; the `incomplete` key on the lookup's answer (service, operation, renderer, `lookup_outcome_http.rs`, a golden only if one covers a failed lookup); `useStoredResolution` and `useAlbumLookup` with its own key, `ResolutionBadge` without a lookup, `LookupSection`, stored match and stored indicators, "Match by audio", panel order, `browse_reads_only.rs`, the request-trace test | US3, FR-008, FR-023–FR-029 |
| 6 | Keeping one's place | Snapshot seed, scroll restore, remembered address, focus fallback, list updates under an open panel | US4, FR-030–FR-033 |
| 7 | Effects, missing albums, removal | `actionEffects.ts` and its readers, `folder-sidecar` in `FileEffect`, `MissingNotice` with "Check again", `RemoveAlbumDialog` from the table with the refusal in the window, the cascade test, the removal-and-return test | US5, US6 (1, 2, 5–8), FR-034–FR-043, FR-047 |
| 8 | Evidence | The real-app pass at both sizes with keyboard, enlarged text and a screen reader's status log; the drive disconnect and reconnect run; `evidence/checks.md` with what was not verified; `docs/desktop.md`, `CLAUDE.md`, `CHANGELOG.md`, a last read of `docs/operations.md` and its counts; the deferred work filed as issues | SC-001–SC-009, FR-044–FR-046 |

Slice 1 comes first because slice 2 needs the route. Slice 3 needs the `lost` state from slice 2. Slices 4 to 7 do not need one another in behaviour once 3 is in, but share files (`Library.tsx`, `useScanStream.ts`, `DetailSheet/index.tsx`), so they are done in order; slice 5 uses the key explanation slice 4 keeps, and slice 7 uses "Check again" from slice 2 and `actionEffects.ts` from slice 5.

## Testing approach

- **Regression first**: each slice starts with a failing test for the behaviour it changes. Where a new test pins behaviour that is already right (the existing read routes write nothing; two starts are one scan; a scan aborted by the sanity check marks nobody Missing), the plan says so and the test is added as a guard, not presented as a fix.
- **One start** (`hooks/useScanStream.test.tsx`, `lib/scanSession.test.ts`): record every `fetch` and every `EventSource` URL; assert exactly one `POST /api/scan/start` after a folder choice across remounts, album opens and closes; assert that no test ever opens `/api/scan/stream`; emit a payload-less `error` (loss) and assert the next requests are `GET /api/scan/status` and `/api/scan/follow`, never a start.
- **Server side of one start** (`ops_scan.rs`, `scan_start_http.rs`): `start` while running returns the running state and the service's start count stays at one; `follow` after the scan ended replays it and starts none (exists; kept).
- **No Missing marks** (`ops_scan.rs`): with the synthetic library scanned, take the folder away by renaming directories (the listing seam `discover_album_dirs_with` is not reachable from `App`): the album folders moved out before an incremental scan (a guard, passes today); the root renamed away while the scan is parked in its first album; the root gone or emptied when `rescan()` is called (both fail until the scan fix). For each: `aborted`, `LibraryScanStopped`, no row's `missing_since` changed; put the folder back, scan, and every album is Present with its match, fingerprints and tags.
- **Browsing trace** (`pages/albumPanel.test.tsx`): open, switch and close albums by keyboard and mouse; assert the requests are a subset of the allow-list in `contracts/album-panel-requests.md`; then activate the lookup and assert exactly one `GET …/resolution`.
- **The lookup's own events** (`hooks/albumLookup.test.tsx`): the result survives its own `AlbumMbAnchorSet` and `TrackFingerprinted`, in both orders of event and response, a scan that changes nothing and a reconnect; a tag write, a cover change, a rename and a cleared match withdraw it; no event causes a request to the lookup route.
- **Not reachable** (`lookup_outcome_http.rs`): a lookup whose requests fail answers with `"incomplete": true`; "nothing found" and a match have no such key.
- **Read routes** (`browse_reads_only.rs`): with the replay transport, `GET` album, tracks, cover, findings and the stored resolution; assert zero outbound requests and equal row counts and digests of the anchor, fingerprint, research and album tables before and after.
- **Removal** (`remove_album_records.rs`, `ops_library.rs`): what deleting an album row removes and leaves, table by table, with the tables read from the schema; removing a Missing album and bringing its folder back, which settles what the confirmation says about My Tags.
- **Keyboard round trip** (`pages/libraryFlow.test.tsx`): filter, search, sort, scroll, Enter on a tile, Escape; assert address, scroll offset and `document.activeElement`.
- **Existing tests that change on purpose**: `pages/firstRun.test.tsx` (the heading; "the AcoustID suggestion stays secondary" becomes "no AcoustID suggestion"; "Try again" becomes "Check again"); `hooks/useScanStream.test.tsx` (the stream URL; "still scans when the effect mounts twice" becomes a start-count test); `components/acoustidPrompt.test.tsx` (adapted: the explanation in the lookup result, no dismissal); `components/DetailSheet/corrections.test.tsx` and `requestResearch.test.tsx` (corrections appear after a lookup); `missingAlbum.test.tsx` (gains "Check again").
- **Real app**: the `run` skill with `--config-dir "$(mktemp -d)/config"`, memory secrets and `--network offline`, a copy of the synthetic library, at 720 × 480 and 1280 × 860, keyboard only, with enlarged text. See [quickstart.md](./quickstart.md).

## Deferred (each becomes a GitHub issue during implementation, none an inline TODO)

- A history of past scans, and any automatic follow-up after a scan beyond checks and fingerprinting.
- Retire `GET /api/scan/stream`'s start-on-connect once no client uses it.
- Remove the unused AcoustID suggestion routes and setting.
- List the skipped items of a partial scan on screen; report folders the walk could not open (needs the scan engine).
- A check limited to one album's folder.
- Make the explicit lookup a non-`GET` request.
- Keep the resolver's results across restarts, so the stored read is not empty after one.
- Refuse a removal in `library.remove_album` itself while a scan runs or the album has unresolved research (this plan refuses in the UI only).

## Complexity Tracking

No violations.
