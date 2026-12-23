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
| Window | 1280 × 860 for every measured configuration. In the native window that is the size the shell opens at: a run with `--selftest-report` neither reads nor writes the saved window state, and no option sets another size. A second pass at 720 × 480 is optional, labelled, and possible only where the window can be sized (the browser surface). |
| Network | `--network offline`. Keys in memory. |

## Configurations

`version` (baseline, candidate) × `view` (rows, tiles) × `covers` (unprepared: the thumbnail folder removed and a `--port` no earlier launch used, so the webview's cache holds nothing for that address; prepared: thumbnails present and a second launch on the same `--port`) × `surface` (native, browser). Each configuration: at least 5 launches.

The webview keeps its storage (the HTTP cache and the page's local storage) outside the config dir, in a folder an installed Musaic shares, keyed by the page's address, which includes the port. The runner never deletes or moves that folder. From this follows:

- Cover addresses are the same for both versions and both views, so "a port no earlier launch used" means no launch of either version, in either view, of this or an earlier session: every unprepared launch gets a port of its own, and the prepared launch is the next launch of the same version and view on that port. The runner logs every port it used.
- The runner cannot know what an installed Musaic or an earlier session left under a port. The probe therefore reports, before the app's own script runs, whether the page's local storage already holds any of the app's keys. An unprepared launch that finds one is invalid (the port was used before, and a stored choice such as a fixed tile column count would change what is measured): the runner reports it, does not average it, and repeats the launch on another port.
- For every launch the runner also records `cover_requests_served`: how many distinct cover addresses the shell saw, counted from the `request` lines of the selftest report. It is kept as a sample and shows how much of a prepared launch the webview's cache really answered; it is not a pass criterion.
- The probe sets the view through the address and nothing else; it writes no preference.

## Measures

| Name | Unit | Per launch | Definition |
| --- | --- | --- | --- |
| `first_albums_ms` | ms | 1 | From the body of the first `GET /api/albums` being read to two animation frames after the first `[data-album-id]` element exists. |
| `peak_links` | count | 1 | The largest number of `[data-album-id]` elements in the page at any frame of the launch. |
| `scroll_frame_ms` | ms | array | Intervals between animation frames during the scripted scroll: a fixed step per frame from the first album to the last and back to the first. |
| `scroll_reached` | ids | 2 | The id of the last album when the scroll reaches the end and of the first when it returns: proof that the whole collection was navigable. |
| `search_paint_ms` | ms | 100 | For each of 100 edits of the search field from a fixed list: from the input event to two frames after the list next changes. |
| `cover_requests` | count | 2 | Cover requests started and finished during the scripted scroll. |
| `cover_requests_served` | count | 1 | Distinct cover addresses the shell answered during the launch (see Configurations). Native surface only. |
| `peak_memory_mb` | MiB | 1 | The largest resident memory of the app's process and its webview processes, sampled from outside every 100 ms. On Linux and Windows the webview's processes are children of the app's process. On macOS they are not (the system starts WebKit's content, networking and GPU processes), so the runner attributes the WebKit processes that appeared with the launch and says in `environment.json` how; no other Musaic may run during a measurement. Where they cannot be attributed the measure is reported as not measured for that platform, never as the shell's process alone. |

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

Checked in this order, the first that applies answers (the same order as the sibling routes in `musaic-desktop/src/gate.rs`):

| Condition | Answer |
| --- | --- |
| No launch cookie, or a Host that is not the app's own | 403, in every kind of run. |
| Not `POST`, or an Origin that is absent or not the app's own | 403, in every kind of run. |
| The app was not started with `--selftest-report` | 404, as for every selftest control, whatever the body; the body is not read. |
| Body larger than 1 MiB | 413, as `menu-state` and the dialog routes answer for theirs; nothing written. |
| Body not a JSON object | 400, as `menu-state` answers a malformed body; nothing written. |
| The report file cannot be written | 500; never 200. |
| Accepted | 200; one line appended to the report file. |

Every answer carries the app's CSP header.

`--selftest-report` requires `--dev-memory-secrets`, which is refused unless the config dir is under the temp dir or a directory named `work`. The control reads nothing, starts nothing and touches no library file.

## What must not happen

- No duration is compared with a threshold in CI or in any automated test.
- No version is measured with a list that is capped, paginated or otherwise not fully navigable.
- No measurement run touches a real library or `~/.musaic`, or makes a network request.
- The fixture, the scanned config dir and the baseline worktree are removed when the evidence is written.

## Acceptance (spec FR-052)

The summary shows: `peak_links` of the candidate within the limit of [drawn-range.md](./drawn-range.md) in every launch, and independent of the collection (the baseline's is 10,000); the median `first_albums_ms` of the candidate below the baseline's for rows and for tiles on each surface measured; and for every measure whose median or spread is worse on the candidate, a paragraph on what was found.
