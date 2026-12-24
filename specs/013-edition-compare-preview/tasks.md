# Tasks: Compare editions and preview exact changes

**Input**: `specs/013-edition-compare-preview/` (spec.md, plan.md, research.md, data-model.md, contracts/editions.md, quickstart.md)

**Format**: `- [ ] T### [P?] [US#?] description with path`. Phase 1 is the starting point; Phases 2 to 6 are the plan's slices 1 to 5, in order. `[US#]` names the user story of spec.md a task serves; tasks without it serve all of them. `[P]` marks a task that shares no file with, and does not depend on, an unfinished task beside it.

**Tests**: required. In every slice the failing tests come first: write them, run them, see them fail for the stated reason, then implement. A slice is finished only at its checkpoint.

## Invariants

Binding for every task.

- Read `CLAUDE.md` first. Its architectural rules 1–7 are binding: (1) publish events, and never invoke the fan-out; (2) findings store references, and dialogs re-derive; (3) path identity by same-file, never by string; (4) one accessor per album-field cascade; (5) SSE-driven cache invalidation: the UI never calls `invalidateQueries` from a mutation handler, and uses `staleTime: Infinity` unless a comment says why; (6) presence is data: scans observe, users decide, and anything that touches album files skips Missing albums; (7) every face goes through `musaic_app::ops`: routes only parse, call one operation and render, and every new route gets a row in `docs/operations.md`. The security posture holds too: loopback only, Host/Origin check, launch cookie, CSP, no webview IPC, navigation lock, and keys only in the OS keyring.
- `unsafe` is forbidden. Clippy `-D warnings` and `cargo fmt` must be clean.
- Never point a development run at `~/.musaic` or at a real music library. Use `--config-dir "$(mktemp -d)/config"` with `--dev-memory-secrets` (desktop) or `--verification-memory-secrets` (server), and `--network offline`; this feature's real-app run uses `--network replay` with generated answers, which opens no socket. Live MusicBrainz, AcoustID or Cover Art Archive requests need the user's go-ahead each time.
- Goldens under `rust/testdata/golden/` change only as a deliberate behaviour change that says why, in the same change. This feature needs none. Fixture databases are copied to a temp dir before opening.
- Public-text rule for code, docs, commits, issues and PR bodies: no commercial or hosting plans, no internal ids or private issue numbers, no private planning links, no private test data (recorded API answers, anything derived from a real library). The planning prompt is named only by title, in `spec.md`'s Input line.
- Deferred work becomes a GitHub issue in `get2knowio/musaic`, never an inline TODO.
- Keep workspaces clean: never commit the regenerated synthetic-library manifest, `rust/target`, temp libraries or private data; remove the scratch dirs you made; stop only the programs you started.
- This feature writes nothing: no file, sidecar, row, key, event, approval or assistant request (FR-020). An operation of the group that would need the work guard is a mistake.

## Notes for the implementer

Found in the code while writing the tasks. Where a note differs from `plan.md`, `research.md`, `data-model.md`, `contracts/editions.md` or `quickstart.md`, T001 amends that document first. Notes marked **(owner)** choose a default the owner may want to change.

**Evidence**

- **N1. Where the listing lives.** `ListedRelease`, `Listing`, `parse_listing`, `fit`, `best_fit_release`, `pick_with_hint`, `search_terms` and `cover_front_url` are in `rust/crates/musaic-resolve/src/find_release.rs`, not `musicbrainz.rs`. `Listing.usable` feeds Tier 1's `best_fit_release`: an incomplete release added to it would change which release the resolver stores. So incomplete listings go in a separate parser and type for editions (`compare.rs`); `parse_listing` and `ListedRelease` stay as they are.
- **N2. `Fit` cannot be the comparison.** It returns totals (`count_gap`, `unpaired`, `diff_ms`), not pairs; it pairs by linear position only and knows no title or disc; `FlacTrack` has no title. `compare.rs` takes its own disk-track type (listed file name, disc, number, title, duration) and pairs by disc and number when the disc is known, else by linear position across discs, as `positional_alignment` with `PositionalScope` does (`musaic-resolve/src/resolution.rs`). A number that repeats, is absent or does not parse pairs by title and duration only when exactly one candidate fits; otherwise the file stays unpaired. Never rank with a new score: when an order is needed, use `fit`.
- **N3. D4's rules contradict the spec's own example.** With eight files, an eight-track original and a ten-track reissue held, D4 calls the reissue `CannotTell` ("a tail that another held edition lacks entirely"), but US1-2 and SC-001 need an answer. Rules, in this order:
  1. The folder cannot be read or has no files → `CannotTell`.
  2. Files pair with nothing, or a known duration is off by more than 3% on more than half of the pairs whose durations are known, or most known titles differ → `DifferentEdition`. More than 3% uniformly in one direction on every pair is reported as "all tracks run longer / shorter", still a duration difference: the pairs stay pairs (spec, Edge Cases).
  3. The edition's tracklist is incomplete → `CannotTell`.
  4. All files pair, nothing left over → `Complete`. Unknown durations or titles do not prevent it; they are named in `unknown`.
  5. All files pair and the edition has more tracks → `DifferentEdition` with the reason "another edition held matches every file and lacks these tracks" when a held edition is `Complete` and has none of the missing ones; otherwise `IncompleteCopy`, with "missing from the middle" as stronger evidence than "missing from the end"; `CannotTell` when nothing beyond the count supports either.
  This is relative to the other held editions, so the function takes the whole list, not one edition.
- **N4. No stored release is known to be the collector's.** `mb_release_mbid` is always written by the app: Tier 1's best fit, or the earliest release. The database has no mark that says otherwise (that is the first deferred issue). So `owned_by_stored_match` is always none in this feature; the comparison may say "the edition Musaic compares this album with", never that it is the one owned (FR-005). **(owner)**
- **N5. The year. (owner)** The resolver's year is the work's first release year. Proposing a reissue's own year would make the next `tags-out-of-sync` run propose the old one back. The preview proposes the year by the existing rule and shows the edition's date in the comparison only. Genre is not implied by an edition and is never proposed. Differences of white space alone are not changes (`isChange` in `frontend/src/lib/suggestions.ts`).

**Lookup**

