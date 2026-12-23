"""Summarise the benchmark's raw samples.

    python3 scripts/bench/summarize.py specs/010-virtualized-album-list/evidence/bench

Reads every `<run>/samples.jsonl` and `<run>/environment.json` under the given
directory and writes `summary.md` there: per surface (native and browser are
never mixed), one table per measure with n, median, minimum, maximum and
interquartile range, and the 95th percentile of the frame and search times. A
`notes.md` in the directory (what got worse and why) is included as it is.
Standard library only. No duration is compared with any threshold.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any, NamedTuple

PLATFORMS = ("Linux", "macOS", "Windows")
MIN_LAUNCHES = 5
MIN_SEARCH_SAMPLES = 100
# One value per launch, or all values of all launches pooled.
SCALARS = ("first_albums_ms", "peak_links", "peak_memory_mb", "cover_requests_served", "scroll_wait_ms",
           "js_heap_mb")
POOLED = ("scroll_frame_ms", "search_paint_ms")
ORDER = (
    "first_albums_ms", "peak_links", "scroll_frame_ms", "search_paint_ms", "peak_memory_mb",
    "cover_requests_started", "cover_requests_finished", "cover_requests_served", "scroll_wait_ms", "js_heap_mb",
)
UNITS = {
    "first_albums_ms": "ms", "peak_links": "count", "scroll_frame_ms": "ms", "search_paint_ms": "ms",
    "peak_memory_mb": "MiB", "cover_requests_started": "count", "cover_requests_finished": "count",
    "cover_requests_served": "count", "scroll_wait_ms": "ms", "js_heap_mb": "MiB",
}


class Summary(NamedTuple):
    rows: list[dict[str, Any]]
    invalid: list[dict[str, Any]]
    flags: list[str]
    not_measured: list[str]


def percentile(values: list[float], q: float) -> float:
    """Linear interpolation between the closest ranks."""
    ordered = sorted(values)
    at = (len(ordered) - 1) * q
    low = int(at)
    high = min(low + 1, len(ordered) - 1)
    return ordered[low] + (ordered[high] - ordered[low]) * (at - low)


def launch_problems(launch: dict[str, dict], expected: dict[str, str], covers: str) -> list[str]:
    """Why a launch does not count; empty when it does."""
    problems = []
    keys = launch.get("stored_keys", {}).get("values") or []
    if covers == "unprepared" and keys:
        problems.append(f"an unprepared launch found stored keys ({', '.join(keys)}): the port was used before")
    reached = launch.get("scroll_reached", {}).get("values")
    if reached != [expected.get("last"), expected.get("first")]:
        problems.append("the scroll did not reach the last album and come back to the first")
    if launch.get("first_albums_ms", {}).get("value") is None:
        problems.append("no first_albums_ms sample")
    if "failure" in launch:
        problems.append(str(launch["failure"].get("value")))
    return problems


def summarize(samples: list[dict], expected: dict[str, str]) -> Summary:
    launches: dict[tuple, dict[str, dict]] = {}
    for sample in samples:
        key = (sample["surface"], sample["view"], sample["covers"], sample["version"],
               sample.get("run", ""), sample["rep"], sample.get("attempt", 1))
        record = launches.setdefault(key, {})
        previous = record.get(sample["measure"])
        if previous is not None and "values" in sample:
            # A sample split to stay under the control's body cap.
            previous["values"] = previous["values"] + sample["values"]
        else:
            record[sample["measure"]] = dict(sample)

    invalid, valid = [], {}
    for key, record in sorted(launches.items()):
        surface, view, covers, version, run, rep, attempt = key
        problems = launch_problems(record, record_expected(record, expected), covers)
        config = (surface, view, covers, version)
        if problems:
            invalid.append({"surface": surface, "view": view, "covers": covers, "version": version,
                            "run": run, "rep": rep, "attempt": attempt, "problems": problems})
        else:
            valid.setdefault(config, []).append(record)

    rows, flags, not_measured = [], [], []
    for config, records in sorted(valid.items()):
        surface, view, covers, version = config
        label = f"{surface} {view} {covers} {version}"
        if len(records) < MIN_LAUNCHES:
            flags.append(f"{label}: fewer than {MIN_LAUNCHES} launches ({len(records)})")
        searches = sum(len(r.get("search_paint_ms", {}).get("values") or []) for r in records)
        if searches < MIN_SEARCH_SAMPLES:
            flags.append(f"{label}: fewer than {MIN_SEARCH_SAMPLES} search samples ({searches})")
        measured: dict[str, list[float]] = {}
        for record in records:
            for measure, sample in record.items():
                if measure in SCALARS:
                    values = measured.setdefault(measure, [])
                    if sample.get("value") is None:
                        reason = f"{label}: {measure} not measured ({sample.get('not_measured', 'no reason given')})"
                        if reason not in not_measured:
                            not_measured.append(reason)
                    else:
                        values.append(sample["value"])
                elif measure in POOLED:
                    measured.setdefault(measure, []).extend(v for v in sample["values"] if v is not None)
                elif measure == "cover_requests":
                    started, finished = sample["values"]
                    measured.setdefault("cover_requests_started", []).append(started)
                    measured.setdefault("cover_requests_finished", []).append(finished)
        for measure, values in measured.items():
            row = {"surface": surface, "view": view, "covers": covers, "version": version,
                   "measure": measure, "unit": UNITS[measure], "launches": len(records), "n": len(values),
                   "median": None,
                   "min": None, "max": None, "iqr": None, "p95": None}
            if values:
                row.update(median=percentile(values, 0.5), min=min(values), max=max(values),
                           iqr=percentile(values, 0.75) - percentile(values, 0.25))
                if measure in POOLED:
                    row["p95"] = percentile(values, 0.95)
            rows.append(row)
    return Summary(rows, invalid, flags, not_measured)


def record_expected(record: dict[str, dict], expected: dict[str, str]) -> dict[str, str]:
    """A run that scanned its own collection says which ids it expects."""
    for sample in record.values():
        if "expected" in sample:
            return sample["expected"]
    return expected


def number(value: float | None) -> str:
    if value is None:
        return "not measured"
    return f"{value:.0f}" if value >= 100 or value == int(value) else f"{value:.1f}"


def markdown(summary: Summary, environments: dict[str, dict], notes: str = "") -> str:
    out = [
        "# Library benchmark",
        "",
        "Generated by `scripts/bench/summarize.py`. Medians and spread over the valid launches;",
        "frame and search times are pooled over all of them. No threshold is applied to any duration.",
        "In a selftest run the shell also writes one report line for the first request of each path,",
        "cover requests included; every version measured pays for that.",
        f"A version marked with its launches has fewer than the required {MIN_LAUNCHES}: with one launch its",
        "\"median\" is a single observation (or the median within that one launch), with no known spread.",
    ]
    surfaces = sorted({r["surface"] for r in summary.rows}, key=lambda s: s != "native")
    for surface in surfaces:
        envs = [e for e in environments.values() if e.get("surface") == surface]
        out += ["", f"## Surface: {surface}", ""]
        for env in envs:
            out.append(
                f"- {env.get('os', '?')}, {env.get('webview', '?')}, {env.get('rendering', '?')} rendering, "
                f"{env.get('display', '?')}; {env.get('cpu', '?')}, {env.get('memory_gb', '?')} GiB; "
                f"window {env.get('window', '?')}; {env.get('date', '?')}; baseline "
                f"`{env.get('commits', {}).get('baseline', '?')}`, candidate "
                f"`{env.get('commits', {}).get('candidate', '?')}`")
        rows = [r for r in summary.rows if r["surface"] == surface]
        for measure in ORDER:
            table = sorted((r for r in rows if r["measure"] == measure),
                           key=lambda r: (r["view"], r["covers"] != "unprepared", r["version"] != "baseline"))
            if not table:
                continue
            pooled = measure in POOLED
            head = ["view", "covers", "version", "n", "median", "min", "max", "IQR"] + (["p95"] if pooled else [])
            out += ["", f"### {measure} ({UNITS[measure]})", "",
                    "| " + " | ".join(head) + " |", "|" + " --- |" * len(head)]
            for r in table:
                # Where the figure is read: too few launches to have a median or a spread.
                few = "" if r["launches"] >= MIN_LAUNCHES else (
                    " (one launch only)" if r["launches"] == 1 else f" ({r['launches']} launches only)")
                cells = [r["view"], r["covers"], r["version"] + few, str(r["n"])]
                cells += [number(r[k]) for k in ("median", "min", "max", "iqr")]
                if pooled:
                    cells.append(number(r["p95"]))
                out.append("| " + " | ".join(cells) + " |")
    native = {e.get("os_family") for e in environments.values() if e.get("surface") == "native"}
    out += ["", "## Not measured", ""]
    out += [f"- The desktop app's own window on {p}." for p in PLATFORMS if p not in native]
    out += [f"- {line}" for line in summary.not_measured]
    if summary.flags:
        out += ["", "## Short of the required repetitions", ""] + [f"- {f}" for f in summary.flags]
    if summary.invalid:
        out += ["", "## Invalid launches (not averaged)", ""]
        out += [f"- {i['surface']} {i['view']} {i['covers']} {i['version']}, repetition {i['rep']}, "
                f"attempt {i['attempt']}: {'; '.join(i['problems'])}" for i in summary.invalid]
    if notes.strip():
        out += ["", notes.strip()]
    return "\n".join(out) + "\n"


def load(directory: Path) -> tuple[list[dict], dict[str, dict]]:
    samples, environments = [], {}
    for path in sorted(directory.glob("*/samples.jsonl")):
        run = path.parent.name
        environments[run] = json.loads((path.parent / "environment.json").read_text(encoding="utf-8"))
        expected = environments[run].get("expected_ids", {})
        for line in path.read_text(encoding="utf-8").splitlines():
            if line.strip():
                samples.append({**json.loads(line), "run": run, "expected": expected})
    return samples, environments


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("directory", type=Path)
    args = ap.parse_args(argv)
    samples, environments = load(args.directory)
    if not samples:
        print("no samples found", file=sys.stderr)
        return 1
    notes = args.directory / "notes.md"
    text = markdown(summarize(samples, {}), environments,
                    notes.read_text(encoding="utf-8") if notes.is_file() else "")
    (args.directory / "summary.md").write_text(text, encoding="utf-8")
    print(f"wrote {(args.directory / 'summary.md').as_posix()}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
