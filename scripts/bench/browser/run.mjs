// Browser diagnostics of the Library benchmark: the same probe against a
// release `musaic-api` serving the same built UI, in Chromium. Results are
// labelled `browser` and are never the desktop app's. See ../README.md.
//
//   node run.mjs --baseline DIR --candidate DIR --library DIR --out DIR
//       [--work work/bench/browser] [--launches 5] [--views rows,tiles]
//
// A build directory holds a release `musaic-api` and `dist/`.
import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const { chromium } = createRequire(import.meta.url)("playwright");
const HERE = path.dirname(fileURLToPath(import.meta.url));
const { values: args } = parseArgs({
  options: {
    baseline: { type: "string" },
    candidate: { type: "string" },
    library: { type: "string" },
    out: { type: "string" },
    work: { type: "string", default: "work/bench/browser" },
    launches: { type: "string", default: "5" },
    views: { type: "string", default: "rows,tiles" },
    "baseline-commit": { type: "string", default: "?" },
    "candidate-commit": { type: "string", default: "?" },
    "time-budget": { type: "string" },
  },
});
for (const need of ["baseline", "candidate", "library", "out"]) {
  if (!args[need]) throw new Error(`--${need} is required`);
}

/** Only the temp directory or a `work` directory, never `~/.musaic`. */
function safe(p, what) {
  const real = path.resolve(p);
  const temp = fs.realpathSync(os.tmpdir());
  const config = path.join(os.homedir(), ".musaic");
  const inWork = real.split(path.sep).includes("work");
  if (real === config || real.startsWith(config + path.sep) || !(inWork || real.startsWith(temp + path.sep))) {
    throw new Error(`refused: ${what} must be inside the temp directory or a directory named work`);
  }
  return real;
}

const work = safe(args.work, "--work");
const library = safe(args.library, "--library");
const family = { linux: "linux", darwin: "macos" }[process.platform] ?? "windows";
const run = path.join(args.out, `${new Date().toISOString().slice(0, 10)}-browser-${family}`);
fs.mkdirSync(work, { recursive: true });
fs.mkdirSync(run, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const builds = { baseline: path.resolve(args.baseline), candidate: path.resolve(args.candidate) };

/** By version: two builds may lie in directories of the same name. */
function probedDist(version, view) {
  const build = builds[version];
  const into = path.join(work, "dist", `${version}-${view}`);
  fs.rmSync(into, { recursive: true, force: true });
  fs.cpSync(path.join(build, "dist"), into, { recursive: true });
  fs.copyFileSync(path.join(HERE, "..", "probe.js"), path.join(into, "probe.js"));
  const index = path.join(into, "index.html");
  const page = fs.readFileSync(index, "utf8");
  fs.writeFileSync(index, page.replace("<head>", `<head>\n    <script src="/probe.js" data-view="${view}"></script>`));
  return into;
}

const freePort = () =>
  new Promise((resolve) => {
    const s = net.createServer().listen(0, "127.0.0.1", () => {
      const { port } = s.address();
      s.close(() => resolve(port));
    });
  });

async function serve(build, config, dist, port) {
  const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("MUSAIC_")));
  const server = spawn(
    path.join(build, "musaic-api"),
    ["--config-dir", config, "--verification-memory-secrets", "--network", "offline", "--port", String(port)],
    { env: { ...env, MUSAIC_FRONTEND_DIR: dist }, stdio: "ignore" },
  );
  for (let i = 0; i < 600; i++) {
    try {
      if ((await fetch(`http://127.0.0.1:${port}/api/health`)).ok) return server;
    } catch {
      await sleep(100);
    }
  }
  server.kill();
  throw new Error("musaic-api did not start");
}

async function stop(server) {
  const gone = new Promise((r) => server.once("exit", r));
  server.kill("SIGTERM");
  await gone;
}

async function api(port, method, route, body) {
  const answer = await fetch(`http://127.0.0.1:${port}${route}`, {
    method,
    headers: { "content-type": "application/json", origin: `http://127.0.0.1:${port}` },
    body: body && JSON.stringify(body),
  });
  return (answer.headers.get("content-type") ?? "").includes("json") ? answer.json() : answer.arrayBuffer();
}

