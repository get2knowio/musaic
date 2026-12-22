# Quickstart: checking the windowed Library

How to see that the feature works. Contracts: [drawn-range](./contracts/drawn-range.md), [place-keeping](./contracts/place-keeping.md), [keyboard-focus](./contracts/keyboard-focus.md), [benchmark](./contracts/benchmark.md).

Never point any of this at `~/.musaic` or at a real music library. Everything below uses generated albums, a scratch config dir and no network.

## 1. Automated checks

```bash
cd frontend
npm ci
npm run lint && npm run typecheck && npm run typecheck:test
npm test                      # includes the 10,000-album tests; they count drawn entries, they time nothing
npm run build

cd ../rust
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace        # includes the selftest control's tests (musaic-desktop)
```

Expected: all green. The tests named in the contracts exist and pass: `lib/virtualRange.test.ts`, `lib/placeMarker.test.ts`, `pages/libraryLarge.test.tsx`, `pages/libraryPlace.test.tsx`, `pages/libraryKeyboard.test.tsx`, `pages/libraryCovers.test.tsx`, and spec 009's `pages/libraryFlow.test.tsx` unchanged.

## 2. The generated collection

From `rust/`, in the Python environment the synthetic library uses (see `CLAUDE.md`, "Tests and test data"):

```bash
python3 ../scripts/bench/gen_bench_library.py --out ../work/bench/library
```

Expected: 10,000 folders under `work/bench/library`, and the printed digest equals `scripts/bench/bench-library.digest.json`.

## 3. The real app

```bash
(cd frontend && npm run build)
cd rust
cargo run --release -p musaic-desktop -- \
  --config-dir "$(mktemp -d)/config" --dev-memory-secrets --network offline
```

Choose `work/bench/library` as the music folder (a copy, if anything else uses it) and let the scan finish. Then, at 1280 × 860 and again at about 720 × 480, each in rows and in tiles, with the keyboard only:

| Step | Expected |
| --- | --- |
| Look at the list after the scan | The first albums are there at once; the scrollbar thumb is small; the count says 10,000. |
| Tab into the list, press End | Focus, visibly, on the last album (`Artist 400 - Album 10000`). Home returns to the first. |
| Hold Tab for a while from the first album | Focus moves album by album without stopping at any edge and never disappears. Shift+Tab goes back the same way. |
| Three times, with focus on an album far down: press `/`; press End and then Tab; press Home and then Shift+Tab | Each leaves the list: the search field, the control after the list, the control before it. Focus is never stuck in the list. On a Mac, do this with the system's keyboard navigation off and on (Option+Tab reaches links when it is off). |
| Press `?` | The Keyboard Shortcuts dialog lists Tab / Shift+Tab, Home / End, Page Up / Page Down and how to leave the list. |
| Page Down several times, Enter | The album opens; focus is on the panel's heading. |
| Escape | Focus is back on that album's entry, in view. |
| F6 twice with the panel open | Focus goes to the album's entry and back to the panel. |
| With an album deep in the list open, resize the window narrower and wider, past the width where the panel covers the list | The open album's entry is in view whenever the list is visible. |
| Tiles: change the column count in the bar (3, 7, automatic) | The album that was in view stays in view. |
| Switch rows ↔ tiles after scrolling each to a different place | Each view returns to its own place. |
| Type a search that matches one album far down; clear it | One result at the top; after clearing, the list starts at the first album. |
| Open `/library/<id>` of an album far down. The desktop window has no address bar: open the album from a Review finding there, and paste the address in a browser against `musaic-api` | The panel shows it and its entry is in view beside it. |
| Drag the scrollbar quickly from top to bottom and stop | Covers appear for the albums at rest; every cover matches its title's number; albums without artwork show the placeholder. |
| Enlarge the text twice (Ctrl/Cmd +) and repeat End, Home, Enter, Escape | No overlap, no gap, the last album reachable, focus visible. |
| With a screen reader, focus an entry far down | It is read as a link with the album's name and its position among the results ("9,500 of 10,000"). |
| Watch the Activity panel and `server.log` while scrolling | No scan, lookup, analysis or research starts. |

Write what was and was not verified, with the platform, to `specs/010-virtualized-album-list/evidence/checks.md`.

## 4. The measurement

Follow `scripts/bench/README.md`. In short:

```bash
# two builds made the same way: the baseline in a temporary worktree, the candidate here
python3 scripts/bench/run_library_bench.py \
  --baseline <dir of the baseline build> --candidate <dir of the candidate build> \
  --library work/bench/library --surface native \
  --out specs/010-virtualized-album-list/evidence/bench
python3 scripts/bench/summarize.py specs/010-virtualized-album-list/evidence/bench
```

Expected: a directory per run with `environment.json` and `samples.jsonl`, and `summary.md` showing, per view and cover state, at least five launches per version, the candidate's `peak_links` within the limit while the baseline's is 10,000, a lower median `first_albums_ms` for the candidate, and a paragraph for anything that got worse. The summary names the platforms not measured.

Remove `work/bench/` and the baseline worktree when the evidence is written.

## 5. On a Mac

```bash
scripts/validate_on_mac.sh --list        # shows the spec-010 checks
scripts/validate_on_mac.sh
```

The checks of `scripts/mac-checks/30-spec-010-virtualized-list.sh` cover the measurement in WKWebView, VoiceOver's position announcements, keyboard travel past the drawn range, leaving the list with the system's keyboard navigation off and on, focus return, place keeping while the panel docks, and enlarged text at both window sizes.
