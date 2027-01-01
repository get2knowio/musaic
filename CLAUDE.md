# CLAUDE.md

Guidance for Claude Code (claude.ai/code) and other coding agents working in this
repository. `AGENTS.md` points here.

## What this is

**Musaic** is a local-first desktop app for browsing and maintaining a personal FLAC
collection. A Rust workspace (`rust/`) holds the backend and a Tauri 2 desktop shell; the
React/TypeScript UI lives in `frontend/`. The SQLite database (`~/.musaic/library.db`) is
the same file format the earlier Python app used, migrated in place. The Python
implementation is preserved at the git tag `python-final`.

The desktop shell runs the HTTP API in-process on an ephemeral `127.0.0.1` port and points
its single webview at that origin, so the UI talks to the backend with ordinary `fetch`,
`EventSource` and `<img>` requests — there is no Tauri IPC.

## Layout

```
rust/                    Cargo workspace (members = crates/*)
rust/crates/             the crates below
rust/testdata/           public test data (goldens, databases, synthetic-library generator)
rust/rust-toolchain.toml the pinned toolchain
frontend/                React + Vite + TypeScript + Tailwind v4 + TanStack Query
scripts/                 packaging and release helpers (package_macos.sh, desktop_notices.py)
scripts/bench/           the Library and store measurements on a generated 10,000-album collection (READMEs there)
docs/                    design notes (desktop.md: the shell, packaging, quitting, data locations)
```

### Crate map

