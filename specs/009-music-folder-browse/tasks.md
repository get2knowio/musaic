# Tasks: Choose a music folder and browse without side effects

**Input**: `specs/009-music-folder-browse/` (spec.md, plan.md, research.md, data-model.md, contracts/, quickstart.md)

**Format**: `- [ ] T### [P?] [Story?] description with path`. One phase per slice of the plan, in order. Each slice starts with tests that fail first and ends with a checkpoint that leaves the whole workspace green. `[P]` marks tasks that touch no file of another `[P]` task in the same group and wait for nothing unfinished. `[US#]` names the user story of spec.md; gate, checkpoint and closing tasks have none. A path marked (new) does not exist yet.

**Decisions these tasks are written for** (owner, 2026-12-22):

- OPEN-1, option A: `POST /api/scan/start`, a thin route over the existing operation `Scan::start(false)`. The UI watches only through `GET /api/scan/follow`.
- OPEN-2, option A: a new read operation `library.stored_resolution` and the route `GET /api/albums/{id}/resolution/stored`.
- Scan engine: fixed in this spec, with the smallest change. A folder that vanishes after discovery, and a forced rescan with the folder gone or empty, end the scan without saving instead of marking albums Missing. Failing tests first (T008), then the fix (T012). Nothing else about the scanning engine changes.

**Invariants for every task**

