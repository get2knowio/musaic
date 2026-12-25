# Evidence

## Baseline (T001), 2026-12-25, commit d153c49

The branch holds `main` and the spec 017 branch (merged; not yet on `main`), so no
merge was needed. Linux, running as root.

- `cargo test -p <crate> --locked`, one crate at a time: every crate passes, 2398 passed,
  0 failed, 12 ignored.
- Skipped on purpose, because they fail or hang as root before this feature (file modes
  do not stop root): `a_failing_rotation_keeps_logging_to_the_file`,
  `an_unwritable_config_dir_leaves_the_console_and_never_fails`,
  `bpm_all_readonly_still_publishes`, `bpm_readonly_file`,
  `cover_sidecar_write_failure_logs`, `failed_rename_batch_logs_error`,
  `failed_staging_is_logged`, `failure_after_dir_rename_reports_the_rename`,
  `source_that_cannot_be_removed_leaves_no_copy`, `http_bpm_all_readonly`,
  `http_bpm_readonly_file`, `one_file_fails`, `one_file_fails_grows`,
  `read_only_file_and_directory_combinations`, `rg_readonly_file_counted_once`,
  `sidecar_write_failure_is_logged`, `trash_keeps_the_source_when_no_name_can_be_claimed`,
  `unwritable_config_dir_exits_1` (hangs).
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `catalog --check`: clean.
- Frontend: lint, both type checks, 1601 tests in 125 files, build: clean.

## Phase 2 checkpoint (T021), 2026-12-25

- `cargo test -p <crate> --locked`, one crate at a time, same skips: 2432 passed, 0
  failed (34 more than the baseline).
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `cargo run -p musaic-cli -- catalog --check`: clean.
- Goldens: none changed. Frontend: not touched.
- `musaic-store-bench` compares catalogs by content, and a saved scan's record has a
  random id: `canonical.rs` now leaves that id out, as it does the library epoch.

## Phase 3 checkpoint (T035), 2026-12-25

- `cargo test -p <crate> --locked`, one crate at a time, same skips: 2444 passed, 0
  failed (46 more than the baseline).
- Named for this checkpoint, all passing: `ops_boundary`, `ops_all_groups` (musaic-app),
  `thin_handlers`, `operations_inventory`, `stream_equivalence` (musaic-api).
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `cargo run -p musaic-cli -- catalog --check`: clean.
- Golden files: none changed. Three tests that replay recordings (`golden_scan`,
  `golden_cases`, `capture_replay`) check the new `scan_id`, `new_count` and
  `changed_count` and leave them out of the comparison, each saying why.
  `scan_cancel` and `stream_equivalence` needed no change.
- Frontend: not touched. Not run in the desktop app (a later slice has the UI).

## Phase 4 checkpoint (T047), 2026-12-25

- Failing first: the nine new cases of `review-filter-cases.json` in both `ops_review`
  and `reviewScope.test.ts`; the new batch and research tests (app and HTTP); the new
  `reviewScope` and `reviewLinks` cases. T037's two tests
  (`an_old_scope_never_grows`, `a_change_of_folder_...`) passed at once: the behaviour
  came with the record (slices 1 and 2); they were seen to fail by breaking it
  (see "Tests seen to fail").
- Rust, one crate at a time, same skips: 2451 passed, 0 failed, 16 ignored.
- `fmt`, `clippy -D warnings`, `catalog --check`: clean. Frontend: lint, both type
  checks, 1619 tests in 125 files, build: clean.

## Phase 5 checkpoint (T059), 2026-12-25

- Frontend: lint (no errors), both type checks, 1657 tests in 126 files, build: clean.
- The real-app pass below then found two faults in the status, fixed test first: the
  button was numbered by the albums new in the scan instead of those that need review,
  and Dismiss on "Nothing new or changed in the last scan. …" dismissed only the empty
  scan, so the status came back after a reload.

## The real app (T064), 2026-12-25

The release server with the built UI (not the desktop shell), `--network offline`,
memory secrets, on a copy of the generated library: a first scan; two folders moved out
and scanned Missing; then back, with three new albums (tones generated with ffmpeg, one
without a cover), a genre edited in one album, and a scan. Offline every new album is
"unidentified", so the three were marked identified in the scratch database, as a lookup
would have, before the checks were run. Driven with Playwright by keyboard at 720 × 480
and 1280 × 860, with the root font at 100% and 200%.

- "3 new albums · at least 1 needs review · 1 changed · 2 folders returned". "Review 1
  new album" lists one album (the one without a cover); the limited view offers no
  whole-library action; the navigation shows the total (16); "Show everything" lists it.
- No sideways scroll. All four actions of the status and the first row of the limited
  view are on screen when focused, also at 720 × 480 and 200%, where the status wraps and
  the header takes much of the window (see issue 475).
- Opening the album and "Back to New in the scan of …" returns to the limited view.
  Research all and the batch preview name the scan.
- A second scan with a new album: the first scan's link still lists its one album, and
  Activity lists both. A restart: the startup scan finds nothing and the status still
  shows the last scan that found something (N1). A restore and a change of library
  folder: no status, the old link lists nothing and offers "Reset filters".
- A scan of the 10,000-album collection cancelled after about 1,400 folders: no record,
  no summary.