| Crate | Role |
|---|---|
| `musaic-core` | Shared primitives: album ids (first 16 hex chars of the SHA-1 of the album's resolved path), config (`config.json`, config dir), the album-field accessors, Python-compatible string helpers the stored data depends on; the synced replacement of a small settings file (`replace.rs`, also used by `musaic-cli`) |
| `musaic-log` | Small logging facade for the lower crates; `musaic-app` installs the sink that writes `server.log` |
| `musaic-db` | Opens, creates and migrates the SQLite database (schema v32; a v16 file from the Python app is backed up, then migrated; a v17+ file is first copied to a snapshot at startup, `musaic-services/src/startup.rs`; v24 folds the old job table into the delegated-work store, keeping each old job as a `research_history` row; v25 marks a match the collector approved, `albums.mb_anchor_chosen`; v26 adds what each album's last lookup found (`local_attempts.rs`), a batch's origin and the digest a request was made from; v27 adds when a pairing last listened, `last_listened_at`; v28 adds what each committed scan found, `scan_commits.rs`, and which albums a check run could not look at; v29 adds where a scan was started from, what each scan with new albums still owes research or why nothing was sent, `scan_dispatches.rs`, a batch's scan and the digest a question was asked from; v30 adds who confirmed an album's release, `release_confirmations.rs`, and the automation rule's runs and each album's decision, `automation_runs.rs`; v31 adds the cover rule's runs and each listed album, `cover_runs.rs`; v32 adds the waiting reason `checks_running` to `scan_dispatches`); the albums "Research all" reads (`research_scope.rs`); all SQL for albums, findings, check inputs, fingerprints, tags, backups and snapshots, delegated work and its batches (`delegated_work.rs`, `work_batches`), the one consistent read behind Review (`review.rs`), and for folding the rows of a multi-disc set into one (`merge.rs`) |
| `musaic-secrets` | API keys in the OS keyring (`keyring` crate), the one-time move of keys out of the settings table, the in-memory test store |
| `musaic-scan` | Library scanner: finds album folders, parses `Artist - Album [FLAC]` names, reads FLAC metadata into album rows |
| `musaic-tags` | FLAC mutation primitives: Vorbis comment writes, cover embed, `cover.jpg` sidecar, the per-file apply steps; adding a front picture to a track that has none without rewriting anything else (`add_picture.rs`) and the raw bytes before a track's audio (`lead.rs`); how a new file takes the place of a track, a cover file or the track-tag file, and how one takes a free name (`replace.rs`, also used by `musaic-fsops`) |
| `musaic-fsops` | File moves that are not tag writes: filename/directory templates, rename plans and their execution, trash (`fsutil.rs` copies to another volume), multi-disc set detection and the conversion plan (`multi_disc.rs`), the per-conversion record under `<config dir>/conversions/` (`conversion_log.rs`) |
| `musaic-dsp` | Chromaprint fingerprints, duplicate-track clustering, ReplayGain (BS.1770) |
| `musaic-bpm` | Tempo (BPM) detection |
| `musaic-net` | Outbound HTTP: MusicBrainz, AcoustID and Cover Art Archive clients, pacing and retry, the public-HTTPS rule for cover downloads, replay transport for tests |
| `musaic-resolve` | The metadata resolver rules as pure functions: AcoustID vote, name search acceptance, tracklist alignment, similarity; the comparison of held editions with the files on disk (`compare.rs`) |
| `musaic-events` | In-process event bus, the post-scan / bulk-run guard flags, the subscriber catalog, the SSE relay core |
| `musaic-checks` | Health-check framework: `Check` trait, registry of the eight checks, findings runner, post-scan reruns, the inputs digest each completed run records (`inputs.rs`) |
| `musaic-services` | Synchronous services: the album apply pipeline, library scan, fingerprinting and its pool, the background check sweep, analysis (BPM / ReplayGain), check fixes, library operations, the multi-disc conversion (`multi_disc_convert.rs`; a set kept in several folders: `multi_disc_gather.rs`); the editions looked up this run, held in memory only (`editions.rs`), and the read-only plan of what approving would change, from each source (`change_plan.rs`); whether the checks have finished for what a scan found (`scan_checks.rs`, derived from the recorded runs); whether research after scans was agreed to and still holds, a file in the config dir (`research_consent.rs`); the automation rule (spec 020): what it is and what one album comes to (`automation_rule.rs`), its own complete listing (`automation_listing.rs`) and the consent file (`automation_consent.rs`); the cover rule (spec 021): what it is (`cover_rule.rs`), its consent file (`cover_consent.rs`), which albums qualify (`cover_eligibility.rs`), the verified images (`cover_images.rs`), writing and restoring one album (`cover_write.rs`, `cover_sidecar.rs`), the run records that keep what a restore needs (`cover_record.rs`) and the free space of a volume (`free_space.rs`); the record of each lookup attempt (`attempt.rs`) and what of an album an assistant would be asked (`research_classify.rs`); the one approved write of an album: the approval's digests (`approval.rs`), the exact write list (`album_write.rs`), the save and its recovery (`album_save.rs`) and its record (`album_save_record.rs`); a reviewed batch of such saves: who is in it, its totals and their digest (`batch_plan.rs`), the run that saves one album at a time through the single-album save (`batch_run.rs`) and its record (`batch_record.rs`) |
| `musaic-ai` | Deterministic resolver synthesis and the old job's wire shape (`job_to_py`). There is no built-in model, worker or queue: what the resolver cannot settle becomes a research request in `musaic-db::delegated_work`, which an assistant the user added claims over MCP |
| `musaic-app` | The application object without HTTP: builder, startup and shutdown, bus wiring, the research requests' host (`desktop_research.rs`: enqueue, review groups, the rename re-derivation), the research after a scan (`research_after_scan.rs` and `research_after_scan/dispatch.rs`: one thread that looks a scan's new albums up and queues what stays unsettled), process log; the automation rule's consent lock and its runner on the dispatcher's thread (`automation.rs`, `automation/run.rs`); the cover rule's consent lock, list preparation on the dispatcher's thread, the thread that writes an approved list, restore and reading back an interrupted one (`covers.rs`, `covers/`); approved saves, reviewed batches (prepared ones are held in memory only) and the preview of editions (`ops/album_saves.rs`, `ops/batches.rs`, `ops/editions.rs`); the Claude Desktop connection (`agent/claude_desktop.rs`: readiness report, MCP bundle, private temporary file; `agent/skill_archive.rs`: the skill zip); and the **operations surface**, `musaic_app::ops` (one module per group: system, library, scan, settings, database, tags, analyze, apply, checks, fixes, jobs, review, editions, research, automation, cover_rule, album_saves, batches, agent), where every user-visible action lives with its guard, validation order, events and follow-up notifications (`docs/operations.md`) |
| `musaic-api` | The HTTP face on axum, an adapter over `musaic_app::ops`: every `/api` route parses its request (`lax`), calls one operation and renders the result (`render/`) and the `OpError` status; also SSE framing, Host/Origin check, launch-cookie gate; and a standalone server binary (`musaic-api`) used for UI development |
| `musaic-commands` | The agent tool contract, a leaf crate (no db, app, axum or tokio): Claude Desktop's configuration file location, whose `musaic` entry it holds and where its extension is unpacked (`claude_desktop.rs`, shared by the CLI and the app); the 23 typed tools and their schemas, permission kinds and `decide`, error codes, the pairing proofs, the descriptor, the Events catalog and wire types (`events.rs`), the embedded work-delegation skill bundle (`skill.rs`; files under `skills/musaic-work-delegation/`), and the generated catalogs (`docs/agent-tools.{json,md}`, `docs/agent-events.{json,md}`) |
| `musaic-mcp` | The MCP adapter over the registry, on `rmcp` (pinned `=3.17.1`): stdio, both the 2026-07-28 and 2025-11-25 profiles; Skills, Resources, the prompt and Events (`events/*` as custom requests, `events/stream` as notifications) |
| `musaic-cli` | The bundled `musaic-cli`: the stdio MCP server, `call`, `doctor`, `setup`/`uninstall` (and `--skill`), `catalog --check`. It must not link `musaic-db`, `rusqlite`, `musaic-app` or `musaic-api` (`tests/no_db_owner.rs`) |
| `musaic-desktop` | The Tauri 2 shell: single-instance lock, loopback server, navigation lock, native dialogs, reveal in file manager, the Claude Desktop hand-off (`POST /__musaic/connect/claude-desktop`: opens one generated file), window state, quit handling |
| `musaic-testdata` | Dev-only: locates public test data and the optional private test data |
| `musaic-store-bench` | Dev-only: measures the catalog store on a generated catalog (`scripts/bench/store/README.md`); nothing the app ships depends on it. The redb prototype once measured beside SQLite is not in the tree: that README names the commit that holds it |

## Commands

All Rust commands run from `rust/`. `rustup` picks up `rust-toolchain.toml` (Rust
**1.99.1**, with `rustfmt` and `clippy`); `rust-version` in `Cargo.toml` says 1.99 — keep
the two in step. The workspace forbids `unsafe` code.

The desktop crate's build script copies `frontend/dist/` into the build, so **build the UI
once before any `cargo build` / `cargo test` of the whole workspace**:

```bash
(cd frontend && npm ci && npm run build)
```

### Rust

```bash
cd rust
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check            # cargo fmt --all to fix
```

Tests that need the synthetic audio library fail with the command that generates it (see
Tests below). Linux also needs the WebKitGTK development packages listed in the README.

### Frontend

```bash
cd frontend
npm ci
npm run lint
npm run typecheck          # app sources
npm run typecheck:test     # the *.test.ts(x) files (tsconfig.vitest.json)
npm test                   # vitest (jsdom)
npm run build              # → frontend/dist
```

### Running

```bash
# the desktop app on a scratch config dir, keys in memory, no network
cd rust
cargo run -p musaic-desktop -- --config-dir "$(mktemp -d)/config" --dev-memory-secrets --network offline

# UI development with hot reload: the API server on :8765 + Vite on :5173 (proxies /api)
cargo run -p musaic-api -- --config-dir "$(mktemp -d)/config" --verification-memory-secrets --network offline
(cd frontend && npm run dev)
```

`--dev-memory-secrets` (desktop) and `--verification-memory-secrets` (server) keep keys in
memory and are refused unless the config dir is under the system temp dir or a directory
named `work`, so neither can be pointed at a real `~/.musaic`. Drop `--network offline` to
make live MusicBrainz / AcoustID / Cover Art Archive requests. `musaic-api --help` lists
every server flag.

Never point a development run at `~/.musaic` or at a real music library; use a copy.

### Measuring the store

`musaic-store-bench` times the catalog store on the 10,000-album collection, run by hand:
see `scripts/bench/store/README.md`. Nothing in CI runs it or generates that collection.

### Agent tool catalog

```bash
cd rust
cargo run -p musaic-cli -- catalog --check     # --write regenerates docs/agent-tools.{json,md}, docs/agent-events.{json,md}, the skill's generated references and its lock
```

CI runs the check; change a tool, an event or a skill file, regenerate, commit the files. A change to any served skill byte needs a new `metadata.version` in `SKILL.md` before `--write` updates `skill.lock.json`.

### Packaging

```bash
cargo install tauri-cli --version 2.12.4 --locked
cargo install cargo-about --version 0.9.3 --locked --features cli
scripts/package_macos.sh       # unsigned Musaic.app + .dmg under rust/target/release/bundle/
```

The script builds the UI, writes `rust/target/desktop-notices/NOTICES.txt`
(`scripts/desktop_notices.py`, via cargo-about; it fails on a licence text that names a
template's `<year> <owner>` instead of the holder; tests: `python3 scripts/test_desktop_notices.py`,
run by the bundle workflows), then runs
`cargo tauri build --bundles app,dmg --config tauri.bundle.conf.json` in
`rust/crates/musaic-desktop/`. `.github/workflows/release.yml` does the same per platform
(AppImage + deb on Linux, NSIS on Windows), after running the Rust tests (`rust-tests.yml`) on each
platform it builds. It also builds an unsigned Windows installer (NSIS, since MSI rejects
pre-release versions) from the release after v0.2.0-rc.1; the Windows tests are required in
CI and gate that build like the others.
Signing, notarisation and an updater are not configured.

The desktop's hidden-window boot test is `#[ignore]`d; run it after building the UI:

```bash
cargo test -p musaic-desktop --test boot -- --ignored --nocapture
```

### Checks that need a Mac

`scripts/validate_on_mac.sh` runs, at a Mac, what CI could not: the macOS CI steps (for
when that job got no runner) and manual checks of the desktop app (packaged window,
VoiceOver, input methods, keyboard). Each check is a line in `scripts/mac-checks/*.sh`
(`auto`, `manual`); a change that leaves something verifiable only on a Mac adds its
checks there, in a file named for the spec. `--list` shows them without running any.
`MUSAIC_CHECK_LIBRARY` names another generated folder for the app checks to copy (default:
the synthetic library).

## Tests and test data

- Unit tests live in `src/` modules; integration tests in `rust/crates/<crate>/tests/`.
- Tests find data through the dev-only crate `musaic-testdata`:
  `musaic_testdata::public("golden/…")` for public data in `rust/testdata/`,
  `musaic_testdata::synthetic_library()` for the generated audio, and
  `musaic_testdata::require_private!(…)` for private data.
- **Public tier** (`rust/testdata/`): synthetic inputs and the results recorded for them.
  Runs from any clone; this is what CI runs. `rust/testdata/db/` holds fixture databases:
  `v16-empty.db`, `v16-synthetic-offline.db`, and `v20-jobs.db`, `v22-jobs.db`,
  `v23-jobs.db` (synthetic old job rows in every status and type, made by the ignored
  generator `musaic-db/tests/make_job_fixtures.rs`) and `v24-library.db` (written by a
  v24 build, for the v25 migration), `v25-research.db` (for the v26 migration), `v26-pairings.db` (for the v27 migration), `v27-scans.db` (for the v28 migration), `v28-research.db` (for the v29 migration), `v29-matches.db` (for the v30 migration), `v30-rules.db` (for the v31 migration) and `v31-dispatches.db` (for the v32 migration); see `rust/testdata/db/README.md`.
- **Private tier**: recorded third-party API answers and data derived from a real music
  library are not in this repository. Tests that need them look in
  `$MUSAIC_PRIVATE_TESTDATA` (or `../private-testdata` next to `rust/` when the variable
  is unset) and otherwise print `skipped: private test data not available (<test>)` and
  pass. Setting the variable to an empty value turns the fallback off.
- **The synthetic audio library** is generated, never committed. From `rust/`, with
  Python 3.10+ and `numpy`, `soundfile`, `mutagen`, `Pillow`:

  ```bash
  pip install numpy==2.5.4 soundfile==0.14.0 mutagen==1.48.1 Pillow==13.0.0   # in a venv
  python3 testdata/synthetic-library/gen_fixture_library.py
  ```

  It writes `rust/testdata/synthetic-library/library/` and rewrites
  `library.manifest.json` (every file's SHA-256 plus the tool versions used). With the
  tool versions the manifest records the output is byte-identical, so a regenerated
  manifest differs only in its timestamp (restore it with `git checkout`); CI pins those
  versions and warns when the library digest changes. Do not commit a manifest
  regenerated with other versions.
- Goldens under `rust/testdata/golden/` were recorded from the Python app. A deliberate
  behaviour change edits the golden in the same change and says why.
- Fixture databases are copied to a temp dir before they are opened; never open one in
  place.

## Architectural rules

These retire whole classes of bugs. Each names where it lives.

### 1. Publish events; never invoke the fan-out

A mutation publishes a typed event at the moment it happens; subscribers do the
cross-cutting work (post-scan check reruns, resolver memo invalidation, thumbnail drop,
the SSE relay). Callers never call those directly.

- Event types: `rust/crates/musaic-events/src/event.rs` (`AlbumTagsChanged`,
  `AlbumCoverChanged`, `AlbumRenamed`, `AlbumMbAnchorSet`, `TrackFingerprinted`,
  `AlbumDeleted`, `AlbumMarkedMissing`, `LibraryScanCompleted`, `BulkBatchCompleted`,
  `LibraryScanStopped`, `SettingsChanged`, `ChecksRerunFinished`, `AgentStateChanged`,
  `AlbumSaveChanged`, `AlbumBatchChanged`, `AutomationChanged`, `CoverRuleChanged`,
  `AlbumMatchRefreshed`, `CoverAttemptsChanged`). Only a scan that saved
  its snapshot publishes `LibraryScanCompleted` (post-scan reruns, fingerprint pool
  kick-off); an aborted, cancelled or failed scan publishes `LibraryScanStopped(reason)`
  and starts nothing.
- `LibraryScanCompleted` names the record the save wrote (`scan_id`, spec 018), so a
  completion reported twice is the same scan.
- `ChecksRerunFinished(checks, failed, album_ids)` reports that a batch of check runs has
  finished and its findings are written; references only (check ids, the ones whose run
  failed, the albums the batch was limited to, empty for the whole library or a long
  list). Published once per batch by `musaic-checks/src/rerun.rs` (`RerunReport`): the
  post-scan and rename reruns (`post_scan.rs`, so also a rerun replayed after a restore),
  one per background sweep pass (`check_sweep.rs`, also when the pass is cut short), and a
  user-started run (`check_ops::run_check_logged`). A bulk loop still yields one rerun and
  one event. A failed run is listed in `failed`; a batch where no run started publishes
  nothing. It is a report, never a trigger: no rerun subscriber is registered for it, and
  the catalog skips the check sweep wake and the findings notify for it, so it cannot
  loop (`musaic-events/tests/rerun_finished.rs`).
- `AlbumMatchRefreshed(album_id)` says that a lookup asked again about the match an album
  has and renewed its time or score, the release staying the same (`resolve_checked`,
  `musaic-services/src/sources.rs`). `AlbumMbAnchorSet` is published only for another match:
  it drops the memo, reruns checks and reloads lists. This one wakes the check sweep, whose
  recorded inputs cover that row, and does nothing else; the UI ignores it. A lookup made by
  a sweep pass is so followed by one more pass, answered from the memo.
- `CoverAttemptsChanged(ids)` says that what no-cover-art reads of research changed: a cover
  request ended or is asked again, or research (an old job's record too) was removed. It wakes
  the check sweep and does nothing else; the UI ignores it. `publish_pending` publishes it from
  the outbox (`OutboxRow::cover_attempts`, `musaic-db/src/delegated_work.rs`), beside
  `AgentStateChanged(work)`, which wakes no sweep: it comes with every claim, renewal and
  progress report, and a sweep pass that finds nothing to do still reads the whole library
  (about 0.15 s on 10,000 albums, `scripts/bench/store/README.md`). A new check input taken
  from research needs its changes marked there.
- `AlbumSaveChanged(save_id, album_id)` reports that an album save moved on (references
  only). Like `ChecksRerunFinished` it is a report: no rerun subscriber is registered for
  it, and the UI's relay carries it (family `saves`). What a save writes is published by
  the ordinary events (`AlbumTagsChanged`, `AlbumCoverChanged`, `AlbumRenamed`,
  `AlbumMbAnchorSet`). A save is the one writer of its album while it runs
  (`WorkGate::album_slot`; every other writer of that album is refused), writes exactly the
  list the collector approved (`musaic-services/src/album_write.rs`), and nothing before
  the approval's digests match what is on disk (`approval.rs`). It gives the place back in the
  same step that makes its end readable (`SaveStore::end`), before the event: the UI accounts
  for an unfinished save as soon as it reads of one.
- `AutomationChanged(run_id)` is the same kind of report for a run of the automation rule
  (spec 020): no rerun subscriber. A run is owed by the snapshot save, works one album at a
  time on the research dispatcher's thread, and confirms a release (`AlbumMbAnchorSet` with
  source `rule`, under `in_bulk_run`; one `BulkBatchCompleted` for what it confirmed,
  when it ends or has to wait) only under an active consent. One lock covers reading the
  consent and writing, and pause and every lapse take it (`musaic-app/src/automation.rs`). It writes no music file and contacts no assistant; research about a scan
  waits for the rule's run of it.
- `CoverRuleChanged(run_id)` is the same kind of report for the cover rule (spec 021): no
  rerun subscriber. A list is owed by the snapshot save or asked for, is prepared one album
  at a time on the research dispatcher's thread, and waits; the consent alone writes no
  library file. An album is left out of its list for good as `checks_unfinished` only once
  nothing can still bring a check to it: two reads, one `recheck` apart, find it behind while
  the work gate, the fingerprint pool, the bus's background subscribers and the sweep are at
  rest, with no sweep wake and no check run since (`at_rest`, `Reads`). A
  write that is never announced therefore costs an album its place, in a test too. The
  observation is `musaic-app/src/checks_rest.rs`, shared with the research dispatcher. Only an approval of the shown list (by its digest) starts a run, on a thread
  of its own, which takes the work guard per album and writes an album only if nothing the
  list showed has changed. Each written or restored album publishes `AlbumTagsChanged` and
  `AlbumCoverChanged` under `in_bulk_run`; a run publishes one `BulkBatchCompleted` for what
  it wrote, and so does a restore. A restore rebuilds only the files the run's write left
  unchanged, and needs no consent. A track renamed since is found by its exact recorded
  content among the plain files of the album's own folder (not what a crash left of a write,
  `is_save_temp`); two with that content are both
  left, and so is a renamed cover file. Pausing the rule or turning it off changes the consent
  file at once, also during a database restore, and never waits for one with the consent lock
  held; the waiting lists are ended once the file is there again, or at the next start
  (`covers::check` decides it from the lists and the file). Lock order, for whoever takes
  more than one: the work gate, the album slot and the database file's lock, the record edit
  lock, the consent lock (`musaic-app/src/covers.rs`). The automation rule is paused, resumed
  and turned off in the same way (`App::database_now`).
- Every connection to the library database is opened through `musaic_db::open_connection` or
  `Db::open`, never `Connection::open`: neither creates a file (only `Db::open_or_create`
  does), and both wait while a restore replaces its content (`musaic-db/src/file.rs`). The
  replacement first waits, at most 10 seconds, for every other open connection to
  close; meanwhile a thread that has a connection may open another, so
  the two never wait for each other. If one is still open then, the restore is refused on
  every platform (`RestoreError::InUse`, `Busy` with the reason `DatabaseInUse`) with nothing
  changed. Another program's connection is not counted: once ours
  are closed, the last one takes the live file out of WAL mode, which SQLite allows only to
  the sole user of a file, and after 2 seconds of being refused that the restore is refused in
  the same way (`take_alone` in `musaic-db/src/backup.rs`). A leftover WAL nobody holds is
  folded into the file by the same step. The exclusive lock that step takes is kept until the
  restored content is complete. Under it the live database is copied to
  `library.db.bak-<tag>`, whole and in rollback-journal mode, and the content is then written
  over it by SQLite, in one transaction. **The live file is never moved, and no other takes its
  name:** SQLite finds a journal by name, so a program with the old file open would use the
  restored database's WAL as its own. A program that opened the file and has not read it holds
  no lock and is not seen; it is told that the database is busy, and then reads the restored
  one. While the lock is held, nothing in the app opens the live file but through SQLite: on
  Unix, closing any other handle on it drops the lock. Not covered: a program that reads the
  file without SQLite's locks (a file copy, `immutable=1`) while the content is written, or a
  file system without working locks. So no connection is held over a network request without
  the work guard, unless a restore suspends its thread. An open's wait
  comes last in every lock order and can be made with any lock held: the replacing thread
  takes no lock while it lasts, and it ends before the restore does. A connection is not kept
  over a wait for `App::db_gate`, which is another matter: a restore holds it until its
  follow-up is done, which takes the consent locks, so it is never waited for with one of
  those held either.
- A restore pauses the fingerprint pool (`FingerprintPool::pause`, held by
  `musaic-services/src/db_admin.rs` `restore_with`), so a pass it cut short runs again however
  the restore ends. One that succeeded also asks for a pass (`after_restore` in
  `musaic-app/src/ops/database.rs`), since the restored database can lack fingerprints the
  replaced one had. It starts once the file lock is released, on a connection of its own.
- `ScanResearchChanged(scan_id)` is the same kind of report for the research after a scan
  (spec 019): no rerun subscriber, and the dispatcher does not subscribe to it. The
  dispatcher (`musaic-app/src/research_after_scan/dispatch.rs`) is woken by other events,
  and a wake only says "look again": what it does is decided from stored state alone
  (`scan_dispatches`, the consent file, the checks recorded for the scan), never from which
  event woke it, so a lost or repeated event changes nothing. Its lookups run under
  `in_bulk_run`, and each round of them that changed an album ends in one
  `BulkBatchCompleted`, on every way out and before anything waits for the rerun it starts;
  after a crash the sweep of the next start does that work. It asks only once no check is
  behind on the scan's albums, by the recorded inputs. One that is behind is waited for,
  shown as `checks_running`, unless `checks_rest.rs` finds that nothing can still bring
  the check to it. `checks_incomplete` is said of a check that failed or could not look at an
  album in the scan's recorded runs: only a retry ends that. That observation of the running app only delays: what is sent is decided
  from stored state. It writes no music file,
  approves nothing and contacts no assistant; offline it sends no request and waits.
- `AlbumBatchChanged(batch_id)` is the same kind of report for a reviewed batch: at its
  start, at its end and at most twice a second between, and when it is dismissed. Each
  member is an ordinary save, so it publishes what a save publishes. The run has its own
  thread, saves under `in_bulk_run` and publishes one `BulkBatchCompleted` at the end.
  Nothing is written before approval, and a batch writes files only through the single-album
  save, which checks each member again against what was frozen at preparation.
- Bus (priorities, background subscribers, isolation): `musaic-events/src/bus.rs`.
- The subscriber list: `musaic-events/src/catalog.rs` (`CATALOG`, `register_all`); the
  real side effects: `musaic-checks/src/post_scan.rs` and
  `musaic-services/src/gated_reruns.rs`; wired in `musaic-app/src/app.rs`.
- The background check sweep (`musaic-services/src/check_sweep.rs`) is one more
  subscriber (`_check_sweep_wake`): every event wakes it but the reports that change no
  check's input (`ChecksRerunFinished` and the others; `changes_check_inputs` in the catalog
  names the two that do, `AlbumMatchRefreshed` and `CoverAttemptsChanged`), and it reruns each check where
  the inputs digest recorded by its last completed run (`check_inputs`,
  `musaic-checks/src/inputs.rs`) no longer matches. It yields to scans, restores and
  any work holding the work gate, uses the background network path (offline it runs a network
  check only for the albums that check can judge without one, and leaves the others stale:
  `musaic-checks/src/offline.rs`), plans nothing while the library folder is absent, and writes only
  what a check run writes. A settings write publishes `SettingsChanged` (names only); the
  operation `settings.patch` (`musaic-app/src/ops/settings.rs`) does it, not the route.
