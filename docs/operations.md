# The operations layer

Every thing the application does is an **operation**: a blocking function on
`musaic_app::ops`, reached from an `App` (`app.ops().<group>().<operation>(...)`). The HTTP
face in `musaic-api` is a thin adapter over it: parse the request, call one operation,
render the result. A second face (an MCP server, a native UI) calls the same operations and
gets the same guard, the same validation order, the same events and the same follow-up
notifications, because those live in the operation and not in a handler. The rules a face
and a handler must follow are in `specs/001-operations-without-http/contracts/`
(`operations-surface.md`, `errors.md`, `events.md`); this file holds the placement decision
and the per-route inventory.

Groups: `system`, `library`, `scan`, `settings`, `database`, `tags`, `analyze`, `apply`,
`checks`, `fixes`, `jobs`, `review`, `editions`, `research`, `automation`, `cover_rule`, `album_saves`, `batches`, `agent`.

The `automation` group is the rule of Intelligent automation (spec 020): its status, the preview
and consent, its runs, and Run now. No operation of this group writes a music file; the albums
are evaluated and confirmed on the research dispatcher's thread, not inside a request.

The `cover_rule` group is the rule that adds missing covers (spec 021): its status, the preview
and consent, the lists prepared under it and their approval, the run that writes what was
approved, restoring and discarding. The consent alone writes no music file.

The `batches` group is a reviewed batch of album saves. A prepared batch is held in memory (four
at most) and writes nothing; its totals and their digest are computed there, never by a face, and
approval names the digest the collector saw. A page also answers `not_listed` (members with no row
in Review). A run's record says `other_library` when it was made in another library than the one
open. Each member is saved by the single-album save; no operation of this group writes a music or
cover file itself.

## Placement decision

The surface lives in `musaic-app`, as the module tree `musaic_app::ops` with one submodule
per group, reached from an `App` handle (`app.ops()`).

- Every precondition an operation must own is held by `App`: the work gate, the bus, the
  scan service, the research requests' host (`desktop_research`, the jobs-stream signal),
  the clock, the secrets store. An operation that takes the guard, acts, publishes and then
  wakes the jobs stream can only be written where all four are in reach.
- `musaic-services` cannot host it: the research requests' host and `ai_jobs_changed()`
  (which wakes the jobs stream) sit above it, and services run under a guard somebody else
  took.
- The dependency direction already fits: `musaic-api` and `musaic-desktop` depend on
  `musaic-app`, nothing below does, and a later MCP crate will sit beside `musaic-api`.
  `musaic-app` already has no HTTP dependency (watch channels only, no runtime).
