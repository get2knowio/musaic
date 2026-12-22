# Contract: the Library measurement

The procedure a person or an agent follows is `scripts/bench/README.md`. This contract fixes what it must hold to, so that results from different days can be compared.

## Inputs

| Input | Rule |
| --- | --- |
| Collection | `scripts/bench/gen_bench_library.py`: 10,000 album folders, generated, the same bytes with the pinned tool versions; its digest is `scripts/bench/bench-library.digest.json`. Written under `work/bench/`, never committed, never a real library. |
| Config dir | A scratch dir under `work/bench/` or the temp dir, with the collection scanned once, offline. Every launch runs on a fresh copy of it. Never `~/.musaic`. |
| Baseline | The last commit before the first change to Library code (the harness commit of slice 1). The evidence holds `git diff --stat <main merge-base> <baseline>` to show the UI is unmodified. It draws every album. |
| Candidate | The commit being evaluated. |
| Builds | Both built on the measuring machine with the same commands: `npm ci && npm run build` in `frontend/`, `cargo build --release -p musaic-desktop -p musaic-api` in `rust/`, the same toolchain. The baseline is built in a temporary worktree that is removed afterwards. |
| Probe | `scripts/bench/probe.js` from the candidate, used unchanged for both versions. It relies only on what both have: `[data-album-id]` links, the search field, the `GET /api/albums` request, the scrolling ancestor of the first entry. |
| Window | 1280 × 860 for every measured configuration. A second pass at 720 × 480 is optional and labelled. |
| Network | `--network offline`. Keys in memory. |

## Configurations

`version` (baseline, candidate) × `view` (rows, tiles) × `covers` (unprepared: the thumbnail folder removed and a `--port` no earlier launch used, so the webview's cache holds nothing for that address; prepared: thumbnails present and a second launch on the same `--port`) × `surface` (native, browser). Each configuration: at least 5 launches.

The webview keeps its storage outside the config dir, in a folder an installed Musaic shares. The runner never deletes or moves it.

## Measures

| Name | Unit | Per launch | Definition |
| --- | --- | --- | --- |
| `first_albums_ms` | ms | 1 | From the body of the first `GET /api/albums` being read to two animation frames after the first `[data-album-id]` element exists. |
| `peak_links` | count | 1 | The largest number of `[data-album-id]` elements in the page at any frame of the launch. |
| `scroll_frame_ms` | ms | array | Intervals between animation frames during the scripted scroll: a fixed step per frame from the first album to the last and back to the first. |
| `scroll_reached` | ids | 2 | The id of the last album when the scroll reaches the end and of the first when it returns: proof that the whole collection was navigable. |
| `search_paint_ms` | ms | 100 | For each of 100 edits of the search field from a fixed list: from the input event to two frames after the list next changes. |
| `cover_requests` | count | 2 | Cover requests started and finished during the scripted scroll. |
| `peak_memory_mb` | MiB | 1 | The largest resident memory of the app's process and its webview processes, sampled from outside every 100 ms. |

Launches whose `scroll_reached` ids are not the expected ones are invalid and are reported, not averaged.

## Outputs

```text
specs/010-virtualized-album-list/evidence/bench/
├── <date>-<surface>-<os>/
│   ├── environment.json     # machine, CPU, memory, OS and version, webview or browser and version, display, rendering, window, commits, fixture digest, tool versions
│   ├── samples.jsonl        # one line per sample: version, view, covers, repetition, measure, value(s), unit
│   └── run.log              # the runner's own log (commands, timings of launches); no secret, no token
└── summary.md               # per surface: one table per measure with n, median, min, max, IQR; p95 for search; baseline against candidate; platforms not measured; what got worse and why
```

- Raw samples are committed. The launch token never appears in any file: the runner reads it from the selftest report and keeps it in memory.
- The summary keeps native and browser results in separate sections, each headed with its surface, OS and webview. A browser figure is never quoted as the desktop app's.
- A native run under a virtual display or software rendering says so in `environment.json` and in the summary's heading.
- The summary lists every supported platform that was not measured.

## How samples leave the window

Decided by the owner on 2026-12-22 (plan, DECISION-1, option A).

The probe posts each sample to `POST /__musaic/selftest/bench-sample` (same origin, launch cookie). The body is one JSON object. The shell appends it to the selftest report as an event named `bench-sample`.

| Condition | Answer |
| --- | --- |
| The app was not started with `--selftest-report` | 404, as for every selftest control, whatever the body. |
| Body larger than 1 MiB | 413, as for the shell's other bodies; nothing written. |
| Body not a JSON object | 400; nothing written. |
| Accepted | 200; one line appended to the report file. |

`--selftest-report` requires `--dev-memory-secrets`, which is refused unless the config dir is under the temp dir or a directory named `work`. The control reads nothing, starts nothing and touches no library file.

## What must not happen

- No duration is compared with a threshold in CI or in any automated test.
- No version is measured with a list that is capped, paginated or otherwise not fully navigable.
- No measurement run touches a real library or `~/.musaic`, or makes a network request.
- The fixture, the scanned config dir and the baseline worktree are removed when the evidence is written.

## Acceptance (spec FR-052)

The summary shows: `peak_links` of the candidate within the limit of [drawn-range.md](./drawn-range.md) in every launch, and independent of the collection (the baseline's is 10,000); the median `first_albums_ms` of the candidate below the baseline's for rows and for tiles on each surface measured; and for every measure whose median or spread is worse on the candidate, a paragraph on what was found.