- **N6. A hint must do something. (owner)** `pick_with_hint` compares a hint with group title and artist only, and D3 ignores it when a match is stored; the spec's own example (a catalog number) would have no effect. Default: with a hint, the lookup also runs the name search beside the stored group and lets `pick_with_hint` choose the first group; the editions browse asks for `labels` too, and an edition whose catalog number, barcode, country, format, date or title contains the hint is marked "matches your hint" and listed first. It is a mark, never evidence for a `Reading`.
- **N7. Do not change `browse_request`.** Its query (limit 25, `inc=media+recordings+artist-credits`) is the replay key of recorded answers and Tier 1 parses it. Editions get their own request (limit 100, `offset`, `inc` with `labels`). The service may return fewer than asked when recordings are included: advance `offset` by the number received; stop at `release-count`, at 100 editions shown, or at an empty page.
- **N8. "Wrong match" holds here too.** Skip the groups of `get_blocked_mb_release_groups` in the search results, and treat a blocked stored group as none (`resolver::cached_anchor`).
- **N9. Failure is not an empty answer.** A page that fails after others succeeded keeps the editions seen and sets `truncated` with its reason; when nothing was obtained the operation is `Unavailable` and the held set stays. "The catalog has no editions" is a success with an empty list. `NetMusicBrainz` keeps a `failed` flag for this (`musaic-services/src/sources.rs`).
- **N10. One art request per edition, not two.** D8's HEAD (`check_release_front`) followed by a GET doubles the requests. Do one `fetch_preview` (`musaic-net/src/preview.rs`) of `https://coverartarchive.org/release/{id}/front-500`: 404 is `None`, any other failure is `Unknown` with the reason. Build the address only from an id that passes `is_mbid`. The held image is a 500 px thumbnail: the preview must not state dimensions for the final cover from it. A staged image's are known (`verify_image`, `musaic-tags`).
- **N11. No progress, no cancel. (owner)** research.md's Risks promise both; the contract has neither a stream nor a cancel route. At one request per second a first lookup takes about 4 to 8 s, plus art. Default: a busy state that says so, the dialog can be left, and the answer is held when it arrives. Shutdown already cancels waits (`net_cancel`).
- **N12. Sharing a run.** Two lookups of one album with the same hint share one run. With another hint the second waits for the first, then runs. The slot is released when a run fails or panics, or later lookups would wait for ever. Never hold the held-set lock across a request.
- **N13. Held-set revision and lifetime.** Take `revision` from one counter for the app: a per-set counter restarts after eviction and could repeat a digest. Besides D2's rules, clear every set when a database is restored (beside `resolver.invalidate(None)` in `rust/crates/musaic-app/src/ops/database.rs`) and when the library folder changes. Housekeeping on `AlbumDeleted` and `AlbumRenamed` is a bus subscriber registered in `app.rs` like `desktop_research::subscribe_rename_rederive`, at a priority before the relay's 400 so the UI hears of a rename after the set has moved. It only runs with `.subscribers(true)`; most test harnesses turn that off.
- **N14. Staged art.** One staged image per album: a new one replaces the old. It may be staged before anything is held. It goes with the entry; there is no discard route, so leaving the dialog only forgets the token. Bound the total bytes held (100 MiB; least recently used first).

**Preview**

- **N15. `agent_proposal::plan` is not pure and has no unit tests.** It runs `apply_album_changes` with `dry_run` over the files and the database connection, takes the first file's value as the album's "before", refuses on a collision, and only names a cover. `quickstart.md`'s `cargo test -p musaic-services agent_proposal` runs zero tests. What guards it is `musaic-app/tests/ops_agent.rs`, `agent_changes_roundtrip.rs` and the research tests, through its callers `agent/proposal.rs`, `agent/run.rs` and `desktop_research.rs`. So: characterization tests first (T029); then `change_plan.rs` in two parts, a read-only gathering of facts and a pure fold over them. `agent_proposal::plan` shares the gathering and keeps its own output, messages, first-file rule and digest (approvals are bound to that digest). `ToolError` stays out of `change_plan.rs`.
- **N16. Collisions.** `collides_with` from `render_targets` (`musaic-fsops/src/plan.rs`) compares folded names among the folder's FLACs, for template names. The rename an apply does is the prefix rename (`proposed_filename_with`, `musaic-tags`), and the dry run does not look whether the target exists. Check it here: the target is listed in the folder (any file, not only FLAC), is not itself moving away in this plan, and is not the same file (`same_file::is_same_file`). A change of case or accent form only is a rename. Two files that would take one name collide with each other. Use names as the folder lists them.
- **N17. Track number and prefix.** They are one change with two effects only when the file has a numeric prefix and the configured pattern has a number part; otherwise the tag changes alone. The number comes from `Numbering` in `rust/crates/musaic-services/src/apply.rs`, which is private: make it `pub(crate)`, do not copy it. A title change alone renames nothing in an apply; the new name built from a template is a separate decision. US2-3 speaks of a title a name is built from: the row says that Rename is separate (`FolderRenameSeparate`, for files too).
- **N18. Kinds not asked for.** A change that needs a kind outside `kinds` (a cover needing the match) cannot pull it in (FR-022): it is listed as excluded, `NotRequested`, naming what it needed. A staged cover needs no match and stays when the match is unticked.
- **N19. One album or several.** `data-model.md`'s `ChangePlan` is one album's; D12 says the type takes a list. The service derives a list of `ChangePlan` from a list of requests; the operation passes one and returns one (FR-026).
- **N20. A Missing album** gives a plan with `presence: Missing`, the exclusion `AlbumMissing` and no change. It is an answer, not an error. In the comparison its files cannot be read, so every reading is `CannotTell` with that reason.
- **N21. Errors.** `OpError` (`musaic-services/src/error.rs`) has no `Stale` and no `Invalid`. Use: release no longer held → `Gone` (410); unknown kind, bad address or not an image → `InvalidInput` (422) with the reason; too large → `TooLarge` (413); address could not be fetched → `Upstream` (502); offline → `Unavailable` (503); no library folder → `NoLibrary` (409).
- **N22. What a preview must not call.** `library.resolution` and the checks' `compute_diffs` may contact the catalog and store a match. `covers::thumb_or_none` writes a thumbnail under the config dir. Read art with `covers::full_cover_or_none`; read tracks with `library_ops::panel_track_rows`; read the row with `sources::cached_album`.
- **N23. Sidecars.** `cover.jpg` is written or replaced and other `cover.*` files go unless they are the same file (`COMPETING_COVER_FILES`, `save_cover_to_album_dir`); `folder.*` and `front.*` are never touched. `.media-manager-tags.json` is rewritten after a rename only when the album has My Tags (`musaic-fsops/src/sidecar.rs`).
- **N24. The digest** covers what `agent_read::file_facts` gives (name, size, time), the row's tags, path and presence, the stored match, the held revision, and the file-name settings, since they change the names proposed. It excludes the request's ticks, so ticking does not look like a change on disk.