- Recursion guard and bulk suppression: `musaic-events/src/context.rs`
  (`in_post_scan_rerun`, `in_bulk_run`). A bulk loop runs under `in_bulk_run` and
  publishes `BulkBatchCompleted` once at the end, for one library-wide rerun instead of N.
- Producers, for example: `musaic-services/src/apply.rs` (end of the apply pipeline),
  `scan.rs`, `fingerprint.rs`, `analyze.rs`, `library_ops.rs`, `check_fixes.rs`.

A merge of several album rows into one (rule 6) has no event of its own: it is
`AlbumRenamed(old, survivor)` per merged row, under `in_bulk_run`.

Delegated work, review decisions and durable agent operations commit an audit entry and a reference-only outbox event in the same transaction. The app publishes pending events after commit. The Review UI refreshes on the `work` and `approvals` event families (rule 5).
A lookup records its attempt (outcome, not values) with a digest of what it read, so the background sweep's writes include those rows.
**Research all** (`ops::research`) previews without writing and, once confirmed, queues one request per question, each in its own transaction, in one batch with origin `research_all`; it publishes like a Fix all batch (`AgentStateChanged(work)` every 128 requests and at the end). It applies nothing and contacts no one.
A bulk **Fix all** with research on (`ops::fixes::quick_fix_all`, `research=1`) makes one request per unsettled album, each in its own transaction like a single request, all with one `batch_id` (a `work_batches` row; `batchId` on the work summaries and on the work events); it defers publishing to every 128th request and the end of the run (`publish_pending` drains every outbox page, one `AgentStateChanged(work)` per page) and still publishes `BulkBatchCompleted` once.
Who may take research work is one rule, `musaic-app` `agent::assistants()`: readiness, the Research all preview, the work list's `waitingForAgent` and the claim all judge by it.
A revoke returns the pairing's held requests to the queue (or fails them when no attempt is left) in its own transaction. A claim or completion refused because the album's facts changed cancels that one request (`stale_context`); a Missing or unreadable album, an album an unfinished save or conversion holds, or a rename not yet re-derived, leaves it queued.
A queued request keeps a hash of its album's context, so a rename would leave it unclaimable: the subscriber `rederive_after_rename` (`musaic-app/src/desktop_research.rs`, registered from `app.rs`, on `AlbumRenamed`) re-derives the queued requests of the new album id. The rename path never calls it. A held one is left alone then and derived again once it is back in the queue (`expire` in `musaic-app/src/agent/delegation.rs`).
The same transaction writes a row of the retained event history (`delegation_events`, 7 days, `musaic-db/src/delegation_events.rs`) whenever a work item is new or its state changes; agents read it through `events/poll` and `events/stream` (`musaic-app/src/agent/events.rs`). The bus and the outbox only wake a parked poll: nothing derives history from them.

