"""Tests of the benchmark's summariser, the runner's resuming and the generator's plan.

Run by hand, not in CI (standard library only):

    python3 -m unittest discover -s scripts/bench -p "test_*.py"
"""
from __future__ import annotations

import contextlib
import io
import json
import os
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import gen_bench_library as gen  # noqa: E402
import run_library_bench as bench  # noqa: E402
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

    def test_a_failed_launch_does_not_count(self):
        # It got past the scroll before it failed, so nothing else gives it away.
        samples = launch(1, first_ms=10) + launch(2, first_ms=999)
        samples.append({**{k: samples[-1][k] for k in ("version", "surface", "view", "covers", "rep")},
                        "measure": "failure", "value": "timed out", "unit": "text"})
        s = summarize.summarize(samples, EXPECTED)
        self.assertEqual(rows_for(s, "first_albums_ms")[0]["n"], 1)
        self.assertEqual([i["problems"] for i in s.invalid], [["timed out"]])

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

    def test_a_figure_of_too_few_launches_says_so_where_it_is_shown(self):
        samples = launch(1, version="baseline")
        for rep in range(1, 6):
            samples += launch(rep)
        lines = summarize.markdown(summarize.summarize(samples, EXPECTED), {}).splitlines()
        rows = [line for line in lines if line.startswith("| rows ")]
        self.assertTrue(rows)
        for row in rows:
            self.assertEqual("(one launch only)" in row, "baseline" in row, row)


class Resume(unittest.TestCase):
    """The same command again: `launch` is replaced, nothing is started."""

    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.root)
        for build in ("baseline", "candidate"):
            (self.root / build / "dist").mkdir(parents=True)
            (self.root / build / "dist" / "index.html").write_text("<head></head>")
            (self.root / build / ("musaic-desktop.exe" if os.name == "nt" else "musaic-desktop")).write_text(build)
        (self.root / "library").mkdir()
        self.failures = []  # one per launch, None when it goes well
        self.launches = 0
        record = {"expected": EXPECTED, "albums": 2, "digest": "d"}
        for name, stand_in in (
            ("launch", self.launch),
            ("make_template", lambda *_: record),
            ("environment", lambda _args, record, builds, _memory: {"expected_ids": record["expected"], "builds": builds}),
        ):
            patch = mock.patch.object(bench, name, stand_in)
            patch.start()
            self.addCleanup(patch.stop)

    def launch(self, *_):
        self.launches += 1
        failure = self.failures.pop(0) if self.failures else None
        samples = [{k: v for k, v in s.items() if k in ("measure", "value", "values", "unit")} for s in launch(1)]
        return samples, failure

    def run_bench(self):
        (self.root / "work" / "template").mkdir(parents=True, exist_ok=True)
        self.launches = 0
        with contextlib.redirect_stdout(io.StringIO()):
            return bench.main([
                "--baseline", str(self.root / "baseline"), "--candidate", str(self.root / "candidate"),
                "--library", str(self.root / "library"), "--out", str(self.root / "out"),
                "--work", str(self.root / "work"), "--launches", "1", "--views", "rows", "--versions", "candidate"])

    def summary(self):
        samples, _ = summarize.load(self.root / "out")
        return summarize.summarize(samples, {})

    def test_a_failed_prepared_launch_is_repeated(self):
        self.failures = [None, "timed out"]
        self.assertEqual(self.run_bench(), 1)
        self.assertEqual(self.run_bench(), 0)
        self.assertEqual(self.launches, 1)
        self.assertEqual(rows_for(self.summary(), "first_albums_ms", covers="prepared")[0]["n"], 1)
        self.assertEqual(self.run_bench(), 0)
        self.assertEqual(self.launches, 0)

    def test_attempts_after_giving_up_are_launches_of_their_own(self):
        self.failures = ["timed out"] * 3
        self.assertEqual(self.run_bench(), 1)
        self.assertEqual(self.run_bench(), 0)
        s = self.summary()
        self.assertEqual(rows_for(s, "first_albums_ms")[0]["n"], 1)
        self.assertEqual([i["attempt"] for i in s.invalid], [1, 2, 3])

    def test_another_build_is_refused(self):
        self.assertEqual(self.run_bench(), 0)
        (self.root / "candidate" / "dist" / "index.html").write_text("<head></head> changed")
        with self.assertRaises(SystemExit):
            self.run_bench()

    def test_a_run_that_does_not_name_its_builds_is_refused(self):
        self.assertEqual(self.run_bench(), 0)
        env_file = next((self.root / "out").glob("*/environment.json"))
        env_file.write_text(json.dumps({"expected_ids": EXPECTED}))
        with self.assertRaises(SystemExit):
            self.run_bench()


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