async function makeTemplate(build, dist) {
  const template = path.join(work, "template");
  const ready = path.join(work, "template.json");
  // Made from this collection, and not from a small trial one at the same path.
  const folders = fs.readdirSync(library, { withFileTypes: true }).filter((e) => e.isDirectory()).length;
  if (fs.existsSync(ready)) {
    const made = JSON.parse(fs.readFileSync(ready, "utf8"));
    if (made.library === library && made.albums === folders) return made;
  }
  fs.rmSync(template, { recursive: true, force: true });
  fs.mkdirSync(template, { recursive: true });
  const port = await freePort();
  const server = await serve(build, template, dist, port);
  try {
    await api(port, "POST", "/api/config", { library_dir: library });
    await api(port, "POST", "/api/scan/start");
    for (let quiet = 0; quiet < 5; ) {
      await sleep(2000);
      const scan = (await api(port, "GET", "/api/scan/status")).status;
      const pool = (await api(port, "GET", "/api/fingerprint-pool/status")).status;
      const sweep = (await api(port, "GET", "/api/checks/sweep")).status;
      const busy = ["running", "cancelling", "idle"].includes(scan) || pool === "running" || sweep !== "idle";
      quiet = busy ? 0 : quiet + 1;
    }
    const { albums } = await api(port, "GET", "/api/albums");
    const number = (a) => Number(a.dir_name.match(/Album (\d+)/)[1]);
    const ordered = [...albums].sort((a, b) => number(a) - number(b));
    for (const a of ordered) {
      if (a.has_embedded_cover || a.cover_file) await api(port, "GET", `/api/albums/${a.id}/cover?v=${a.dir_mtime}`);
    }
    const record = { library, albums: albums.length, expected: { first: ordered[0].id, last: ordered.at(-1).id } };
    fs.writeFileSync(ready, JSON.stringify(record));
    return record;
  } finally {
    await stop(server);
  }
}

/** Resident memory (MiB) of this process's descendants other than `not`. */
function browserMemory(not) {
  if (process.platform !== "linux") return null;
  const parent = new Map();
  const rss = new Map();
  for (const pid of fs.readdirSync("/proc").filter((e) => /^\d+$/.test(e))) {
    try {
      const status = fs.readFileSync(`/proc/${pid}/status`, "utf8");
      parent.set(Number(pid), Number(status.match(/^PPid:\s+(\d+)/m)[1]));
      rss.set(Number(pid), Number(status.match(/^VmRSS:\s+(\d+)/m)?.[1] ?? 0));
    } catch {
      /* gone */
    }
  }
  let total = 0;
  for (const [pid] of rss) {
    for (let p = parent.get(pid); p; p = parent.get(p)) {
      if (p === process.pid) {
        if (pid !== not) total += rss.get(pid);
        break;
      }
    }
  }
  return total / 1024;
}

async function launch(build, view, covers, config, dist, port, profile) {
  const server = await serve(build, config, dist, port);
  const samples = [];
  let done = false;
  let failure = null;
  let peak = 0;
  const context = await chromium.launchPersistentContext(profile, { viewport: { width: 1280, height: 860 } });
  try {
    const page = context.pages()[0] ?? (await context.newPage());
    await page.exposeFunction("__benchSink", (sample) => {
      if (sample.measure === "done") done = true;
      else if (sample.measure === "probe_error") failure = `probe error: ${sample.value}`;
      else samples.push(sample);
    });
    await page.goto(`http://127.0.0.1:${port}/`);
    const cdp = await context.newCDPSession(page);
    await cdp.send("Performance.enable");
    let heap = 0;
    for (const end = Date.now() + 900_000; !done && !failure && Date.now() < end; ) {
      peak = Math.max(peak, browserMemory(server.pid) ?? 0);
      const { metrics } = await cdp.send("Performance.getMetrics").catch(() => ({ metrics: [] }));
      heap = Math.max(heap, metrics.find((m) => m.name === "JSHeapUsedSize")?.value ?? 0);
      await sleep(100);
    }
    // Kept with the samples: they do not count, now or in the summary.
    if (!done) failure ??= "timed out";
    if (failure) samples.push({ measure: "failure", value: failure, unit: "text" });
    samples.push({ measure: "js_heap_mb", value: Math.round(heap / 104857.6) / 10, unit: "MiB" });
    samples.push(
      peak
        ? { measure: "peak_memory_mb", value: Math.round(peak * 10) / 10, unit: "MiB" }
        : { measure: "peak_memory_mb", value: null, not_measured: "only on Linux here", unit: "MiB" },
    );
    return { samples, version: context.browser()?.version() };
  } finally {
    await context.close();
    await stop(server);
  }
}