`AgentStateChanged(what, ids)` (families `pairings`, `approvals`, `activity`, `changes`, `work`, `operations`, `hosts`) reports that a pairing, an approval card, an agent's
activity or its change records (an undo) changed (references only), so the UI refreshes
Settings, Assistants and the Review inbox. The desktop's Undo of an agent change
(`musaic-app/src/agent/undo.rs`) renames back through the rename service and restores
through the apply pipeline (`apply::apply_restore`), so it publishes what any rename and
apply publish. Like `ChecksRerunFinished` it is a report: no rerun subscriber, no findings
notify and no sweep wake. A cover request that ended (failed, applied, discarded) is an input
of no-cover-art and is announced as `CoverAttemptsChanged` too. The inputs digest covers those
requests alone, so asking, claiming and answering make no check stale
(`musaic-checks/src/inputs.rs`).

New mutation → publish the right event. A direct call to the post-scan rerun outside the
subscriber wiring is a smell.

### 2. Findings store references; dialogs re-derive

A finding stores stable references (album id, sometimes file names). A Resolve dialog asks
a preview endpoint that re-derives the plan against current disk and database state, so it
never shows ghost rows.

- `GET /api/checks/filename-mismatch/findings/{id}/plan-preview` →
  `musaic-fsops/src/plan.rs` (`derive_plan`).
