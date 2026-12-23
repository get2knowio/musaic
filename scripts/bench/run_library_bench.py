"""Measure two prepared builds of the Library in the desktop app's own window.

    python3 scripts/bench/run_library_bench.py \\
        --baseline BUILD_DIR --candidate BUILD_DIR \\
        --library work/bench/library --out EVIDENCE_DIR

A build directory holds `musaic-desktop` (or `musaic-desktop.exe`), a release
build, and `dist/`, the built UI of the same commit. The procedure is in
README.md beside this file; what it must hold to is in
specs/010-virtualized-album-list/contracts/benchmark.md. Standard library only
(Windows also needs psutil for the memory measure). Nothing is built here, no
duration is compared with anything, and nothing is written to the output that
names a user, a host or a home directory.
"""
from __future__ import annotations

import argparse
import contextlib
import datetime
import hashlib
import json
import os
import platform
import random
import re
import shutil
import signal
import socket
import sqlite3
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import gen_bench_library as gen  # noqa: E402
import summarize  # noqa: E402

COVER_PATH = re.compile(r"^/api/albums/[^/]+/cover$")
VIEWS = ("rows", "tiles")
ATTEMPTS = 3


def refuse_unsafe(path: Path, what: str) -> Path:
    """Only the temp directory or a `work` directory, never `~/.musaic`."""
    real = path.expanduser().resolve()
    home_config = (Path.home() / ".musaic").resolve()
    if real == home_config or home_config in real.parents or not gen.work_or_temp(real):
        raise SystemExit(f"refused: {what} must be inside the temp directory or a directory named work")
    return real


class Log:
    def __init__(self, path: Path, hide: list[tuple[str, str]]):
        self.path, self.hide = path, hide

    def clean(self, line: str) -> str:
        for secret, label in self.hide:
            line = line.replace(secret, label)
        return line

    def __call__(self, line: str) -> None:
        line = self.clean(line)
        stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%H:%M:%SZ")
        with self.path.open("a", encoding="utf-8") as f:
            f.write(f"{stamp} {line}\n")
        print(line, flush=True)


# ---------- the app ----------

def binary(build: Path) -> Path:
    name = "musaic-desktop.exe" if os.name == "nt" else "musaic-desktop"
    path = build / name
    if not path.is_file() or not (build / "dist" / "index.html").is_file():
        raise SystemExit(f"{build}: expected {name} and dist/index.html")
    return path


def probed_dist(build: Path, into: Path, view: str) -> Path:
    """A copy of the built UI whose page loads the probe before the app."""
    shutil.rmtree(into, ignore_errors=True)
    shutil.copytree(build / "dist", into)
    shutil.copyfile(HERE / "probe.js", into / "probe.js")
    index = into / "index.html"
    page = index.read_text(encoding="utf-8")
    tag = f'<head>\n    <script src="/probe.js" data-view="{view}"></script>'
    if "<head>" not in page:
        raise SystemExit("index.html has no <head>")
    index.write_text(page.replace("<head>", tag, 1), encoding="utf-8")
    return into


def app_env() -> dict[str, str]:
    return {k: v for k, v in os.environ.items() if not k.startswith("MUSAIC_")}


