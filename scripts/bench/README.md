# Measuring the Library

How long the Library takes to show a 10,000-album collection, how many entries it
draws, how it scrolls and searches and how much memory the app uses, for two
versions measured the same way on the same machine. What a measurement must hold
to is in
[`contracts/benchmark.md`](../../specs/010-virtualized-album-list/contracts/benchmark.md).

Run by hand or by an agent. Nothing here runs in CI, and **no threshold is ever
applied to a duration**.

The catalog store has its own measurement on the same collection:
[`store/README.md`](store/README.md).

| File | What it is |
| --- | --- |
| `gen_bench_library.py` | The collection: 10,000 generated albums, the same every time (`bench-library.digest.json`) |
| `probe.js` | The in-page probe, the same file for every version |
| `run_library_bench.py` | Runs every configuration in the desktop app's own window |
| `summarize.py` | Medians, spread and 95th percentile into `summary.md` |
| `browser/run.mjs` | Optional diagnostics in Chromium against `musaic-api` |
| `test_bench.py` | Tests of the summariser and the generator's plan: `python3 -m unittest discover -s scripts/bench -p "test_*.py"` |

## What you need

- The Rust toolchain and Node as for any build (see `CLAUDE.md`).
- A Python environment with the pinned tools of the synthetic library:

  ```bash
  python3 -m venv work/bench/venv
  work/bench/venv/bin/pip install numpy==2.5.4 soundfile==0.14.0 mutagen==1.48.1 Pillow==13.0.0
  ```

- About 10 GB of free disk for two release builds, the collection (about 300 MB),
  the scanned config dirs and the webview's cache.
- **No other Musaic running** while measuring, and as little else as possible.
- On Linux without a display, `xvfb` (below). On Windows, `psutil` for the memory
  measure.

Everything goes under `work/`, which git ignores. The scripts refuse any other
place except the temp directory, and never `~/.musaic`.

## 1. The collection

```bash
work/bench/venv/bin/python scripts/bench/gen_bench_library.py --out work/bench/library
```

It prints the digest and fails if it differs from the committed one. `--count 200`
makes a small collection for trying the procedure out.

## 2. Two builds, made the same way

The **baseline** is the version the change is based on (the last commit before the
first change to the Library's code); the **candidate** the one being judged. Build
both on the measuring machine with the same commands, the baseline in a temporary
worktree:

```bash
git worktree add work/bench/baseline-tree <baseline commit>
(cd work/bench/baseline-tree/frontend && npm ci && npm run build)
(cd work/bench/baseline-tree/rust && cargo build --release -p musaic-desktop -p musaic-api)
mkdir -p work/bench/builds/baseline
cp work/bench/baseline-tree/rust/target/release/musaic-{desktop,api} work/bench/builds/baseline/
cp -r work/bench/baseline-tree/frontend/dist work/bench/builds/baseline/dist
git worktree remove --force work/bench/baseline-tree
```

Then the same in the candidate's tree, into `work/bench/builds/candidate`.

## 3. The desktop app's own window

```bash
work/bench/venv/bin/python scripts/bench/run_library_bench.py \
  --baseline work/bench/builds/baseline --candidate work/bench/builds/candidate \
  --library work/bench/library --out specs/010-virtualized-album-list/evidence/bench \
  --baseline-commit <id> --candidate-commit <id>
```

The first run scans the collection once into `work/bench/run/template` (through
`musaic-api` of the baseline build) and waits for the scan, the checks and the
fingerprinting to finish. The app fingerprints one album each half second, so the
runner lets it do one and copies that value to the other albums' tracks in this
scratch database: nothing is then left to run beside the measured launches. Then every
configuration (version × view × covers) is launched five times on a fresh copy of
that config dir, at 1280 × 860, offline, the versions alternating so that a
drifting machine hits both. A window opens for each launch: leave it alone and
uncovered, a hidden window draws no frames.

A full run takes hours, mostly for a version that draws every album.
`--time-budget SECONDS` stops before a launch pair would pass the budget (exit
status 3); the same command goes on where it stopped, and repeats a launch that
failed or was invalid. It refuses an `--out` whose samples are of another build or
another collection: give each measurement its own.

Without a display:

```bash
xvfb-run -a -s "-screen 0 1920x1200x24" work/bench/venv/bin/python scripts/bench/run_library_bench.py \
  --display "Xvfb virtual display" --rendering software ...
```

**Label a virtual display or software rendering** with `--display` and
`--rendering`: frame times measured there say little about a real screen.

### What the probe does, the same for every version

- It answers the page's `GET /api/scan/status` with a finished scan, so the launch
  starts no scan of its own. A scan applies its results to the list one event at a
  time, which on 10,000 albums takes many minutes and would be what got measured.
- It scrolls to the end and back in 200 steps each way (at least 600 px a step),
  so a launch that draws every album still ends. A frame time is the time one such
  step took, not the time of a frame of smooth scrolling.

### Covers not yet prepared and prepared

The webview keeps its HTTP cache and local storage outside the config dir, in a
folder an installed Musaic shares, keyed by the page's address (port included).
The runner never deletes it. An **unprepared** launch removes the thumbnail folder
of its config copy and uses a port no launch used before (the ports are listed in
`work/bench/run/ports-used.txt`; keep that file between sessions). The
**prepared** launch follows on the same port. An unprepared launch that finds the
app's stored keys under its port is invalid and is repeated on another one.

### Memory

Sampled from outside every 100 ms: the app and its webview processes. On Linux
(and on Windows, with `psutil`) those are its children. On macOS the system
starts them, so the WebKit processes that appeared with the launch are counted,
and `environment.json` says so; if none can be attributed the measure is reported
as not measured, never as the shell's process alone.

On Windows, write the WebView2 version into `environment.json` by hand.

## 4. In a browser (optional)

```bash
node scripts/bench/browser/run.mjs --baseline work/bench/builds/baseline \
  --candidate work/bench/builds/candidate --library work/bench/library \
  --out specs/010-virtualized-album-list/evidence/bench
```

Uses Playwright's Chromium (`npm install` in `browser/` if it is not installed).
The results are kept in their own directory, labelled `browser`, and are never
the desktop app's.
A pair whose prepared launch failed is run again whole, but an unprepared launch
already recorded is not recorded twice. That bookkeeping is in `browser/launches.mjs`:
`node --test scripts/bench/browser/launches.test.mjs`.

## 5. Summarise

```bash
python3 scripts/bench/summarize.py specs/010-virtualized-album-list/evidence/bench
```

Writes `summary.md`. Put what got worse, and why, into `notes.md` beside it; the
summary includes it. Commit the raw `samples.jsonl`, `environment.json` and
`run.log`. None of them holds the launch token, a user name, a host name or a
home path.

## 6. Clean up

```bash
rm -rf work/bench
git worktree prune
```