**Faces and UI**

- **N25. Inventory.** `docs/operations.md` goes from 114 rows / 46 `EXTRA_ROUTES` / 110 operation-bearing to **119 / 51 / 115**; streamed stays 10. Each route is in `EXTRA_ROUTES` (`rust/crates/musaic-api/src/lib.rs`), in `the_extra_route_list_is_exactly_this` (`rust/crates/musaic-api/tests/inventory.rs`) at the same position, and in the table in registration order. The path parameter is `{album_id}`. The Python route goldens do not change.
- **N26. Words `ops/editions.rs` may not contain**: `serde_json`, `Json`, `http::`, `StatusCode` (`ops_boundary`). Call `panel_track_rows`, which returns `Json`, from `musaic-services`. The accessor `pub fn editions(&self) -> editions::Editions<'_> {` stays on one line for `ops_all_groups`.
- **N27. More events than D7 lists.** A scan that finds changed tags publishes only `LibraryScanCompleted`; so do edits made by another program, once scanned (before a scan nothing reports them: say so in the docs). An event naming the album marks the preview stale at once. `LibraryScanCompleted`, `BulkBatchCompleted`, `SettingsChanged` and a reopened stream name no album: ask for the plan again quietly and mark stale only when `derived_from` differs. What is shown is never replaced by that answer.
- **N28. One event stream.** `useLibraryEventsStream.ts` holds the only `EventSource`. It passes events to a small store (`frontend/src/lib/editionStale.ts`), as it does with `noteRename` (`lib/reviewPass.ts`). An open dialog follows `AlbumRenamed` to the new id and is marked stale.
- **N29. Ticks.** The UI works out from `requires` everything an untick takes along and sends one request. Adding the server's `removed` ids to the set afterwards would change the query key and fetch twice. `removed` gives the sentence shown. An answer to a tick whose `derived_from` differs from the one shown marks the preview stale instead of replacing it. Rows may stay on screen while the next answer loads only when `release_id` is the same; for another edition they go at once (SC-003).
- **N30. Mount the dialog on the page, not in a row.** Review and Library draw a window of rows: a row leaves the DOM when scrolled away or when its last finding goes, and a dialog inside it would go too. `Review.tsx` and the detail view own it. Find albums in the results (`revealAlbum`, `focusAlbumEntry` in `components/DetailSheet/panelFocus.ts`), never with `querySelector`. `useReturnFocus` restores nothing when its opener has left the DOM: then focus the row's place in Review, or the panel.
- **N31. Where the entry is in Review.** A closed row has one fixed height and one next action. "Compare editions" goes in the opened row, above its items, under D9's conditions, so closed rows do not change.
- **N32. Assistant's help** is today's `HintDialog` with `purpose="research"` and the same request the detail view makes, offered only with an active pairing (`useAgentPairings`, `revokedAt === null`), a Present album and no unresolved request for it. The typed hint may prefill it; nothing is sent until its own button.
- **N33. Timers.** The desktop boot test runs a hidden window, where `requestAnimationFrame` may never fire: nothing the dialog needs to open, focus or announce may wait for a frame.

**Tests**