- Rejected: a new crate `musaic-ops` above `musaic-app` (it would need `App`'s internals
  public, which lets a face reach them too), `musaic-services` (above), and methods directly
  on `App` (about thirty public host methods already; a separate handle keeps "what a face
  may call" a reviewable list and gives the source checks one directory to scan).

Operations are synchronous. The HTTP face keeps calling them through `http::blocking`; the
face picks the thread. Source: `specs/001-operations-without-http/research.md` D1 and D2,
requirement FR-019.

## Open points settled

1. **The second SSE channel in `routes/fixes.rs` is the multi-disc conversion.** It is the
   `convert_multi_disc` handler (`POST .../multi-disc-layout/findings/{finding_id}/convert`),
   which answers JSON or, when the request says `Accept: text/event-stream`, a stream
   (`progress`, then one `result` or `refused`), under `WorkKind::Apply`. So it is a ninth
   streamed operation. It is one route with two answers, so the operation takes an optional
   sink and the HTTP face chooses by the `Accept` header. `quick-fix-all` in the same file is
   the other streamed fix (`start`, `progress`, `done`).
2. **`recording_canonical.rs` belongs to `checks`.** Its only caller is
   `GET /api/checks/duplicate-tracks/findings/{finding_id}/canonical` in `routes/checks.rs`:
   a read of a duplicate-tracks finding with no guard and no Missing refusal. It is
   `checks.duplicate_canonical`, converted in the checks slice, not with tags or fixes. The
   app-lifetime cache it needs (`st.0.recording_canonical`) moves with it into the `App`.

## The inventory

The table below has one row per row of `musaic_api::route_table()`, in registration order.
**173 rows**: 64 routes of the Python app (its one-album apply stream and cover upload, which
wrote without a preview, are withdrawn; its provider list, queue resume, job retry and
acted-on routes are removed: Musaic has no built-in model, research goes to an assistant
the user added; its `GET /api/scan/stream`, which started a scan on connect, is retired), the 107 `EXTRA_ROUTES` (the agent bridge's routes among them), and 2 routing aliases
(`DELETE /api/ai/jobs/stream`, `POST /api/ai/jobs/active/{album_id}`). **164 rows are
operation-bearing** (each names exactly one operation, which `operations_inventory.rs`
checks); 4 are HTTP face only (the two aliases and the two static-file routes).
**9 rows are streamed**: the scan (`scan.follow`), 4 runs (analyze, quick-fix-all, the
research confirmation and the conversion, which streams only when asked) and 4 feeds (library events, fingerprint
pool, check runs, research requests as job cards). `apply.apply_changes` and
`apply.upload_cover` are operations no route calls: the collector's changes are written by an
approved save (`album_saves`).

Who starts a scan and who watches one: watchers use `scan.follow`, which starts nothing;
starters use `scan.start` or `scan.rescan`. No `GET` starts a scan
(`musaic-api/tests/scan_start_http.rs`).

Columns: method, path, group, classification (thin adapter, or carries behaviour), what
moves into the operation (or stays HTTP, where said), operation, result type, `OpError`
variants it can return (statuses per `contracts/errors.md`), streamed (`no`, `run`, `scan`,
`feed`) and the order of preconditions where it differs from the default. The default is:
wire parse (422), meaning validation, guard (writes), library configured, target exists,
target not Missing. "body 422" means the structured 422 of `lax`, which stays in
`musaic-api`. Helpers that are not routes (`database.scratch`, `database.restore_allowed`)
are named in the row of the operation that uses them.

<!-- Table format, read by tests/operations_inventory.rs: one markdown table; each data row
starts with two cells, the HTTP method in upper case and the path, each in backticks, exactly
as `route_table()` prints them (`RouteRow { method, path }`: axum's spelling, so a catch-all
is `{*full_path}` and a path parameter keeps its name). Further cells are free text. -->

| Method | Path | Group | Classification | What moves | Operation | Result | Errors | Streamed | Precondition order |
|---|---|---|---|---|---|---|---|---|---|
| `GET` | `/api/health` | system | thin adapter | body construction | `system.health` | Health | none | no | default |
| `GET` | `/api/config` | library | carries behaviour | body construction (the folder check is in the operation) | `library.config` | LibraryConfig | none | no | default |
| `POST` | `/api/config` | library | carries behaviour | guard; folder validation (in the service); body construction (`kept_stored_spelling` only when true) | `library.set_library_dir` | LibraryChoice | Rejected, Busy, Internal | no | body 422, guard, folder checks (`Rejected`). Deviates from FR-008: a restore running answers 409 even for a bad folder, as the route always did (kept so the HTTP answer is unchanged) |
| `GET` | `/api/albums` | library | carries behaviour | guard only when `refresh=true`; library check; snapshot drop on refresh; body construction | `library.list_albums` | AlbumList of AlbumRecord | Busy (refresh only), NoLibrary, Internal | no | query 422, guard if refresh, library configured and present, list |
| `GET` | `/api/scan/status` | scan | thin adapter | body construction | `scan.status` | ScanState | none | no | default |
| `GET` | `/api/library-events/stream` | system | carries behaviour | stream assembly: relay connect before the response, `ready` frame first, ping | `system.library_events` | LibraryEvents (subscription yielding LibraryEvent: name and payload as the relay renders them) | none | feed | default |
| `GET` | `/api/fingerprint-pool/status` | system | thin adapter | body construction | `system.pool_status` | PoolState | none | no | default |
| `GET` | `/api/fingerprint-pool/stream` | system | carries behaviour | stream assembly: subscribe before the first read, coalesce, keepalive frame | `system.pool_feed` | Feed of PoolState | none | feed | default |
| `POST` | `/api/scan/start` | scan | thin adapter | body construction (the scan state); starts a scan unless one runs, and streams nothing | `scan.start` | ScanState | Busy, NoLibrary, Internal | no | guard, then library check (no body to validate) |
| `POST` | `/api/scan/rescan` | scan | carries behaviour | guard; library check; snapshot drop; start scan; body construction | `scan.rescan` | RescanStarted (library folder and ScanState) | Busy, NoLibrary, Internal | no | guard, then library check (no body to validate) |
| `POST` | `/api/scan/cancel` | scan | thin adapter | body construction (`outcome`, `scan`); no guard, works during a restore | `scan.cancel` | CancelOutcome with ScanState | none | no | default |
| `GET` | `/api/scan/follow` | scan | thin adapter | join the running scan or replay the last one, never start one (`Idle` with no scan since startup, rendered as one `idle` event); no guard, no library check, works during a restore | `scan.follow` | ScanFollow (Following ScanSubscription, or Idle ScanState) | none | scan | default |
| `GET` | `/api/scan/summary` | scan | thin adapter | the latest current record of the configured library that listed an album (else the latest), the id and time of the newest current record (`latest`) and the state of the checks on the first one's Present new albums, derived from the recorded runs, and what became of the research after that scan (`research`, with a `waitingReason` while it waits: `checks_running`, `checks_incomplete`, `looking_up`, `lookups_incomplete`); `null` before the first scan of the library and after a restore or a change of folder; no guard, writes, publishes and starts nothing; not Missing-filtered beyond the checked albums | `scan.summary` | ScanSummary or nothing | Internal | no | default |
| `GET` | `/api/scan/records` | scan | thin adapter | every kept record, newest first, each marked current or not, with what became of the research after it (`research`); no guard; reads only | `scan.records` | list of ListedScan | Internal | no | default |
| `GET` | `/api/scan/records/{id}/albums` | scan | thin adapter | the face refuses a missing or unknown `kind` (400); the record and its lists are read, and one list sent; reads only | `scan.record` | ScanDetail | Gone (`scan_gone`), Internal | no | kind, then record |
| `POST` | `/api/scan/records/{id}/retry-checks` | scan | thin adapter | guard (`CheckRun`); a scan running; the record; then each incomplete check run as `checks.run` does, limited to the record's Present new albums (multi-disc layout and artist sort always look at the whole library); one `ChecksRerunFinished` per run; nothing runs when none is incomplete | `scan.retry_checks` | CheckRetry | Busy, Conflict (scan running), Gone (`scan_gone`), Internal | no | guard, scan running, record |
| `GET` | `/api/albums/{album_id}` | library | carries behaviour | library check in the handler; body construction | `library.album` | AlbumRecord | NoLibrary, NotFound, Internal | no | library configured, album |
| `DELETE` | `/api/albums/{album_id}` | library | carries behaviour | guard; the refusals (a scan running, unresolved research) and publish (inside `library_ops`); an unfinished save of the album is accounted for first, and ended with the album; body construction (`ok`, `deleted_album_id`) | `library.remove_album` | DeletedAlbum | Busy, NotFound (also without a library), Conflict (scan running or folders being changed, album present, research unresolved), Internal | no | guard, album, scan running, album Missing, research unresolved. Scans are held off until the row is gone |
| `GET` | `/api/albums/{album_id}/cover` | library | carries behaviour | album resolve; full-or-thumb choice; embedded-cover bytes. Stays HTTP: ETag, If-None-Match, 304, Cache-Control, file response | `library.cover` | CoverImage (path or bytes, mime) | NoLibrary, NotFound, Failed | no | album, then cover (404 when none) |
| `GET` | `/api/albums/{album_id}/tracks` | library | carries behaviour | album resolve; body construction (`album_id`, `tracks`) | `library.tracks` | TrackList of TrackRecord | NoLibrary, NotFound, Failed | no | default |
| `POST` | `/api/albums/{album_id}/mb-anchor/clear` | library | carries behaviour | guard; publish (inside `library_ops`); body construction (`blocked_mbid`) | `library.clear_mb_anchor` | ClearedAnchor | Busy, NoLibrary, NotFound, Failed, Internal | no | guard, library, album |
| `GET` | `/api/albums/{album_id}/resolution` | library | carries behaviour | guard although a read (it can store fingerprints and an anchor); album resolve; wording of the notes; says `incomplete` when a catalog request failed and `audio_incomplete` when matching by audio did not finish. Called only when someone asks for a lookup | `library.resolution` | Lookup (resolution, whether it is incomplete, whether the audio match is) | Busy, NoLibrary, NotFound, Failed, Internal | no | query 422, guard, album |
| `GET` | `/api/albums/{album_id}/resolution/stored` | library | thin adapter | body construction (the resolution, or `null`); no guard, no network, no write. Opening an album reads this | `library.stored_resolution` | Option<Resolution> | NoLibrary, NotFound, Failed, Internal | no | library, then album |
| `GET` | `/api/settings` | settings | carries behaviour | body construction (`keys_pending_removal` inserted after `keyring_available`, now in `SettingsRecord::new`); the retired model-provider, queue and key fields are not in the body | `settings.get` | SettingsRecord | Internal | no | default |
| `PATCH` | `/api/settings` | settings | carries behaviour | guard; range validation (in the service); fingerprint pool kick when an AcoustID key was set; body construction; a retired model-provider, queue or key name is ignored like any unknown key (nothing written, no `SettingsChanged`) | `settings.patch` | SettingsRecord | Rejected, Busy, Unavailable, Internal | no | body 422, guard, apply, kick pool, body. Values are checked after the guard (a restore running answers 409 even for a bad value, as the route always did) |
| `GET` | `/api/ui-prefs` | settings | thin adapter | body construction (range filtering of stored values) | `settings.ui_prefs` | UiPrefs | Internal | no | default |
| `PUT` | `/api/ui-prefs` | settings | carries behaviour | meaning validation (400s) before the guard; guard; writes; publish `SettingsChanged` only when something was written; body construction | `settings.set_ui_prefs` | UiPrefs | Rejected, Busy, Internal | no | body must be an object (400, stays in the handler), field meaning (400, in the operation, in body order), guard, write, publish |
| `PUT` | `/api/settings/cleanup-mode` | settings | thin adapter | value validation (422) before the guard; guard; Manual first lapses the cover rule's consent (`SettingsChanged(cover_rule)`), and a mode other than Intelligent automation the automation rule's (`SettingsChanged(automation)`); write; publish `SettingsChanged` | `settings.set_cleanup_mode` | CleanupMode | InvalidInput, Busy, Internal | no | value, guard, write, publish |
| `GET` | `/api/db/info` | database | carries behaviour | takes the database gate for reading; body construction | `database.info` | DbInfo | Internal | no | default |
| `GET` | `/api/db/backup` | database | carries behaviour | backup copy and its filename (in `db_admin`), written into a scratch directory of its own, removed when the result drops. Stays HTTP: Content-Disposition, file response | `database.backup` | Backup (the BackupFile: path, suggested name) | Internal | no | default |
| `POST` | `/api/db/restore` | database | carries behaviour | restore guard; early busy check before the upload is read (`database.restore_allowed`, a helper the face calls before reading the upload; `database.scratch` holds the staging); temp staging of the upload; body construction. Stays HTTP: multipart reading and the upload cap (the cap becomes TooLarge when the operation takes a reader) | `database.restore_upload` | RestoreInfo | Rejected, Busy, Internal (TooLarge stays a 413 built in the handler, which reads the upload) | no | multipart 422, early busy check (`restore_allowed`), read upload with cap (413), restore guard, the wait for open connections (`Busy` when one stays open, another program's included), restore, fingerprinting resumes |
| `GET` | `/api/db/snapshots` | database | carries behaviour | body construction (`valid`, `counts`) | `database.snapshots` | list of SnapshotEntry | Internal | no | default |
| `POST` | `/api/db/snapshots` | database | carries behaviour | guard; body construction | `database.create_snapshot` | CreatedSnapshot | Busy, Conflict (snapshots disabled), Internal | no | guard, create |
| `DELETE` | `/api/db/snapshots/{name}` | database | carries behaviour | guard; name validation; body construction | `database.delete_snapshot` | SnapshotDeleted | Busy, Rejected (bad name), Internal | no | guard, then name check |
| `POST` | `/api/db/snapshots/{name}/restore` | database | carries behaviour | restore guard; body construction | `database.restore_snapshot` | RestoreInfo | Busy, Rejected (bad name or unknown snapshot: a 400 today, so not `NotFound`), Internal | no | restore guard first, then the name is looked at, then the wait for open connections (`Busy` when one stays open, another program's included), restore, fingerprinting resumes |
| `GET` | `/api/checks/stream` | checks | carries behaviour | stream assembly: the feed value read on a blocking thread, a `state` frame from the summaries (key order of the Python app), a `sweep` frame, ping | `checks.runs_feed` | Feed of CheckRunsState (the checks when they changed, the sweep when it did) | none | feed | default |
| `GET` | `/api/checks/sweep` | checks | thin adapter | body construction | `checks.sweep_status` | SweepState | none | no | default |
| `GET` | `/api/checks/findings` | checks | carries behaviour | filter assembly; body construction (finding wording, taken at the time of the read) | `checks.list_findings` | list of FindingRecord | Internal | no | query 422 |
| `GET` | `/api/checks` | checks | thin adapter | body construction (summaries) | `checks.list` | list of CheckSummaryRecord | Internal | no | default |
| `GET` | `/api/checks/{check_id}` | checks | carries behaviour | 404 for an unknown check decided in the operation; body construction | `checks.get` | CheckDetailRecord | NotFound, Internal | no | default |
| `POST` | `/api/checks/{check_id}/run` | checks | carries behaviour | guard (`CheckRun`); scope validation; library check; run and its log line; body construction | `checks.run` | CheckRun (the run row) | Rejected, Busy, NoLibrary, Internal (an unknown check is `Rejected`, a 400 today, not `NotFound`) | no | body 422, guard, scope (400), library (409), run (400 unknown check, albums scope without ids). The guard is before the meaning validation |
| `POST` | `/api/checks/{check_id}/findings/{finding_id}/ignore` | checks | carries behaviour | guard; the finding must belong to the check; body construction (finding or null) | `checks.ignore_finding` | Option of FindingRecord | Busy, NotFound, Internal | no | path int 422, body 422, guard, ignore |
| `POST` | `/api/checks/{check_id}/findings/{finding_id}/unignore` | checks | carries behaviour | guard; the finding must belong to the check; body construction (finding or null) | `checks.unignore_finding` | Option of FindingRecord | Busy, NotFound, Internal | no | path int 422, guard, unignore |
| `GET` | `/api/checks/filename-mismatch/findings/{finding_id}/plan-preview` | checks | thin adapter | the plan re-derived (`derive_plan`) and its album-gone fallback; body construction | `checks.filename_plan_preview` | PlanPreview (Derived, or AlbumGone) | NotFound, Rejected (finding without an album), Internal | no | path int 422 |
| `GET` | `/api/checks/duplicate-tracks/findings/{finding_id}/cluster-preview` | checks | carries behaviour | the finding read and the checks crate called in the operation (`cluster_preview`); its refusals mapped (404, 400, 500); body is the document the checks crate builds | `checks.cluster_preview` | ClusterPreview (record) | NotFound, Rejected (finding without an album), Internal | no | path int 422 |
| `GET` | `/api/checks/multi-disc-layout/findings/{finding_id}/conversion-preview` | checks | thin adapter | log directory taken from the config dir by the operation; the preview re-derived (`derive_conversion`); body construction; no guard (a read) | `checks.conversion_preview` | ConversionPreview (Derived, or NotInLibrary) | NotFound, Rejected (finding without an album), Internal | no | path int 422 |
| `GET` | `/api/checks/duplicate-tracks/findings/{finding_id}/canonical` | checks | carries behaviour | MusicBrainz client built from the app transport and the app-lifetime cache used by the operation; body construction (`reason_code` in the body); no guard, no Missing refusal | `checks.duplicate_canonical` | CanonicalRecording (title, artist, mbid, reason) | NotFound, Internal | no | path int 422, finding |
| `POST` | `/api/albums/{album_id}/analyze/stream` | analyze | carries behaviour | guard (`Analyze`); album resolve; request assembly; run with the bus context; stream assembly; abort reason logged | `analyze.run` | AnalyzeOutcome (Finished with the summary, or Aborted); the events are AnalyzeEvent | Busy, NoLibrary, NotFound, Conflict (Missing, or the folder cannot be listed), Internal | run | body 422 (`what`), guard, album, run. An aborted run ends the body with no final frame |
| `POST` | `/api/albums/{album_id}/saves` | album_saves | carries behaviour | key, kinds and one of ticked/unticked checked; a repeat of the key answers its save; guard (`AlbumSave`), the album's writer slot; the changes derived again and compared with the approval, the record written before any file; the save then runs on its own thread to its end; `AlbumSaveChanged` per record write, then the events of what was written (`AlbumTagsChanged`, `AlbumCoverChanged`, `AlbumMbAnchorSet`, `AlbumRenamed`) | `album_saves.approve` | Approved (202 new, 200 repeat) | InvalidInput, NoLibrary, NotFound, Busy, Conflict (stale with its parts, Missing, key reused, album busy), Internal | no | body 422, key, kinds, library, repeat, guard, unfinished save, writer, Missing, held edition, comparison, selection |
| `GET` | `/api/albums/{album_id}/saves/current` | album_saves | thin adapter | the album's running or unfinished save, from the records; no guard | `album_saves.current` | Option of SaveView | Internal | no | default |
| `GET` | `/api/album-saves` | album_saves | thin adapter | the saves kept, newest first: one album's with `album`, one batch's with `batch`, else those approved one at a time; no guard | `album_saves.list` | SaveList | Internal | no | default |
| `GET` | `/api/album-saves/{save_id}` | album_saves | thin adapter | one save with each change's outcome; no guard | `album_saves.get` | SaveView | NotFound, Internal | no | save (404) |
| `POST` | `/api/album-saves/{save_id}/reconcile` | album_saves | carries behaviour | an ended save is answered as it is; guard (`AlbumSave`), the album's writer slot; each step without an outcome compared with its file, no audio, tag or picture written; a rename caught half-way completed, reversed, or, with both names taken, given a visible name the record holds; then `AlbumSaveChanged` and the events of what was found written. Also run at startup and before an album's preview | `album_saves.reconcile` | SaveView | NotFound, Busy, Conflict (writer, other library), Internal | no | save (404), guard, writer, library, comparison |
| `POST` | `/api/album-saves/{save_id}/dismiss` | album_saves | carries behaviour | marks an ended save as seen; `AlbumSaveChanged` | `album_saves.dismiss` | SaveView | NotFound, Conflict (not ended), Internal | no | save (404), ended |
| `POST` | `/api/review/batches` | batches | carries behaviour | Manual refused before anything is read; the scope and filter checked; an optional `scan` limits `category`, `page` and `selection` to that scan's new albums (an empty one is 400 at the face; refused for `all`; an album outside it is refused and nothing is prepared); for `all`, refused while a scan or check runs, the sweep works or waits, a check has no completed run or, offline, has not looked at every album, or a part of Review cannot be read; members decided from the catalog, the held editions and the albums' folders; the batch held in memory (four at most). Writes, asks and publishes nothing | `batches.prepare` | BatchPage | Refused, InvalidInput, NoLibrary, Gone (`scan_gone`), Conflict (incomplete), Internal | no | body 422, empty scan 400, mode, scope, library, scan, completeness |
| `GET` | `/api/review/batches/{batch_id}` | batches | thin adapter | one page of a held batch in the asked order, the totals, and whether Review has a row it did not have | `batches.page` | BatchPage | Gone, InvalidInput, Internal | no | query 422, batch (410), limit, sort |
| `PATCH` | `/api/review/batches/{batch_id}` | batches | carries behaviour | changes left out of, or taken back into, a held batch; an id outside it refuses the whole request | `batches.select` | Totals | Gone, InvalidInput, Internal | no | body 422, batch (410), ids |
| `DELETE` | `/api/review/batches/{batch_id}` | batches | thin adapter | the batch forgotten; idempotent | `batches.discard` | () | Internal | no | default |
| `GET` | `/api/review/batches/{batch_id}/covers/{album_id}` | batches | carries behaviour | the image of a member's cover change from the batch's own copy; never fetches. Stays HTTP: the response headers | `batches.cover` | BatchCover (bytes, mime) | Gone, NotFound, Internal | no | batch (410), member (404) |
| `POST` | `/api/review/batches/{batch_id}/approve` | batches | carries behaviour | the request key checked; a run recorded under it answered, or the key refused for other content; Manual refused; the batch held, the same library, the totals digest, something included, no shared folder, no scan, no run going and the work guard, in that order; then the batch record written and the run started on its own thread, each album through the single-album save. 202, or 200 for a repeat | `batches.approve` | ApprovedBatch (batch id, repeated) | InvalidInput, Refused, Gone, NoLibrary, Conflict, Busy, Internal | yes (`AlbumBatchChanged`; each save's events; one `BulkBatchCompleted` if anything was saved) | body 422, key, replay, mode, batch (410), library, totals, included, folders, scan, running, guard |
| `POST` | `/api/album-batches/{batch_id}/stop` | batches | carries behaviour | the run's stop flag set: the album in hand ends, no further one starts; idempotent; 202 | `batches.stop` | () | NotFound, Internal | no | batch (404) |
| `POST` | `/api/album-batches/{batch_id}/dismiss` | batches | carries behaviour | the batch and its ended saves marked as seen; refused while it runs or one of its saves is open | `batches.dismiss` | BatchRunDetail | NotFound, Conflict, Internal | yes (`AlbumSaveChanged`, `AlbumBatchChanged`) | batch (404), running, open save |
| `GET` | `/api/album-batches` | batches | thin adapter | the batch records kept, newest first, with members counted by outcome | `batches.list` | Vec of BatchRun | Internal | no | default |
| `GET` | `/api/album-batches/{batch_id}` | batches | thin adapter | one batch and each member's outcome, reason and save id, read from the saves where there is one | `batches.get` | BatchRunDetail | NotFound, Internal | no | batch (404) |
| `GET` | `/api/albums/{album_id}/editions` | editions | thin adapter | reads only: the album row, its stored match, blocked groups and waiting research, the folder's FLACs, and the held editions compared with them; no guard, no event, no request | `editions.held` | HeldView | NoLibrary, NotFound, Internal | no | default |
| `POST` | `/api/albums/{album_id}/editions/look-up` | editions | carries behaviour | asks MusicBrainz and the Cover Art Archive and holds the answer in memory; stores no match, writes nothing, publishes nothing; no guard, so it works during a restore | `editions.look_up` | HeldView | NoLibrary, NotFound, Conflict (Missing with no stored match), Unavailable, Internal | no | body 422, library, album (404), Missing (409), lookup |
| `POST` | `/api/albums/{album_id}/editions/preview` | editions | thin adapter | a read sent as a POST for its body: the album row, its folder and the named sources (one held edition, the match already looked up, a held cover, the file-name template, or an earlier save; `release_id` alone is one edition) folded into what approving would change (`change_plan::derive`); `lookup_needed` when no match is held; contacts nobody, writes nothing, no guard, no event; works during a restore | `editions.preview` | ChangePlan | NoLibrary, NotFound, InvalidInput, Gone, Conflict (files unreadable), Internal | no | body 422, kinds, library, image (410), album (404), edition (410) |
| `POST` | `/api/albums/{album_id}/editions/art` | editions | carries behaviour | the upload or the `url` field parsed and capped (HTTP); the image checked, a web address fetched under the public-HTTPS rule, and held in memory for the open comparison; nothing is written | `editions.stage_cover` | StagedCover | NoLibrary, NotFound, InvalidInput, TooLarge, Upstream, Unavailable, Internal | no | body 422 / 413, album (404), address, size, image |
| `GET` | `/api/albums/{album_id}/editions/art/{reference}` | editions | carries behaviour | a held edition's art or a staged image; never fetches. Stays HTTP: the response headers (no-store, nosniff, CSP) | `editions.cover` | CoverPreview (bytes, mime) | NotFound | no | held reference (404) |
| `GET` | `/api/albums/{album_id}/tags` | tags | thin adapter | env assembly (`with_tag_env`) | `tags.album_tags` | AlbumTags (TagSet per track) | NoLibrary, NotFound, Internal | no | default |
| `PUT` | `/api/albums/{album_id}/tags` | tags | carries behaviour | shape validation of `track_tags` (422, body key order); guard; env assembly | `tags.replace_album_tags` | AlbumTags | Busy, NoLibrary, NotFound, Conflict (Missing), Rejected (a name that is not a FLAC of the album), Internal | no | body 422, guard, replace |
| `POST` | `/api/albums/{album_id}/tags` | tags | carries behaviour | guard; env assembly | `tags.add_album_tag` | AlbumTags | Busy, NoLibrary, NotFound, Conflict (Missing, or no tracks), Rejected, Internal | no | body 422, guard, add |
| `DELETE` | `/api/albums/{album_id}/tags/{tag}` | tags | carries behaviour | guard; env assembly | `tags.remove_album_tag` | AlbumTags | Busy, NoLibrary, NotFound, Conflict (Missing), Rejected (blank tag), Internal | no | guard, remove |
| `POST` | `/api/albums/{album_id}/tracks/{filename}/tags` | tags | carries behaviour | guard; env assembly | `tags.add_track_tag` | AlbumTags (the album's whole tag state, as the route answers) | Busy, NoLibrary, NotFound, Conflict (Missing), Rejected, Internal | no | body 422, guard, add |
| `DELETE` | `/api/albums/{album_id}/tracks/{filename}/tags/{tag}` | tags | carries behaviour | guard; env assembly | `tags.remove_track_tag` | AlbumTags | Busy, NoLibrary, NotFound, Conflict (Missing), Rejected, Internal | no | guard, remove |
| `GET` | `/api/tags` | tags | thin adapter | nothing beyond the call | `tags.list_tags` | TagCounts | Internal | no | default |
| `GET` | `/api/tags/{tag}/tracks` | tags | thin adapter | nothing beyond the call | `tags.tracks_for_tag` | TagTracks | Rejected (blank tag), Internal | no | default |
| `GET` | `/api/vocabulary` | tags | thin adapter | nothing beyond the call | `tags.list_vocabulary` | Vocabulary | Internal | no | default |
| `POST` | `/api/vocabulary` | tags | carries behaviour | guard; clock (`now_iso`) | `tags.add_vocabulary_entry` | Vocabulary | Busy, Rejected, Internal | no | body 422, guard, add |
| `POST` | `/api/vocabulary/orphans/{tag}/promote` | tags | carries behaviour | guard; clock | `tags.promote_orphan_tag` | Vocabulary | Busy, Rejected, Internal | no | guard, promote |
| `DELETE` | `/api/vocabulary/{tag}` | tags | carries behaviour | guard | `tags.delete_vocabulary_entry` | VocabularyDeleted | Busy, Rejected, Internal | no | query 422, guard, delete |
| `PATCH` | `/api/vocabulary/{tag}` | tags | carries behaviour | guard | `tags.patch_vocabulary_entry` | Vocabulary | Busy, Rejected, Conflict (several entries fold to the tag), Internal | no | body 422, guard, patch |
| `POST` | `/api/vocabulary/{tag}/merge` | tags | carries behaviour | guard | `tags.merge_vocabulary_entry` | VocabularyMerged | Busy, Rejected, Internal | no | body 422, guard, merge |
| `POST` | `/api/vocabulary/{tag}/rename` | tags | carries behaviour | guard | `tags.rename_vocabulary_entry` | VocabularyRenamed | Busy, Rejected, Conflict (the new name is taken), Internal | no | body 422, guard, rename |
| `POST` | `/api/checks/{check_id}/findings/{finding_id}/fix` | fixes | thin adapter | guard (`Other`) before the lookup; the three previewed checks refused; fix flow; what the resolver cannot settle becomes a research request (every build delegates; "Research requested. You can follow it in Review."), whose commit publishes `AgentStateChanged(work)` | `fixes.fix` | FixResult | Busy, NotFound, Rejected (check not registered or with no fix path; tags out of sync, track gaps and no cover art, which are previewed and approved instead), Conflict (album Missing), Internal | no | path int 422, body 422, guard, lookup, fix, request |
| `POST` | `/api/checks/{check_id}/quick-fix-all` | fixes | thin adapter | typed request (`research`, `confirmed`); guard (`QuickFixAll`); unknown check; the check's open findings, on the listing the loop iterates, must be `confirmed` in number, else refused with the current number (nothing written, requested or published); the loop under `in_bulk_run`; the pause hook (a test seam); one `BulkBatchCompleted`. With `research=1` (the face reads the flag): Missing albums skipped before the resolver; an album of the four research-capable checks the resolver cannot settle (or, for tags-out-of-sync, settles only in part, after writing the settled fields) becomes one research request in the run's batch (its own transaction with audit, outbox and event rows; the batch row with the first), an album with an unresolved request of that kind is counted as already requested; `AgentStateChanged(work)` published every 128 requests and at the end; the batch's `finished_at` written only when the run reaches `done`; the `done` item gains `sent_for_research`, `already_requested`, `batch_id` | `fixes.quick_fix_all` | QuickFixEnd (`Finished(QuickFixSummary)`, the `done` item, or `Stopped`) | Busy, NotFound, Conflict (the open findings are not `confirmed` in number), Internal | run | 422 parsing (a query parameter other than `confirmed` and `research` is refused, never ignored; `confirmed` is a required non-negative integer), guard, unknown check (404), count (409 with `open`), then the stream. A loop that fails is an `error` item; a database failure before the first item is an `error` item too |
| `POST` | `/api/checks/filename-mismatch/findings/{finding_id}/apply` | fixes | thin adapter | guard; the folder only (a file rename in `plan` is `Rejected`); env assembly; a refusal carries the rename code's `reason_code` and `user_message` as typed details | `fixes.apply_filename_rename` | RenameOutcome | Busy, NotFound, Rejected, Conflict (Missing album; a rename that did nothing, with details), Internal | no | path int 422, body 422, guard, rename |
| `POST` | `/api/checks/duplicate-tracks/findings/{finding_id}/delete-file` | fixes | thin adapter | guard; env assembly | `fixes.delete_duplicate_file` | DuplicateDeleted | Busy, NotFound, Rejected, Conflict (album folder unreachable), Internal | no | path int 422, body 422, guard, delete |
| `POST` | `/api/checks/inconsistent-artist-sort/findings/{finding_id}/apply-sort` | fixes | thin adapter | guard; env assembly | `fixes.apply_cluster_sort` | SortResult | Busy, NotFound, Rejected, Internal | no | path int 422, body 422, guard, apply |
| `POST` | `/api/checks/multi-disc-layout/findings/{finding_id}/convert` | fixes | thin adapter | guard (`Apply`); the `Accept: text/event-stream` choice between JSON and stream stays HTTP; convert env with a typed progress report (droppable); a refusal carries `reason_code`, `user_message`, `blockers` or the fresh `digest` as typed details | `fixes.convert_multi_disc` | ConversionRecord (the answer is the return value; the sink hears `Started`, then `Progress`) | Busy, Rejected, NotFound, Conflict (with details), Failed (with details), Internal | run | path int 422, body 422 (`digest`), guard, convert (re-derives the plan, refuses on a stale digest). With an `Accept` stream a refusal after the guard is a `refused` item, not a status |
| `POST` | `/api/checks/multi-disc-layout/findings/{finding_id}/abandon-conversion` | fixes | thin adapter | guard (`Apply`); same refusal details | `fixes.abandon_multi_disc` | AbandonRecord | Busy, Rejected, NotFound, Conflict (with details), Failed (with details), Internal | no | path int 422, guard, abandon |
| `GET` | `/api/research/work` | jobs | thin adapter | reads rows only (queued, claimed, running, awaiting review, failed, cancelled; current library epoch; batched items included, each with its `groupId` and `batchId`; Activity reads it for who holds what), writes nothing and touches no file, so a Missing album's work is listed; the last error is bounded and cleaned; `waitingForAgent` is queued work while no assistant that may take research is listening; each item also says `claimedAt`, `outcome` (while awaiting review), `endReason` (`apply_failed` for an answer whose changes did not finish applying) and `batchOrigin` | `jobs.delegated_work` | list of DelegatedItem | Internal | no | default |
| `GET` | `/api/research/groups/{group}` | jobs | thin adapter | jobs | `jobs.research_items` | Work and result summaries for one desktop review group, each result with its `contributor` (the assistant's name and whether it was removed) | Database failure | no | desktop |
| `POST` | `/api/research/{id}/preview/{digest}` | jobs | thin adapter | jobs | `jobs.research_preview` | Current diff and preview digest | Stale context, verification pending | no | desktop |
| `POST` | `/api/research/{id}/decision` | jobs | thin adapter | jobs; a metadata proposal applied or discarded stamps the album's `metadata_ai_acted_on_at` (the album panel's Reviewed row) and publishes `AlbumTagsChanged` of that field | `jobs.research_decide` | Apply, discard or retry outcome | Stale revision, partial write | no | desktop |
| `GET` | `/api/research/batches` | jobs | thin adapter | reads rows only: every batch with a request left, any library epoch, newest first, each with its `origin` (`fix_all`, `research_all` or `after_scan`; only a Fix all batch has a `checkId`, only an after-scan batch a `scanId`); counts by state derived from the items; `waiting` is the queued count while no assistant that may take research is listening; `unfinished` when the run that made it neither finished nor still runs | `jobs.research_batches` | Vec of BatchSummary | Internal | no | default |
| `GET` | `/api/research/batches/{batch_id}` | jobs | thin adapter | reads rows only: the batch and every item (any epoch and state; Missing albums listed) | `jobs.research_batch` | BatchDetail | NotFound, Internal | no | default |
| `POST` | `/api/research/batches/{batch_id}/cancel` | jobs | carries behaviour | guard; every queued, claimed or running item of the batch cancelled in one transaction (an audit, outbox and event-history row each); awaiting review and finished items untouched; `AgentStateChanged(work)` after the commit | `jobs.cancel_research_batch` | BatchCancelled (BatchSummary and `cancelled`) | Busy, NotFound, Internal | no | guard, batch (404), cancel |
| `POST` | `/api/research/preview` | research | thin adapter | library check; an optional `scan` on a `matching` or `selected` scope limits it to that scan's new albums (an empty one is 400 at the face; a selected album outside is refused); one consistent read of the scope's albums, classified into questions and exclusions; the list is kept in memory under `preview_id` (confirmable for 15 minutes, held to compare with until 8 newer ones push it out); with `compare_with` the answer also says what changed since that preview (with `rows_of`, the present rows of the albums named), and a chosen album that has gone is not refused; no guard, no write, no event, no request to anyone | `research.preview` | Preview | NoLibrary, InvalidInput (unknown album, or outside the scan), Gone (`scan_gone`), Internal | no | body 422 (an unknown key is refused), library, scope, scan (410) |
| `POST` | `/api/research/confirm` | research | thin adapter | guard; the kept preview, then the library and database epoch, the assistants that may take work, the scan the preview was limited to (`Gone` `scan_gone` when no longer held) and the hint; the albums are classified again and at most what the preview listed is queued, one transaction per request (audit, outbox and event rows; the batch row with the first); the assistants are read again before each; `AgentStateChanged(work)` published every 128 requests and at the end; `finished_at` written only when the run reaches its end; nothing is resolved or applied | `research.confirm` | ConfirmResult (`None` when the client went away) | Busy, Gone (unknown or expired preview), Conflict (`library_changed`, `assistants_changed`), InvalidInput (hint), Internal | run | body 422, guard, preview (410), library (409), assistants (409), scan (410), hint (422), then the stream |
| `GET` | `/api/research/after-scan` | research | thin adapter | reads only: the consent file, the database epoch and the assistants that may take research; a consent that no longer holds is reported `paused` without being written; no guard, no event | `research.after_scan_status` | AfterScanStatus (`state` off/on/paused, `pausedReason`, `consentedAt`, `assistants`, `assistantsFingerprint`, `canEnable`, `neverScanned`, `unreadable`) | Internal | no | default |
| `POST` | `/api/research/after-scan/enable` | research | thin adapter | guard; the library folder; the assistants that may take research and their fingerprint; writes `research-after-scan.json` (on already for the same library and assistants: nothing); `SettingsChanged(research_after_scan)`; queues nothing for scans already saved | `research.after_scan_enable` | AfterScanStatus | Busy, NoLibrary, Conflict (`no_assistant`, `assistants_changed`), Internal | no | body 422, guard, library, assistant (409), fingerprint (409), write |
| `POST` | `/api/research/after-scan/disable` | research | thin adapter | guard; removes the consent file; `SettingsChanged(research_after_scan)` when there was one; queued requests stay | `research.after_scan_disable` | AfterScanStatus | Busy, Internal | no | default |
| `POST` | `/api/research/after-scan/cancel-waiting` | research | thin adapter | guard; cancels only queued requests of `after_scan` batches of the current database epoch, of one scan or all; publishes the work events | `research.after_scan_cancel_waiting` | `{cancelled}` | Busy, Internal | no | body 422, guard |
| `GET` | `/api/automation` | automation | thin adapter | reads only: the cleanup mode, the consent file, the database epoch, and whether confirmed and observed identity can be told apart; a consent that no longer holds is reported `lapsed` without being written; no guard, no event | `automation.status` | Status (`mode`, `rule`, `status`, `lapsedReason`, `unavailableReason`, `activatedAt`, `researchAfterScan`) | Internal | no | default |
| `GET` | `/api/automation/preview` | automation | thin adapter | reads only: the albums, the collector's decisions and the unfinished saves and conversions; no lookup, nothing written | `automation.preview` | Preview (`rule`, `digest`, `eligible`, `excluded`, `timing`, `effects`, `never`, `lookups`, `stops`) | NoLibrary, Internal | no | default |
| `POST` | `/api/automation/activate` | automation | thin adapter | guard; under the consent lock: the mode, the library folder, the digest of the rule, library and mode; writes `automation.json`; `SettingsChanged(automation)`; looks nothing up and changes no album | `automation.activate` | Status | Conflict (`restore_running`, `not_intelligent_mode`, `no_library`, `unavailable`, `preview_changed`), Internal | no | body 422, guard, mode (409), library (409), available (409), digest (409), write |
| `POST` | `/api/automation/pause` | automation | thin adapter | under the consent lock: the consent counts as active (while a restore has the database, the consent file alone decides, at once); writes it paused; `SettingsChanged(automation)` | `automation.pause` | Status | Conflict (`not_active`), Internal | no | default |
| `POST` | `/api/automation/resume` | automation | thin adapter | under the consent lock: the consent counts as paused (a lapsed one never does); writes it active; `SettingsChanged(automation)` | `automation.resume` | Status | Conflict (`not_paused`), Internal | no | default |
| `POST` | `/api/automation/deactivate` | automation | thin adapter | removes the consent file; `SettingsChanged(automation)` when there was one | `automation.deactivate` | Status | Internal | no | default |
| `GET` | `/api/automation/runs` | automation | thin adapter | reads only: every kept run with its decisions counted by outcome | `automation.runs` | Vec of RunSummary | Internal | no | default |
| `GET` | `/api/automation/runs/{id}` | automation | thin adapter | reads only: the run, each album's outcome, reason, release and evidence, and the list's digest while it waits for approval | `automation.run` | RunDetail | NotFound (`run_gone`), Internal | no | run (404) |
| `POST` | `/api/automation/run-now` | automation | thin adapter | guard; for a scan scope its record is current; under the consent lock: the rule is active and no other such run is open; writes the run and its albums; `AutomationChanged`; the dispatcher's thread evaluates them and writes nothing to the catalog | `automation.run_now_prepare` | the run id | Conflict (`restore_running`, `not_active`, `run_now_open`), Gone (`scan_gone`), InvalidInput, Internal | no | body 422, guard, scan (410), active (409), open (409), write |
| `POST` | `/api/automation/runs/{id}/approve` | automation | thin adapter | guard; under the consent lock: the run waits for approval, the rule is active under the same consent, the digest is the list's; the run goes on; `AutomationChanged` | `automation.run_now_approve` | RunSummary | NotFound (`run_gone`), Conflict (`restore_running`, `not_awaiting_approval`, `not_active`, `list_changed`), Internal | no | body 422, guard, run (404), state, active, digest, write |
| `POST` | `/api/automation/runs/{id}/cancel` | automation | thin adapter | guard; an unfinished Run now ends `cancelled` (a finished one is answered as it is); what it confirmed stays, and one `BulkBatchCompleted` covers it; `AutomationChanged` | `automation.run_now_cancel` | RunSummary | NotFound (`run_gone`), Conflict (`restore_running`, `not_run_now`), Internal | no | guard, run (404), kind, write |
| `GET` | `/api/cover-rule` | cover_rule | thin adapter | reads only: the cleanup mode, the consent file, the database epoch, and the lists that wait; a consent that no longer holds is reported `lapsed` without being written; no guard, no event | `cover_rule.status` | Status (`state`, `reason`, `mode`, `rule`, `activatedAt`, `recovery`, `lists`) | Internal | no | default |
| `GET` | `/api/cover-rule/preview` | cover_rule | thin adapter | reads only: the database epoch; no lookup, nothing written | `cover_rule.preview` | Preview (the rule's lists, `reasons`, `recoveryLocation`, `digest`) | Conflict (`no_library`), Internal | no | default |
| `POST` | `/api/cover-rule/activate` | cover_rule | thin adapter | guard; under the consent lock: the mode is not Manual, the library folder, the digest of the rule, library and database; writes `cover-rule.json`; `SettingsChanged(cover_rule)`; writes no music file and changes no album | `cover_rule.activate` | Status | Conflict (`restore_running`, `mode_manual`, `no_library`, `rule_changed`), Internal | no | body 422, guard, mode (409), library (409), digest (409), write |
| `POST` | `/api/cover-rule/pause` | cover_rule | thin adapter | under the consent lock: the consent counts as active (while a restore replaces the database file, the consent file alone decides, at once, and the answer waits for the restore); writes it paused; `SettingsChanged(cover_rule)` | `cover_rule.pause` | Status | Conflict (`not_active`), Internal | no | default |
| `POST` | `/api/cover-rule/resume` | cover_rule | thin adapter | under the consent lock: the consent counts as paused (a lapsed one never does); writes it active; `SettingsChanged(cover_rule)` | `cover_rule.resume` | Status | Conflict (`not_paused`), Internal | no | default |
| `POST` | `/api/cover-rule/deactivate` | cover_rule | thin adapter | removes the consent file at once; then, when no restore is replacing the database file, ends the waiting lists, `CoverRuleChanged` for each; `SettingsChanged(cover_rule)` when there was a consent | `cover_rule.deactivate` | Status | Internal | no | default |
| `GET` | `/api/cover-rule/runs` | cover_rule | thin adapter | reads only: the records of approved runs and the database's other lists, newest first, with counts by outcome, whether anything can be restored and the size of what is kept | `cover_rule.runs` | Vec of RunSummary | Internal | no | default |
| `GET` | `/api/cover-rule/runs/{id}` | cover_rule | thin adapter | reads only: the run and each album's outcome, reason and per-file state; the digest only while it waits for approval; no path | `cover_rule.run` | RunDetail | NotFound (`run_gone`), Internal | no | run (404) |
| `POST` | `/api/cover-rule/prepare` | cover_rule | thin adapter | guard; for a scan scope its record is current; under the consent lock: the rule is active and no other list asked for is open; writes the list and its albums; `CoverRuleChanged`; the dispatcher's thread looks at them, keeps their images in the config dir and writes no music file | `cover_rule.prepare` | RunDetail | Conflict (`restore_running`, `not_active`, `list_open`), Gone (`scan_gone`), InvalidInput, Internal | no | body 422, guard, scan (410), active (409), open (409), write |
| `POST` | `/api/cover-rule/runs/{id}/approve` | cover_rule | thin adapter | guard; under the consent lock: not Manual, the list waits, the rule is active under the same consent, the digest is the list's, the chosen albums are on it; writes the run's record, then the run goes on on its own thread, which writes each album only if nothing shown has changed; `CoverRuleChanged` | `cover_rule.approve` | RunSummary | NotFound (`run_gone`), Conflict (`restore_running`, `mode_manual`, `not_awaiting_approval`, `not_active`, `list_changed`), InvalidInput, Internal | no | body 422, guard, mode (409), run (404), state, active, digest, albums (422), write |
| `POST` | `/api/cover-rule/runs/{id}/cancel` | cover_rule | thin adapter | guard; a list not yet approved ends `cancelled` (a finished one is answered as it is); its unused images are removed; no library file changes; `CoverRuleChanged` | `cover_rule.cancel` | RunSummary | NotFound (`run_gone`), Conflict (`restore_running`, `not_awaiting_approval`), Internal | no | guard, state (409), write |
| `POST` | `/api/cover-rule/runs/{id}/stop` | cover_rule | thin adapter | under the consent lock, which waits out a write in hand: the run starts no further album; its own thread then ends it and names the rest | `cover_rule.stop` | RunSummary | NotFound (`run_gone`), Conflict (`not_running`), Internal | no | run (404), state (409) |
| `GET` | `/api/cover-rule/runs/{id}/albums/{album}/image` | cover_rule | thin adapter | reads only: the kept JPEG of a listed album | `cover_rule.image` | image/jpeg | NotFound, Internal | no | run (404), album (404) |
| `POST` | `/api/cover-rule/runs/{id}/albums/{album}/keep` | cover_rule | thin adapter | guard; the album's slot: a partly done album is recorded as kept, which ends its hold; no file is written and nothing discarded; `CoverRuleChanged` | `cover_rule.keep` | RunSummary | NotFound (`run_gone`), Conflict (`restore_running`, `album_held`, `not_partly_done`), Internal | no | guard, slot (409), run (404), state (409), write |
| `POST` | `/api/cover-rule/runs/{id}/albums/{album}/restore` | cover_rule | thin adapter | guard; the album's slot: what an interrupted write left is read back first; each track is rebuilt only if its content is exactly what the run left (one renamed since, or that exchanged names with another, is found by that content in the album's folder), `cover.jpg` removed only if it is still the run's; the row is read again; `AlbumTagsChanged`, `AlbumCoverChanged`, `BulkBatchCompleted`, `CoverRuleChanged`; needs no consent | `cover_rule.restore` | Restored (`files`, `sidecar`, `damaged`) | NotFound, Conflict (`other_library`, `album_missing`, `album_held`, `run_active`, `nothing_to_restore`, `scan_running`), Gone (`recovery_discarded`), Internal | no | guard, run and album (404), library (409), discarded (410), missing (409), held (409), state (409), scan (409), write |
| `POST` | `/api/cover-rule/runs/{id}/discard-recovery` | cover_rule | thin adapter | guard; removes everything kept to restore the run; what it wrote stays; `CoverRuleChanged` | `cover_rule.discard_recovery` | RunSummary | NotFound (`run_gone`), Conflict (`restore_running`, `nothing_to_discard`, `run_active`, `partly_done`), InvalidInput, Internal | no | body 422, confirm, guard, run (404), state (409), write |
| `POST` | `/api/ai/jobs/{job_id}/cancel` | jobs | carries behaviour | guard; every queued, claimed or running item of one job card (group id, old group id, or the old job id its requests name) cancelled in one transaction, as "Cancel research" does (an audit, outbox and event-history row each); awaiting review and finished items untouched; `AgentStateChanged(work)` after the commit (FR-036) | `jobs.cancel_research_group` | GroupCancelled (`id`, `cancelled`) | Busy, NotFound, Conflict (nothing waiting or held, or an old job's history record), Internal | no | guard, card (404), cancel (409) |
| `GET` | `/api/review` | review | thin adapter | reads only, in one read transaction: open findings, research requests of the current epoch and folder, pending permission requests and each check's last finished run, with, while the app is offline, how many Present albums a check that asks MusicBrainz has not looked at (`needsNetwork`, in no count), folded into one row per album, group rows and counts; no guard, no event; a part that cannot be read is named in `incomplete` and the rest is given | `review.snapshot` | ReviewSnapshot | Internal | no | default |
| `GET` | `/api/ai/jobs` | jobs | thin adapter | the research requests as job cards (one per request group, in the Python app's job shape) and the history records of old jobs; status list splitting (values not trimmed; the HTTP face splits, the operation takes a slice); body construction; a card whose requests all belong to a batch is left out (the batch is listed by `/api/research/batches`) | `jobs.list` | Vec of Job | Internal | no | default |
| `POST` | `/api/ai/jobs` | jobs | thin adapter | guard; job-type check before the database; the resolver first, then a research request for what it cannot settle (audit, outbox and event rows in one transaction); an unresolved request of the same album and kind is answered with its card instead of a new one; notification (in the operation) | `jobs.enqueue` | Job | Rejected, Busy, NotFound, Conflict (the album is Missing), Internal | no | body 422, guard, job type (400), album (404), Missing (409), enqueue |
| `DELETE` | `/api/ai/jobs` | jobs | thin adapter | guard; status-list meaning (400, 409 for `running`, `queued`, `completed`); over the single store: `acted_on` removes applied and discarded requests, `failed` failed and cancelled ones (each with attempts, results and replays, multi-item claim replays included), the history records they leave unlinked and the history-only records of that status; a batch left with no request goes too; the count is requests plus history-only records; notification | `jobs.delete_many` | DeletedJobs (count and statuses) | Rejected, Busy, Conflict, Internal | no | status missing 422, guard, status list (400), delete (409), notify jobs |
| `GET` | `/api/ai/jobs/stream` | jobs | thin adapter | the research requests feed (job cards); stream assembly: subscribe before the first snapshot, `jobs` frame per change, ping; the frame's `queue_state` carries `clearable` and `clearable_failed` (what Clear applied or discarded and Clear failed would remove, in requests plus history-only records) | `jobs.feed` | Feed of Result of JobsList | none | feed | default |
| `DELETE` | `/api/ai/jobs/stream` | HTTP face only | carries behaviour | routing alias: Starlette sends it to `DELETE /api/ai/jobs/{job_id}` with id `stream`; no operation of its own | - | - | - | no | as DELETE /api/ai/jobs/{job_id} |
| `GET` | `/api/ai/jobs/active/{album_id}` | jobs | thin adapter | body construction (job or null); a batched request counts like any other | `jobs.active_for_album` | Option of Job | Internal | no | default |
| `POST` | `/api/ai/jobs/active/{album_id}` | HTTP face only | carries behaviour | routing alias: always a 405 (the GET route matched by path); the job routes `acted-on` and `retry` it reached in the Python app are gone; no operation of its own | - | - | - | no | 405 |
| `GET` | `/api/ai/jobs/{job_id}` | jobs | thin adapter | a request group or an old job's history record, as a job card; body construction | `jobs.get` | Job | NotFound, Internal | no | default |
| `DELETE` | `/api/ai/jobs/{job_id}` | jobs | thin adapter | guard; removes a finished card (its requests, or an old job's history record); notification | `jobs.delete` | DeletedJob | Busy, NotFound, Conflict (the card has an unresolved request: cancel it first), Internal | no | guard, delete (404, 409), notify jobs |
| `GET` | `/api/ai/jobs/{job_id}/cover-preview` | apply | carries behaviour | card read; cover URL taken from the stored research result (an old job's from its history record); remote fetch (`fetch_preview`). Stays HTTP: the response headers (no-store, nosniff, CSP) | `apply.job_cover_preview` | CoverPreview (bytes, mime) | NotFound, Upstream, Internal | no | job, stored URL (404), fetch (502) |
| `GET` | `/api/albums/{album_id}/cover-preview` | apply | carries behaviour | album existence and Missing refusal; the cover address derived from the anchor; the fetch; a 404 from the archive means no cover. Stays HTTP: the response headers | `apply.album_cover_preview` | CoverPreview (bytes, mime) | NotFound, Conflict (Missing), Upstream, Internal | no | album (404), Missing (409), anchor URL (404), fetch (502, or 404 when the archive has none) |
| `GET` | `/api/agent/pairings` | agent | thin adapter | body construction (never a secret) | `agent.list_pairings` | list of PairingRecord (scopes and the effective decision per permission) | Internal | no | default |
| `POST` | `/api/agent/pairings` | agent | carries behaviour | name and scope validation; the 20-pairing cap; the secret goes to the OS keyring (service `musaic-agent`) and is never returned; publishes `AgentStateChanged` | `agent.create_pairing` | CreatedPairing (the record and how to connect) | InvalidInput, Conflict (20 active), Unavailable, Internal | no | body, cap, secret stored, row written, publish |
| `DELETE` | `/api/agent/pairings/{pairing_id}` | agent | carries behaviour | drops the pairing's tokens, deletes its keyring entry, returns the requests it holds to the queue (or fails those with no attempt left) in the revoke's transaction, denies the cards waiting on it; publishes `AgentStateChanged` | `agent.revoke_pairing` | PairingRecord | NotFound, Internal | no | pairing, revoke, tokens, secret, cards |
| `PUT` | `/api/agent/pairings/{pairing_id}/policy` | agent | thin adapter | decision validation (a read or a preview cannot be Ask; a permission outside the scope cannot be set); publishes `AgentStateChanged` | `agent.set_policy` | PairingRecord | InvalidInput, NotFound, Internal | no | pairing, validation, write |
| `POST` | `/api/agent/pairings/{pairing_id}/research-rights` | agent | carries behaviour | guard; `library.read` and `proposal.submit` added to the pairing's scope when missing and set to Allow, in one transaction, and no other right touched; the pairing's tokens dropped when its scope grew; publishes `AgentStateChanged(pairings)` and writes a log line only when something changed; no body | `agent.grant_research_rights` | PairingRecord | Busy, NotFound, Internal | no | guard, pairing (404), write |
| `GET` | `/api/agent/pairings/{pairing_id}/activity` | agent | thin adapter | body construction (tool, outcome, time; no argument values) | `agent.activity` | list of ActivityRecord (last 100) | NotFound, Internal | no | default |
| `GET` | `/api/agent/approvals` | agent | thin adapter | body construction; the diff is a label only | `agent.list_approvals` | list of ApprovalRecord | Internal | no | query `state` (pending or all) |
| `POST` | `/api/agent/approvals/{approval_id}/approve` | agent | carries behaviour | the decision happens once; an apply then runs under the work guard after revalidating everything (revision, files, expiry, pairing); a start spawns its worker; publishes `AgentStateChanged` | `agent.decide_approval` | ApprovalRecord | NotFound, Conflict (no longer pending), Internal | no | card, decision, revalidation, before-image, apply |
| `POST` | `/api/agent/approvals/{approval_id}/deny` | agent | thin adapter | the decision happens once; nothing is written; publishes `AgentStateChanged` | `agent.decide_approval` | ApprovalRecord | NotFound, Conflict (no longer pending), Internal | no | card, decision |
| `GET` | `/api/agent/changes` | agent | thin adapter | body construction; whether Undo would run now is derived from the files (state, album present, the files still hold what the change left); nothing is written | `agent.list_changes` | list of ChangeRecord (newest first, at most 20) | NotFound (unknown pairing), Internal | no | query `pairing` (optional) |
| `GET` | `/api/agent/diagnostics` | agent | thin adapter | desktop only; four facts per pairing with times, shown in Settings, Assistants as Added, Connected, Listening for work (a subscription active within 90 s) and Last request picked up and the host's report, plus the `musaic-cli` version the live session reported, whether it is older than the app, and the app's version; nothing is written and nothing says "ready" | `agent.diagnostics` | list of PairingDiagnostics (with `cliVersion`, `cliOlder`, `appVersion`) | Internal | no | default |
| `GET` | `/api/agent/research-readiness` | agent | thin adapter | desktop only; per unrevoked pairing: `added` or `authenticated`, listening `now` / `last` (with the time, this run's or the stored one) / `never`, and which of the two research rights it lacks, by the rule work claims are judged by; reads only, takes no guard | `agent.research_readiness` | list of AssistantReadiness | Internal | no | default |
| `GET` | `/api/agent/claude-desktop` | agent | thin adapter | desktop only; read-only readiness report for Connect Claude Desktop, derived from the files as they are now: whether Claude Desktop was found, whose `musaic` entry its configuration file holds, whether the Musaic extension's folder is there, the exact command the extension would run, the configuration-file command; nothing is written | `agent.claude_desktop_status` | ClaudeDesktopStatus | none | no | default |
| `GET` | `/api/agent/skill-archive` | agent | thin adapter | desktop download; the embedded skill (guide and references) as a zip under one folder, deterministic bytes, named for the skill's version | `agent.skill_archive` | SkillArchive (a zip) | Internal | no | default |
| `POST` | `/api/agent/changes/{change_id}/undo` | agent | carries behaviour | desktop only (no agent tool); takes the apply guard; refuses a change that is not applied or partial, already undone, an undo itself, on a Missing album, or whose files changed since (listing what); records its own before-image, renames back through the rename service, restores tags, pictures and cover files through the apply pipeline (`AlbumRenamed`, `AlbumTagsChanged`, `AlbumCoverChanged` as any rename and apply), marks the change `undone`, records an activity row, publishes `AgentStateChanged(changes)` | `agent.undo_change` | UndoOutcome (the change, the undo's record id, complete or what was not put back) | NotFound, Restoring, Busy, Conflict (state, Missing album), ChangedSince (409 with `changed`), Unavailable (nothing put back), Internal | no | guard, change, state, album, changed since, saved copies, own before-image, renames, apply, finish |
| `POST` | `/__musaic/agent/v1/hello` | agent | thin adapter | the agent route guard (loopback peer, exact Host, no Origin, JSON, 256 KiB) | `agent.hello` | HelloResponse (instance id, one-time nonce) | none | no | guard only |
| `POST` | `/__musaic/agent/v1/exchange` | agent | thin adapter | mutual HMAC proof of the pairing secret; every failure is one `NOT_PAIRED`; lockout after 5 failures in a minute | `agent.exchange` | ExchangeResponse (token, scopes, server proof) | NotPaired, LockedOut | no | guard, lockout, nonce, instance, pairing, secret, proof |
| `GET` | `/__musaic/agent/v1/tools` | agent | thin adapter | bearer token; the catalog is rendered by musaic-commands | `agent.list_tools` | RegistryInfo | NotPaired | no | guard, token |
| `POST` | `/__musaic/agent/v1/tools/{tool_id}` | agent | carries behaviour | bearer token; the body is parsed by `musaic_commands::parse_call` in the route; scope and policy decide before anything runs; reads take no work guard; writes take the apply guard after revalidation and a recorded before-image; a work claim or completion refused because the album's facts changed cancels that request (`stale_context`) | `agent.call_tool` | ToolOutput (typed per tool) | the contract's tool errors, rendered as `{ok:false, error}` with status 200 | no | guard, token, parse, authorization, then the tool's own order |
| `POST` | `/__musaic/agent/v1/tasks/create` | agent | thin adapter | bearer token and principal ownership | `agent.task_create` | Durable task handle | Typed task error | no | guard, token, operation |
| `POST` | `/__musaic/agent/v1/tasks/get` | agent | thin adapter | bearer token and principal ownership | `agent.task_get` | Task state and terminal result | Typed task error | no | guard, token, operation |
| `POST` | `/__musaic/agent/v1/tasks/update` | agent | thin adapter | bearer token and principal ownership | `agent.task_update` | Updated task snapshot | Typed task error | no | guard, token, operation |
| `POST` | `/__musaic/agent/v1/tasks/cancel` | agent | thin adapter | bearer token and principal ownership | `agent.task_cancel` | Cancellation status | Typed task error | no | guard, token, operation |
| `POST` | `/__musaic/agent/v1/events/list` | agent | thin adapter | bearer token; the pairing must be active and allowed to read work | `agent.events_list` | the two event types (`musaic.work.requested.v1`, `musaic.work.updated.v1`) with their schemas | EventForbidden | no | guard, token, permission |
| `POST` | `/__musaic/agent/v1/events/poll` | agent | thin adapter | bearer token; permission re-checked on every wake; at most 4 waiting polls per pairing; waits without a work guard or a connection; events whose work the caller can no longer see are skipped; writes the time the pairing listened, at most once a minute and not while a restore holds the gate (a failure never fails the poll) | `agent.events_poll` | PollResult (events, cursor, truncated, hasMore, nextPollMs) | EventInvalid, EventNotFound, EventForbidden, EventLimit | no | guard, token, parse, permission, cursor, filters, then wait |
| `POST` | `/__musaic/agent/v1/session/observe` | agent | thin adapter | bearer token; the host's name, version and profile, and the optional `cliVersion` of the CLI, are bounded and cleaned (the CLI version is kept in memory only), shown as "reported by the host"; a bad body stores nothing and never fails the session; publishes `AgentStateChanged(hosts)` when the stored values changed (at most once per pairing every 5 seconds) | `agent.observe_host` | `{}` | none | no | guard, token, clean, store, publish |
| `GET` | `/__musaic/agent/v1/session` | agent | thin adapter | bearer token; the pairing's own row only | `agent.session_status` | SessionStatus (observation, skill version, subscription active) | Internal | no | guard, token |
| `GET` | `/` | HTTP face only | thin adapter | static file: `index.html` of the built UI; 404 without a UI dir | - | - | - | no | default |
| `GET` | `/{*full_path}` | HTTP face only | carries behaviour | static files and the SPA fallback; refuses `api/` paths, contains the path under the UI dir, `/assets/*` 404s when missing | - | - | - | no | default |

### The desktop shell's request

Not a route of the router, so not a row above: the desktop shell's guarded request
`POST /__musaic/connect/claude-desktop` (launch cookie, exact Host, same Origin, no body) calls
one operation, `agent.claude_desktop_bundle`, which refuses unless the readiness report's route is
the bundle, takes one hand-off at a time and writes `Musaic.mcpb` to a private folder under the
temporary directory; the shell then opens that file and answers without its path. A failed open
calls `agent.discard_claude_desktop_bundle`. The standalone server has no such request.

## Deviations and decisions

Where the code differs from the spec's ideal order (FR-008: invalid input, then guard, then
the rest) or from the first inventory, and why. **FR-008's order follows today's routes**:
the HTTP answer must not change, so each operation keeps the order its route had (several
take the guard before the meaning validation, listed per row and below).

- `POST /api/config` takes the guard before it checks the folder (400), so a restore running
  answers 409 even for a path that is not a directory. FR-008 and `contracts/errors.md` rule 4
  want the invalid input reported first; no test pins either order, and the HTTP answer must
  not change, so `library.set_library_dir` follows the route's order (guard, then folder).
  The other routes of the library and scan groups already matched their operations.
- The album lookup of the tracks, cover, anchor-clear and resolution routes answered a
  database failure as `500 {"detail": <cause>}`, not the plain-text 500 that `Internal` gives.
  `OpError::Failed` (status 500, cause kept in `detail`) carries exactly that case; nothing
  else raises it.
- `POST /api/db/restore` stages the upload in a `database.scratch` directory and hands it to
  `database.restore_upload`, which removes it right after the swap (as the route did), not
  after the scrub. `database.restore_from` restores from a file the caller keeps.
- The desktop shell's reveal-in-file-manager finds the album folder with
  `library.album_folder` (the same lookup as the tracks route), so the shell goes through
  `ops` like the HTTP face.
- `App::start_scan` is `pub(crate)`: only `ops/scan.rs` calls them.

- `POST /api/checks/{check_id}/run` takes the guard before it checks the scope (400) and the
  library (409), so a restore running answers 409 even for a bad scope. The lifecycle in
  `data-model.md` says validation first; this route is the exception it allows for.
- Several handlers answer an error with more than `detail`: the filename rename, the
  multi-disc convert and abandon (`reason_code`, `user_message`, `blockers` or a fresh
  `digest`, and their own status), and, until spec 006 removed the job queue, the job
  enqueue and retry conflicts (the existing job). `OpError::Conflict` needs a way to carry
  that, or those operations return a typed refusal of their own.
- Where today's meaning validation answers 400 (scope, UI preferences, job type, snapshot
  name, status list, rename and merge inputs), `contracts/errors.md` maps `InvalidInput` to
  422 and `Rejected` to 400. The Errors column therefore says `Rejected` for those and
  keeps `InvalidInput` for the apply removals check, which is a 422 today. T004 confirms.
- `GET .../resolution` takes the guard although it is a read (it can store fingerprints and
  an anchor), and `GET .../albums?refresh=true` takes it only then.
- `GET /api/ai/jobs/{job_id}/cover-preview` is placed in `apply` with the album cover
  preview (research D10), although its URL sits under the jobs.
- The two preview routes in `routes/preview.rs` and `cluster_preview` / `duplicate_canonical`
  in `routes/checks.rs` do their work in the handler (reading rows, deriving a URL, calling
  a client), not through a service. These move whole.
- Behaviour that stays in the HTTP face: multipart reading and the upload caps, ETag and 304
  for covers, response headers of the previews, `Content-Disposition` of the backup, SSE
  framing, pings, the `Accept` choice of the conversion, the Starlette routing aliases and
  the static files.

- The settings and database group (slice 3). `PATCH /api/settings` checks its values
  (400, 503) after the guard, so a restore running answers 409 even for a bad value;
  `FR-008` wants the invalid input first, and the HTTP answer must not change (as for
  `POST /api/config`). `PUT /api/ui-prefs` already validated first, and does in the operation.
  `T031` asked for `InvalidInput` for a bad patch value; today's answer is 400, so it is
  `Rejected` (as `contracts/errors.md` says).
- An unknown snapshot name on `POST /api/db/snapshots/{name}/restore` and every other
  `RestoreError` (including a database failure during the swap) answer 400 today, so
  they are all `Rejected`, not `NotFound` / `Internal`. One is not: a restore that waited 10
  seconds for the connections others have to the database and found one still open is `Busy`
  (reason `DatabaseInUse`, 409), as a restore refused by the guard is, and so is one that finds
  the database open in another program (waited for 2 seconds). Nothing was changed, so
  the same request can be made again.
- A restore writes the restored content into the live file, in one transaction and with the file
  locked, after copying the live database to `library.db.bak-<tag>`; the file itself is never
  moved. Another program that opens the database meanwhile, or has it open without having read
  it, is told by SQLite that it is busy, and then reads the restored one. One that reads the file
  without SQLite's locks (a file copy, `immutable=1`) can get a mix while the content is
  written, as during any other write.
- A restore pauses fingerprinting. A pass it cut short runs again however the restore ends,
  and after a success one runs over the restored database in any case.
- A failed patch can have written the fields before the refused one (secrets included) and
  publishes `SettingsChanged` for them; `settings.patch` keeps that, and also restarts the
  fingerprint pool when the AcoustID key was among them, which the route did not (#312).
- The backup is written to a scratch directory the result owns (`database.backup`; `backup_to`
  writes into a directory the caller names) and no longer holds the database file lock while the HTTP face reads the copy into its response.
- `SettingsRecord` keeps `serde_json` (in `record.rs`, the allow-list) because the
  settings body's floats are rendered by `serde_json`, not `py_float_repr`; `musaic-app`
  therefore has `serde_json` as a normal dependency.

- The tags group (slice 4). Today's statuses govern, not the `NotFound` the inventory first had: no tag or
  vocabulary route answers 404 for a tag (a patch of an unknown tag changes nothing and
  answers 200), vocabulary `merge` and `delete` refusals are 400 (`Rejected`), `rename` and
  `patch` refusals are 409 (`Conflict`). A write to a Missing album is a 409 (`Conflict`,
  the apply text), after the album lookup and before the tag is checked; reads answer.
- The six album / track tag routes all answer the album's whole tag state, so the first-draft
  `TrackTags` result is `AlbumTags` for the track routes too. `TagSet` (in `record.rs`) is
  the tags of one track or the tags every track has.
- The album lookup answers a database failure with the plain-text 500 on the tag routes
  (`Internal`), where the library routes keep the cause in the body (`Failed`); the tags
  service maps `Failed` to `Internal`.
- A tag write publishes no event, as before: the recorded behaviour (the golden) has none and
  nothing subscribes to a tag. The task text expected `AlbumTagsChanged`; publishing it would
  change what the library-events stream carries, so it is left for a decision.
- `golden_tags_vocab.rs` moved from `musaic-services/tests` to `musaic-api/tests`
  (assertions unchanged): the body it compares is built by `render::tags` now. It still
  includes `musaic-services/tests/deltas/tags_vocab.rs`, which `tags_vocab_http.rs` includes
  by path, so that file stays where it is.

- The analyze group (slice 5), the first run with a sink:
  `analyze().run(album_id, what, sink: &mut dyn FnMut(AnalyzeEvent) -> Listening) ->
  Result<AnalyzeOutcome, OpError>`. Refusals (guard, library, album, Missing, unreachable
  folder) are returned before the sink is called; the order is the route's (guard, then the
  album lookup). The terminal event is `Done`; `Aborted` (the folder vanished after the
  checks) is `Ok(Aborted)` with no terminal event, as the body ended with no final frame
  before, and the operation logs it (target `musaic.api.analyze`, unchanged). A sink that
  panics counts as `Gone`.
  `analyze().run_cancellable(album_id, what, cancel, sink)` (the agent bridge's, #349) also
  takes a cancel flag, looked at only before each file: once set, no further file starts,
  no album gain is written, the album is rescanned and `AlbumTagsChanged` published when a
  file was written, `Done` carries the partial counts and the outcome is `Cancelled`. The
  route has no flag.
- Each of the three runs (`analyze.run`, `apply.apply_changes`, `apply.upload_cover`) is
  also offered in two steps: `prepare` / `prepare_changes` / `prepare_upload` take the
  guard and find the album, writing nothing, and return a run (`AnalyzeRun`, `ApplyRun`)
  whose `run(sink)` does the work. The HTTP face awaits the first step and only then
  starts the second, so a client that leaves during the album lookup starts no run, as
  before the operations existed (the handler was dropped while it awaited the lookup).
  The one-call form is the two steps back to back.
- The HTTP handler learns of a refusal through a one-shot: the operation runs on a blocking
  thread, the sink signals "first event out", a refusal signals the error, and the handler
  answers a status for the one and the stream for the other. SSE channel capacity 1 stays
  in the handler.
- `golden_analyze.rs` moved from `musaic-services/tests` to `musaic-api/tests`, and the
  analysis half of `rewrite_warnings.rs` to `analyze_rewrite_warnings.rs` (the apply half
  stays): both compare the rendered items. Assertions unchanged except that a refusal's
  status is read through `ApiError::from(OpError)` and the outcome carries `OpError`.
- `ApplyItem` and its `sse_frame` stay for the apply group; `analyze.rs` no longer uses
  them.

- The apply group (slice 6), the second run with a sink (its two HTTP routes were withdrawn
  by spec 014; what follows describes the operations):
  `apply().apply_changes(album_id, &ApplyChanges, sink)` and
  `apply().upload_cover(album_id, content_type, bytes, sink)`, each returning
  `Result<ApplyOutcome, OpError>` (`Finished`, or `Stopped` when the sink went away
  and a dry run ended early). `ApplyEvent`: `CoverDownloading`, `CoverDownloaded`,
  `Tags(TagEvent)` (the tag writer's `Start`, `FileStarted`, `FileDone`,
  `FileRenamed`, `Done`), `CoverSaved`, `UpdatedAlbum(AlbumRecord)`, `RemovedAlbum`,
  `Error`. It is the services' `ApplyEvent<A>` with the album as an `AlbumRecord`
  (`ApplyEvent<AlbumRecord>`); the services use it with the album document, and
  `ops::apply::typed` converts (one list of steps, #314).
- The order is today's. An apply checks `clear` / `track_clear` first (422, as the
  handler did, rendered from the typed `RemovalProblem`s the operation also uses
  for its `InvalidInput`), then takes the guard (`Apply`, a dry run included), then
  the album (409 no library, 404, 409 Missing). An upload takes the guard unlabelled
  (`WorkKind::Other`, as the route did, not `Apply`), then checks the image type and
  content (400 `Rejected`, `Empty file` is 400 too), the size (413 `TooLarge`, the
  service's check; the handler's own 413 for the request body cap stays in the
  handler), then the album. `OpError::Failed` carries the album lookup's database
  failure, as for the library routes.
- A database failure after the 200 is still an `error` item: the operation opens a
  second connection for the run itself and answers `Error { "database unavailable" }`
  when that open fails, as the handler did.
- "Cover download" is the `cover_url` of an apply: the pipeline fetches it through
  `musaic-net`'s cover client (`check_public_url`: https, public hosts, every redirect
  checked) via `App::with_apply_env`. There is no separate download route.
- `apply_changes` has no separate "clear": the removals are part of its request.
- The preview operations keep the log line (`musaic.api.preview`) and their 502
  (`Upstream`). The `Cache-Control`, `nosniff` and CSP headers stay in the handler.
  `routes::preview` keeps its public message constants (re-exported from the
  operations) because `tests/cover_preview_http.rs` imports them.
- `refuse_missing`, `resolve_album` and `validate_cover_upload` in `musaic-services`
  return `OpError` now. `stored_cover_url` moved to `apply.rs` in
  services (the operations may not name `serde_json`).
- `golden_apply.rs`, `remove_tags.rs` and the apply half of `rewrite_warnings.rs`
  (now `apply_rewrite_warnings.rs`) moved from `musaic-services/tests` to
  `musaic-api/tests`, assertions unchanged except that an item is read through
  `render::apply` and a refusal's status through `ApiError::from(OpError)`;
  `tag_event_json` moved with them into `render::apply`. `renumber_pattern.rs` and
  `logging_seams.rs` stay and read the typed events.

- The checks group (slice 7). `checks.run` follows the route: the guard (`CheckRun`), then the
  scope (`Rejected`), then the library (`NoLibrary`, "No library configured"), then the run. An
  unknown check or an `albums` scope without ids is `Rejected` (a 400 today), not the `NotFound`
  the first inventory had; only `checks.get` and the finding lookups are `NotFound`.
  `checks.run_cancellable(…, cancel)` (the agent bridge's, #349) stops the check before its
  next album once the flag is set: the run ends `failed` ("check run cancelled") with the
  findings it wrote, resolves nothing, records no inputs and is still reported in
  `ChecksRerunFinished`. The route has no flag.
- The check summaries, a check's detail, a finding and the cluster preview are record newtypes
  (`CheckSummaryRecord`, `CheckDetailRecord`, `FindingRecord`, `ClusterPreview`, in `record.rs`):
  they are documents the checks crate builds from stored data (a finding's detail is stored text
  of any shape; the cluster's `recording_mbid` is copied as stored) in the key order its tests pin.
  The plan preview, the conversion preview and the canonical recording are typed (`PlanPreview`,
  `ConversionPreview`, `CanonicalRecording`); the JSON built from them moved to
  `render::checks`. The run is the stored row (`CheckRun` = `RunRow`).
- `checks.runs_feed()` is a `Feed<CheckRunsState>` over two counters (the checks tick and the
  sweep's change counter): a value says which of the two changed (`CheckList::Unchanged`, or
  `sweep: None`), so the stream sends a `state` frame only for a change of the checks and a
  `sweep` frame only for a change of the sweep, as before. A change of both between two reads is
  one value and the two frames in the old order. A value reads the database, so a face on an async
  thread waits with the new `Feed::wait` (resolves when a value is ready, reads nothing) and reads
  with `next(Duration::ZERO)` on a blocking thread, which is what the stream handler does.
  A list that cannot be read ends the stream, as before.
- `recording_canonical_golden.rs` moved from `musaic-services/tests` to `musaic-api/tests`,
  assertions unchanged except that the body is read through `render::checks::canonical` and an
  error's status through `ApiError::from(OpError)`. It skips without the private replay data, as
  before.
- `routes::checks::ordered` (the key-order helper of the stream's `state` frame) moved to
  `render::checks`. `check_ops::run_check_logged` takes a connection, not an opener, and no longer
  has an error type parameter.

- The fixes group takes the work guard before looking up a finding. A fix applies deterministic resolver changes and queues unresolved research through `jobs.enqueue`. Review shows the resulting group when the work transaction commits.
- `quick_fix_all` is a run with a sink (`QuickFixEvent`: `Start`, `Progress`, `Done`, `Error`);
  `QuickFixItem` and its `sse_frame` are gone. A sink that answers `Gone` (or panics) stops the
  loop at the next finding, as a client that went away always did, and the one
  `BulkBatchCompleted` is still published; this is the route's behaviour kept, not the
  "finish the rest" of the other runs. The gate rule for `QuickFixAll` (FR-030) is the
  gate's only rule: a restore is refused while work runs and work while a restore runs, and nothing
  else, so a second quick-fix-all started while one runs is admitted and runs beside it (a
  second HTTP client gets the same stream). The operation takes a typed request (`BulkRun {
  research, confirmed }`). The stream's refusals are statuses before the first item (422 from
  parsing, then 409 for a restore, 404 for an unknown check and 409 with `open` when the
  confirmed number is not what is open); a database failure before the first item stays an
  `error` item.
- Researching unresolved albums (spec 015) is two operations. `research.preview` takes no work
  guard, because it writes nothing and must answer while other work runs; `research.confirm`
  does, as every writer of requests does. Neither resolves anything: both classify albums by
  what local lookups already recorded. The confirmation's refusals are statuses before the
  first event, and none of them queues anything; a client that goes away stops the run, what
  was queued stays, and confirming again completes it.
- The conversion is the ninth streamed operation: `convert_multi_disc(finding_id, digest,
  Option<sink>)` returns its answer, and the sink hears `Started` (the guard is held; always
  first, so the HTTP face can tell a restore's 409 from a refusal that is an item), then
  `Progress { step, done, total }`. A refusal after `Started` is the return value (the stream
  renders it as a `refused` item). `convert` and `abandon` in `musaic-services` still return the
  JSON document because pre-existing `musaic-api` tests call them; progress is reported only
  typed, through `ConvertEnv::on_progress` (the JSON callback went in #315), and the operation's result is the record newtype `ConversionRecord` / `AbandonRecord` (in
  `record.rs`: the document keeps its sorted key order).
- A conversion refusal's `reason_code`, `user_message`, `blockers` and `digest` are
  `Details::Refusal` on `Rejected` / `Conflict`. A 404 refusal is `NotFound`
  (`Subject::Finding`, or `Subject::Album` for "album no longer in the library") and the renderer
  names its code from the subject; a 500 refusal (database error, record that could not be
  written) is `OpError::Failed`, which now carries `details` too, so its body keeps `detail`,
  `reason_code` and `user_message`. `OpError::Failed` is built with `OpError::failed(cause)`.
- `check_fixes::apply_filename_rename` no longer bridges `refuse_missing` to `HttpError`; a failed
  read of the album there is still the plain-text 500 (`Failed` becomes `Internal`, as the old
  bridge made it).
- `HttpError` no longer has a caller in the jobs group: `ai_jobs.rs` returns `OpError`, so
  `fix_flow::fix_finding` no longer maps a `JobError` itself (the type is gone).
- `golden_check_fixes.rs` moved from `musaic-services/tests` to `musaic-api/tests` (assertions
  unchanged except that a body or frame is read through `render::fixes` and a refusal's status
  through `ApiError::from(OpError)`). It still includes `musaic-services/tests/deltas/check_fixes.rs`,
  which `check_fixes_http.rs` includes by path. `fix_name_search_anchor.rs` and
  `recording_canonical_golden.rs` pin no moved body and stay (the latter moved in slice 7).
- `AppState::begin_work_as` is gone (nothing calls it).

- The jobs group (slice 9, then spec 006). Since spec 006 there is no job queue: the job routes
  answer from the delegated-work store, where each research request group is a job card and each
  old job is a `research_history` row (`Job` = `musaic_db::research_history::JobRow`, built from a
  history row or by `desktop_research::group`; `render::jobs` builds the Python app's key order
  through `job_to_py`). The helpers the operations share (`check_job_type`, `album_for_job`,
  `bulk_delete_statuses`) are in `musaic_services::research_request`. 400 refusals are
  `Rejected`, 404 `NotFound` (`Subject::Job`, or `Subject::Album` for an album not in the cache),
  the 409 refusals `Conflict`. An enqueue that meets an unresolved request of the same album and
  kind answers that request's card. `Details::ExistingJob` and `render::jobs::job_error` stay for
  the Python app's 409 body shape, which no operation produces any more.
- Every writer takes the guard first (a restore running answers 409 even for a bad job type or
  status list, as the routes always did) and wakes the feeds itself with `ai_jobs_changed()`; a
  request's own commit also publishes `AgentStateChanged(work)` through the outbox. A refusal, an
  enqueue that met an unresolved request and a bulk delete that matched nothing wake nobody.
- `jobs.feed()` is `Feed<Result<JobsList, OpError>>`, not `Feed<JobsList>`: a value reads the
  database, and today's stream answers a failure of the first read as an error response and skips a
  later one. The route reads the first value before the response begins and keeps the channel
  capacity (2) and the ping. The `jobs` frame is `Py::dumps` text, as before; its `queue_state`
  is fixed at `paused: false`, `max_parallel: 1` and carries `clearable` and `clearable_failed`.
- `jobs.delete_many` takes a slice of statuses (the HTTP face splits the query on `,`); trimming and
  dropping blanks are the operation's. Unresolved research is cancelled, never deleted:
  `jobs.cancel_research_group` (`POST /api/ai/jobs/{job_id}/cancel`) and
  `jobs.cancel_research_batch` do it, and `delete`, `delete_many` refuse it with `Conflict`.
- `musaic_app::jobs` keeps only `subscribe_jobs` (the settings and fixes tests call it) and the
  library-change notice; the provider list, the queue resume, the job retry and acted-on
  operations went with the built-in model in spec 006.

## What stays public in `musaic-app`, and why

`AppState::begin_work` and `begin_work_as` are gone; the work gate is reached only inside an
operation (`self.app.gate().begin_work()`), and `thin_handlers.rs` bans `begin_work` in any
file under `routes/`. The guard-taking helpers are `pub(crate)`: `start_scan`,
`cancel_scan`, `cancel_scan_and_wait`, `with_apply_env`,
`with_analyze_env`, `with_tag_env`, `with_fix_env`.
These stay `pub`, because an existing test or another crate calls them:

- `App::with_convert_env`: called by `musaic-api/tests/multi_disc_convert_http.rs` and
  `multi_disc_gather_http.rs`, which must not be edited.
- `App::subscribe_jobs`: called by `musaic-app/tests/ops_fixes.rs` and `ops_settings.rs`.
- `App::gate()`, `begin_shutdown`, `shutdown_signal`, the builder and the other host methods
  the desktop shell and the tests use (not guard-taking helpers).

## Remaining deviations, in one list

- FR-008 order: see the rows' last column; `POST /api/config`, `PATCH /api/settings`,
  `POST /api/checks/{id}/run`, `fixes.fix`, the job writers and `GET .../resolution` take the
  guard before the meaning validation, as their routes always did.
- Tag writes publish no event, as today (no subscriber wants one).
- Meaning validation answers 400 (`Rejected`), not the 422 `InvalidInput` that
  `contracts/errors.md` first mapped; `InvalidInput` stays for the apply removals check.
- A quick-fix-all whose sink goes away stops the loop (the route's behaviour), unlike the
  other runs, which finish.
- `OpError::Failed` exists (a 500 with a cause in the body) and `OpError` can carry `Details`
  (refusal and existing-job bodies); neither was in the first contract.
- `thin_handlers.rs` scans every file under `routes/` but `mod.rs`; its allow-list of
  `musaic_services::` paths is empty and its allowed state methods are the HTTP-only settings
  (`frontend_dir`, `ping_interval`, `allowed_hosts`, `cover_body_limit`,
  `restore_upload_limit`) plus `ops` and `shutdown_signal`.