def start(app: Path, config: Path, dist: Path, report: Path, port: int) -> subprocess.Popen:
    args = [str(app), "--config-dir", str(config), "--dev-memory-secrets", "--network", "offline",
            "--selftest-report", str(report), "--frontend-dir", str(dist), "--port", str(port)]
    return subprocess.Popen(args, env=app_env(), stdin=subprocess.DEVNULL,
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def stop(app: subprocess.Popen) -> None:
    """Stop the app this run started, and what it started."""
    helpers = descendants(app.pid)
    app.send_signal(signal.SIGTERM)
    try:
        app.wait(timeout=30)
    except subprocess.TimeoutExpired:
        app.kill()
        app.wait(timeout=30)
    time.sleep(0.5)
    for pid in helpers:
        if parent_of(pid) in (app.pid, 1):
            try:
                os.kill(pid, signal.SIGKILL)
            except OSError:
                pass


class Report:
    """The selftest report, read as it grows. It holds the launch token, which
    stays in memory and leaves with the file."""

    def __init__(self, path: Path):
        self.path, self.offset, self.events = path, 0, []

    def poll(self) -> list[dict]:
        new = []
        if self.path.is_file():
            with self.path.open("rb") as f:
                f.seek(self.offset)
                data = f.read()
            end = data.rfind(b"\n") + 1
            self.offset += end
            new = [json.loads(line) for line in data[:end].splitlines() if line.strip()]
        self.events += new
        return new


def api(port: int, method: str, path: str, body: object = None) -> object:
    """A request to the server that prepares the config dir."""
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}", method=method,
        data=None if body is None else json.dumps(body).encode(),
        headers={"Origin": f"http://127.0.0.1:{port}", "Content-Type": "application/json"})
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(request, timeout=600) as response:
        data = response.read()
    return json.loads(data) if data and response.headers.get_content_type() == "application/json" else data


def fingerprinted(config: Path) -> int:
    with contextlib.closing(sqlite3.connect(config / "library.db")) as db:
        return db.execute("SELECT count(*) FROM track_fingerprints").fetchone()[0]


def stand_in_fingerprints(config: Path) -> None:
    """Give every other album's track the first one's fingerprint.

    The app fingerprints one album each half second, so 10,000 would take hours,
    and until it has, every launch would be measured with that work running
    beside it. Fingerprints are compared inside one album only and the Library
    shows none, so one real value stands in for all.
    """
    with contextlib.closing(sqlite3.connect(config / "library.db")) as db, db:
        columns = "filename, fingerprint, duration_s, last_computed_at, fingerprint_impl"
        db.execute(
            f"INSERT OR IGNORE INTO track_fingerprints (album_id, {columns}) "
            f"SELECT albums.id, {columns} FROM albums, (SELECT {columns} FROM track_fingerprints LIMIT 1)")


def port_is_free(port: int) -> bool:
    with socket.socket() as s:
        try:
            s.bind(("127.0.0.1", port))
        except OSError:
            return False
    return True


def new_port(used_file: Path) -> int:
    """A port no launch of this or an earlier session used (see README.md)."""
    used = set(used_file.read_text().split()) if used_file.is_file() else set()
    while True:
        port = random.SystemRandom().randrange(20000, 32000)
        if str(port) not in used and port_is_free(port):
            with used_file.open("a") as f:
                f.write(f"{port}\n")
            return port


# ---------- memory ----------

def parent_of(pid: int) -> int | None:
    try:
        stat = Path(f"/proc/{pid}/stat").read_text()
        return int(stat.rsplit(")", 1)[1].split()[1])
    except (OSError, IndexError, ValueError):
        return None


def descendants(pid: int) -> list[int]:
    if sys.platform != "linux":
        return []
    children: dict[int, list[int]] = {}
    for entry in os.listdir("/proc"):
        if entry.isdigit():
            parent = parent_of(int(entry))
            if parent is not None:
                children.setdefault(parent, []).append(int(entry))
    out, todo = [], [pid]
    while todo:
        found = children.get(todo.pop(), [])
        out += found
        todo += found
    return out