- `GET /api/checks/duplicate-tracks/findings/{id}/cluster-preview` →
  `musaic-checks/src/checks/duplicate_tracks.rs` (`derive_cluster`, `cluster_preview`).
- `GET /api/checks/multi-disc-layout/findings/{id}/conversion-preview` →
  `musaic-fsops/src/multi_disc.rs` (`derive_conversion`; the plan itself is the pure
  `plan_conversion`). Read-only: no conversion is built yet.
- Operations: `musaic-app/src/ops/checks.rs`; the HTTP routes over them: `musaic-api/src/routes/checks.rs`.
- `POST /api/albums/{id}/editions/preview` → `musaic-services/src/change_plan.rs` (`derive`):
  every value, path and collision is derived from the files, the album row and the held
  edition at the time of asking; nothing of a plan is stored or applied.

Use stored `detail` for labels only, never as the source of what to apply.

### 3. Path identity by same-file, never by string

"Are these the same file?" is answered by the filesystem (`same_file::is_same_file`, i.e.
same device + inode / file index), never by comparing path strings — case-insensitive
volumes and NFC/NFD spellings make equal files look different.
See `musaic-fsops/src/rename.rs` (`samefile`) and `musaic-tags/src/sidecar.rs`.

Album ids, by contrast, hash the resolved path string (symlinks followed, no case or
Unicode normalisation) (`musaic-core/src/album_id.rs`, `musaic-scan/src/listing.rs` `py_resolve`):
changing that orphans every user's database. On Windows the resolved path is the OS's
final path, as Python's `Path.resolve()` gives there (8.3 short names expanded, on-disk
case, no `\\?\` prefix: `musaic-core/src/config.rs` `windows_realpath`), so one folder
has one id however its path was typed.

An id, a stored path and a file row are derived from the spelling the filesystem
lists, which can differ from the one asked for (HFS+ stores names decomposed, NFD): code
that creates or moves a row reads the name back from the parent directory after the
rename and never records the requested one (`musaic-scan/src/listing.rs`
`listed_spelling`, used by `musaic-fsops/src/rename.rs` and `musaic-tags/src/apply.rs`).

### 4. One accessor per album-field cascade

The "album artist" and sort-key fallbacks are defined once:
`musaic-core/src/album_fields.rs` (`display_artist(…, include_dir_artist)`, `sort_key`)
and `frontend/src/lib/albumFields.ts` (`displayArtist`). Path-rendering callers pass
`include_dir_artist = true`, so a library with only `ARTIST` tags never loses the artist
token from a proposed folder name. The MusicBrainz search keeps its own order (folder
name first) on purpose.

### 5. SSE-driven cache invalidation in the UI

The backend relays every bus event to `GET /api/library-events/stream`
(`musaic-events/src/relay.rs`: priority 400, after every other subscriber; bounded
drop-oldest queue per connection; route in `musaic-api/src/routes/system.rs`). One
App-level hook, `frontend/src/hooks/useLibraryEventsStream.ts`, maps events to TanStack
Query invalidations for albums, tracks and resolution, and for findings and checks on
`ChecksRerunFinished`: the rerun a mutation triggers runs in the background, so the
mutation's own event reaches the UI before the findings are written, and findings are
refreshed only on the event published after them. `useChecksStream.ts`
(`/api/checks/stream`) stays for what the bus does not carry: a running check's state
(every run start and end), ignore / unignore, and the sweep's progress; its invalidation
of findings at the end of a run overlaps the bus path, so the bus handler reuses a
refetch already in flight (`cancelRefetch: false`). One thing no event refreshes is the
answer to an album lookup the user asked for (`GET /api/albums/{id}/resolution`, which
contacts MusicBrainz and stores the match): it is kept under `["album-lookup", id]`
(`frontend/src/hooks/useAlbumResolution.ts`), outside the invalidation map, because the
lookup's own `AlbumMbAnchorSet` would discard it and no event may start a lookup. For the
same reason of not moving things under the reader, the comparison of editions
(`["album-editions", id]`) and its preview (`["album-editions-preview", …]`,
`frontend/src/hooks/useAlbumEditions.ts`) are outside the map: events are passed to
`frontend/src/lib/editionStale.ts`, which marks the open comparison out of date, and only
"Refresh" asks again. `AgentStateChanged` of `pairings` and `hosts` refreshes `["agent","research-readiness"]`, which setup and every "Waiting for you to ask …" sentence read. `AlbumSaveChanged` refreshes `["album-saves"]`, the saves Activity
and the changes dialog show (`frontend/src/hooks/useAlbumSaves.ts`), and
`AlbumBatchChanged` refreshes `["album-batches"]` (`useAlbumBatches.ts`). The preview of a
batch is not in the query cache at all (`frontend/src/hooks/useBatch.ts`): no event may
move what is about to be approved. The preview of "Research all" (`["research-preview", …]`,
`frontend/src/hooks/useResearchPreview.ts`) is outside the map too: the collector's ticks are
against the list shown, and the confirmation is what says the library changed. The albums
selected in Review are held by id in `frontend/src/lib/reviewSelection.ts`; the event hook
only carries a rename to them. The dialog is `components/ResearchAllDialog`. Opening an
album reads only what is held (`…/resolution/stored`). The UI's only starter of a scan is
`frontend/src/lib/scanSession.ts`. Mutation
handlers in the UI do not call `invalidateQueries`. Caches kept fresh this way use
`staleTime: Infinity`; any other stale time in `frontend/src/hooks/` needs a comment
saying why.

Review, the navigation's number and the sentence after a scan read one answer, `["review"]`
(`GET /api/review`, operation `review.snapshot`): one row per album, group and permission
request, counted there and nowhere else (`frontend/src/hooks/useReviewSnapshot.ts`). Only
events refresh it (the key list is in `useLibraryEventsStream.ts`, through `refreshReview`):
many different events refresh it, and one arriving during an older read must cause a newer
one, so the running read finishes and one more follows. It is neither reused as the answer nor
cancelled: a fingerprinting run sends events faster than a large snapshot is read. An older
`revision` is ignored. `frontend/src/lib/refreshSteadily.ts` does this, for every list that
events can ask for faster than it is read: after a read that was not quick the next one
rests 2 to 8 seconds, and one read is owed however many events arrive.
The snapshot also says how many Present albums each check has not looked at because the app
is offline (`needsNetwork`; read from the recorded inputs, no digest computed). It is in no
count, and withholds the all-clear and "all matching". Whether the app is offline is fixed
when it starts, so no event is needed for that: a restart reopens the event stream.

The Library list itself draws only a window of its albums (rows and tiles,
`frontend/src/components/VirtualAlbums.tsx`; the arithmetic is `lib/virtualRange.ts` and
`lib/placeMarker.ts`). So an album is looked for in the results before the DOM: anything
that focuses or shows one goes through `components/DetailSheet/panelFocus.ts`
(`revealAlbum`, `focusAlbumEntry`), never a `querySelector` for its entry. Layout is read
only in `lib/listGeometry.ts`, and all entries of a view have one height (a line that may
be empty is still reserved). Review draws a window too (`frontend/src/hooks/useRowWindow.ts`):
closed rows have one height and the one opened row is measured.

Research after scans (spec 019) is `["research-after-scan"]`
(`frontend/src/hooks/useResearchAfterScan.ts`), refreshed by `ScanResearchChanged`,
`SettingsChanged`, `LibraryScanCompleted`, `BulkBatchCompleted` and `AgentStateChanged` of
`pairings`; `ScanResearchChanged` also refreshes the three keys of what the scans found.

The automation rule (spec 020) is `["automation"]` and `["automation-runs"]`, one run's
detail under the second (`frontend/src/hooks/useAutomation.ts`), refreshed by
`AutomationChanged`, `SettingsChanged`, scans, bulk runs, renames and removals, and the
runs also by `ChecksRerunFinished`. The activation preview and the list "Run now" asks to
have approved are outside the map: neither may move under the reader, and an approval the
server refuses because the list changed is read again and asked again.

The cover rule (spec 021) is `["cover-rule"]` and `["cover-runs"]`, one run's detail under
the second (`frontend/src/hooks/useCoverRule.ts`), refreshed by `CoverRuleChanged` (which
also refreshes the three scan keys below), `SettingsChanged`, scans and bulk runs, the runs
also by renames and removals. Its preview (`["cover-rule-preview"]`) and a list being read
for approval (`["cover-list", id, …]`) are outside the map, for the same reason.

What the scans found (spec 018) is three keys, `["scan-summary"]`, `["scan-records"]` and
`["scan-record-albums", id]` (`hooks/useScanRecords.ts`), refreshed by
`LibraryScanCompleted`, `BulkBatchCompleted`, `SettingsChanged`, work changes, renames,
removals and `ChecksRerunFinished`. The summary does not say how many new albums need
review: the UI counts the held `["review"]` answer against the scan's ids with the shared
matching rule (`lib/reviewScope.ts` `matchingAlbums`, `musaic-app/src/ops/review.rs`), so
the two cannot disagree on screen. A view limited to a scan (`/review?scan=`) lists nothing
until the ids are known, and nothing when the scan is gone (410 `scan_gone`). The status calls
that count final only after a Review read made since the checks ended
(`readReviewFromNow`), because the summary is refreshed before Review is.

### 6. Presence is data: scans observe, users decide

A scan never deletes an album row. An album whose folder is gone gets `missing_since`
set (`AlbumMarkedMissing`) and keeps its fingerprints, anchors and tags; a returning album
clears it (`AlbumTagsChanged` with field `missing_since`). A scan that would mark a large
share of the library Missing at once is aborted as untrustworthy (an unmounted drive).
A running scan can be cancelled (`POST /api/scan/cancel`; the app's shutdown does the
same); the snapshot save is the commit point, so an aborted or cancelled scan writes
nothing and nobody is marked Missing from a partial walk.

- `musaic-db/src/albums.rs`: `save_snapshot`, `mark_album_missing`, `delete_album`.
- What a scan found (new, changed, returned, missing) is recorded only by the snapshot
  save, in its transaction (`musaic-db/src/scan_commits.rs`), with, for a scan that lists
  new albums, whether it owes research or why not (`scan_dispatches.rs`, spec 019): an
  interrupted scan records
  nothing. With the rule active the same transaction writes the run it owes for the new
  albums (`automation_runs`), whatever research says; a record with an unfinished run is not
  trimmed. With the cover rule active the same transaction writes the list it owes for the
  new albums (`cover_runs`), and a record whose list is still being made is not trimmed.
  The save also forgets what the checks recorded about an album it finds new, so a
  removed album that returns is checked again. A record belongs to one library folder and
  database epoch; after a restore or a change of folder it is refused (`scan_gone`). A view
  or operation given a scan names only that scan's new albums, and the set never grows. A
  forced Rescan adopts a respelled folder like any scan, and a merge or rename moves the
  records' rows with the album.
- Scan states (`idle`, `running`, `cancelling`, `done`, `aborted`, `cancelled`, `error`),
  the sanity check, cancellation and the scan stream's events (`start`, `album`,
  `progress`, `marked_missing`, `cancelling`, then exactly one of `done` / `aborted` /
  `cancelled` / `error`): `musaic-services/src/scan.rs` (module docs). Routes
  `GET /api/scan/status`, `GET /api/scan/follow`, `POST /api/scan/start`,
  `POST /api/scan/rescan`, `POST /api/scan/cancel`:
  `musaic-api/src/routes/library.rs`. A scan is started with `start` / `rescan` and
  watched with `follow`; no `GET` starts one. A scan whose library folder goes away
  (not listable when it would save) ends `aborted` and saves nothing.
- Checks: `musaic-checks/src/runner.rs` drops Missing albums from scope and keeps their
  open findings; SQL-only checks filter `missing_since IS NULL` themselves.
- Two paths drop a row, and nothing else may: the user's "Remove from library"
  (`DELETE /api/albums/{id}` → `musaic-services/src/library_ops.rs`), and a
  user-confirmed merge of the discs of one set into one album
  (`musaic-db/src/merge.rs` `merge_album_rows`), which deletes the merged rows only
  after moving everything on them to the surviving row in the same transaction, and
  refuses (changing nothing) while any per-file row, unresolved research request
  (queued, claimed, running or awaiting review: `delegated_work::unresolved_for_albums`,
  which also blocks a multi-disc conversion) or conflicting anchor is left on them. Each file's rows move first, one file per transaction
  (`merge::move_track_rows`). The merged rows' findings stay under their old ids as
  resolved history. After the commit the caller publishes `AlbumRenamed(merged id →
  surviving id)` for each merged row, under `in_bulk_run` (its subscribers handle
  several old ids naming one new id: `musaic-events/tests/merged_renames.rs`).
  A merged row may be Missing only when the caller vouches that this merge emptied
  its folder (`MergeRequest::emptied`); the survivor never.
- A scan adopts instead of marking Missing when a vanished Present row's stored path
  still opens and is the same file (rule 3) as exactly one folder found under another
  spelling that has no row and no rows under its id: the row and everything on it move
  to the new id inside the snapshot save (`musaic-services/src/scan_adopt.rs` plans it,
  `musaic-db` `albums::save_snapshot_adopting` / `renames::move_album_rows` do it; research
  requests and research history move with the row), and
  `AlbumRenamed` is published after the commit under `in_bulk_run`. Any ambiguity refuses.
  Adopted rows count neither as vanished nor as new for the sanity check.
- A scan leaves the albums and folders of an unfinished multi-disc conversion exactly
  as they are (no refresh, no Missing, no new row for its folders): its record under
  `<config dir>/conversions/` names them (`multi_disc_convert::held_albums`, handed to
  `ScanService::set_held`), and only the conversion's resume, which reads the record,
  puts a half-gathered set together. Finishing or abandoning the conversion
  (`multi_disc_gather::abandon`) ends the hold.
- A scan holds in the same way the albums with a running or unfinished save of the current
  library (`<config dir>/album-saves/`, one JSON record each, outside the database so a
  restore does not lose it). What a stopped save did is read back from the files at the next
  start or when asked (`album_save_reconcile::reconcile`); a record is never carried out
  again. The scan saves the rows of held albums as they are by then, not as it read them.
  An unfinished save whose folder is gone holds nothing, and removing its album ends it.
  Changes left over are previewed and approved like any other.
- A scan holds in the same way the albums a cover run or a restore left in between (being
  written, partly done, being restored), as every other writer does. The run records are
  under `<config dir>/cover-runs/` and the verified images under `<config dir>/cover-images/`,
  outside the database so that a restore of it loses neither. Recovery information is kept
  until the collector discards it. What an interrupted write did is read back from the files
  (`musaic-app/src/covers/reconcile.rs`); nothing recorded is written again. The same step
  first has each record follow an album whose rename or merge was committed and never
  announced, from the run's own database rows and the conversion records; an album that
  cannot be told is left, and its restore answers `album_missing`. A partly done
  album is held until it is restored or kept. One exception, for the scan alone: such an
  album whose row is Missing is not held from it, so that a returned folder is Present
  again and can be restored.
- A Missing album is never a member of a reviewed batch, and one that goes Missing before its
  turn is skipped. A batch's record is under `<config dir>/album-save-batches/`, outside the
  database too; one still marked running at start is shown as interrupted and never carried
  on.
- A merge drops the recorded lookup attempts of every row it folds, the survivor's included:
  one disc's answer says nothing about the set.
- A merge keeps the confirmation of the release it keeps, a collector's before the rule's
  (the rule's never outranks a collector's choice); an undecided decision of a merged row
  ends as `gone`, a decided one becomes the survivor's history.
- A rename moves a cover list's albums and the run records with the album; a removed or
  merged-away album that was not yet written ends as `gone` in its list. After a merge a run
  can list the surviving album more than once: a restore covers every place, and never
  removes a `cover.jpg` on a merged disc's account, as it can be the survivor's own.
- A merge keeps the collector's chosen match (`mb_anchor_chosen`); two different chosen
  releases clear the release and the mark, and are reported.

New operation that touches an album's files → skip Missing albums.

### 7. Operations surface: every face goes through `ops`

What the app does is an operation, a blocking function on `musaic_app::ops`
(`app.ops().<group>().<operation>(…)`); `docs/operations.md` is the inventory, one row per
route. The operation takes the work guard, validates in the documented order, publishes the
events and wakes the job queue; it returns typed results and `OpError`, and knows no status
code or wire format. A face (the HTTP routes today, an MCP server or a native UI later)
only parses, calls one operation and renders: a handler under `musaic-api/src/routes/`
takes no guard, publishes nothing, sends no notification and calls nothing but `ops()`.
Streams are an operation's sink or `Feed`; the face adds only framing and pings. A new
mutation is a new operation (rule 1 still applies inside it), with an inventory row. Three
tests hold the boundary: `musaic-app/tests/ops_boundary.rs` (no HTTP dependency or wire
word under `src/ops/`), `musaic-api/tests/thin_handlers.rs` (every file under `routes/`
but `mod.rs`) and `musaic-api/tests/operations_inventory.rs` (every route has a row naming
one operation); `musaic-app/tests/ops_all_groups.rs` requires an ops test per group and
`musaic-api/tests/stream_equivalence.rs` that the streams are the rendered events.

The agent bridge follows the same rule: `/__musaic/agent/v1/*` and `/api/agent/*` are
faces over `musaic_app::ops::agent` (the tool route parses with
`musaic_commands::parse_call` and renders the typed `ToolOutput`; `ops/agent.rs` stays free
of `serde_json`). The CLI is a client: it never links the database, so the app stays the
database's only owner.

## Security posture (keep it)

- The API binds `127.0.0.1` only. `musaic-api/src/host_check.rs` refuses requests whose
  `Host` or `Origin` is not loopback (DNS rebinding, cross-site POSTs).
- The desktop app adds a per-launch cookie (`musaic-api/src/launch.rs`) and a strict CSP
  header (`musaic-desktop/src/gate.rs`); the webview has no IPC capabilities and a
  navigation lock (`musaic-desktop/src/nav.rs`).
- Every remote image fetch goes through `musaic-net/src/preview.rs`
  (`check_public_url`): `https`, public host, re-checked on each redirect.
- Keys live only in the OS keyring (`musaic-secrets`); nothing writes a key to SQLite or
  to the log. Agent pairing secrets live there too (service `musaic-agent`); the database
  holds only a SHA-256 fingerprint of each. The keys of the removed model provider and
  web-scraping service (`RETIRED_SECRET_KEYS`) are never moved to the keyring: they stay on
  every scrub list, and their keyring entries are deleted once at startup
  (`musaic-services/src/keyscrub.rs` `remove_retired_keys`, settings marker
  `retired_keys_removed`, retried on the next start after a failure, logging only names).
- The agent route family `/__musaic/agent/v1/*` has its own guard
  (`musaic-api/src/agent_guard.rs`: loopback peer, exact Host, no Origin, JSON, 256 KiB,
  bearer token; mutual HMAC proof at the handshake) and never accepts the launch cookie.
  The launch gate and the Host / Origin check are unchanged for every other route. The
  tools return no filesystem path. See `docs/agents.md`.

See `SECURITY.md`.

## Adding a health check

1. Add `rust/crates/musaic-checks/src/checks/<name>.rs` implementing `Check`
   (`musaic-checks/src/base.rs`: `meta()` and `run(ctx, scope, emit)`); export it from
   `checks/mod.rs`. A check that looks at albums one at a time calls `ctx.checkpoint()?`
   before each, so a cancelled run (an agent's) stops between albums.
2. Add it to `Registry::default` in `musaic-checks/src/registry.rs` (order is display
   order).
3. A fix, if any, goes in `musaic-services/src/check_fixes.rs`, and mutates through the
   apply pipeline or publishes the matching event (rule 1). The face reaches it through
   `musaic_app::ops::fixes` (rule 7), never from a route.
4. Exclude Missing albums (rule 6); store references in findings (rule 2).
5. Tell the background sweep what the check depends on (`Check` in `base.rs`):
   `granularity()` (per album, or the whole library), `input_extras()` for settings or
   resolver configuration it reads (never a secret value), `refresh_after()` if its
   result also changes with time or with MusicBrainz, `uses_network()` if it resolves. A
   check that uses the network says in `judged_without_network()` which albums it can judge
   without a request (default: none). Offline it runs for those only; the others keep their
   findings, get no recorded inputs, and are counted in Review's `needsNetwork` until the
   app is online. For an album it names, `run` must make no request.
   A setting it reads must be listed in `checks_for_setting` in `check_sweep.rs`.
6. An album it cannot look at (folder unreadable, MusicBrainz request failed) is reported
   with `ctx.could_not_evaluate(album_id)`, never as "nothing wrong": the runner then keeps
   that album's findings and does not record its inputs.
7. A check whose finding can concern several albums says which in `group_members`
   (`Check` in `base.rs`): Review then lists it as a row of its own, not under one album.


## Conventions

- Rust edition 2024; `unsafe_code = "forbid"` workspace-wide.
- Clippy with `-D warnings` and `cargo fmt` must be clean; CI checks both.
- Keep comments about *why*; the code says what.
- Cover images are normalised to JPEG before they are written.
- A FLAC is never written in place: a save writes the whole new file beside it, syncs it,
  renames it over the old one and syncs the folder (`musaic-tags/src/replace.rs`), so a crash
  leaves the old file or the new one. A new way to change a FLAC goes through it, and so does
  replacing `cover.jpg` or the track-tag file (the cover rule creates its `cover.jpg` in the
  same order: `musaic-services/src/cover_sidecar.rs`). A file moved
  to another volume is copied to a temporary name (`.<name>.musaic-move.tmp`), synced, given
  its name only if that is free, and the source is removed last (`musaic-fsops/src/fsutil.rs`).
  `musaic_scan::is_save_temp` is the one place that knows every temporary name such a write or
  move can leave in an album folder: a new one is added there. The next write in the folder
  removes those left by a crash (none while another write is under way there:
  `UnderWay` in `replace.rs`), a multi-disc conversion treats them as clutter, and a cover
  restore does not take one for a renamed track. Each only where it is a plain file.
- What a change can be undone or recovered from is on the disk before the change starts: the
  files of a record are written whole and synced, and so are the folders made for them
  (`create_dir_synced` in `replace.rs`; `agent_changes::record_spec` also syncs every folder
  up to the config dir and refuses the change when that fails). A saved copy is compared with
  its digest before it is put back. An undo writes the saved cover files first and removes the
  others after (`restore_cover_sidecars` in `musaic-tags/src/sidecar.rs`).
- `config.json` and a host's configuration file are replaced in the same order as a FLAC,
  through `musaic-core/src/replace.rs` (neither crate can use `musaic-tags`).
- A change record's folder without a row is removed at startup only once everything in it is
  older than the time rows are kept (`agent_changes::remove_orphans`): the row can be in
  another copy of the database until then.
- MusicBrainz is paced (one request per second) by `musaic-net`; do not bypass the client.