- **N34. Fixtures.** The builders in `musaic-resolve/tests/synthetic/mod.rs` belong to that crate's tests and cannot be imported. `flac_bytes(tags, seconds, padding)` and `build_album` in `musaic-services/tests/common/mod.rs` make header-only FLACs with a duration in whole seconds; `musaic-api/tests/http_world/mod.rs` includes them with `#[path]`. Put Night Drive and Tides, with their catalog answers and a stub `Transport`, in one file included the same way (T004). All names, ids and images are invented. The library generator and its manifest are not touched.
- **N35. Portable tests.** Compare paths by component or build them with `join`; never write `/` into an expected path. A file made unreadable by its mode is still readable by root and on Windows: produce failures with a stub, a removed folder or a damaged file. A case-only or NFC/NFD test asks the volume first whether both names open one file, and asserts what holds there.
- **N36. "Nothing is written"** compares library files (bytes and time), every table row by row (not the selected list in `browse_reads_only.rs`' `tables()`, and not the database file's bytes, which a reader's WAL changes), the memory keyring's contents, the outbox, approvals and delegated work, and the events on the bus.
- **N37. `--net-log DIR`** makes the server write `replay-hits.jsonl` and `unobserved.jsonl`. `quickstart.md` step 2 checks "the network log" but never turns it on, and never sets `MUSAIC_FIXTURE_DIR`.

## Phase 1: Starting point

- [X] T001 Amend the design documents per N1 to N37 where they say otherwise: `specs/013-edition-compare-preview/plan.md`, `specs/013-edition-compare-preview/research.md`, `specs/013-edition-compare-preview/data-model.md`, `specs/013-edition-compare-preview/contracts/editions.md`, `specs/013-edition-compare-preview/quickstart.md`. In `contracts/editions.md` give the error of every refusal (N21) and the JSON field names of each answer; in `quickstart.md` set `MUSAIC_FIXTURE_DIR="$W"` and `--net-log "$W/net"`. If the owner answered a note marked (owner) differently, change the note here too.
- [X] T002 On the untouched branch run the **full gate**: `cd frontend && npm ci && npm run lint && npm run typecheck && npm run typecheck:test && npm test && npm run build`; `cd rust && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo run -p musaic-cli -- catalog --check` (generate the synthetic library per `CLAUDE.md` if absent, then restore `rust/testdata/synthetic-library/library.manifest.json`). Record counts and every failure that already exists in `specs/013-edition-compare-preview/evidence/checks.md` (new).

## Phase 2: Slice 1 - Evidence (US1; P1)

**Goal**: a pure function says how the files on disk compare with every held edition.

**Independent test**: `cargo test -p musaic-resolve --test compare`.

### Failing tests first

- [X] T003 [US1] `rust/crates/musaic-resolve/tests/compare.rs` (new): (1) Night Drive, eight files against an eight-track original and a ten-track reissue: the original is `Complete`, the reissue `DifferentEdition` naming the two tracks and the reason of N3; (2) only the reissue held: `IncompleteCopy` or `CannotTell` per N3, never `Complete`; (3) a track missing from the middle: `IncompleteCopy`; (4) every duration 1% longer: `Complete` with duration differences, all pairs kept; more than 3% on most tracks: `DifferentEdition`, pairs still listed; (5) no durations, no titles, no date: each in `unknown`, neither agreement nor difference; (6) an incomplete tracklist: `CannotTell`; (7) extra files listed; (8) two discs against one folder, with and without disc numbers, `disc_counts` per disc; (9) repeated, absent and unparsable numbers (N2); (10) two editions equal on every compared attribute are in one `indistinguishable` set, and an unknown attribute never makes two editions equal; (11) no files: `CannotTell`; (12) the result does not depend on the order of files or editions.
- [X] T004 [P] [US1] `rust/crates/musaic-services/tests/common/editions.rs` (new, included with `#[path]` by other crates, N34): Night Drive and Tides as `build_album` recipes, their search, browse, group and art answers, and a counting stub `Transport` keyed by `Request::replay_key()` that can also fail, answer slowly and answer offline. Tides: a stored match, a cover on disk, and an edition with other artwork.
- [X] T005 [US1] `rust/crates/musaic-resolve/tests/compare.rs`: parsing an editions browse page: a release with a medium without tracks or a blank title is kept and marked incomplete; country, format, catalog number and barcode read or unknown; a year-only date; `release-count`; a damaged body is an error. The same body through `parse_listing` gives today's `usable` (N1).

### Implementation

- [X] T006 [US1] `rust/crates/musaic-resolve/src/compare.rs` (new) and `pub mod compare;` in `rust/crates/musaic-resolve/src/lib.rs`: `Edition`, `EditionTrack`, `DiskTrack`, `Comparison`, `Reading` and closed reason and unknown-attribute enums per `data-model.md`; `parse_editions_page`; `compare(files, editions)` by N2 and N3; `indistinguishable`. No I/O and no English sentences: codes only, worded by the UI.
- [X] T007 Checkpoint: `cargo test -p musaic-resolve`, then fmt and clippy for the workspace. The existing tests of `find_release.rs`, `tier1_*` and `cascade_*` pass with no change to their files. Record in `specs/013-edition-compare-preview/evidence/checks.md`.

## Phase 3: Slice 2 - Held editions and the lookup (US1, US4; P1, P2)

**Goal**: opening shows what is held and contacts nobody; an explicit lookup adds editions and stores no match.

**Independent test**: `cargo test -p musaic-app --test ops_editions` and `cargo test -p musaic-api --test editions_http`.

### Failing tests first

- [X] T008 [P] [US4] `rust/crates/musaic-net/tests/editions_browse.rs` (new): the request of N7 (limit, offset, `inc`) and its replay key; `browse_request`'s key unchanged; the release art address is built only from an MBID (N10).
- [X] T009 [US4] `rust/crates/musaic-services/tests/editions_lookup.rs` (new; stub of T004): with a stored match, one group browsed and no search; without one, a search and the best three groups; short pages are followed to `release-count`, at most 100, `truncated` with shown and total (N7); blocked groups skipped, also a blocked stored one (N8); a hint per N6; a failing later page and a failing first page (N9); an empty catalog answer is a success; art for at most 12 editions, 404 `None`, failure `Unknown` with its reason, an unsafe redirect refused; the stored match (`get_album_mb_anchor`) and every table unchanged; no event published.
- [X] T010 [US4] `rust/crates/musaic-app/tests/ops_editions.rs` (new; helpers in `rust/crates/musaic-app/tests/common/mod.rs`): `held` with nothing held is an empty list, revision 0, and zero requests on the counting transport; after `look_up` the editions are held and read again with no request; an unknown album is `NotFound`, no folder `NoLibrary`; offline is `Unavailable` and the held set stays; a Missing album: `held` readable, readings `CannotTell` (N20), `look_up` without a stored match `Conflict`; two lookups at once with one hint make one run, with two hints two, and a failed run frees the slot (N12); works while `common::hold_restore` holds the gate; no edition is owned, whatever is stored (N4); a waiting research proposal is reported as waiting, without its values.
- [X] T011 [US4] `rust/crates/musaic-app/tests/ops_editions.rs` with `.subscribers(true)`: the set moves on `AlbumRenamed`, goes on `AlbumDeleted`, on a restore and on a folder change; the 65th album evicts the least recently used; `revision` never repeats (N13); staged art replaces staged art and the byte bound holds (N14).
  - Note 2026-12-23: the eviction of the 65th album and the 100 MiB bound on staged images are tested on `HeldEditions` itself, in `rust/crates/musaic-services/tests/editions_lookup.rs`.
- [X] T012 [US4] `rust/crates/musaic-app/tests/ops_editions.rs`: `stage_cover` from bytes gives token, dimensions and type; not an image, too large, `http`, a private host and a redirect to one are refused with the reason and nothing held; offline address is `Unavailable`; bytes work offline; the album's folder is unchanged. `cover` serves a held release and a token, `NotFound` otherwise, with no request.
- [X] T013 [US1] `rust/crates/musaic-api/tests/editions_http.rs` (new; modelled on `lookup_outcome_http.rs` and `review_http.rs`): JSON shape of `held` and `look_up`; every error status of N21; Host, Origin and the launch cookie refuse as elsewhere; art answers carry `no-store`, `nosniff` and the sandbox policy of `routes/preview.rs`; multipart and `{"url": …}` on one route; a body over the limit is 413; a missing or misspelt field is 422.

### Implementation

- [X] T014 [P] [US4] `rust/crates/musaic-net/src/clients.rs`, `rust/crates/musaic-net/src/caa.rs`: the editions browse request and client call (N7), the release front address (N10). Sent through the paced transport like the rest.
- [X] T015 [US4] `rust/crates/musaic-services/src/editions.rs` (new) and `pub mod editions;` in `rust/crates/musaic-services/src/lib.rs`: `look_up(...)`, which is given no `AnchorStore` and no bus, so it can neither store nor publish; `HeldEditions` with the bounds, counter, rekey, clear, staged art and shared runs of N12 to N14; `disk_tracks` from `library_ops::panel_track_rows` and disc numbers from `musaic_scan::flacmeta`.
- [X] T016 [US1] `rust/crates/musaic-app/src/ops/editions.rs` (new), `rust/crates/musaic-app/src/ops/mod.rs` (`pub mod editions;`, one-line accessor, N26), `rust/crates/musaic-app/tests/ops_handle.rs`: `held`, `look_up`, `cover`, `stage_cover`. No guard, no event. Read the database under `db_gate`, and do not hold it across a request.
- [X] T017 [US4] `rust/crates/musaic-app/src/app.rs` (the held sets in `AppInner`; the subscriber of N13), `rust/crates/musaic-app/src/ops/database.rs` (clear on restore), and the folder change in `rust/crates/musaic-app/src/ops/library.rs` `set_library_dir`.
- [X] T018 [US1] `rust/crates/musaic-api/src/routes/editions.rs` and `rust/crates/musaic-api/src/render/editions.rs` (new), their `mod` lines, routes and `EXTRA_ROUTES` entries in `rust/crates/musaic-api/src/lib.rs` for `held`, `look_up`, `stage_cover`, `cover`. Share `image_response` (`routes/preview.rs`) and the multipart reader of `upload_cover` (`routes/apply.rs`) by moving each to one helper; their routes behave as before. The files obey `thin_handlers`.
- [X] T019 [US1] `rust/crates/musaic-api/tests/inventory.rs` (four entries, comment "Deliberate addition (spec 013)") and `docs/operations.md`: four rows of ten cells, `editions` in the group list, and the counts as they stand now: **118 / 50 / 114** (119 / 51 / 115 after T035).
- [X] T020 Checkpoint: `cargo test -p musaic-net`, `cargo test -p musaic-services --test editions_lookup`, `cargo test -p musaic-app --test ops_editions --test ops_all_groups --test ops_boundary --test ops_handle`, `cargo test -p musaic-api --test editions_http --test inventory --test operations_inventory --test thin_handlers --test browse_reads_only --test starlette_routing`, then fmt and clippy for the workspace. `git diff --stat rust/testdata/golden` is empty. Record in `specs/013-edition-compare-preview/evidence/checks.md`.

## Phase 4: Slice 3 - The change plan (US2, US3, US5; P1, P2)

**Goal**: one read says exactly what choosing an edition would change, and what depends on what.

**Independent test**: `cargo test -p musaic-services --test change_plan` and the preview cases of `ops_editions` and `editions_http`.

### Failing tests first

- [X] T021 [US2] `rust/crates/musaic-services/tests/change_plan.rs` (new; albums of T004): Night Drive with the reissue: every tag with each file's own old value, the new value, source and certainty; one `match` change for the catalog effect, saying that nothing records it now; `Overwrite` only where a value existed; files and sidecars per change (N23); the year by N5, no genre; white-space differences absent; an edition's unknown title or number proposes nothing; extra files excluded as `ExtraFileUntouched`, never removed; tracks not on disk are not changes.
- [ ] T022 [US2] `rust/crates/musaic-services/tests/change_plan.rs`: names (N16, N17, N35): a number change with its prefix rename is one change, `inseparable` with the reason, path before and after; without a numeric prefix, or with a pattern without a number, the tag alone; a target that exists (FLAC or not) is `RenameCollision` naming it, the rest of the plan stands; two files swapping numbers do not collide; two files taking one name do; case-only and accent-form-only are renames; an edition implying another folder name is excluded as `FolderRenameSeparate`.
  - Open (2026-12-24): everything but the case-only and accent-form-only cases, which have no test: the only renames a plan proposes replace a number prefix, so neither can arise.
- [X] T023 [US2] `rust/crates/musaic-services/tests/change_plan.rs`: groups and art: verified, conflict and excluded are disjoint and cover every change; a paired file whose title and duration both disagree is `ValueDisagrees`; art held, none, unknown and never asked for each give their row and leave the others (FR-019); replacing embedded art or `cover.jpg` is `Replacement`, other `cover.*` files are listed as removed, `folder.jpg` is not; a staged image is source `Collector` with its dimensions, a held one states none (N10); a waiting research proposal is excluded as `ResearchProposalWaiting` without its values.
- [X] T024 [US3] `rust/crates/musaic-services/tests/change_plan.rs`: dependencies: Tides with the match unticked: the edition's cover is in `removed` with the match as `needed`; with a staged cover it stays (N18); removal follows chains; unknown ids are ignored; ids are equal across derivations and differ between editions; `kinds` limits the plan and never grows it, a dependent of an unasked kind is `NotRequested`; two albums give two plans, each equal to its own derived alone (N19).
- [X] T025 [US5] `rust/crates/musaic-services/tests/change_plan.rs`: `derived_from` is stable over repeated reads and over ticks, and changes with a file's bytes, time, name, addition or removal, the row's tags, path, presence, stored match, held revision and file-name pattern (N24); a Missing album per N20; a folder that vanished without a scan is an error or an empty plan, never a plan of removals.
- [X] T026 [US2] `rust/crates/musaic-services/tests/change_plan.rs`: truth: on a copy of each album, apply the plan's verified tag, number and staged-cover changes through `apply_album_changes`, and compare every tag, name, sidecar and embedded picture on disk with what the plan said. This is the test that makes "exact" mean something.
- [X] T027 [US2] `rust/crates/musaic-app/tests/ops_editions.rs`: `preview` for a held release; `Gone` for one not held; `InvalidInput` for an unknown kind; `NotFound`; a Missing album; no request on the counting transport, also when art is unknown; works while the restore guard is held; publishes nothing.
- [X] T028 [US2] `rust/crates/musaic-api/tests/editions_http.rs`: the JSON of a plan (ids, groups, marks, reasons, effects, `requires`, `removed`, `derived_from`, `presence`); file names only, relative to the album's folder, and the folder's name, never an absolute path; statuses of N21; switching from the reissue to the original leaves no value of the reissue in the body (SC-003).
- [X] T029 [US2] `rust/crates/musaic-services/tests/agent_proposal_plan.rs` (new): **passes on today's code** before T030: characterization of `agent_proposal::plan` (N15): diff order, first file's "before", effects, digest for fixed files and times, the messages for a collision, an empty change, a missing cover candidate, a bad address and an unreadable file, and the rename diff with and without a folder title.

### Implementation

- [X] T030 [US2] `rust/crates/musaic-services/src/change_plan.rs` (new), `pub mod change_plan;` in `rust/crates/musaic-services/src/lib.rs`, `rust/crates/musaic-services/src/agent_proposal.rs`, `rust/crates/musaic-services/src/apply.rs` (`Numbering` to `pub(crate)`): first move only the read-only gathering out of `agent_proposal::plan` and call it from there. T029 and `cargo test -p musaic-app --test ops_agent --test agent_changes_roundtrip` pass with no change to their files before going on.
- [X] T031 [US2] `rust/crates/musaic-services/src/change_plan.rs`: the types of `data-model.md`; facts (rows, per-file tags, listed names, art, match, settings, held revision) and the pure fold for tags, the match, numbers with their rename, and collisions (N16, N17).
- [X] T032 [US2] `rust/crates/musaic-services/src/change_plan.rs`: covers, sidecar effects, exclusions, groups, sources and certainty (N10, N20, N23).
- [X] T033 [US3] `rust/crates/musaic-services/src/change_plan.rs`: stable ids, `requires`, `removed`, `kinds`, the digest and the list form (N18, N19, N24).
- [X] T034 [US2] `rust/crates/musaic-app/src/ops/editions.rs`: `preview`. `rust/crates/musaic-api/src/routes/editions.rs`, `rust/crates/musaic-api/src/render/editions.rs`, `rust/crates/musaic-api/src/lib.rs`: its route.
- [X] T035 [US2] `rust/crates/musaic-api/tests/inventory.rs` and `docs/operations.md`: the fifth entry and row, saying it is a read sent as a POST for its body; counts **119 / 51 / 115** (N25).
- [X] T036 Checkpoint: `cargo test -p musaic-services`, `cargo test -p musaic-app`, `cargo test -p musaic-api`, `cargo run -p musaic-cli -- catalog --check`, then fmt and clippy for the workspace. Record in `specs/013-edition-compare-preview/evidence/checks.md`, with the failures T002 already had.

## Phase 5: Slice 4 - The dialog (US1 to US5)

**Goal**: the collector answers "Which edition do you own?", sees the exact changes, and leaves with nothing changed.

**Independent test**: `npx vitest run src/components/EditionsDialog src/lib/editionPlan.test.ts src/lib/editionStale.test.ts`.

### Failing tests first

- [X] T037 [P] [US3] `frontend/src/lib/editionPlan.test.ts` (new): unticking takes every dependent along, through chains; ticking the prerequisite again leaves them unticked; ticking a dependent whose prerequisite is unticked is not possible; a new edition starts from its own ticks; the sentence names what went and what it needed (N29).
- [X] T038 [P] [US5] `frontend/src/lib/editionStale.test.ts` (new) and cases in `frontend/src/hooks/useLibraryEventsStream.test.tsx`: each event of N27 named for this album, for another album and for none; a rename followed; the stream's `open`; no refetch of `["album-editions", …]` or `["album-editions-preview", …]` from any event; one `EventSource`.
- [X] T039 [US1] `frontend/src/components/EditionsDialog/comparison.test.tsx` (new): US1-1 to US1-6: the heading; each attribute and gap; "Unknown" as a word, not a colour; each reading with its reason; indistinguishable editions said so; no edition marked owned when only the work is matched; nothing held offers lookup, help (only per N32) and "Skip"; opening makes one GET and nothing else; a Missing album; a multi-disc set links to its own decision; a waiting proposal is mentioned and linked; "showing 100 of N".
- [X] T040 [US2] `frontend/src/components/EditionsDialog/preview.test.tsx` (new): US2-1 to US2-7, US3-1 to US3-3: old, new, source and certainty; marks in words; three groups with headings; inseparable changes as one checkbox with the reason; collision and unavailable art on their rows; no value of the old edition on screen while the next loads (SC-003); one request per tick; Tides' cover leaves with its sentence and returns unticked (SC-004); no control named Apply, Save or Fix; nothing but GET and the group's POSTs is sent.
- [X] T041 [US4] `frontend/src/components/EditionsDialog/evidence.test.tsx` (new): Enter in the hint, blur, and Enter while composing text send nothing; "Look up editions" sends the hint once, and nothing while it runs; offline, refused and failed say so and keep the editions; leaving during a lookup keeps its answer; a file and an address become a candidate; a refused address shows the reason; assistant help says what is sent, sends only from its own button, and is absent without an assistant.
- [X] T042 [US5] `frontend/src/components/EditionsDialog/stale.test.tsx` (new): US5-1 to US5-3: stale says what to do and keeps the rows; "Refresh" keeps the edition when still held, else returns to the comparison with the reason; a tick's answer with another `derived_from` marks stale (N29); Missing offers no changes; a new lookup marks an open preview stale; derived, stale and failed are each announced once.
- [X] T043 [US1] `frontend/src/components/EditionsDialog/entry.test.tsx` (new), and cases in `frontend/src/pages/reviewRows.test.tsx` and `frontend/src/components/DetailSheet/LookupSection.test.tsx`: the action is in the opened Review row under D9's conditions and not on other rows; in the lookup section, absent for a Missing album with nothing held; the dialog survives its row leaving the list (N30); focus returns to the opener, or to the row's place; Escape, "Skip" and "Done" leave the album in Review and the counts unchanged; fixes, corrections and the existing lookup behave as before.

### Implementation

- [X] T044 [P] [US1] `frontend/src/lib/api.ts` and `frontend/src/lib/types.ts`: the five calls and the types of `contracts/editions.md`.
- [X] T045 [P] [US3] `frontend/src/lib/editionPlan.ts` (new): the selection and its closure over `requires`, pure.
- [X] T046 [P] [US1] `frontend/src/lib/editionWords.ts` (new) with `frontend/src/lib/editionWords.test.ts` first: the sentence for every reading, reason, unknown attribute, conflict, exclusion, mark, source and certainty; the type makes a missing code a compile error.
- [X] T047 [US5] `frontend/src/lib/editionStale.ts` (new) and `frontend/src/hooks/useLibraryEventsStream.ts`: the store of N28, events per N27.
- [X] T048 [US1] `frontend/src/hooks/useAlbumEditions.ts` (new): `["album-editions", id]` and `["album-editions-preview", id, release, unticked, kinds, art]` with sorted ids, both `staleTime: Infinity` and outside the invalidation map, each with a comment saying why; the lookup writes its answer with `setQueryData`, as `useAlbumLookup` does; placeholder rows only for the same release; the quiet re-check of N27. No `invalidateQueries`.
- [X] T049 [US1] `frontend/src/components/EditionsDialog/index.tsx` and `frontend/src/components/EditionsDialog/Comparison.tsx` (new): the Radix dialog as in `MultiDiscResolveDialog.tsx`, with `useReturnFocus`; the comparison as a real table with row and column headers that becomes a list at narrow width; its own scroll area reachable by keyboard; art through `fetchCoverPreview` (`lib/coverPreview.ts`) with a text for none and unknown; "Skip" and "Done".
- [X] T050 [US2] `frontend/src/components/EditionsDialog/Preview.tsx` and `frontend/src/components/EditionsDialog/ChangeRow.tsx` (new): the three groups, marks, paths before and after with the difference shown as `ChangedName.tsx` does, ticks, removed lines, and the sentence that nothing has been written and where to confirm changes.
- [X] T051 [US4] `frontend/src/components/EditionsDialog/Evidence.tsx` (new): hint, lookup, artwork from a file or address, assistant help (N32). `frontend/src/lib/actionEffects.ts` and its test: what a lookup of editions contacts, and that it saves no match.
- [X] T052 [US5] `frontend/src/components/EditionsDialog/index.tsx`: stale banner, "Refresh", following a rename, and one always-mounted polite live region for derived, stale and failed.
- [X] T053 [US1] `frontend/src/pages/Review.tsx`, `frontend/src/components/ReviewAlbumRow.tsx`, `frontend/src/components/DetailSheet/LookupSection.tsx`, `frontend/src/components/DetailSheet/index.tsx`: the entries and page-level mounting (N30, N31). `Escape` closes the dialog only, not the panel behind it.
- [X] T054 Checkpoint: `cd frontend && npm run lint && npm run typecheck && npm run typecheck:test && npm test && npm run build`; no test file outside T038 and T043 changed meaning. Record in `specs/013-edition-compare-preview/evidence/checks.md`.

## Phase 6: Slice 5 - Whole-feature evidence

**Goal**: the promises hold over a full session, in the real app, at size.

- [X] T055 [US2] `rust/crates/musaic-api/tests/editions_reads_only.rs` (new), and `tables()` in `rust/crates/musaic-api/tests/browse_reads_only.rs` extended to every table (N36; shared through `rust/crates/musaic-api/tests/common/mod.rs`): with subscribers on, an anchored and an unanchored album, a pending approval, a waiting research proposal and a stored key: open, look up with a hint, preview both editions with every combination of ticks, stage art from a file and an address, refused calls, offline calls, refresh, leave. Before and after: every library file, every table row by row, the keyring store, the outbox, approvals and delegated work are equal, and the bus carried no event. Then one real apply, to show the comparison would have caught a write.
- [X] T056 [P] `rust/crates/musaic-api/tests/editions_fixture.rs` (new, `#[ignore]`): writes Night Drive and Tides under `$MUSAIC_FIXTURE_DIR/library` and their answers, art and its redirects included, under `$MUSAIC_FIXTURE_DIR/replay` as `<replay_key>.json`; refuses a directory outside the system temp dir or one named `work`. It prints both paths.
- [X] T057 [P] `CLAUDE.md`: crate map rows of `musaic-resolve` (`compare.rs`), `musaic-services` (`change_plan.rs`, `editions.rs`) and `musaic-app` (`editions` in the ops list); rule 5: the two query keys outside the invalidation map and why, beside `["album-lookup", id]`, and `lib/editionStale.ts`; rule 2: the preview route in its list. `docs/operations.md`: read it through once more against the code.
- [X] T058 [P] `CHANGELOG.md`, Unreleased, Added: comparing editions and previewing exact changes, in a collector's words, and that nothing is written.
- [X] T059 [P] `scripts/mac-checks/50-spec-013-edition-preview.sh` (new), in the style of `40-spec-011-one-review-decision.sh` (skipped without this spec's `quickstart.md`; `USE_APP=1`; `manual` checks; `stop_app`): VoiceOver reads the comparison's headers and says derived, stale and failed once; Tab and Option+Tab reach every control with keyboard navigation off and on; an input method's Enter in the hint sends nothing; a cover dropped and pasted; enlarged text at 720 × 480 and 1280 × 860; Escape closes only the dialog. The app runs offline there: say which checks need editions held, and how to serve the fixture of T056. `scripts/validate_on_mac.sh --list` shows them.
- [X] T060 Real app, per `quickstart.md`: `W="$(mktemp -d)"`, the fixture of T056, `cargo run -p musaic-api -- --config-dir "$W/config" --verification-memory-secrets --network replay --replay-dir "$W/replay" --net-log "$W/net"`. Steps 1 to 7 at 1280 × 860: `$W/net` has no new line after opening, one lookup's lines after one press; the library and every table equal their copies of before step 2, apart from what the scan and the tag change of step 6 wrote. Stop the server you started. Record in `specs/013-edition-compare-preview/evidence/checks.md`.
- [X] T061 Real app, steps 2 to 5 by keyboard only at 720 × 480 and at 1280 × 860 with enlarged text (200%), with a 60-track edition and very long titles: focus is always visible, nothing is cut off or out of reach, no sideways page scroll. Also a tag changed by another route marks the preview stale within two seconds and does not replace it (SC-007). Screenshots of generated data only, in `specs/013-edition-compare-preview/evidence/`.
- [X] T062 SC-009: generate the 10,000-album collection (`scripts/bench/README.md`, step 1, under `work/`), scan it with a release build of `musaic-api` on a scratch config dir, and add one fixture album of 12 and one of 60 tracks. Time the press to the shown preview, and the request alone, 20 times each with no art to fetch; median and slowest in `specs/013-edition-compare-preview/evidence/checks.md` with the machine. Under one second for one album; if not, find the cause before the checkpoint. No timing threshold goes into a test. Remove the collection afterwards.
- [X] T063 [P] `gh issue create --repo get2knowio/musaic` for "Remember the edition a collector chose, so later matching does not replace it": today a stored release is always the app's best fit, and a refresh may replace it (N4). Search for an existing issue first; the text obeys the public-text rule. T067 records the issue numbers. Filed as #445.
- [X] T064 [P] The same for "Keep looked-up editions after a restart": held in memory only; wanted if asking again proves tiresome. Filed as #446.
- [X] T065 [P] The same for "Corrections panel guesses file names with a fixed two-digit prefix": `CorrectionsDiff` should show the names of the change plan, which follow the configured pattern. Filed as #447.
- [X] T066 [P] The same for "A dry run of apply downloads the cover": `apply_album_changes` with `dry_run` fetches the image it will not write. Filed as #448.
- [X] T067 Final gate: the full gate of T002 again; the desktop boot test (`cargo test -p musaic-desktop --test boot -- --ignored --nocapture`) where a display is available; the failures equal T002's list. `git status` shows no manifest, library, `work/` or `target` file; the diff obeys the public-text rule; every FR and SC of the tables below has its evidence named in `specs/013-edition-compare-preview/evidence/checks.md`, with the issue numbers of T063 to T066, and what was not run is listed there.

## Dependencies

- Phase 1 before everything. Phases run in order: slice 2 needs `compare.rs`; slice 3 needs held editions; slice 4 needs all routes; slice 5 needs the dialog. T004 is used by T009 to T013, T021 to T028, T055 and T056.
- T029 before T030; T030 before T031 to T033, which share a file and run in order.
- T017 after T015 and T016. T019 and T035 with their routes, or `operations_inventory` fails.
- T047 before T048; T049 before T050 to T053. T063 to T066 can be done at any time after T001.

| Story | Tests | Implementation | Usable after |
|---|---|---|---|
| US1 Which edition (P1) | T003, T005, T010, T013, T039, T043 | T006, T015, T016, T018, T048, T049, T053 | T054 |
| US2 Exact changes (P1) | T021 to T023, T026 to T029, T040, T055 | T030 to T032, T034, T050 | T054 |
| US3 Dependencies (P1) | T024, T037, T040 | T033, T045, T050 | T054 |
| US4 Own evidence (P2) | T008 to T012, T041 | T014, T015, T017, T051 | T054 |
| US5 Staleness (P2) | T025, T038, T042 | T033, T047, T052 | T054 |

US1 needs US4's lookup in the backend, since nothing else fills the held set. US2 needs US1's edition choice. US3 and US5 extend US2.

## Parallel examples

- Slice 1: T003 beside T004.
- Slice 2: T008 beside T009; T014 beside the tests of T010 to T012.
- Slice 4: T037 beside T038; then T044, T045 and T046 together.
- Slice 5: T056, T057, T058, T059 together; T063 to T066 together.

## Implementation strategy

The smallest useful cut is slices 1 and 2 with the comparison half of slice 4 (T037 to T039 and T041 without their preview cases, T044, T046 to T049, T051, T053): a collector can tell which edition they own. The preview is the second cut. Merge neither without T055 for the operations it has. Commit at each checkpoint, never between a failing test and its implementation.

## Requirement coverage

| Requirement | Tests | Implementation |
|---|---|---|
| FR-001 | T013, T039 | T016, T018, T049 |
| FR-002 | T003, T039 | T006, T049 |
| FR-003 | T003, T005, T039 | T006, T046 |
| FR-004 | T003, T039 | T006, T046 |
| FR-005 | T010, T039 | T016, T049 |
| FR-006 | T039, T041, T043 | T049, T051 |
| FR-007 | T010, T039, T055 | T016, T048 |
| FR-008 | T009, T041, T055 | T015, T051 |
| FR-009 | T041 | T051 |
| FR-010 | T012, T013, T041 | T015, T016, T051 |
| FR-011 | T008 to T010, T041 | T014, T015 |
| FR-012 | T041, T055 | T051 |
| FR-013 | T021 to T023, T026, T028 | T031, T032, T050 |
| FR-014 | T021, T040 | T031, T032, T050 |
| FR-015 | T021 to T023, T040 | T031, T032, T050 |
| FR-016 | T022, T040 | T031, T050 |
| FR-017 | T023, T040 | T032, T050 |
| FR-018 | T022 | T031 |
| FR-019 | T023, T027, T040 | T032 |
| FR-020 | T027, T055 | T015, T016, T034 |
| FR-021 | T040, T043 | T050, T053 |
| FR-022 | T024 | T033 |
| FR-023 | T028, T040 | T033, T048 |
| FR-024 | T024, T037, T040 | T033, T045 |
| FR-025 | T037, T040 | T045 |
| FR-026 | T024 | T033 |
| FR-027 | T025, T038, T042 | T033, T047, T052 |
| FR-028 | T042 | T052 |
| FR-029 | T025, T027, T042 | T032, T034 |
| FR-030 | T010, T023, T039 | T032, T049 |
| FR-031 | T042, T043, T060, T061 | T049, T052 |

| Criterion | Evidence |
|---|---|
| SC-001 | T003, T039, T060 |
| SC-002 | T055, T060 |
| SC-003 | T028, T040 |
| SC-004 | T024, T037, T040 |
| SC-005 | T022, T023, T040 |
| SC-006 | T010, T039, T041, T060 |
| SC-007 | T038, T042, T061 |
| SC-008 | T043, T061 |
| SC-009 | T062 |