- CLAUDE.md rules 1 to 7 and the security posture hold: publish events and never invoke the fan-out; findings store references; path identity by same-file; one accessor per album-field cascade; no `invalidateQueries` in a mutation handler, and `staleTime: Infinity` unless a comment says why; scans observe, users decide, and anything that touches album files skips Missing albums; every face goes through `musaic_app::ops`, with a row in `docs/operations.md` per route.
- `unsafe` is forbidden; clippy `-D warnings` and `cargo fmt` stay clean.
- Never run against `~/.musaic` or a real library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`. A live catalog request needs the owner's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. Fixture databases are copied before they are opened. Tests wait for observed progress, never for a fixed time.
- Public text (code, docs, commits, issues, PR bodies) carries no internal ids, private links, private test data, or anything about pricing, paid services or a hosted relay.
- Deferred work becomes a GitHub issue, never an inline TODO. Remove build output and scratch libraries that are no longer needed; disk is tight.

**Points found by reading the code.** The first draft of the plan did not hold in these places; plan.md, research.md, data-model.md and the contracts now say the same as the tasks named. T005 confirms each against the merged code before any code is written.

1. *Lookup result withdrawn by its own events* (T048). A lookup that stores a match publishes `AlbumMbAnchorSet`, and `TrackFingerprinted` when it fingerprints. The first of these drops the resolver's memo and makes the event stream invalidate `["album-resolution", id]`. With the cache rule of research R5 a successful lookup would remove its own result, and the stored read would be empty too.
2. *"Not reachable" is not in the answer* (T042, T045). `ResolveParts::resolve_checked` knows that a request failed, but `library_ops::album_resolution` drops it, so the UI cannot tell "no match" from "not reachable" (FR-027).
3. *A second caller of the lookup* (T050). `ResolutionBadge.tsx`, drawn by `AlbumHero.tsx`, also calls `useAlbumResolution` on open and retries it on click. The plan names only `index.tsx`.
4. *Scans that mark albums Missing when the folder goes away* (T008, T012). The owner decided on 2026-12-22 that this spec fixes it (spec.md FR-049; plan.md "Backend: a scan whose folder goes away").
5. *Refused removal* (T069). `library.remove_album` is not refused while a scan runs or while research is unresolved. spec.md's edge case says the app's window refuses; the refusal in the operation is deferred work (T079).
6. *What a returning folder gets back* (T071). A scan imports the tag file in an album's folder for a row it inserts, so the removal text about My Tags may be wrong; the wording follows the test.

---

## Phase 1: Gate and setup

- [X] T001 GATE, before every other task: confirm that spec 008 (branch `008-scoped-cleanup-actions`, PR #405) is merged to `main` (`git fetch origin`, then look for its merge on `origin/main`). If it is not, stop here. Once it is, merge `origin/main` into `009-music-folder-browse`, then re-check every row of the table "Dependency on spec 008" in `specs/009-music-folder-browse/plan.md` against the merged files: `frontend/src/pages/Library.tsx`, `frontend/src/hooks/useRememberedLibraryUrl.ts`, `frontend/src/lib/{libraryLinks,reviewLinks,fixConsequences,reviewScope}.ts`, `frontend/src/components/DetailSheet/{index,FindingsSection,HintDialog,CoverUploadDialog,MyTagsSection}.tsx`, `frontend/src/pages/Review.tsx`, `frontend/src/pages/libraryFlow.test.tsx`. Adjust the tasks below where an anchor moved.
  - Gate satisfied differently, by the owner's decision of 2026-12-22: PR #405 was not waited for; its branch was already merged into this one (`9253ef6`), and the anchors were re-checked against the working tree. See evidence/checks.md.
- [X] T002 Build the UI once (`cd frontend && npm ci && npm run build`) and generate the synthetic library per CLAUDE.md in a venv outside the repository, then `git checkout rust/testdata/synthetic-library/library.manifest.json`.
- [X] T003 Create `specs/009-music-folder-browse/evidence/checks.md` (new) with the result of T001 (merge commit, anchors that moved) and the baseline counts on the untouched branch: `cargo test --workspace` from `rust/`, `npm test` from `frontend/`.
- [X] T004 Record in `specs/009-music-folder-browse/evidence/checks.md` that the boundary tests pass before any change: `ops_boundary`, `ops_all_groups` (`rust/crates/musaic-app/tests/`), `thin_handlers`, `operations_inventory`, `inventory`, `stream_equivalence` (`rust/crates/musaic-api/tests/`).
- [X] T005 Confirm the six points above against the merged code and record the result of each in `specs/009-music-folder-browse/evidence/checks.md`: `rust/crates/musaic-services/src/sources.rs` (`resolve_checked`), `rust/crates/musaic-services/src/library_ops.rs` (`album_resolution`, `delete_album`), `rust/crates/musaic-events/src/catalog.rs` (`_resolver_invalidate`), `frontend/src/components/DetailSheet/ResolutionBadge.tsx`, `rust/crates/musaic-services/src/scan.rs` (`scan_body`, and the sidecar import for inserted rows). Record there too that the owner decided on 2026-12-22 that T012 is done in this spec.

---

## Phase 2: Slice 1 - A request that starts a scan (US2)

**Goal**: a start is a request of its own, and a scan that does not save changes nobody's presence.
**Independent test**: `cargo test -p musaic-app --test ops_scan` and `cargo test -p musaic-api --test scan_start_http`.

### Tests first

- [X] T006 [P] [US2] `rust/crates/musaic-api/tests/scan_start_http.rs` (new), failing until T009: `POST /api/scan/start` answers 200 with the body `GET /api/scan/status` gives and `status: running`; a second start while the scan is parked (`on_scan_album`, as in `scan_cancel_http.rs`) answers 200, `started_at` is unchanged and one `LibraryScanCompleted` is published; 409 while a restore holds the gate, before the library is looked at; 409 with no folder configured and with a configured folder that is gone, with the bodies `GET /api/scan/stream` gives; `GET` on the path is 405; `GET /api/scan/follow` after the end replays the scan and starts none; a foreign `Origin` is refused.
- [X] T007 [P] [US2] `rust/crates/musaic-app/tests/ops_scan.rs`: `start(false)` twice while the scan is parked is one scan (same `started_at`, one terminal event, one `LibraryScanCompleted`). This pins behaviour that is already right; say so in the test's comment.
- [X] T008 [US2] `rust/crates/musaic-app/tests/ops_scan.rs` (after T007, same file): a library folder that goes away. Scan the synthetic library (13 albums), then for each case assert that no row's `missing_since` changed, and that after the folder is back a scan leaves every album Present with its match, fingerprints and tags: (a) the album folders are moved out before an incremental scan, leaving the root: `Aborted`, `LibraryScanStopped("vanish_ratio_exceeded")` (a guard, passes today); (b) the root is renamed away while the scan is parked in its first album, after discovery; (c) the root is gone, or emptied, when `rescan()` is called. In (b) and (c) the scan must end `Aborted` with `LibraryScanStopped`, as in (a), and save nothing. From reading `scan.rs`, (b) and (c) fail today: a folder that was found but could not be read is not counted as vanished yet is saved as Missing, and a forced scan counts no album as Present before, so its sanity check never applies. Do not use `discover_album_dirs_with` for this: it has no path in from `App`; rename directories instead.

### Implementation

- [X] T009 [US2] Add the route. `rust/crates/musaic-api/src/lib.rs`: `SCAN_START_ROUTE`, an `EXTRA_ROUTES` entry beside the scan's others ("start the library scan without subscribing to it; not a route of the Python app") and `.route(SCAN_START_ROUTE, post(library::scan_start))`. `rust/crates/musaic-api/src/routes/library.rs`: `scan_start`, on a blocking thread as `rescan` is, calls `ops().scan().start(false)` and renders `render::scan_state`. No body, no query, nothing else in the handler.
- [X] T010 [US2] `rust/crates/musaic-api/tests/inventory.rs`: add `POST /api/scan/start` to `the_extra_route_list_is_exactly_this`, in the order of `EXTRA_ROUTES`, with a comment that it is a deliberate addition.
- [X] T011 [US2] `docs/operations.md`: one row for `POST /api/scan/start` (group `scan`, thin adapter, `scan.start`, `ScanState`, errors `Busy, NoLibrary, Internal`, not streamed, order guard then library); raise the counts above the table (all rows, `EXTRA_ROUTES`, operation-bearing) by one from what `main` says after T001; one sentence in the scan notes: watchers use `follow`, starters use `start` or `rescan`, and `stream` still starts a scan and has no caller in the UI.
- [X] T012 [US2] The scan fix, decided by the owner on 2026-12-22 (spec.md FR-049; plan.md "Backend: a scan whose folder goes away"); without it User Story 6 scenario 4 and SC-004 are not met. It is the only change to the scanning engine. Smallest change in `rust/crates/musaic-services/src/scan.rs` `scan_body`, before `enter_save`: count as vanished every Present row that the save would mark Missing (found but not read included); for a forced scan take the Present rows from the stored snapshot, not from the empty cache; end without saving when the library folder itself can no longer be listed. The scan ends in the existing `aborted` state with the existing `LibraryScanStopped`; no state, event kind or stream event is added. Held albums and adoptions keep their rules. Update the module docs. Keep `rust/crates/musaic-api/tests/golden_scan.rs`, `scan_cancel.rs` and `scan_adopt.rs` passing; a golden that differs is edited deliberately, with the reason, in the same change.
- [X] T013 [US2] Add `startScan()` to `frontend/src/lib/api.ts` (`POST /api/scan/start`, returning the shape `getScanStatus` returns). No caller yet.
- [X] T014 Checkpoint: from `rust/`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; from `frontend/`, `npm run lint`, `npm run typecheck`, `npm run typecheck:test`, `npm test`, `npm run build`. The six tests of T004 pass. Record counts in `specs/009-music-folder-browse/evidence/checks.md`.

---

## Phase 3: Slice 2 - One starter in the UI (US2, US3, US1)

**Goal**: only `lib/scanSession.ts` starts a scan; every reader watches through `follow`; lost contact never starts one.
**Independent test**: `npm test -- scanSession useStartupScan useScanStream rescanController activityPanel`.

### Tests first

- [X] T015 [P] [US2] `frontend/src/lib/scanSession.test.ts` (new): `decideStartupScan` for every pair of (folder exists or not) and (`idle`, `running`, `cancelling`, `done`, `aborted`, `cancelled`, `error`); two `startScan` calls in flight share one request; a call while the record is active sends nothing and resolves as joined; a 409 is returned with the server's reason, sends no second request and leaves the record as it was; `rescanAll` sends one `POST /api/scan/rescan`, then only `follow`.
- [X] T016 [P] [US2] `frontend/src/hooks/useStartupScan.test.tsx` (new): one start per page load with the app opened on `/library`, `/library/<id>`, `/review` and `/settings`; one start under StrictMode's double mount; none when the server says `done`; a running scan is joined; none while the folder is unreachable; choosing a folder later in the same session is one start in all, not two.
- [X] T017 [US2] `frontend/src/hooks/useScanStream.test.tsx`: record every `fetch` and every `EventSource` URL. Exactly one `POST /api/scan/start` after a folder choice across remounts, opening and closing albums, and a visit to Review; no test ever opens `/api/scan/stream`; after an `error` event with no payload, during a scan and just after one ended, the next requests are `GET /api/scan/status` then `/api/scan/follow`, and none is a `POST`; the replay after a loss shows the real outcome, counts and skipped items; a forced rescan does not empty the list or close the open album. Replace "still scans when the effect mounts twice" with the start count and drop `requestScanOnNextLoad` from the setup.
- [X] T018 [P] [US2] `frontend/src/lib/rescanController.test.ts` (new): the rescan command from the Library and from Review sends one `POST /api/scan/rescan` and opens no `/api/scan/stream`; a second activation while a scan runs sends nothing.

### Implementation

- [X] T019 [US2] `frontend/src/lib/scanSession.ts` (new) per data-model.md "Scan session" and `contracts/scan-start.md`: `startScan(reason)` with `folder-chosen | startup | scan-again | check-again`, `rescanAll()`, `decideStartupScan(config, status)`, `startupDecided`, `inFlight`, `lastStart`, and a test reset. A start records the returned state (`noteScanStatus`) and asks for a follow (`requestScanFollow`). It is the only module that calls `startScan` or `rescanLibrary` of `lib/api.ts`.
- [X] T020 [US2] `frontend/src/lib/scanActivity.ts`: `lost` leaves only through `GET /api/scan/status` followed by `follow`. When the status says a scan has ended, ask for one `follow` so its reason and counts come from its own terminal event. When it says `idle` (the server has run no scan since it started), the lost record goes back to idle; today `noteScanStatus` ignores that answer and the record would stay lost. Update the file's header comment (the Library no longer reads `/api/scan/stream`).
- [X] T021 [US2] `frontend/src/hooks/useScanFollower.ts`: `checkScanStatus()` runs when contact is lost, when the Library is shown with a lost record, and on "Check again" of the lost status; it opens `follow` to rejoin or to replay. No polling.
- [X] T022 [US2] `frontend/src/hooks/useScanStream.ts`: remove `start(force)`, `_initialScanDone` and `requestScanOnNextLoad`; load the snapshot; while the scan record is active, read `/api/scan/follow` as the stream's owner and merge its events as today; map a dropped connection to a `lost` state, detach as owner and call `checkScanStatus()`; keep the reload from the cache after a scan that did not save. A rescan no longer empties the album map (FR-019). Mounting starts nothing.
- [X] T023 [US2] `frontend/src/lib/rescanController.ts`: `triggerRescan` goes through `rescanAll()` whether or not the Library is mounted; remove `registerRescan` and its use in `useScanStream.ts` if nothing needs them. `frontend/src/lib/commands.ts` keeps one definition of the command.
- [X] T024 [US2] `frontend/src/hooks/useStartupScan.ts` (new), mounted once in `frontend/src/App.tsx`: wait for the config query and one `GET /api/scan/status`, then decide once. It does not read the route or the open album (FR-012).
- [X] T025 [US1] `frontend/src/components/LibraryPathForm.tsx`: after a successful save, `startScan("folder-chosen")`; keep `markFirstScan`; remove `requestScanOnNextLoad`. `frontend/src/hooks/useLibraryConfig.ts`: remove the `invalidateQueries` from the mutation handler (rule 5). The server publishes no event for a new folder, so make sure the list of the old folder does not stay: the new folder's snapshot is loaded on the change of `library_dir` and the scan's own events refresh it. Give `CONFIG_KEY`'s stale time its comment.
- [X] T026 [US2] Update the tests that relied on the old start: `frontend/src/pages/firstRun.test.tsx`, `frontend/src/pages/libraryPathEntry.test.tsx`, `frontend/src/components/activityPanel.test.tsx`, `frontend/src/components/Titlebar.test.tsx`. Update the comments that name `/api/scan/stream` as the UI's stream in `frontend/src/lib/sse.ts` and `frontend/src/lib/types.ts`.
- [X] T027 Checkpoint: the commands of T014. `grep -rn "scan/stream" frontend/src` finds only tests that assert its absence and comments that say the UI does not use it. Record counts in `specs/009-music-folder-browse/evidence/checks.md`.

---

## Phase 4: Slice 3 - The scan status (US2)

**Goal**: exactly one of eight statuses, true to what was saved, announced once.
**Independent test**: `npm test -- scanStatus ScanStatus`.

### Tests first

- [X] T028 [P] [US2] `frontend/src/lib/scanStatus.test.ts` (new): one case per row of `contracts/scan-status.md`, first match wins as in data-model.md: `scanning`, `checking`, `complete`, `verified-empty`, `partial`, `cancelled`, `failed` (once for `error`, once for `aborted`, with their two wordings), `lost-contact`, `none`. Assert for each the headline, whether it says the collection was saved, the action and whether it can be dismissed. "Complete" never appears for a scan that did not save or that skipped items; "1 album" and "N albums"; `partial` wins over `checking`. A library whose stored snapshot has a scan time and no album is `verified-empty` also when no scan ran in this session; one never scanned is not.
- [X] T029 [P] [US2] `frontend/src/components/ScanStatus.test.tsx` (new): one `role="status"` region; its text changes only when the status changes and progress numbers sit in an `aria-live="off"` element; focus does not move; complete, checking and partial can be dismissed and stay dismissed for that scan across remounts, and a newer scan shows its own; the others offer no Dismiss; "Scan again" makes one start, "Check again" makes none; "Review findings" is a link to `/review` and nothing navigates by itself; "Cancel" sends one `POST /api/scan/cancel`; a refused "Scan again" shows the server's reason and is not retried.

### Implementation

- [X] T030 [US2] `frontend/src/lib/scanActivity.ts`: `skipped` in the scan record, from `done.skipped_non_utf8_count`, else 0, reset by `start`.
- [X] T031 [US2] `frontend/src/lib/scanStatus.ts` (new): the pure `shownStatus(input)` with the texts and actions of `contracts/scan-status.md`.
- [X] T032 [US2] `frontend/src/components/ScanStatus.tsx` (new) replaces `frontend/src/components/FirstScanReport.tsx` (delete it) in `frontend/src/pages/Library.tsx`; dismissal keyed by the scan's end time in `sessionStorage`; the region wraps at 720 × 480 and stays above the list, outside the part that becomes inert. `verified-empty` renders `EmptyLibrary`, with the folder named, the folder-per-album rule and "Choose another folder…"; `Library.tsx` no longer infers it from "no album and done". `frontend/src/lib/firstScan.ts` stays for the "First scan complete" wording only.
- [X] T033 [US2] Announce once (FR-021): remove the "Scan cancelled" and "Scan stopped without saving" toasts from `frontend/src/hooks/useScanStream.ts`, which would announce the same change a second time. When a start is refused because the folder is not there, `frontend/src/pages/Library.tsx` reads the configuration again (the query's own `refetch`, as Retry does), so the unreachable page appears.
- [X] T034 [US2] Update `frontend/src/pages/firstRun.test.tsx` for the new component: "only follows a newly chosen folder" becomes "applies to every scan of the session" (FR-018).
- [X] T035 Checkpoint: the commands of T014, counts recorded in `specs/009-music-folder-browse/evidence/checks.md`.

---

## Phase 5: Slice 4 - First run (US1, US6)

**Goal**: one decision, the folder, leads to the list; a folder that is away is reported, not lost.
**Independent test**: `npm test -- firstRun libraryPathEntry`.

### Tests first

- [X] T036 [US1] `frontend/src/pages/firstRun.test.tsx`: the heading "Where's your music?", "Choose music folder…" as the only primary action, both required sentences of `contracts/scan-status.md`, a typed path as the alternative (desktop) and as the way in (browser); from first launch to the end of the first scan nothing names AcoustID, a mode or an assistant (replaces "the AcoustID suggestion stays secondary"). The unreachable page (US6) shows "Can't reach your music folder", the last path, that albums, tags and findings are kept, "Check again" first and "Change folder…" second; "Check again" while it is still away starts nothing; once it is back it makes one start if no scan ran this session and none otherwise. In `frontend/src/pages/libraryPathEntry.test.tsx`: a cancelled chooser sends nothing, shows nothing and returns focus to the button that opened it; a chooser that cannot open says why and focuses the path field; a refusal is a `role="alert"` beside the field, the text is kept and the field has focus; a save refused because a scan is running says that a scan is running, not that a restore cannot start; choosing the folder already in use makes at most one start.
- [X] T037 [P] [US1] `rust/crates/musaic-app/tests/ops_library.rs`: `set_library_dir` with a missing path, a file, and (Unix, not as root) an unreadable directory is `Rejected` and leaves `config.json` and the database byte for byte as they were, with the folder in use still in use; while a scan is parked it is `Busy` and saves nothing. This pins existing behaviour (FR-005, SC-009).

### Implementation

- [X] T038 [US1] `frontend/src/pages/Library.tsx`: the copy of `NoLibraryConfigured`; stop rendering `AcoustidPrompt`. `LibraryFolderUnreachable`: the title and texts of the contract, "Check again" in place of "Try again", which reads the configuration again and, once the folder is back and no scan has run this session, calls `startScan("check-again")`.
- [X] T039 [US1] `frontend/src/components/LibraryPathForm.tsx`: focus back to the chooser button after a cancel, once it is enabled again (it is disabled while the chooser is open); focus to the field after a refusal or a chooser that could not open; focus to the list region after a save on the Library. `frontend/src/lib/folderRefusal.ts`: plain words for the "work is running" refusal, whose server text speaks of restoring the database.
- [X] T040 [US1] `frontend/src/components/AcoustidPrompt.tsx` has no caller left on the Library: keep its explanation of the key and `ACOUSTID_KEY_HASH` (used by `frontend/src/pages/Settings.tsx`) for slice 5, and remove its dismissal, its `scannedAt` rule (`shouldShowAcoustidPrompt` in `frontend/src/lib/fingerprintStatus.ts`), `frontend/src/hooks/useAcoustidPrompt.ts`, the two client functions in `frontend/src/lib/api.ts` and their key in `frontend/src/hooks/useLibraryEventsStream.ts`. The server's routes and setting stay (T079). Adapt `frontend/src/components/acoustidPrompt.test.tsx`.
- [X] T041 Checkpoint: the commands of T014, counts recorded in `specs/009-music-folder-browse/evidence/checks.md`.

---

## Phase 6: Slice 5 - A panel that only shows (US3)

**Goal**: opening an album reads stored data; a lookup happens when asked for, once.
**Independent test**: `cargo test -p musaic-api --test browse_reads_only --test lookup_outcome_http` and `npm test -- albumPanel albumLookup LookupSection`.

### Backend

Tests first:

- [X] T042 [P] [US3] `rust/crates/musaic-api/tests/lookup_outcome_http.rs` (new), failing until T045: with a stub transport, `GET /api/albums/{id}/resolution` whose requests fail answers with `"incomplete": true`; one that is answered "nothing found" has no such key; one that finds a match has none and stores the match.
- [X] T043 [P] [US3] `rust/crates/musaic-app/tests/ops_library.rs`, failing until T046: `stored_resolution` is `None` when nothing is held, returns what a resolve just memoized, sends nothing, writes nothing, is not refused during a parked scan or a restore; `NotFound` for an unknown album, `NoLibrary` without a folder.
- [X] T044 [P] [US3] `rust/crates/musaic-api/tests/browse_reads_only.rs` (new): over every album of the synthetic library, `GET` the album, its tracks, its cover, the findings and `…/resolution/stored`; assert zero outbound requests, unchanged digests of the album, match, rejected-match, fingerprint, tag and research tables, and unchanged bytes and times of the library's files. `…/resolution/stored` answers 200 with `null`, 404 and 409 as in `contracts/album-panel-requests.md`. The part about the existing reads is a guard that passes today (say so in its comment); the stored route's part fails until T046.

Implementation:

- [X] T045 [US3] Say when the catalog was not reached: `rust/crates/musaic-services/src/library_ops.rs` `album_resolution` uses `resolve_checked` and returns its flag; `rust/crates/musaic-app/src/ops/library.rs` `resolution` returns it typed; `rust/crates/musaic-api/src/render/library.rs` adds `"incomplete": true` only when it is set (as `skipped_non_utf8_count` is added), so the usual body is unchanged. No resolver rule changes. If a recorded golden in `rust/testdata/golden/api/cases.json` covers a failed lookup, edit it in the same change and say why. Update the `library.resolution` row in `docs/operations.md`.
- [X] T046 [US3] The stored read: `library.stored_resolution(id)` in `rust/crates/musaic-app/src/ops/library.rs` over `library_ops::stored_album_resolution` (no guard; the notes reworded on a copy, as `resolution` does); `STORED_RESOLUTION_ROUTE`, its `EXTRA_ROUTES` entry and `.route(…)` in `rust/crates/musaic-api/src/lib.rs`; `get_stored_resolution` in `rust/crates/musaic-api/src/routes/library.rs`; `render::resolution`, or `null`. Add the route to `the_extra_route_list_is_exactly_this` in `rust/crates/musaic-api/tests/inventory.rs`.
- [X] T047 [US3] `docs/operations.md`: a row for `GET /api/albums/{album_id}/resolution/stored` (group `library`, thin adapter, `library.stored_resolution`, errors `NoLibrary, NotFound, Failed, Internal` as the code gives them, no guard), the counts raised by one again, and a note that opening an album uses this read while `library.resolution` is called only on request.

### UI

- [X] T048 [US3] `frontend/src/hooks/useAlbumResolution.ts` with `frontend/src/hooks/albumLookup.test.tsx` (new, failing first). `useStoredResolution(id)`: an ordinary query, key under `["album-resolution", id]`, `staleTime: Infinity`, refreshed by the event stream. `useAlbumLookup(album)`: never fetches on its own; `lookup({ force })` sends one `GET /api/albums/{id}/resolution` per activation, and a second activation while it runs sends none. Its result has a key of its own (`["album-lookup", id]`), `staleTime: Infinity` and `gcTime: Infinity` (the default drops it five minutes after the panel closes, which would break "for the session"). It is current while the album record is still what the lookup saw: same `dir_mtime`, path and presence, and a `mb_release_group_mbid` equal to the one before the lookup or to the one the lookup found; otherwise it is withdrawn. So the lookup's own `AlbumMbAnchorSet` and `TrackFingerprinted`, a scan that changes nothing and a reconnect keep it, and a tag write, a cover change, a rename or a cleared match withdraw it. Test each of these, in both orders of event and response, and that no event causes a request to the lookup route. Say in a comment why it is not in the invalidation map.
- [X] T049 [US3] The request trace, failing until T050, in `frontend/src/pages/albumPanel.test.tsx`: with 100 albums in the list, open, switch and close them by mouse and by keyboard, and deliver a library event with an album open; every request is in the allow-list of `contracts/album-panel-requests.md`, none is a `POST`, `PUT`, `PATCH` or `DELETE`, none is `…/resolution`. Once T052 is in, add: one activation of the lookup is exactly one `GET …/resolution`.
- [X] T050 [US3] `frontend/src/components/DetailSheet/index.tsx` and `frontend/src/components/DetailSheet/ResolutionBadge.tsx` stop calling the lookup on render. The badge (in `AlbumHero.tsx`) shows the stored match from the album record and the held or looked-up resolution, has no retry of its own, and says nothing rather than "Not identified" when nothing is held. Keep `frontend/src/test/noProviderWording.test.tsx` passing.
- [X] T051 [P] [US3] `frontend/src/components/DetailSheet/LookupSection.test.tsx` (new), failing until T052: the label and the always visible description; busy while running, with the panel usable; found, no match, not reachable (never "no match"), refused with the server's reason; the result of album A never appears on album B, and is there on returning to A; "Match by audio" only after "no match"; without a key it sends nothing, explains the key and links to `/settings#acoustid-key`; with a key it sends one `…/resolution?force=true`; the outcome is announced once; no file is changed until Apply.
- [X] T052 [US3] `frontend/src/lib/actionEffects.ts` (new) with the `lookup` row only (slice 7 adds the rest), and `frontend/src/components/DetailSheet/LookupSection.tsx` (new) per `contracts/album-panel-requests.md`. Outcomes: `incomplete` with nothing to propose is "MusicBrainz could not be reached." with Try again; `incomplete` with something to propose is found, saying that part of the catalog could not be reached; else an anchor is found and none is no match. The section is not offered for a Missing album (FR-036).
- [X] T053 [US3] `frontend/src/components/DetailSheet/index.tsx`: the body order of `contracts/album-panel-requests.md`; `useCorrections`, the MusicBrainz cover offer and `TrackList` take the lookup result when it is current, else the stored one; a lookup result or apply progress that appears is scrolled into view; the footer keeps the one primary action. `frontend/src/components/DetailSheet/TrackList.tsx`: with neither value the per-track indicator is absent. Tests in `frontend/src/pages/albumPanel.test.tsx` for the order and the absent indicators. The link to a finding (`focusFindingId`) still scrolls to and focuses it.
- [X] T054 [US3] Adapt on purpose: `frontend/src/components/DetailSheet/corrections.test.tsx` and `requestResearch.test.tsx` (corrections come from a held resolution or after a lookup), `frontend/src/hooks/useLibraryEventsStream.test.tsx` and the event map in the comment of `frontend/src/hooks/useLibraryEventsStream.ts`.
- [X] T055 Checkpoint: the commands of T014; `cargo test -p musaic-services --test stored_resolution` and the six tests of T004 pass. Counts in `specs/009-music-folder-browse/evidence/checks.md`.