const began = Date.now();
const views = args.views.split(",");
const dists = {};
for (const v of Object.keys(builds)) for (const view of views) dists[`${v} ${view}`] = probedDist(v, view);
const record = await makeTemplate(builds.baseline, dists[`baseline ${views[0]}`]);
const samplesFile = path.join(run, "samples.jsonl");
/** Launches recorded by an earlier session: key → attempt → measure → sample. */
const recorded = new Map();
if (fs.existsSync(samplesFile)) {
  for (const line of fs.readFileSync(samplesFile, "utf8").split("\n").filter(Boolean)) {
    const s = JSON.parse(line);
    const key = `${s.version} ${s.view} ${s.covers} ${s.rep}`;
    if (!recorded.has(key)) recorded.set(key, new Map());
    const attempts = recorded.get(key);
    if (!attempts.has(s.attempt)) attempts.set(s.attempt, new Map());
    attempts.get(s.attempt).set(s.measure, s);
  }
}
const reached = JSON.stringify([record.expected.last, record.expected.first]);
/** As `launch_problems` in summarize.py. */
const isValid = (launch) =>
  !launch.has("failure") &&
  launch.get("first_albums_ms")?.value != null &&
  JSON.stringify(launch.get("scroll_reached")?.values) === reached;
const isDone = (key) => [...(recorded.get(key)?.values() ?? [])].some(isValid);
/** A number used twice would merge the samples of two launches. */
const nextAttempt = (key) => Math.max(0, ...(recorded.get(key)?.keys() ?? [])) + 1;
const envFile = path.join(run, "environment.json");
if (!fs.existsSync(envFile)) {
  const probe = await chromium.launch();
  const version = probe.version();
  await probe.close();
  const release = fs.existsSync("/etc/os-release")
    ? fs.readFileSync("/etc/os-release", "utf8").match(/^PRETTY_NAME="?([^"\n]*)/m)?.[1]
    : os.type();
  fs.writeFileSync(
    envFile,
    JSON.stringify(
      {
        date: new Date().toISOString().slice(0, 10),
        surface: "browser",
        os_family: { linux: "Linux", darwin: "macOS" }[process.platform] ?? "Windows",
        os: `${release} (kernel ${os.release()})`,
        webview: `Chromium ${version} (headless)`,
        cpu: `${os.cpus().length} x ${os.cpus()[0].model}`,
        memory_gb: Math.round(os.totalmem() / 107374182.4) / 10,
        display: "headless",
        rendering: "software",
        window: "1280x860",
        commits: { baseline: args["baseline-commit"], candidate: args["candidate-commit"] },
        fixture_albums: record.albums,
        expected_ids: record.expected,
      },
      null,
      2,
    ) + "\n",
  );
} else if (JSON.stringify(JSON.parse(fs.readFileSync(envFile, "utf8")).expected_ids) !== JSON.stringify(record.expected)) {
  console.error(`${run} holds samples of another collection: use another --out or delete it`);
  process.exit(1);
}

let pairMs = 0;
for (let rep = 1; rep <= Number(args.launches); rep++) {
  for (const view of views) {
    for (const version of rep % 2 ? ["baseline", "candidate"] : ["candidate", "baseline"]) {
      if (isDone(`${version} ${view} prepared ${rep}`)) continue;
      if (args["time-budget"] && Date.now() - began + pairMs > Number(args["time-budget"]) * 1000) {
        console.log("time budget reached; run the same command again to go on");
        process.exit(3);
      }
      const pairBegan = Date.now();
      const port = await freePort();
      const profile = path.join(work, "profile");
      fs.rmSync(profile, { recursive: true, force: true });
      for (const covers of ["unprepared", "prepared"]) {
        const config = path.join(work, "config");
        fs.rmSync(config, { recursive: true, force: true });
        fs.cpSync(path.join(work, "template"), config, { recursive: true });
        if (covers === "unprepared") fs.rmSync(path.join(config, "thumbs"), { recursive: true, force: true });
        const { samples } = await launch(builds[version], view, covers, config, dists[`${version} ${view}`], port, profile);
        const attempt = nextAttempt(`${version} ${view} ${covers} ${rep}`);
        const tag = { version, surface: "browser", view, covers, rep, attempt, port };
        fs.appendFileSync(samplesFile, samples.map((s) => JSON.stringify({ ...tag, ...s }) + "\n").join(""));
        const valid = isValid(new Map(samples.map((s) => [s.measure, s])));
        console.log(`${version} ${view} ${covers} rep ${rep} ${valid ? "done" : "INVALID"}`);
      }
      fs.rmSync(profile, { recursive: true, force: true });
      pairMs = Date.now() - pairBegan;
    }
  }
}
console.log("all configurations measured");