class Memory:
    """Resident memory of the app and its webview processes."""

    def __init__(self) -> None:
        self.method, self.reason, self.before = "", "", set()
        if sys.platform == "linux":
            self.method = "VmRSS of the app's process and its descendants (/proc)"
        elif sys.platform == "darwin":
            self.method = ("ps RSS of the app plus the com.apple.WebKit processes that appeared "
                           "with the launch (the system starts them, so they are not its children)")
        else:
            try:
                import psutil  # noqa: F401

                self.method = "psutil RSS of the app's process and its descendants"
            except ImportError:
                self.reason = "psutil is not installed"

    def before_launch(self) -> None:
        if sys.platform == "darwin":
            self.before = set(self.webkit())

    def webkit(self) -> dict[int, int]:
        out = subprocess.run(["ps", "-axo", "pid=,rss=,comm="], capture_output=True, text=True).stdout
        found = {}
        for line in out.splitlines():
            fields = line.split(None, 2)
            if len(fields) == 3 and "com.apple.WebKit." in fields[2]:
                found[int(fields[0])] = int(fields[1])
        return found

    def sample(self, pid: int) -> float | None:
        """MiB, or None when the webview's processes cannot be attributed."""
        if sys.platform == "linux":
            total = 0
            for p in [pid, *descendants(pid)]:
                try:
                    for line in Path(f"/proc/{p}/status").read_text().splitlines():
                        if line.startswith("VmRSS:"):
                            total += int(line.split()[1])
                except OSError:
                    pass
            return total / 1024
        if sys.platform == "darwin":
            helpers = {p: kb for p, kb in self.webkit().items() if p not in self.before}
            if not helpers:
                self.reason = "no WebKit process appeared with the launch"
                return None
            own = subprocess.run(["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True).stdout
            return (sum(helpers.values()) + int(own.strip() or 0)) / 1024
        if self.reason:
            return None
        import psutil

        try:
            process = psutil.Process(pid)
            return sum(p.memory_info().rss for p in [process, *process.children(recursive=True)]) / 1048576
        except psutil.Error:
            return None


# ---------- one launch ----------

def launch(app: Path, config: Path, dist: Path, report_path: Path, port: int, memory: Memory,
           timeout: float) -> tuple[list[dict], str | None]:
    """The samples of one launch, and why it failed when it did."""
    report_path.unlink(missing_ok=True)
    report = Report(report_path)
    memory.before_launch()
    process = start(app, config, dist, report_path, port)
    samples, served, peak, failure, done = [], set(), 0.0, None, False
    deadline = time.monotonic() + timeout
    next_read = 0.0
    try:
        while not done:
            value = memory.sample(process.pid)
            peak = max(peak, value or 0.0)
            if time.monotonic() >= next_read:
                next_read = time.monotonic() + 0.5
                for event in report.poll():
                    if event["event"] == "bench-sample":
                        sample = {k: v for k, v in event.items() if k not in ("event", "ts")}
                        if sample["measure"] == "done":
                            done = True
                        elif sample["measure"] == "probe_error":
                            failure = f"probe error: {sample['value']}"
                        else:
                            samples.append(sample)
                    elif event["event"] == "request" and COVER_PATH.match(event.get("path", "")):
                        served.add(event["path"])
                    elif event["event"] == "boot-failed":
                        failure, done = f"boot failed: {event.get('error')}", True
            if process.poll() is not None and not done:
                failure, done = f"the app exited with {process.returncode}", True
            if time.monotonic() > deadline and not done:
                failure, done = "timed out", True
            time.sleep(0.1)
    finally:
        if process.poll() is None:
            stop(process)
        report_path.unlink(missing_ok=True)
    samples.append({"measure": "cover_requests_served", "value": len(served), "unit": "count"})
    memory_sample = {"measure": "peak_memory_mb", "value": round(peak, 1) or None, "unit": "MiB"}
    if not peak:
        memory_sample["not_measured"] = memory.reason or "no sample"
    samples.append(memory_sample)
    return samples, failure


# ---------- the template config ----------

def make_template(app: Path, dist: Path, work: Path, library: Path, log: Log) -> dict:
    """Scan the collection once; every launch runs on a copy of the result."""
    template = work / "template"
    ready = work / "template.json"
    digest = gen.digest(library)
    if ready.is_file() and template.is_dir():
        record = json.loads(ready.read_text())
        # The digest too: a small trial collection is often made at the same path.
        if record["library"] == str(library) and record.get("digest") == digest:
            return record
    shutil.rmtree(template, ignore_errors=True)
    template.mkdir(parents=True)
    log("scanning the collection into the config template")
    # With the server beside the app when there is one: no window redraws
    # through the hour the fingerprinting of 10,000 albums takes.
    server = app.with_name(app.name.replace("desktop", "api"))
    if not server.is_file():
        raise SystemExit(f"{server.name} is needed beside the app to prepare the config dir")

    def serve() -> tuple[subprocess.Popen, int]:
        port = new_port(work / "ports-used.txt")
        process = subprocess.Popen(
            [str(server), "--config-dir", str(template), "--verification-memory-secrets", "--network", "offline",
             "--port", str(port)],
            env={**app_env(), "MUSAIC_FRONTEND_DIR": str(dist)},
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        end = time.monotonic() + 120
        while True:
            time.sleep(0.2)
            try:
                api(port, "GET", "/api/health")
                return process, port
            except OSError:
                if time.monotonic() > end or process.poll() is not None:
                    stop(process)
                    raise SystemExit("the server did not start") from None

    def wait(port: int, *, pool: bool) -> None:
        """Until the scan and the checks, and with `pool` the fingerprinting, are over."""
        quiet = 0
        while quiet < 5:
            time.sleep(2)
            busy = api(port, "GET", "/api/scan/status")["status"] in ("running", "cancelling", "idle")
            if pool:
                busy = (busy or api(port, "GET", "/api/fingerprint-pool/status")["status"] == "running"
                        or api(port, "GET", "/api/checks/sweep")["status"] != "idle")
            quiet = 0 if busy else quiet + 1

    process, port = serve()
    try:
        api(port, "POST", "/api/config", {"library_dir": str(library)})
        api(port, "POST", "/api/scan/start")
        wait(port, pool=False)
        end = time.monotonic() + 600
        while not fingerprinted(template):  # one real fingerprint to stand in for the others
            if time.monotonic() > end:
                raise SystemExit("no track was fingerprinted")
            time.sleep(1)
    finally:
        stop(process)
    stand_in_fingerprints(template)
    process, port = serve()
    try:
        api(port, "POST", "/api/scan/start")
        wait(port, pool=True)
        albums = api(port, "GET", "/api/albums")["albums"]
        by_name = {a["dir_name"]: a["id"] for a in albums}
        plan = gen.plan(len(albums))
        expected = {"first": by_name[plan[0].folder], "last": by_name[plan[-1].folder]}
        for album in albums:  # thumbnails for the whole collection
            if album["has_embedded_cover"] or album["cover_file"]:
                api(port, "GET", f"/api/albums/{album['id']}/cover?v={album['dir_mtime']}")
    finally:
        stop(process)
    record = {"library": str(library), "digest": digest, "expected": expected, "albums": len(albums)}
    ready.write_text(json.dumps(record))
    log(f"template ready: {len(albums)} albums")
    return record


# ---------- the environment ----------

def command_output(*args: str) -> str:
    try:
        return subprocess.run(list(args), capture_output=True, text=True, timeout=20).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return ""


def build_digest(build: Path) -> str:
    """Tells one build from another: the app's binary and its built UI."""
    h = hashlib.sha256(binary(build).read_bytes())
    h.update(gen.digest(build / "dist").encode())
    return h.hexdigest()


def environment(args: argparse.Namespace, record: dict, builds: dict[str, str], memory: Memory) -> dict:
    family = {"Linux": "Linux", "Darwin": "macOS", "Windows": "Windows"}.get(platform.system(), platform.system())
    cpu, memory_gb, model, os_name, webview = platform.processor(), None, "unknown", platform.platform(terse=True), "?"
    if family == "Linux":
        info = Path("/proc/cpuinfo").read_text()
        match = re.search(r"model name\s*:\s*(.+)", info)
        cpu = f"{os.cpu_count()} x {match.group(1) if match else platform.machine()}"
        kb = re.search(r"MemTotal:\s*(\d+)", Path("/proc/meminfo").read_text())
        memory_gb = round(int(kb.group(1)) / 1048576, 1) if kb else None
        release = dict(re.findall(r'^(\w+)="?([^"\n]*)"?', Path("/etc/os-release").read_text(), re.M))
        os_name = f"{release.get('PRETTY_NAME', 'Linux')} (kernel {platform.release()})"
        product = Path("/sys/class/dmi/id/product_name")
        model = product.read_text().strip() if product.is_file() else "virtual machine or container"
        webview = "WebKitGTK " + (command_output("dpkg-query", "-W", "-f=${Version}", "libwebkit2gtk-4.1-0") or "?")
    elif family == "macOS":
        cpu = command_output("sysctl", "-n", "machdep.cpu.brand_string")
        memory_gb = round(int(command_output("sysctl", "-n", "hw.memsize") or 0) / 1073741824, 1)
        model = command_output("sysctl", "-n", "hw.model")
        os_name = f"macOS {platform.mac_ver()[0]}"
        webview = "WKWebView " + command_output(
            "defaults", "read", "/System/Library/Frameworks/WebKit.framework/Resources/Info", "CFBundleVersion")
    else:
        webview = "WebView2 (version: see README.md)"
    digest = record["digest"]
    committed = json.loads(gen.DIGEST_FILE.read_text()) if gen.DIGEST_FILE.is_file() else {}
    return {
        "date": datetime.date.today().isoformat(), "surface": args.surface, "os_family": family, "os": os_name,
        "webview": webview, "machine": model, "cpu": cpu, "memory_gb": memory_gb, "display": args.display,
        "rendering": args.rendering, "window": "1280x860",
        "commits": {"baseline": args.baseline_commit, "candidate": args.candidate_commit},
        "builds": builds,
        "fixture_albums": record["albums"], "fixture_digest": digest,
        "fixture_matches_committed_digest": digest == committed.get("library_digest"),
        "tool_versions": committed.get("tool_versions", {}), "python": platform.python_version(),
        "memory_attribution": memory.method or f"not measured: {memory.reason}",
        "expected_ids": record["expected"],
    }


# ---------- the runs ----------

def refuse_other_setup(env_file: Path, record: dict, builds: dict[str, str]) -> None:
    """Samples of another collection or another build are never added to."""
    before = json.loads(env_file.read_text())
    if before.get("expected_ids") != record["expected"]:
        raise SystemExit(f"{env_file.parent} holds samples of another collection: use another --out or delete it")
    if "builds" not in before:
        raise SystemExit(f"{env_file.parent} does not say which builds it holds samples of: use another --out")
    for version, digest in before["builds"].items():
        if builds.get(version, digest) != digest:
            raise SystemExit(f"{env_file.parent} holds samples of another {version} build: use another --out or delete it")


def done_launches(samples_file: Path) -> dict[tuple, dict]:
    done: dict[tuple, dict] = {}
    if samples_file.is_file():
        for line in samples_file.read_text().splitlines():
            s = json.loads(line)
            key = (s["version"], s["view"], s["covers"], s["rep"])
            record = done.setdefault(key, {})
            record.setdefault(s.get("attempt", 1), {})[s["measure"]] = s
    return done


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--baseline", required=True, type=Path)
    ap.add_argument("--candidate", required=True, type=Path)
    ap.add_argument("--library", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path, help="evidence directory; a run directory is made in it")
    ap.add_argument("--work", type=Path, default=Path("work/bench/run"))
    ap.add_argument("--surface", choices=["native"], default="native", help="browser: see browser/run.mjs")
    ap.add_argument("--launches", type=int, default=5)
    ap.add_argument("--views", default=",".join(VIEWS))
    ap.add_argument("--versions", default="baseline,candidate")
    ap.add_argument("--display", default="physical display")
    ap.add_argument("--rendering", default="hardware")
    ap.add_argument("--baseline-commit", default="?")
    ap.add_argument("--candidate-commit", default="?")
    ap.add_argument("--launch-timeout", type=float, default=900)
    ap.add_argument("--time-budget", type=float, help="stop before a launch pair would exceed this; run again to go on")
    return ap.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    began = time.monotonic()
    work = refuse_unsafe(args.work, "--work")
    library = refuse_unsafe(args.library, "--library")
    work.mkdir(parents=True, exist_ok=True)
    versions = args.versions.split(",")
    views = args.views.split(",")
    builds = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    apps = {v: binary(builds[v]) for v in versions}
    family = {"linux": "linux", "darwin": "macos"}.get(sys.platform, "windows")
    existing = sorted(args.out.glob(f"*-{args.surface}-{family}")) if args.out.is_dir() else []
    run = existing[-1] if existing else args.out / f"{datetime.date.today().isoformat()}-{args.surface}-{family}"
    run.mkdir(parents=True, exist_ok=True)
    repo = HERE.parent.parent
    log = Log(run / "run.log", [(str(work), "<work>"), (str(repo), "<repo>"), (str(Path.home()), "<home>"),
                                (str(builds["baseline"]), "<baseline>"), (str(builds["candidate"]), "<candidate>")])
    log.hide.sort(key=lambda pair: -len(pair[0]))
    dists = {(v, view): probed_dist(builds[v], work / "dist" / f"{v}-{view}", view)
             for v in versions for view in views}
    first = versions[0]
    record = make_template(apps[first], builds[first] / "dist", work, library, log)
    memory = Memory()
    env_file = run / "environment.json"
    digests = {v: build_digest(builds[v]) for v in versions}
    if env_file.is_file():
        refuse_other_setup(env_file, record, digests)
    else:
        env_file.write_text(json.dumps(environment(args, record, digests, memory), indent=2, sort_keys=True) + "\n")
    samples_file = run / "samples.jsonl"
    done = done_launches(samples_file)

    def one(version: str, view: str, covers: str, rep: int, attempt: int, port: int) -> list[str]:
        config = work / "config"
        shutil.rmtree(config, ignore_errors=True)
        shutil.copytree(work / "template", config, symlinks=True)
        (config / "agent-instance.json").unlink(missing_ok=True)
        if covers == "unprepared":
            shutil.rmtree(config / "thumbs", ignore_errors=True)
        start_at = time.monotonic()
        log(f"launch {version} {view} {covers} rep {rep} attempt {attempt} port {port}")
        samples, failure = launch(apps[version], config, dists[(version, view)], work / "report.jsonl", port,
                                  memory, args.launch_timeout)
        if failure:  # kept with the samples: they do not count, now or in the summary
            samples.append({"measure": "failure", "value": log.clean(failure), "unit": "text"})
        tag = {"version": version, "surface": args.surface, "view": view, "covers": covers, "rep": rep,
               "attempt": attempt, "port": port}
        with samples_file.open("a", encoding="utf-8") as f:
            for sample in samples:
                f.write(json.dumps({**tag, **sample}, sort_keys=True) + "\n")
        shutil.rmtree(config, ignore_errors=True)
        by_measure = {s["measure"]: s for s in samples}
        problems = summarize.launch_problems(by_measure, record["expected"], covers)
        log(f"  {time.monotonic() - start_at:.0f} s, "
            + ("valid" if not problems else "INVALID: " + "; ".join(problems)))
        return problems

    pair_seconds = 0.0
    for rep in range(1, args.launches + 1):
        for view in views:
            for version in versions if rep % 2 else list(reversed(versions)):
                before = {c: done.get((version, view, c, rep), {}) for c in ("unprepared", "prepared")}
                valid = {c: [a for a, launched in attempts.items()
                             if not summarize.launch_problems(launched, record["expected"], c)]
                         for c, attempts in before.items()}
                if valid["prepared"]:
                    continue
                # Attempts go on from those recorded: a number used twice would
                # merge the samples of two launches.
                following = {c: max(attempts, default=0) + 1 for c, attempts in before.items()}
                if args.time_budget and time.monotonic() - began + pair_seconds > args.time_budget:
                    log("time budget reached; run the same command again to go on")
                    return 3
                pair_began = time.monotonic()
                port = None
                if valid["unprepared"]:
                    port = next(iter(before["unprepared"][valid["unprepared"][-1]].values()))["port"]
                if port is None:
                    for attempt in range(following["unprepared"], following["unprepared"] + ATTEMPTS):
                        port = new_port(work / "ports-used.txt")
                        if not one(version, view, "unprepared", rep, attempt, port):
                            break
                    else:
                        log(f"giving up on {version} {view} rep {rep}")
                        return 1
                if one(version, view, "prepared", rep, following["prepared"], port):
                    return 1
                pair_seconds = time.monotonic() - pair_began
    log("all configurations measured")
    return 0


if __name__ == "__main__":
    sys.exit(main())