---

## Phase 7: Slice 6 - Keeping one's place (US4)

**Goal**: opening, closing and leaving change nothing about the list.
**Independent test**: `npm test -- libraryFlow useRememberedLibraryUrl`.

### Tests first

- [X] T056 [US4] `frontend/src/pages/libraryFlow.test.tsx`: from a list with collection, search, sort and view set, and scrolled: Enter on an entry, then Escape; the address, the scroll offset and `document.activeElement` are as before, in tiles and in rows, and with a row width at which the panel covers the list. Library to Review and to Settings and back through the Sidebar restores address, open album and scroll, with the list never shown empty first. An album whose entry is filtered out closes to the labelled list region, never `<body>`. With an album open, a snapshot replacement and a running scan leave the panel open, the focus and the scroll as they were. The whole path works with the keyboard alone.
- [X] T057 [P] [US4] `frontend/src/hooks/useRememberedLibraryUrl.test.tsx` (new): an album opened from Review, Settings or a notification, and one swapped to from there, does not replace the remembered address; one opened in the Library does; `finding` is still never remembered; closing still returns to the page it was opened from.

### Implementation

- [X] T058 [US4] `frontend/src/hooks/useScanStream.ts`: seed the album map from the `["albums-snapshot"]` cache when it has data, and do not go through an empty loading state when seeded. Keep the row stamps so an older snapshot does not replace newer rows.
- [X] T059 [US4] `frontend/src/pages/Library.tsx` `ScrollPersistedArea`: restore once, when the content first has the height for it, not one frame after mount; do not store the clamped offset of an empty list before that; give the region a label.
- [X] T060 [US4] `frontend/src/hooks/useRememberedLibraryUrl.ts`: do not save an address whose history entry is in `albumOpenedFrom`.
- [X] T061 [US4] `frontend/src/components/DetailSheet/panelFocus.ts`: `focusAlbumTileOrMain` falls back to the list region before `<main>`; adapt its callers in `frontend/src/pages/Library.tsx`.
- [X] T062 Checkpoint: the commands of T014, counts recorded in `specs/009-music-folder-browse/evidence/checks.md`.

