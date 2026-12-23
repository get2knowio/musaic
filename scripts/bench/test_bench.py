"""Tests of the benchmark's summariser and of the generator's plan.

Run by hand, not in CI (standard library only):

    python3 -m unittest discover -s scripts/bench -p "test_*.py"
"""
from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import gen_bench_library as gen  # noqa: E402
import summarize  # noqa: E402

EXPECTED = {"first": "first-id", "last": "last-id"}


def launch(rep, *, version="candidate", surface="native", view="rows", covers="unprepared",
           first_ms=100.0, reached=("last-id", "first-id"), stored=(), search=None, memory=None):
    """The samples of one launch, as the runner writes them."""
    tag = {"version": version, "surface": surface, "view": view, "covers": covers, "rep": rep}
    out = [
        {**tag, "measure": "stored_keys", "values": list(stored), "unit": "keys"},
        {**tag, "measure": "first_albums_ms", "value": first_ms, "unit": "ms"},
        {**tag, "measure": "scroll_reached", "values": list(reached), "unit": "ids"},
        {**tag, "measure": "search_paint_ms", "values": search or [10.0] * 100, "unit": "ms"},
    ]
    if memory is None:
        out.append({**tag, "measure": "peak_memory_mb", "value": None,
                    "not_measured": "the webview's processes could not be attributed", "unit": "MiB"})
    else:
        out.append({**tag, "measure": "peak_memory_mb", "value": memory, "unit": "MiB"})
    return out


def rows_for(summary, measure, **config):
    want = {"surface": "native", "view": "rows", "covers": "unprepared", "version": "candidate"}
    want.update(config)
    return [r for r in summary.rows
            if r["measure"] == measure and all(r[k] == v for k, v in want.items())]


class Statistics(unittest.TestCase):
    def test_median_spread_and_95th_percentile_of_known_values(self):
        samples = []
        for rep, ms in enumerate([10, 20, 30, 40, 100], 1):
            samples += launch(rep, first_ms=ms, search=list(range(1, 101)))
        s = summarize.summarize(samples, EXPECTED)
        [row] = rows_for(s, "first_albums_ms")
        self.assertEqual((row["n"], row["median"], row["min"], row["max"], row["iqr"]),
                         (5, 30, 10, 100, 20))
        [search] = rows_for(s, "search_paint_ms")
        self.assertEqual(search["n"], 500)
        self.assertEqual(search["median"], 50.5)
        # Linear interpolation between the closest ranks.
        self.assertAlmostEqual(search["p95"], 95.05)
        self.assertEqual(s.flags, [])

    def test_native_and_browser_stay_apart(self):
        samples = launch(1, first_ms=10) + launch(1, surface="browser", first_ms=1000)
        s = summarize.summarize(samples, EXPECTED)
        self.assertEqual(rows_for(s, "first_albums_ms")[0]["median"], 10)
        self.assertEqual(rows_for(s, "first_albums_ms", surface="browser")[0]["median"], 1000)
        text = summarize.markdown(s, {})
        self.assertLess(text.index("Surface: native"), text.index("Surface: browser"))

    def test_invalid_launches_are_listed_and_not_averaged(self):
        samples = launch(1, first_ms=10)
        samples += launch(2, first_ms=999, reached=("some-other-id", "first-id"))
        samples += launch(3, first_ms=999, stored=("mm.tile.columns",))
        # A prepared launch is expected to find what the unprepared one stored.
        samples += launch(1, covers="prepared", stored=("mm.theme",), first_ms=12)
        s = summarize.summarize(samples, EXPECTED)
        self.assertEqual(rows_for(s, "first_albums_ms")[0]["n"], 1)
        self.assertEqual(rows_for(s, "first_albums_ms", covers="prepared")[0]["n"], 1)
        self.assertEqual(sorted(i["rep"] for i in s.invalid), [2, 3])
        text = summarize.markdown(s, {})
        self.assertIn("stored keys", text)
        self.assertIn("did not reach", text)

    def test_not_measured_stays_not_measured(self):
        s = summarize.summarize(launch(1), EXPECTED)
        [row] = rows_for(s, "peak_memory_mb")
        self.assertEqual(row["n"], 0)
        self.assertIsNone(row["median"])
        self.assertIn("not measured", summarize.markdown(s, {}))

    def test_too_few_launches_or_search_samples_are_flagged(self):
        samples = []
        for rep in range(1, 5):
            samples += launch(rep, search=[1.0] * 20)
        flags = " ".join(summarize.summarize(samples, EXPECTED).flags)
        self.assertIn("fewer than 5 launches", flags)
        self.assertIn("fewer than 100 search samples", flags)


class GeneratorPlan(unittest.TestCase):
    def test_the_same_plan_twice(self):
        a, b = gen.plan(40), gen.plan(40)
        self.assertEqual(a, b)
        self.assertEqual(len(a), 40)
        self.assertEqual(a[0].folder, "Artist 001 - Album 00001 [FLAC]")
        self.assertEqual(a[25].folder, "Artist 002 - Album 00026 [FLAC]")
        self.assertEqual({k: sum(x.art == k for x in a) for k in ("embedded", "sidecar", "none")},
                         {"embedded": 32, "sidecar": 4, "none": 4})

    def test_ten_thousand_albums_of_400_artists(self):
        p = gen.plan(10_000)
        self.assertEqual(p[-1].folder, "Artist 400 - Album 10000 [FLAC]")
        self.assertEqual(len({x.artist for x in p}), 400)


if __name__ == "__main__":
    unittest.main()