- A forced Rescan of the unchanged library: nothing new, changed, returned or missing.
- Opening the status and the limited view a second time left files (bytes and times),
  albums, findings, delegated work, batches, scan records and check runs identical.
  The first time, the difference was the app's own startup scan (one record, the reruns
  that follow it). The requests other than GET were that scan, the research preview and
  a batch preparation that was then discarded.

Not verified: the desktop shell and its packaged window; a screen reader (the
announcement is covered by component tests only); browser zoom (the root font size was
enlarged instead); macOS and Windows; a folder respelled by case on a case-insensitive
volume (on Linux it is another folder); the "final" count in the running app, since the
tag check needs the network (`ops_scan_records` covers it with the replay transport).

## 10,000 albums (T065), 2026-12-25

`gen_bench_library.py`, release build, offline. Intel Xeon 2.10 GHz (4 threads), 15 GB,
Linux, virtual disk.

| | first scan | unchanged rescan | +100 albums |
|---|---|---|---|
| Scan, from the log | 7.8 s | 4.7 s | 5.0 s |
| `GET /api/scan/summary` just after `done` | 0.21 s | 0.21 s | 0.004 s |
| Snapshot save, with the record (3 runs) | 0.62 s | 0.72 to 0.74 s | 0.73 to 0.76 s |
| Snapshot save, record left out | 0.58 s | 0.72 s | 0.72 to 0.74 s |

In a browser on 10,100 albums with 100 new: the status shows its link 1.6 s after the
Library page starts loading (the whole page, not timed from a scan's end); the limited
view opens 0.17 s after the link, and 0.48 s on a cold load. SC-005 holds.

The run found two costs, both fixed before these numbers: the check state was worked out
album by album over every run (now run by run), and the save forgot check inputs with one
table read per new album (now in chunks). The UI also no longer re-reads the summary
every few seconds for a first scan. The check state stayed "running" for the minutes
watched, while fingerprinting was still going.

## Issues filed (T066)

- #478: follow an album folder moved or renamed outside Musaic (N2).
- #479: notice edits the album row does not record (N3).

The app pass ran into nothing else without an issue already: #475 (enlarged text) and
#436 (offline, the tag check never completes).

## Requirements and criteria

| | Shown by |
|---|---|
| FR-001, FR-002, FR-005, FR-006, FR-007 | `musaic-db` `scan_commits` |
| FR-003 | `scan_commits`, `musaic-services` `scan_record` |
| FR-004 | `scan_record` (`an_adopted_folder_is_neither_new_nor_changed`); case on a Mac: `spec-018-case` |
| FR-008 | `ops_scan_records`, `scan_records_http`, `scanStatus.test.ts`, `ScanStatus.test.tsx` |
| FR-009, FR-010, FR-012 | `scanStatus.test.ts`, `ScanStatus.test.tsx`, `reviewNewAlbums.test.tsx` |
| FR-011 | `ops_scan_records`, `ScanStatus.test.tsx` |
| FR-013 to FR-017 | `reviewScope.test.ts`, `reviewNewAlbums.test.tsx`, `ops_batches`, `ops_research`, `batches_http`, `research_http`, `scan_acceptance` |
| FR-018 | `scan_acceptance`, `ops_scan_records`, the app pass |
| FR-019 | `scan_record` |
| FR-020 | `scan_commits`, `scan_record`, `useLibraryEventsStream.test.tsx` |
| FR-021 | `ops_scan_records`, `scan_records_http` |
| SC-001 to SC-004 | `scan_acceptance`; `scan_record` for SC-003; the app pass |
| SC-005 | the table above |
| SC-006 | component tests, the app pass; on a Mac: `scripts/mac-checks/95-spec-018-review-new-albums.sh` |

Only a Mac can confirm: the packaged window, VoiceOver, keyboard order with Keyboard
navigation off and on, and a respelling on a case-insensitive volume.

## Tests seen to fail

Before their code: the tests of phases 1 to 3 as `tasks.md` asks, the Phase 4 cases
above, the status, event-refresh, limited-view and Activity tests of Phase 5, and the two
faults the app pass found. By breaking the behaviour afterwards, then restoring it:

- `scan_record`: no albums listed; sanity check off; cancel ignored.
- `ops_scan_records`: no albums listed; every record treated as current; the scope
  taking every scan's albums; the summary's choice of record.
- The golden completion event without `scan_id`; a removed album returning as new
  without forgetting its check inputs; `scan_acceptance` with every record current.

Not seen failing: the batch-options test for a scan (`albumBatch.test.ts`), the Activity
test of a scan card's counts, and the assertion that a fingerprint written in the second
a duplicate run starts counts as covered (it records the behaviour).

## Final gate (T067), 2026-12-25

On the working tree as handed over (not yet committed), Linux as root, same skips.

- `cargo test -p <crate> --locked`, all 23 crates one at a time: 2454 passed, 0 failed,
  17 ignored. The desktop boot test under `xvfb-run`: 2 passed.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `cargo run -p musaic-cli -- catalog --check`: clean.
- Frontend: lint (no errors), both type checks, 1659 tests in 126 files, build: clean.
- Not run: the Windows and macOS CI jobs.