---

## Phase 8: Slice 7 - Effects, missing albums, removal (US5, US6)

**Goal**: each action says what it writes; a missing folder is checked before anything is removed.
**Independent test**: `cargo test -p musaic-db --test remove_album_records` and `npm test -- actionEffects missingAlbum`.

### Tests first

- [X] T063 [P] [US6] `rust/crates/musaic-db/tests/remove_album_records.rs` (new): on a scratch database, give two albums a row in every table that has an album id, delete one, and assert table by table what is gone (`track_fingerprints`, `fingerprint_rejects`, `track_tags`, `album_blocked_mb_release_groups`, the row's own match) and what stays (findings, research history and any other), and that the other album is untouched. The list of tables is read from the schema, so a new table with an album id fails the test until it is classified.
- [X] T064 [P] [US5] `frontend/src/lib/actionEffects.test.ts` (new): every action of `contracts/action-effects.md` has one row with its statement; `fileEffects` and `contactsNetwork` agree with the statement; the lost records of `remove-album` are those T063 shows; no component repeats a statement as its own text.
- [X] T065 [US6] `frontend/src/components/DetailSheet/missingAlbum.test.tsx`: the notice shows the last path, since when, when last checked (and "not known" when the library has no saved scan time, as after a cancelled full rescan), what is kept, and "Check again" with its description. "Check again" makes one start however often it is activated, and joins a running scan. The four outcomes: running with counts that are not announced one by one; back, with everything recorded; "Still not found. Last checked …"; "The check did not finish: … Nothing was changed.". The removal dialog has the parts of the contract, opens on Cancel; Enter at once, Escape and Cancel send nothing and return focus; confirming sends one `DELETE` and closes the panel; a refusal is shown in the dialog, which stays open; it is refused with its reason, and nothing is sent, while a scan runs or research for the album is unresolved. A present album offers neither.
- [X] T066 [P] [US5] `frontend/src/components/DetailSheet/panelActions.test.tsx` (new): for a present album My Tags, the cover action, showing the folder (desktop) and analysis are each reachable by Tab and show their statement before they run; for a Missing album none is offered; `SettingsBackup` shows the backup statement.

### Implementation

- [X] T067 [US5] `frontend/src/lib/actionEffects.ts`: all rows of the contract. `frontend/src/lib/fixConsequences.ts`: add `folder-sidecar` to `FileEffect` (data-model.md); no check uses it.
- [X] T068 [US5] Read the statements from the table in `frontend/src/components/DetailSheet/MyTagsSection.tsx`, `AudioAnalysis.tsx`, `CoverUploadDialog.tsx`, `AlbumHero.tsx` (the cover menu), `PropTable.tsx` (where Show in file manager is) and `frontend/src/pages/SettingsBackup.tsx`; adapt the tests of spec 008 that quote the old wording (`CoverUploadDialog.test.tsx`, `myTagsSection.test.tsx`).
- [X] T069 [US6] `frontend/src/components/DetailSheet/index.tsx` and `RemoveAlbumDialog.tsx`: the dialog's text from the `remove-album` row, corrected to what T063 shows, with the refusal inside the dialog instead of a toast. Before sending, read the scan's state once (`checkScanStatus`, so a scan an assistant started is seen) and the album's unresolved research, and refuse with the reason. `library.remove_album` itself is not changed, as the plan says, so this holds for the app's window only; the refusal in the operation is filed with T079.
- [X] T070 [US6] `MissingNotice` in `frontend/src/components/DetailSheet/index.tsx`: last checked from the library's `scanned_at`, "Check again" through `startScan("check-again")`, the scan's progress in place and the outcome for this album. The notice is not a second live region for the scan: `ScanStatus` announces that, the notice announces only its own result.
- [X] T071 [US6] `rust/crates/musaic-app/tests/ops_library.rs`: removing a Missing album deletes that row only, publishes one `AlbumDeleted` and touches no file; with the folder back, a scan adds it as a new album without its old match, fingerprints and rejected matches. State in the test what happens to My Tags: they are also kept in the small file in the album's folder, which a scan imports for a row it inserts, so the contract's "without its previous … My Tags" may be wrong. The sentence in the table follows the test, and `contracts/action-effects.md` is corrected in the same change.
- [X] T072 Checkpoint: the commands of T014, counts recorded in `specs/009-music-folder-browse/evidence/checks.md`.

---

## Phase 9: Slice 8 - Documentation and evidence

- [X] T073 [P] `docs/desktop.md`: first run (what the first screen asks and says), the startup scan (decided once per session, from the scan's state, independent of the page), and what happens when the music folder is away.
- [X] T074 [P] `CLAUDE.md`. Rule 5: the album lookup is never refreshed by an event, and why its key is not in the invalidation map; `lib/scanSession.ts` is the UI's only starter of a scan. Rule 6: `POST /api/scan/start` and `GET /api/scan/follow` in the list of scan routes, that watching never starts a scan in the UI, and T012's rule (a scan whose folder goes away ends without saving). Crate map: only rows whose text is no longer true (`musaic-app` and `musaic-api` gain no module; check the rest). `CHANGELOG.md`: what changes for the user.
- [X] T075 Read `docs/operations.md` once more against the router: two new rows, the counts, the notes; `operations_inventory` and `inventory` pass.
- [X] T076 Real app, 1280 × 860 (`run` skill): `cargo run -p musaic-desktop -- --config-dir "$WORK/config" --dev-memory-secrets --network offline` with a scratch copy of the synthetic library. Sections 1 to 6 of `specs/009-music-folder-browse/quickstart.md`, with the keyboard only, visible focus at every step, text enlarged to 200%, and a screen reader or the accessibility inspector logging every status announcement (each once). Result per numbered step in `specs/009-music-folder-browse/evidence/checks.md`.
  - Run against `musaic-api` with the built UI in Chromium, not the desktop shell; no screen reader. What was and was not run: evidence/checks.md.
- [X] T077 Real app, 720 × 480: the same, with the panel covering the list; no action hidden, the panel's primary action and the list's first row not covered. Result per step in `specs/009-music-folder-browse/evidence/checks.md`.
  - Same limits as T076.
- [X] T078 Finish `specs/009-music-folder-browse/evidence/checks.md`: the drive that goes away and comes back (quickstart section 3), before, during and after a scan and with a full rescan; each of SC-001 to SC-009 with the test or step that shows it; and a list "Not verified" with a reason for each item (a platform not available, a name that is not valid text on a file system that refuses it, a screen reader not available, results that need live answers). Nothing is reported as verified that was not run.
- [X] T079 File the deferred work in `get2knowio/musaic`, one `gh issue create` each (`gh api repos/get2knowio/musaic/issues -f title=… -f body=…` where that command is not available), after searching the open issues so nothing is filed twice (#192 already covers folders a scan cannot read; #378 is a setting for the launch scan and names the flag T022 removes). Public-text rule. Items: a history of past scans and any automatic follow-up beyond checks and fingerprinting; retiring the start-on-connect of `GET /api/scan/stream`; removing the unused AcoustID suggestion routes and setting; listing the skipped items of a partial scan on screen and reporting folders the walk could not open; a check limited to one album's folder; making the lookup a request that is not a `GET`; keeping the resolver's results across restarts; and refusing a removal in `library.remove_album` itself while a scan runs or research is unresolved. Record the numbers here.
  - Filed: #407 (scan history and follow-up), #408 (start-on-connect), #409 (AcoustID prompt routes), #410 (skipped and unopenable items), #411 (one-album check), #412 (lookup not a GET), #413 (lookup results across restarts), #414 (refusal in the operation), and #415 (sidebar at enlarged text, found in T077).
- [ ] T080 Final checkpoint: the commands of T014 on the branch with `origin/main` merged in; `cargo test -p musaic-desktop --test boot -- --ignored --nocapture`; `git diff --stat` shows no unintended change under `rust/testdata/golden/`, `docs/agent-*` or `skills/`; no TODO was added; no scratch library, venv or build output is left behind. Final counts in `specs/009-music-folder-browse/evidence/checks.md`.
  - Everything but the merge of `origin/main` is done and recorded in evidence/checks.md; the merge is left to whoever commits this branch.

---

## Dependencies and order

- T001 blocks everything. T002 to T005 block every code task.
- Slice 1 (T006 to T014) before slice 2, which needs the route. Slice 2 (T015 to T027) before slice 3, which needs the `lost` state. Slices 4 to 7 need slice 3.
- Slices 4, 5 and 6 do not need one another in behaviour, but share files: `Library.tsx` (4, 6), `useScanStream.ts` (2, 3, 6), `DetailSheet/index.tsx` (5, 7). Do them in order in one worktree. Slice 7 needs `actionEffects.ts` from T052 and `startScan("check-again")` from T019. Slice 5 needs the key explanation kept by T040.
- In slice 7, T071 pins what the backend already does and decides the sentence about My Tags, so run it before T067 and T069 write that sentence (it changes no code they depend on).
- Slice 8 comes last. T073 and T074 can start once the behaviour they describe is in.
- Within a slice: tests, seen failing, then implementation, then the checkpoint.

**Stories**: US2 is complete after slice 3; US1 after slice 4; US3 after slice 5; US4 after slice 6; US5 and US6 after slice 7. First useful delivery: slices 1 to 4 (one folder choice, one scan, a true outcome).

**Parallel examples**

- Slice 1: T006 and T007 together; T008 follows T007.
- Slice 2: T015, T016 and T018 together, beside T017.
- Slice 3: T028 and T029 together.
- Slice 4: T037 beside T036.
- Slice 5: T042, T043 and T044 together; T051 while T048 and T050 are under way.
- Slice 6: T057 beside T056.
- Slice 7: T063, T064 and T066 together, beside T065.
- Slice 8: T073 and T074 together.

## Requirements and the tasks that cover them

| Requirement | Tests | Implementation |
| --- | --- | --- |
| FR-001, FR-002, FR-003 | T036 | T038 |
| FR-004 | T036 | T039 |
| FR-005 | T036, T037 | T039 |
| FR-006 | T016, T017, T036 | T025, T039 |
| FR-007 | T036 | T038, T040 |
| FR-008 | T036, T051 | T038, T040, T052 |
| FR-009 | T006, T007, T015, T018 | T009, T019, T023 |
| FR-010 | T006, T017 | T009, T019, T022 |
| FR-011 | T017, T029 | T020, T021, T022 |
| FR-012 | T016 | T024 |
| FR-013 | T006, T015, T029 | T019, T032 |
| FR-014, FR-015, FR-016, FR-017 | T028, T029 | T030, T031, T032 |
| FR-018 | T028, T029, T034 | T031, T032 |
| FR-019 | T017, T056 | T022, T058 |
| FR-020 | T029 | T032 |
| FR-021 | T029 | T032, T033, T070 |
| FR-022 | T008 | T012 |
| FR-049 | T008 | T012 |
| FR-023 | T053 | T053 |
| FR-024 | T044, T049 | T046, T050 |
| FR-025 | T043, T048, T049 | T046, T048, T053 |
| FR-026 | T048, T051 | T048, T052 |
| FR-027 | T042, T051 | T045, T052 |
| FR-028 | T051 | T048, T052 |
| FR-029 | T053 | T053 |
| FR-030 | T056 | T059, T061 |
| FR-031 | T056, T057 | T058, T059, T060 |
| FR-032 | T017, T056 | T022, T058 |
| FR-033 | T056, T076, T077 | T061 |
| FR-034 | T066 | T068 |
| FR-035 | T064, T066 | T067, T068 |
| FR-036 | T065, T066 | T052, T068 |
| FR-037, FR-038 | T065 | T070 |
| FR-039 | T036 | T033, T038 |
| FR-040 | T063, T065, T071 | T067, T069 |
| FR-041, FR-042 | T064, T065 | T069 |
| FR-043 | T065 | T069 (the window's refusal; the operation's is deferred, T079) |
| FR-044 | T006, T008, T017, T044, T049, T056 | all slices |
| FR-045 | every test task | T002 |
| FR-046 | T076, T077, T078 | T078 |
| FR-047 | T065 | T070 |
| FR-048 | T015, T017, T018, T029 | T019, T021, T022, T023 |
