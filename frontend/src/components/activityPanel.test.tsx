/**
 * The Activity panel (#332): one global entry for background work, opened
 * over whatever page is current, fed only by the streams the app already
 * has open (no polling).
 *
 *  - several activities at once: the toolbar names the first and counts
 *    the rest, the panel lists each with its own state;
 *  - a scan started away from Library is followed to completion there,
 *    without leaving the page;
 *  - stale and unavailable progress say so;
 *  - Cancel only where the API can (scan, a waiting or running research
 *    request, through the research cancel, never a delete);
 *  - Clear counts research requests (the jobs stream's `clearable`);
 *  - keyboard: the control opens it, focus moves in, Escape closes it and
 *    focus returns to the control;
 *  - a Fix all batch of research requests appears once, with its size,
 *    counts and Cancel.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";

vi.mock("sonner", () => ({ toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }) }));

import { toast } from "sonner";
import ActivityPanel from "@/components/ActivityPanel";
import { AlbumBatchAnnouncer } from "@/components/AlbumBatches";
import Titlebar from "@/components/Titlebar";
import { CHECK_SWEEP_STATUS_KEY } from "@/hooks/useCheckSweepStatus";
import { useChecksStream } from "@/hooks/useChecksStream";
import { useLibraryEventsStream } from "@/hooks/useLibraryEventsStream";
import { getAlbumChanges, resetAlbumChanges } from "@/lib/albumChanges";
import { FINGERPRINT_POOL_STATUS_KEY } from "@/hooks/useFingerprintPoolStatus";
import { QUEUE_STATE_QUERY_KEY } from "@/hooks/useJobs";
import { useScanFollower } from "@/hooks/useScanFollower";
import {
  bulkSummary,
  jobsSummary,
  scanSummary,
  sweepSummary,
  toolbarText,
} from "@/lib/activityModel";
import { getActivityPanel, openActivityPanel, resetActivityPanel } from "@/lib/activityPanel";
import { resetBulkRuns } from "@/lib/bulkRuns";
import {
  IDLE_SCAN,
  getScanActivity,
  noteScanEvent,
  noteScanStarting,
  reduceScan,
  requestScanFollow,
  resetScanActivity,
} from "@/lib/scanActivity";
import { resetScanSession } from "@/lib/scanSession";
import { resetStreamHealth } from "@/lib/streamHealth";
import { makeJob } from "@/test/fixtures";
import { albumRow, requestItem, snapshot } from "@/test/reviewSnapshot";
import { MockEventSource } from "@/test/setup";
import type { BatchDetail, BatchSummary, DelegatedWorkItem } from "@/lib/api";
import { save, step } from "@/test/editions";
import { batchDetail, batchRun, result } from "@/test/batches";
import type { AlbumSave, AppConfig, CheckSweepStatus, FingerprintPoolStatus, Job } from "@/lib/types";

const sweep = (over: Partial<CheckSweepStatus> = {}): CheckSweepStatus => ({
  status: "idle",
  total: 0,
  completed: 0,
  current_check: null,
  started_at: null,
  completed_at: null,
  ...over,
});

const pool = (over: Partial<FingerprintPoolStatus> = {}): FingerprintPoolStatus => ({
  status: "idle",
  library_dir: "/m",
  total: 0,
  completed: 0,
  errors: 0,
  current_album_id: null,
  started_at: null,
  completed_at: null,
  skip_reason: null,
  ...over,
});

function client(
  opts: { jobs?: Job[]; sweep?: CheckSweepStatus; pool?: FingerprintPoolStatus; clearable?: number; batches?: BatchSummary[] } = {},
) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["config"], { library_dir: "/m", exists: true } as AppConfig);
  qc.setQueryData(["jobs"], opts.jobs ?? []);
  qc.setQueryData(QUEUE_STATE_QUERY_KEY, { running: 0, queued: 0, clearable: opts.clearable ?? 0 });
  qc.setQueryData(CHECK_SWEEP_STATUS_KEY, opts.sweep ?? sweep());
  qc.setQueryData(FINGERPRINT_POOL_STATUS_KEY, opts.pool ?? pool());
  qc.setQueryData(["research", "batches"], opts.batches ?? []);
  qc.setQueryData(["checks"], [{ meta: { id: "no-cover-art", label: "No cover art" }, open_count: 0, last_run: null }]);
  return qc;
}

type Handler = (url: string, init?: RequestInit) => Response | undefined;

function stubFetch(handler: Handler = () => undefined) {
  const calls: { url: string; method: string }[] = [];
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input);
    calls.push({ url, method: init?.method ?? "GET" });
    const r = handler(url, init);
    if (r) return r;
    if (url === "/api/scan/status") return json({ status: "idle", total: 0, scanned: 0, error: null });
    return new Response("{}", { status: 404 });
  });
  vi.stubGlobal("fetch", fetchMock);
  return calls;
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

function Where() {
  const l = useLocation();
  return <div data-testid="where">{l.pathname + l.search}</div>;
}

/** What App mounts for activity: the streams' followers and the panel. */
function Host() {
  useScanFollower();
  useLibraryEventsStream();
  useChecksStream();
  return <ActivityPanel />;
}

function renderApp(url: string, qc = client()) {
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[url]}>
        <Titlebar />
        <Where />
        <Host />
        <Routes>
          <Route path="/settings" element={<button>Settings field</button>} />
          <Route path="/review" element={<div>Review page</div>} />
          <Route path="/library/*" element={<div>Library page</div>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return qc;
}

const toggle = () => document.getElementById("activity-toggle") as HTMLButtonElement;
const toggleText = () => toggle().querySelector("[data-activity-text]")!.textContent;
const where = () => screen.getByTestId("where").textContent;
const card = (id: string) => document.querySelector(`[data-activity="${id}"]`) as HTMLElement;
const stateOf = (id: string) => card(id).querySelector("[data-activity-state]")!.getAttribute("data-activity-state");

beforeEach(() => {
  resetActivityPanel();
  resetScanActivity();
  resetScanSession();
  resetBulkRuns();
  resetStreamHealth();
  resetAlbumChanges();
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

describe("several activities at once", () => {
  it("the toolbar names the first and counts the rest; the panel gives each its own state", async () => {
    stubFetch();
    renderApp(
      "/review",
      client({
        sweep: sweep({ status: "waiting", total: 12, completed: 3 }),
        pool: pool({ status: "running", total: 50, completed: 10 }),
        jobs: [
          makeJob({ id: "run", status: "running", job_type: "metadata", album_title: "Running album" }),
          makeJob({ id: "q", status: "queued", job_type: "cover", album_title: "Queued album" }),
        ],
      }),
    );
    act(() => {
      noteScanStarting();
      noteScanEvent({ type: "start", library_dir: "/m", total: 180, cached_count: 0, force: true });
      noteScanEvent({ type: "progress", scanned: 42, total: 180 });
    });
    expect(toggleText()).toBe("Scanning · 42 of 180 +3");
    expect(toggle()).toHaveAccessibleName("Activity: Scanning · 42 of 180 +3");

    fireEvent.click(toggle());
    const panel = await screen.findByRole("dialog", { name: "Activity" });
    expect(where()).toBe("/review");
    expect(stateOf("scan")).toBe("running");
    expect(stateOf("checks")).toBe("waiting");
    expect(stateOf("fingerprint")).toBe("running");
    expect(stateOf("jobs")).toBe("running");
    expect(within(card("scan")).getByRole("progressbar")).toHaveAttribute("aria-valuetext", "42 of 180");
    expect(within(card("fingerprint")).getByRole("progressbar")).toHaveAttribute("aria-valuetext", "10 of 50");

    // Cancel only where the API has one: the scan and the research
    // requests still waiting or running.
    expect(within(card("scan")).getByRole("button", { name: "Cancel scan" })).toBeEnabled();
    expect(within(card("checks")).queryByRole("button")).toBeNull();
    expect(within(card("fingerprint")).queryByRole("button")).toBeNull();
    expect(within(card("jobs")).getByText("Research requests")).toBeInTheDocument();
    expect(within(panel).queryByRole("button", { name: /Resume/ })).toBeNull();
    const jobs = within(panel).getByRole("list", { name: "Research requests in progress" });
    const rows = within(jobs).getAllByRole("listitem");
    expect(rows.map((r) => r.getAttribute("data-activity-job")).sort()).toEqual(["q", "run"]);
    const running = rows.find((r) => r.getAttribute("data-activity-job") === "run")!;
    const queued = rows.find((r) => r.getAttribute("data-activity-job") === "q")!;
    expect(within(running).getByRole("button", { name: /^Cancel the metadata research request/ })).toBeInTheDocument();
    expect(within(queued).getByRole("button", { name: /^Cancel the cover art research request/ })).toBeInTheDocument();
  });

  it("cancels the scan through the API and shows it stopping, then stopped", async () => {
    const calls = stubFetch((url) =>
      url === "/api/scan/cancel" ? json({ outcome: "requested", scan: { status: "cancelling" } }) : undefined,
    );
    renderApp("/settings");
    act(() => {
      noteScanStarting();
      noteScanEvent({ type: "start", library_dir: "/m", total: 10, cached_count: 0, force: false });
    });
    act(() => openActivityPanel());
    fireEvent.click(await screen.findByRole("button", { name: "Cancel scan" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Cancelling…" })).toBeDisabled());
    expect(calls).toContainEqual({ url: "/api/scan/cancel", method: "POST" });
    act(() =>
      noteScanEvent({ type: "cancelled", reason: "cancelled", phase: "walk", scanned: 4, total: 10, detail: "cancelled" }),
    );
    expect(stateOf("scan")).toBe("stopped");
    expect(card("scan").textContent).toMatch(/Nothing was saved/);
  });
});

describe("a scan started away from Library", () => {
  it("is followed to completion on Settings, and the user stays there", async () => {
    stubFetch((url) =>
      url === "/api/scan/rescan" ? json({ status: "scan started", library_dir: "/m" }) : undefined,
    );
    renderApp("/settings");
    expect(toggleText()).toBe("Activity");

    fireEvent.click(screen.getByRole("button", { name: "Rescan" }));
    // The follower joins the scan (it was started by the rescan) on the
    // follow-only endpoint, which never starts one.
    const es = await waitFor(() => {
      const s = MockEventSource.instances.find((i) => i.url === "/api/scan/follow");
      if (!s) throw new Error("not following yet");
      return s;
    });
    act(() => {
      es.emit("start", { library_dir: "/m", total: 10, cached_count: 0, force: true });
      es.emit("progress", { scanned: 3, total: 10 });
    });
    expect(toggleText()).toBe("Scanning · 3 of 10");
    expect(where()).toBe("/settings");

    act(() => es.emit("done", { count: 10, marked_missing_count: 2, scanned_at: "2026-11-20T00:00:00Z" }));
    expect(toggleText()).toBe("Activity");
    expect(es.closed).toBe(true);
    expect(where()).toBe("/settings");

    fireEvent.click(toggle());
    await screen.findByRole("dialog", { name: "Activity" });
    expect(stateOf("scan")).toBe("completed");
    // The result links to the affected albums.
    const missing = within(card("scan")).getByRole("link", { name: "Show 2 missing albums" });
    expect(missing).toHaveAttribute("href", "/library?filter=missing");
    fireEvent.click(missing);
    expect(where()).toBe("/library?filter=missing");
    expect(getActivityPanel().open).toBe(false);
  });

  it("a scan already running at startup is joined; none is started just to look", async () => {
    stubFetch((url) =>
      url === "/api/scan/status" ? json({ status: "running", total: 20, scanned: 5, error: null }) : undefined,
    );
    renderApp("/review");
    await waitFor(() => expect(toggleText()).toBe("Scanning · 5 of 20"));
    expect(MockEventSource.instances.filter((i) => i.url === "/api/scan/follow")).toHaveLength(1);
    // The follower never opens the stream that starts a scan.
    expect(MockEventSource.instances.some((i) => i.url === "/api/scan/stream")).toBe(false);
  });

  it("a follower that finds no scan to follow goes back to idle", async () => {
    stubFetch();
    renderApp("/settings");
    act(() => {
      noteScanStarting();
      requestScanFollow();
    });
    const es = await waitFor(() => {
      const s = MockEventSource.instances.find((i) => i.url === "/api/scan/follow");
      if (!s) throw new Error("not following yet");
      return s;
    });
    act(() => es.emit("idle", { status: "idle", total: 0, scanned: 0, error: null }));
    expect(es.closed).toBe(true);
    expect(getScanActivity().phase).toBe("idle");
    expect(toggleText()).toBe("Activity");
    expect(MockEventSource.instances.some((i) => i.url === "/api/scan/stream")).toBe(false);
  });

  it("opens no scan stream when no scan runs", async () => {
    const calls = stubFetch();
    renderApp("/review");
    await waitFor(() => expect(calls.some((c) => c.url === "/api/scan/status")).toBe(true));
    expect(MockEventSource.instances.some((i) => i.url === "/api/scan/stream")).toBe(false);
    expect(MockEventSource.instances.some((i) => i.url === "/api/scan/follow")).toBe(false);
  });
});

describe("honest states", () => {
  it("a lost checks stream turns running progress into 'out of date'", async () => {
    stubFetch();
    renderApp("/review", client({ sweep: sweep({ status: "running", total: 8, completed: 2 }) }));
    const es = MockEventSource.instances.find((i) => i.url === "/api/checks/stream")!;
    act(() => es.emit("open"));
    expect(toggleText()).toBe("Checking · 2 of 8");
    act(() => es.emit("error"));
    expect(toggle()).toHaveAccessibleName("Activity: Checking · 2 of 8 (out of date)");
    act(() => openActivityPanel());
    await screen.findByRole("dialog", { name: "Activity" });
    expect(stateOf("checks")).toBe("stale");
    expect(within(card("checks")).getByRole("progressbar")).toHaveAttribute("aria-valuetext", "2 of 8 (out of date)");
    // The next event means it is live again.
    act(() => es.emit("sweep", sweep({ status: "running", total: 8, completed: 3 })));
    expect(stateOf("checks")).toBe("running");
  });

  it("a scan whose connection broke is not reported as finished or failed", async () => {
    const calls = stubFetch();
    renderApp("/review");
    // The app's first read of the scan's state answers before the loss.
    await waitFor(() => expect(calls.some((c) => c.url === "/api/scan/status")).toBe(true));
    await act(() => new Promise<void>((r) => setTimeout(r, 10)));
    act(() => {
      noteScanStarting();
      noteScanEvent({ type: "start", library_dir: "/m", total: 10, cached_count: 0, force: false });
      noteScanEvent({ type: "progress", scanned: 6, total: 10 });
      noteScanEvent({ type: "error", detail: "Scan stream error", lost: true });
    });
    act(() => openActivityPanel());
    await screen.findByRole("dialog", { name: "Activity" });
    expect(stateOf("scan")).toBe("stale");
    expect(card("scan").textContent).toMatch(/may still be running/);
    expect(within(card("scan")).getByRole("button", { name: "Check again" })).toBeInTheDocument();
  });

  it("status that never loaded is unavailable, not idle", () => {
    expect(sweepSummary(undefined, { failed: true, health: { state: "unknown", lastEventAt: null } }).state).toBe(
      "unavailable",
    );
  });
});

describe("keyboard", () => {
  it("opens from the toolbar control, moves focus in, hides the page behind, Escape closes and returns focus", async () => {
    stubFetch();
    renderApp("/settings");
    const button = toggle();
    button.focus();
    expect(button).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(button);
    const panel = await screen.findByRole("dialog", { name: "Activity" });
    expect(button).toHaveAttribute("aria-expanded", "true");
    await waitFor(() => expect(panel.contains(document.activeElement)).toBe(true));
    expect(document.activeElement).toHaveTextContent("Activity");

    // Everything outside is hidden from assistive tech while it is open.
    expect(screen.queryByRole("button", { name: "Settings field" })).toBeNull();

    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(document.activeElement).toBe(button);
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(where()).toBe("/settings");
  });

  it("the close button closes it", async () => {
    stubFetch();
    renderApp("/review");
    fireEvent.click(toggle());
    const panel = await screen.findByRole("dialog", { name: "Activity" });
    fireEvent.click(within(panel).getByRole("button", { name: "Close Activity" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  // `?activity=` links: pages/review.test.tsx ("old links").
  it("opens from code (a native menu item)", async () => {
    stubFetch();
    renderApp("/review");
    act(() => openActivityPanel());
    expect(await screen.findByRole("dialog", { name: "Activity" })).toBeInTheDocument();
  });
});

describe("research request rows (FR-036)", () => {
  it("Cancel on a waiting request cancels it through the research cancel, never a delete", async () => {
    const calls = stubFetch((url, init) =>
      url === "/api/ai/jobs/q/cancel" && init?.method === "POST" ? json({ id: "q", cancelled: 1 }) : undefined,
    );
    const qc = renderApp(
      "/settings",
      client({ jobs: [makeJob({ id: "q", status: "queued", job_type: "cover", album_title: "Queued album" })] }),
    );
    const spy = vi.spyOn(qc, "invalidateQueries");
    fireEvent.click(toggle());
    await screen.findByRole("dialog", { name: "Activity" });
    fireEvent.click(screen.getByRole("button", { name: /^Cancel the cover art research request/ }));
    await waitFor(() => expect(calls).toContainEqual({ url: "/api/ai/jobs/q/cancel", method: "POST" }));
    expect(calls.some((c) => c.method === "DELETE")).toBe(false);
    expect(spy).not.toHaveBeenCalled();
  });

  it("Clear counts the requests it removes, as the jobs stream says", async () => {
    stubFetch();
    renderApp(
      "/settings",
      client({
        clearable: 3,
        jobs: [makeJob({ id: "a", status: "acted_on", acted_on_action: "applied", album_title: "Done album" })],
      }),
    );
    fireEvent.click(toggle());
    await screen.findByRole("dialog", { name: "Activity" });
    expect(within(card("history")).getByRole("button", { name: "Clear 3 applied or discarded" })).toBeInTheDocument();
  });
});

describe("Fix all batches", () => {
  const B = "11111111-2222-4333-8444-555555555555";
  const batch: BatchSummary = {
    batchId: B,
    origin: "fix_all",
    checkId: "no-cover-art",
    startedAt: new Date().toISOString(),
    finishedAt: null,
    unfinished: true,
    waiting: 0,
    size: 120,
    counts: { queued: 100, claimed: 5, running: 3, awaiting_review: 10, applied: 1, discarded: 1 },
  };

  it("lists nothing when there is no batch", async () => {
    stubFetch();
    renderApp("/settings");
    fireEvent.click(toggle());
    await screen.findByRole("dialog", { name: "Activity" });
    expect(card("batches")).toBeNull();
  });

  it("shows a batch once, with its size, counts, unfinished run and a link to its items in Review", async () => {
    stubFetch();
    renderApp("/settings", client({ batches: [batch] }));
    fireEvent.click(toggle());
    await screen.findByRole("dialog", { name: "Activity" });
    const section = card("batches");
    const entries = within(section).getAllByRole("region");
    expect(entries).toHaveLength(1);
    expect(entries[0]).toHaveAccessibleName("120 research requests from Fix all · No cover art");
    expect(
      within(section).getByText("100 queued · 5 claimed · 3 running · 10 awaiting review · 2 finished"),
    ).toBeInTheDocument();
    expect(within(section).getByText("from an unfinished run")).toBeInTheDocument();
    fireEvent.click(within(section).getByRole("link", { name: "See the requests in Review" }));
    expect(where()).toBe("/review");
  });

  it("names a Research all batch for its action, with progress and a cancel that keeps finished answers", async () => {
    stubFetch();
    renderApp("/settings", client({ batches: [{ ...batch, origin: "research_all", checkId: null, size: 12, unfinished: false }] }));
    fireEvent.click(toggle());
    await screen.findByRole("dialog", { name: "Activity" });
    const section = card("batches");
    expect(within(section).getAllByRole("region")[0]).toHaveAccessibleName("12 research requests from Research all");
    expect(within(section).getByText(/100 queued/)).toBeInTheDocument();
    fireEvent.click(within(section).getByRole("button", { name: /^Cancel unfinished research: 108 requests/ }));
    expect(within(section).getByRole("group", { name: "Confirm cancel" })).toHaveTextContent("Answers already returned stay.");
  });

  it("cancels the batch's waiting and held requests in one call", async () => {
    const calls = stubFetch((url, init) =>
      url === `/api/research/batches/${B}/cancel` && init?.method === "POST"
        ? json({ ...batch, counts: { cancelled: 108, awaiting_review: 10, applied: 1, discarded: 1 }, cancelled: 108 })
        : undefined,
    );
    const qc = renderApp("/settings", client({ batches: [batch] }));
    const spy = vi.spyOn(qc, "invalidateQueries");
    fireEvent.click(toggle());
    await screen.findByRole("dialog", { name: "Activity" });
    const section = card("batches");
    fireEvent.click(within(section).getByRole("button", { name: "Cancel unfinished research: 108 requests of this batch" }));
    fireEvent.click(within(section).getByRole("button", { name: "Cancel requests" }));
    await waitFor(() => expect(calls.some((c) => c.url === `/api/research/batches/${B}/cancel` && c.method === "POST")).toBe(true));
    expect(spy).not.toHaveBeenCalled();
  });
});

describe("the model", () => {
  it("names one busy activity, or just Activity", () => {
    expect(toolbarText([]).text).toBe("Activity");
    expect(toolbarText([scanSummary({ ...IDLE_SCAN, phase: "done" })]).text).toBe("Activity");
    const scanning = scanSummary({ ...IDLE_SCAN, phase: "running", scanned: 1, total: 0 });
    expect(toolbarText([scanning]).text).toBe("Scanning · 1 so far");
  });

  it("keeps running, waiting, stopped, failed and completed apart", () => {
    const at = (phase: typeof IDLE_SCAN.phase) => scanSummary({ ...IDLE_SCAN, phase }).state;
    expect(at("running")).toBe("running");
    expect(at("cancelled")).toBe("stopped");
    expect(at("aborted")).toBe("stopped");
    expect(at("error")).toBe("failed");
    expect(at("done")).toBe("completed");
    expect(at("lost")).toBe("stale");
    expect(sweepSummary(sweep({ status: "waiting" }), { failed: false, health: { state: "live", lastEventAt: 1 } }).state).toBe(
      "waiting",
    );
  });

  it("names research requests, not jobs, in the toolbar", () => {
    const live = { failed: false, health: { state: "live" as const, lastEventAt: 1 } };
    const job = (status: string) => ({ id: status, status }) as unknown as Parameters<typeof jobsSummary>[0][number];
    expect(jobsSummary([job("queued")], live).verb).toBe("1 research request queued");
    expect(jobsSummary([job("queued"), job("queued")], live).verb).toBe("2 research requests queued");
    expect(jobsSummary([job("running")], live).verb).toBe("1 research request running");
  });

  it("follows a scan's events", () => {
    let s = reduceScan(IDLE_SCAN, { type: "start", library_dir: "/m", total: 3, cached_count: 0, force: false }, 1);
    s = reduceScan(s, { type: "progress", scanned: 2, total: 3 }, 2);
    expect([s.phase, s.scanned, s.total]).toEqual(["running", 2, 3]);
    s = reduceScan(s, { type: "done", count: 3, marked_missing_count: 0, scanned_at: "x" }, 3);
    expect([s.phase, s.message]).toEqual(["done", "Library up to date"]);
  });

  it("an interrupted bulk run is out of date, not completed", () => {
    const run = {
      id: "b",
      checkId: "c",
      checkLabel: "Tags",
      actionLabel: "Fix all",
      fixKind: "deterministic" as const,
      research: false,
      phase: "interrupted" as const,
      total: 3,
      started: true,
      counts: { fixed: 1, skipped: 0, errors: 0, not_applicable: 0, sent_for_research: 0, already_requested: 0 },
      items: [{ findingId: 1, albumId: "a", album: "A", outcome: "fixed" as const, reason: "" }],
      summary: null,
      error: "x",
      startedAt: 0,
      endedAt: 1,
    };
    expect(bulkSummary(run).state).toBe("stale");
    expect(toolbarText([bulkSummary(run)]).text).toBe("Activity");
  });
});

/** What Review's "Delegated work" listed (spec 011): waiting, held and
 *  cancelled research, batched requests included, and old records. */
describe("research requests moved from Review", () => {
  const work = (over: Partial<DelegatedWorkItem>): DelegatedWorkItem => ({
    workId: "w1",
    groupId: "g1",
    albumId: "a1",
    albumLabel: "Example Artist - Sample Record",
    kind: "metadata.identify",
    state: "queued",
    revision: 3,
    holder: null,
    lastHeartbeatAt: null,
    leaseExpiresAt: null,
    attempts: 0,
    maxAttempts: 3,
    lastError: null,
    waitingForAgent: false,
    claimedAt: null, outcome: null, endReason: null, batchOrigin: null,
    ...over,
  });
  const card = (id: string, status: Job["status"], over: Partial<Job> = {}) =>
    makeJob({ id, status, album_id: "a1", album_title: `Album ${id}`, result: { delegated: true }, ...over });
  const B = "11111111-2222-4333-8444-555555555555";
  const batched: BatchSummary = {
    batchId: B,
    origin: "fix_all",
    checkId: "no-cover-art",
    startedAt: new Date().toISOString(),
    finishedAt: null,
    unfinished: true,
    waiting: 0,
    size: 2,
    counts: { queued: 1, running: 1 },
  };

  async function open(jobs: Job[], items: DelegatedWorkItem[], batches: BatchSummary[] = []) {
    const qc = client({ jobs, batches });
    qc.setQueryData(["research", "work"], items);
    renderApp("/review", qc);
    act(() => openActivityPanel({ section: "jobs" }));
    const panel = await screen.findByRole("dialog", { name: "Activity" });
    return { qc, panel };
  }
  const line = (id: string) => document.querySelector(`[data-activity-job="${id}"]`) as HTMLElement;

  it("shows who holds a request, when it was last heard from and when the claim lapses, or that it waits", async () => {
    stubFetch();
    await open(
      [card("g1", "running"), card("g2", "queued")],
      [
        work({ state: "running", holder: "Alice", lastHeartbeatAt: new Date().toISOString(), leaseExpiresAt: new Date(Date.now() + 240_000).toISOString() }),
        work({ workId: "w2", groupId: "g2", waitingForAgent: true }),
      ],
    );
    expect(line("g1").textContent).toContain("Held by Alice");
    expect(line("g1").textContent).toContain("last renewed just now");
    expect(line("g1").textContent).toContain("runs out at");
    expect(line("g2").textContent).toContain("Waiting for you to ask an assistant to start");
  });

  it("shows a cancelled request as cancelled, never failed, and sends it again with the existing decision", async () => {
    const calls: { url: string; body: unknown }[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string, init?: RequestInit) => {
        if (init?.method === "POST") calls.push({ url: String(url), body: JSON.parse(String(init.body)) });
        return json({ ok: true });
      }),
    );
    const { qc } = await open([card("g1", "failed")], [work({ state: "cancelled", revision: 2 })]);
    const spy = vi.spyOn(qc, "invalidateQueries");
    expect(line("g1").textContent).toContain("Cancelled");
    expect(line("g1").textContent).not.toContain("Failed");
    expect(within(line("g1")).queryByRole("link", { name: "See in Review" })).toBeNull();
    fireEvent.click(within(line("g1")).getByRole("button", { name: /^Send to assistant again/ }));
    await waitFor(() => expect(calls).toEqual([{ url: "/api/research/w1/decision", body: { revision: 2, action: "retry" } }]));
    expect(spy).not.toHaveBeenCalled();
  });

  it("offers no resend of a request whose album changed: it would be refused", async () => {
    stubFetch();
    const ended = { state: "cancelled", endReason: "stale_context" } as const;
    const { panel } = await open([card("g1", "failed")], [work(ended), work({ ...ended, workId: "solo", groupId: "g7" })]);
    expect(panel.textContent).toContain("album changed");
    expect(within(panel).queryAllByRole("button", { name: /^Send to assistant again/ })).toEqual([]);
  });

  it("lists a waiting or cancelled request that no listed card names", async () => {
    stubFetch();
    const { panel } = await open([], [work({ workId: "solo", state: "cancelled" }), work({ workId: "w9", groupId: "g9", waitingForAgent: true })]);
    const other = within(panel).getByRole("list", { name: "Other research requests" });
    expect(within(other).getAllByRole("listitem")).toHaveLength(2);
    expect(other.textContent).toContain("Cancelled");
    expect(other.textContent).toContain("Waiting for you to ask an assistant to start");
  });

  it("opens a batch to its items, with who holds each, and no link to Review while nothing there waits", async () => {
    const items = [
      work({ workId: "x1", batchId: B, albumLabel: "First - One", state: "queued", waitingForAgent: true }),
      work({ workId: "x2", batchId: B, albumLabel: "Second - Two", state: "running", holder: "Bob" }),
    ];
    stubFetch((url) =>
      url === `/api/research/batches/${B}` ? json({ ...batched, items } satisfies BatchDetail) : undefined,
    );
    const { panel } = await open([], items, [batched]);
    const entry = within(panel).getByRole("region", { name: /2 research requests from Fix all/ });
    expect(within(entry).getByText("from an unfinished run")).toBeTruthy();
    expect(within(panel).queryByRole("link", { name: /in Review/ })).toBeNull();
    fireEvent.click(within(entry).getByRole("button", { name: "Show requests (2)" }));
    const list = await within(panel).findByRole("list", { name: "Requests in this batch" });
    expect(list.textContent).toContain("Held by Bob");
    expect(list.textContent).toContain("Waiting for you to ask an assistant to start");
    // Batched requests are in their batch, not listed a second time.
    expect(within(panel).queryByRole("list", { name: "Other research requests" })).toBeNull();
    // An album opened from it closes the panel, as every link here does.
    fireEvent.click(within(list).getByRole("link", { name: "Second - Two" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Activity" })).toBeNull());
  });

  it("offers the instructions once for the requests of their own, until a listener arrives", async () => {
    stubFetch();
    const two = [work({ groupId: "g2", waitingForAgent: true }), work({ workId: "w3", groupId: "g9", waitingForAgent: true })];
    const { qc, panel } = await open([card("g2", "queued")], two);
    qc.setQueryData(["agent", "research-readiness"], [{ name: "Claude", eligible: true }]);
    await waitFor(() => expect(panel.textContent).toContain("2 research requests: Waiting for you to ask Claude to start"));
    expect(within(panel).getAllByRole("button", { name: "Copy instructions" })).toHaveLength(1);
    act(() => void qc.setQueryData(["research", "work"], two.map((w) => ({ ...w, waitingForAgent: false }))));
    await waitFor(() => expect(within(panel).queryByRole("button", { name: "Copy instructions" })).toBeNull());
    expect(panel.textContent).not.toContain("Waiting for you to ask");
  });

  it("counts a batch's requests by state, with the instructions beside those waiting", async () => {
    const sent: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string, init?: RequestInit) => {
        if (init?.method === "POST") sent.push(String(url));
        return json({ ...batched, cancelled: 7 });
      }),
    );
    const counts = { queued: 5, claimed: 1, running: 1, awaiting_review: 3, applied: 2, discarded: 1, failed: 1, cancelled: 1 };
    const b = { ...batched, size: 15, counts, waiting: 5, unfinished: false };
    const { qc, panel } = await open([], [], [b]);
    const entry = within(panel).getByRole("region", { name: /15 research requests/ });
    expect(entry).toHaveTextContent(
      "5 waiting for a prompt · 1 claimed · 1 running · 3 awaiting review · 3 finished · 1 failed · 1 cancelled",
    );
    expect(within(entry).getByRole("button", { name: "Copy instructions" })).toBeTruthy();
    act(() => void qc.setQueryData(["research", "batches"], [{ ...b, waiting: 0 }]));
    await waitFor(() => expect(within(entry).queryByRole("button", { name: "Copy instructions" })).toBeNull());
    expect(entry).toHaveTextContent("5 queued · 1 claimed");

    fireEvent.click(within(entry).getByRole("button", { name: /Cancel unfinished research/ }));
    expect(entry).toHaveTextContent("Cancel 7 unfinished requests? Answers already returned stay.");
    fireEvent.click(within(entry).getByRole("button", { name: "Cancel requests" }));
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        "Cancelled 7 research requests. Answers already returned stay.",
        expect.anything(),
      ),
    );
    expect(sent).toEqual([`/api/research/batches/${B}/cancel`]);
  });

  it("keeps the focus on the batch when its button goes away", async () => {
    stubFetch();
    const { qc, panel } = await open([], [], [batched]);
    const entry = within(panel).getByRole("region", { name: /2 research requests/ });
    within(entry).getByRole("button", { name: /Cancel unfinished research/ }).focus();
    act(() => void qc.setQueryData(["research", "batches"], [{ ...batched, counts: { awaiting_review: 2 } }]));
    await waitFor(() => expect(within(entry).queryByRole("button", { name: /Cancel/ })).toBeNull());
    expect(document.activeElement).toBe(entry);
  });

  it("links a failed or returned request to Review only while Review lists it", async () => {
    stubFetch();
    const { qc } = await open([card("g1", "failed"), card("g2", "failed"), card("g3", "completed")], []);
    const toReview = (id: string) => within(line(id)).queryByRole("link", { name: /See in Review|Review the proposal/ });
    act(() => {
      qc.setQueryData(["review"], snapshot({ albums: [albumRow("a1", [requestItem("g1", "failed")])] }));
    });
    await waitFor(() => expect(toReview("g2")).toBeNull());
    expect(toReview("g1")).toBeTruthy();
    expect(toReview("g3")).toBeNull();
    // Not known when the requests could not be read: the links stay.
    act(() => {
      qc.setQueryData(["review"], snapshot({ incomplete: ["requests"] }));
    });
    await waitFor(() => expect(toReview("g2")).toBeTruthy());
  });

  it("removes cancelled requests from the history, once confirmed", async () => {
    const sent: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string, init?: RequestInit) => {
        if (init?.method === "DELETE") sent.push(String(url));
        return json({ deleted: 1, statuses: ["failed"] });
      }),
    );
    const { qc, panel } = await open([card("g1", "failed")], [work({ state: "cancelled" })]);
    act(() => {
      qc.setQueryData(QUEUE_STATE_QUERY_KEY, { running: 0, queued: 0, clearable: 0, clearable_failed: 1 });
    });
    fireEvent.click(await within(panel).findByRole("button", { name: "Clear 1 failed or cancelled" }));
    expect(sent).toEqual([]);
    fireEvent.click(await screen.findByRole("button", { name: "Remove 1" }));
    await waitFor(() => expect(sent).toEqual(["/api/ai/jobs?status=failed"]));
  });

  it("offers a batch's failed and cancelled items their retry, not those of an earlier library", async () => {
    const failed = work({ workId: "x4", albumLabel: "Fourth - Four", state: "failed", revision: 9, batchId: B });
    const cancelled = work({ workId: "x5", albumLabel: "Fifth - Five", state: "cancelled", batchId: B });
    // Not in the work list: an item of an earlier library epoch.
    const elsewhere = work({ workId: "x6", albumLabel: "Sixth - Six", state: "failed", batchId: B });
    const done = { ...batched, size: 3, counts: { failed: 2, cancelled: 1 } };
    const calls: { url: string; body: unknown }[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string, init?: RequestInit) => {
        if (init?.method === "POST") {
          calls.push({ url: String(url), body: JSON.parse(String(init.body)) });
          return json({ ok: true });
        }
        return json({ ...done, items: [failed, cancelled, elsewhere] } satisfies BatchDetail);
      }),
    );
    const { panel } = await open([], [failed, cancelled], [done]);
    fireEvent.click(within(panel).getByRole("button", { name: "Show requests (3)" }));
    const list = await within(panel).findByRole("list", { name: "Requests in this batch" });
    expect(within(list).getAllByRole("button", { name: /^Send to assistant again: / })).toHaveLength(2);
    fireEvent.click(within(list).getByRole("button", { name: "Send to assistant again: Fourth - Four" }));
    await waitFor(() => expect(calls).toEqual([{ url: "/api/research/x4/decision", body: { revision: 9, action: "retry" } }]));
  });

  it("shows a batch with nothing left to cancel and no unfinished run, and Keep leaves one alone", async () => {
    stubFetch();
    const finished = { ...batched, unfinished: false, finishedAt: new Date().toISOString(), counts: { applied: 1, failed: 1 } };
    const running = { ...batched, batchId: "22222222-2222-4333-8444-555555555555", unfinished: false };
    const { panel } = await open([], [], [finished, running]);
    expect(within(panel).queryByText("from an unfinished run")).toBeNull();
    expect(within(panel).getByText("1 finished · 1 failed")).toBeTruthy();
    expect(within(panel).getAllByRole("button", { name: /^Cancel unfinished research/ })).toHaveLength(1);
    fireEvent.click(within(panel).getByRole("button", { name: /^Cancel unfinished research/ }));
    expect(within(panel).getByText(/Answers already returned stay/)).toBeTruthy();
    fireEvent.click(within(panel).getByRole("button", { name: "Keep" }));
    expect(within(panel).getByRole("button", { name: /^Cancel unfinished research/ })).toBeTruthy();
  });

  it("an old failed record keeps its transcript and its Remove", async () => {
    stubFetch();
    const old = makeJob({
      id: "old",
      status: "failed",
      job_type: "lyrics" as Job["job_type"],
      album_title: "Old record",
      result: { failure_excerpt: "what was said" },
    });
    await open([old], []);
    fireEvent.click(within(line("old")).getByRole("button", { name: "Show transcript" }));
    expect(line("old").textContent).toContain("what was said");
    fireEvent.click(within(line("old")).getByRole("button", { name: "Remove from history" }));
    expect(await screen.findByRole("heading", { name: "Remove from the history?" })).toBeTruthy();
  });

  it("says when the list of requests could not be loaded", async () => {
    stubFetch((url) => (url === "/api/research/work" ? json({ detail: "no" }, 500) : undefined));
    const qc = client();
    renderApp("/review", qc);
    act(() => openActivityPanel({ section: "jobs" }));
    const panel = await screen.findByRole("dialog", { name: "Activity" });
    expect(await within(panel).findByText("Who holds these requests could not be loaded.")).toBeTruthy();
  });
});

describe("album saves", () => {
  const stub = (saves: () => AlbumSave[], extra: Handler = () => undefined) =>
    stubFetch((url, init) => {
      const other = extra(url, init);
      if (other) return other;
      if (url === "/api/album-saves") {
        return json({ saves: saves().map((s) => ({ ...s, steps: undefined })), revision: 1 });
      }
      const found = saves().find((s) => url === `/api/album-saves/${s.save_id}`);
      return found ? json({ save: found }) : undefined;
    });
  const section = () => screen.findByRole("region", { name: "Album saves" });
  const changed = () =>
    act(() =>
      MockEventSource.instances
        .find((e) => e.url === "/api/library-events/stream")!
        .emit("AlbumSaveChanged", { album_id: "a1", save_id: "s_1" }),
    );
  const partly = save("partly_saved", [
    step("s1", { outcome: "confirmed" }),
    step("s2", { file: "02 - A.flac", change_ids: ["b"], outcome: "failed", reason: "not_writable" }),
  ]);

  it("lists each save with album, time, result and the result of every change", async () => {
    stub(() => [partly]);
    renderApp("/review");
    fireEvent.click(toggle());
    const region = await section();
    expect(region).toHaveTextContent("Night Drive");
    expect(region).toHaveTextContent("Partly saved");
    expect(region.querySelector("time")).toHaveAttribute("datetime", partly.approved_at);
    await waitFor(() => expect(region).toHaveTextContent("Not saved: the file cannot be written"));
    expect(region).toHaveTextContent("Title in 01 - Dusk.flac");
  });

  it("is not shown with nothing saved", async () => {
    stub(() => []);
    renderApp("/review");
    fireEvent.click(toggle());
    await screen.findByRole("dialog", { name: "Activity" });
    expect(screen.queryByRole("region", { name: "Album saves" })).toBeNull();
  });

  it("follows AlbumSaveChanged alone and announces the change once", async () => {
    let now = save("running");
    stub(() => [now]);
    renderApp("/review");
    fireEvent.click(toggle());
    const region = await section();
    expect(region).toHaveTextContent("Saving");
    const said = () => screen.getByRole("status", { name: "Album save status" }).textContent;
    expect(said()).toBe("");
    now = save("confirmed", [step("s1", { outcome: "confirmed" })]);
    changed();
    await waitFor(() => expect(region).toHaveTextContent("Saved"));
    await waitFor(() => expect(said()).toBe("Night Drive: Saved."));
  });

  it("opens a save and dismisses an ended, unresolved one", async () => {
    let now = partly;
    const calls = stub(
      () => [now],
      (url, init) => {
        if (url !== "/api/album-saves/s_1/dismiss" || init?.method !== "POST") return undefined;
        now = { ...now, dismissed: true };
        return json({ save: now });
      },
    );
    renderApp("/review");
    fireEvent.click(toggle());
    const region = await section();
    fireEvent.click(within(region).getByRole("button", { name: "Dismiss the save of Night Drive" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/dismiss"))).toBe(true));
    changed();
    await waitFor(() =>
      expect(within(region).queryByRole("button", { name: /Dismiss/ })).toBeNull(),
    );
    fireEvent.click(within(region).getByRole("button", { name: "Open the save of Night Drive" }));
    expect(where()).toBe("/library/a1");
    await waitFor(() =>
      expect(getAlbumChanges()).toEqual({ albumId: "a1", source: { kind: "show_save", saveId: "s_1" } }),
    );
    expect(screen.queryByRole("dialog", { name: "Activity" })).toBeNull();
  });
});

describe("batches", () => {
  const members = [
    result("su", "Sunday", { outcome: "skipped", reason: "changed", save_id: null }),
    result("ti", "Tides", { outcome: "partly_saved", reason: "offline", save_id: "s_1" }),
    result("bu", "Burn Bright"),
    result("ho", "Horizon", { outcome: "not_reached", save_id: null }),
  ];
  const counts = { saved: 1, partly_saved: 1, skipped: 1, not_reached: 1 };
  const stopped = batchRun({ state: "stopped", counts });
  const partly = save("partly_saved", [step("s1", { outcome: "failed", reason: "offline" })]);

  const stub = (run: () => typeof stopped, extra: Handler = () => undefined) =>
    stubFetch((url, init) => {
      const other = extra(url, init);
      if (other) return other;
      if (url === "/api/album-batches") return json({ batches: [run()] });
      if (url === "/api/album-batches/b1") return json({ batch: { ...batchDetail(members), ...run() } });
      if (url === "/api/album-saves") return json({ saves: [], revision: 1 });
      if (url === "/api/album-saves/s_1") return json({ save: partly });
      return undefined;
    });
  const section = () => screen.findByRole("region", { name: "Batches" });
  const changed = () =>
    act(() =>
      MockEventSource.instances
        .find((e) => e.url === "/api/library-events/stream")!
        .emit("AlbumBatchChanged", { batch_id: "b1" }),
    );
  const openPanel = async () => {
    renderApp("/review");
    fireEvent.click(toggle());
    return section();
  };

  it("is one entry with counts by outcome and its albums beneath, problems first", async () => {
    stub(() => stopped);
    const region = await openPanel();
    expect(region).toHaveTextContent("Stopped");
    expect(region).toHaveTextContent("All matching albums");
    expect(region).toHaveTextContent("1 saved, 1 partly saved, 1 skipped, 1 not reached");
    const albums = await within(region).findByRole("list", { name: "Albums of this batch" });
    const lines = within(albums).getAllByRole("listitem").filter((li) => li.parentElement === albums);
    expect(lines.map((li) => li.querySelector("[data-batch-album]")!.textContent)).toEqual([
      "Tides: Partly saved, Musaic is offline",
      "Sunday: Skipped, changed since the preview",
      "Horizon: Not reached",
      "Burn Bright: Saved",
    ]);
    fireEvent.click(within(albums).getByRole("button", { name: "Show changes of Tides" }));
    await waitFor(() => expect(albums).toHaveTextContent("Title in 01 - Dusk.flac"));
  });

  it("keeps problems until dismissed", async () => {
    let now = stopped;
    const calls = stub(
      () => now,
      (url, init) => {
        if (url !== "/api/album-batches/b1/dismiss" || init?.method !== "POST") return undefined;
        now = { ...stopped, dismissed: true, resolved: true };
        return json({ batch: batchDetail(members, now) });
      },
    );
    const region = await openPanel();
    fireEvent.click(within(region).getByRole("button", { name: /^Dismiss the batch/ }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/b1/dismiss"))).toBe(true));
    changed();
    await waitFor(() => expect(within(region).queryByRole("button", { name: /^Dismiss/ })).toBeNull());
    expect(within(region).queryByRole("list", { name: "Albums of this batch" })).toBeNull();
    // Still there after it was seen.
    expect(region).toHaveTextContent("1 partly saved");
  });

  it("offers Stop while it runs, and follows AlbumBatchChanged", async () => {
    let now = batchRun({ counts: { saved: 1 } });
    const calls = stub(
      () => now,
      (url) => (url === "/api/album-batches/b1/stop" ? json({ batch_id: "b1" }, 202) : undefined),
    );
    const region = await openPanel();
    expect(region).toHaveTextContent("Saving");
    expect(within(region).queryByRole("button", { name: /^Dismiss/ })).toBeNull();
    fireEvent.click(within(region).getByRole("button", { name: /^Stop the batch/ }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/b1/stop") && c.method === "POST")).toBe(true));
    now = batchRun({ state: "finished", resolved: true, counts: { saved: 4 } });
    changed();
    await waitFor(() => expect(region).toHaveTextContent("Finished"));
    expect(within(region).queryByRole("button", { name: /^Stop/ })).toBeNull();
  });

  it("says a batch belongs to another library, and offers no way into its albums", async () => {
    stub(() => ({ ...stopped, other_library: true }));
    const region = await openPanel();
    expect(region).toHaveTextContent("Belongs to another library.");
    await within(region).findByRole("list", { name: "Albums of this batch" });
    expect(within(region).queryByRole("button", { name: /^Open the save/ })).toBeNull();
  });

  it("is announced at its start and end while nothing else shows it", async () => {
    const qc = client();
    qc.setQueryData(["album-batches", "list"], { batches: [] });
    render(
      <QueryClientProvider client={qc}>
        <AlbumBatchAnnouncer />
      </QueryClientProvider>,
    );
    const said = () => screen.getByRole("status", { name: "Batch progress" }).textContent;
    const set = (run: typeof stopped) =>
      act(async () => {
        qc.setQueryData(["album-batches", "list"], { batches: [run] });
        await new Promise((r) => setTimeout(r, 10));
      });
    await set(batchRun());
    expect(said()).toBe("Saving the batch: 4 albums.");
    await set(batchRun({ state: "finished", counts: { saved: 4 } }));
    expect(said()).toBe("Batch finished: 4 saved.");
  });
});

describe("recent scans (spec 018)", () => {
  const scanned = (id: string, over: Record<string, unknown> = {}) => ({
    id,
    committedAt: "2026-05-03T10:00:00Z",
    firstScan: false,
    albumCount: 9,
    counts: { new: 2, changed: 1, returned: 0, missing: 0 },
    current: true,
    ...over,
  });

  it("lists each with its counts and offers Review new only where there is something to review", async () => {
    localStorage.setItem("mm.library.dismissedScans", JSON.stringify(["s1"]));
    stubFetch((url) =>
      url === "/api/scan/records"
        ? json({
            records: [
              scanned("empty", { counts: { new: 0, changed: 0, returned: 0, missing: 0 } }),
              scanned("s1"),
              scanned("changed", { counts: { new: 0, changed: 3, returned: 0, missing: 0 } }),
              scanned("stale", { current: false }),
              scanned("first", { firstScan: true, counts: { new: 9, changed: 0, returned: 0, missing: 0 } }),
            ],
          })
        : undefined,
    );
    renderApp("/review");
    act(() => openActivityPanel());
    const list = await screen.findByRole("list", { name: "Recent scans" });
    const entries = within(list).getAllByRole("listitem");
    expect(entries.map((e) => e.dataset.scan)).toEqual(["s1", "changed", "stale", "first"]);
    expect(entries[0]).toHaveTextContent("2 new albums · 1 changed");
    expect(entries[1]).toHaveTextContent("3 changed");
    const links = within(list).getAllByRole("link", { name: /Review new/ });
    expect(links).toHaveLength(1);
    expect(entries[0]).toContainElement(links[0]!);
    expect(links[0]).toHaveAttribute("href", "/review?scan=s1");
    localStorage.clear();
  });

  it("says how a scan's covers list stands and opens it (spec 021)", async () => {
    stubFetch((url) =>
      url === "/api/scan/records"
        ? json({
            records: [
              scanned("s1", {
                coverRule: { runId: "c1", state: "awaiting_approval", eligible: 1, written: 0, leftOut: 1 },
              }),
            ],
          })
        : undefined,
    );
    renderApp("/review");
    act(() => openActivityPanel());
    const list = await screen.findByRole("list", { name: "Recent scans" });
    expect(list).toHaveTextContent("1 new album is ready for a cover and 1 was left out.");
    fireEvent.click(within(list).getByRole("button", { name: /Review the covers list/ }));
    expect(await screen.findByRole("dialog", { name: "Add missing covers" })).toBeVisible();
  });

  it("the scan card counts from the record the scan wrote", () => {
    let s = reduceScan(IDLE_SCAN, { type: "album", album: { _status: "fresh" } as never }, 1);
    s = reduceScan(s, { type: "done", count: 9, marked_missing_count: 1, scanned_at: "x", scan_id: "s", new_count: 3, changed_count: 0 }, 2);
    expect(scanSummary(s).detail).toBe("3 new, 1 missing");
  });
});

describe("research after a scan, in Activity (spec 019)", () => {
  const scanned = (id: string, research: unknown) => ({
    id,
    committedAt: "2026-05-03T10:00:00Z",
    firstScan: false,
    albumCount: 9,
    counts: { new: 3, changed: 0, returned: 0, missing: 0 },
    current: true,
    research,
  });
  const none = { alreadyAsked: 0, awaitingApproval: 0, settled: 0, missing: 0, held: 0, notAskable: 0 };
  const batch = (id: string, queued: number): BatchSummary => ({
    batchId: id,
    origin: "after_scan",
    scanId: "s1",
    checkId: null,
    startedAt: new Date().toISOString(),
    finishedAt: null,
    unfinished: false,
    waiting: 0,
    size: 2,
    counts: { queued, applied: 2 - queued },
  });

  async function open(research: unknown[], batches: BatchSummary[] = []) {
    const calls: { url: string; body: unknown }[] = [];
    stubFetch((url, init) => {
      if (url === "/api/scan/records") return json({ records: research.map((r, i) => scanned(`s${i + 1}`, r)) });
      if (url === "/api/research/after-scan/cancel-waiting") {
        calls.push({ url, body: JSON.parse(String(init!.body)) });
        return json({ cancelled: 2 });
      }
      return undefined;
    });
    const qc = renderApp("/settings", client({ batches }));
    act(() => openActivityPanel());
    const list = await screen.findByRole("list", { name: "Recent scans" });
    const entry = (n: number) => within(list).getAllByRole("listitem")[n]!;
    return { qc, calls, entry };
  }

  it("says how many were sent and left out and why, and cancels that group only", async () => {
    const { entry, calls, qc } = await open(
      [
        {
          state: "done",
          queued: 2,
          batchId: "after1",
          leftOut: { alreadyAsked: 1, awaitingApproval: 3, settled: 1, missing: 1, held: 1, notAskable: 2 },
        },
      ],
      [batch("after1", 2)],
    );
    const spy = vi.spyOn(qc, "invalidateQueries");
    expect(entry(0)).toHaveTextContent("2 sent to research after this scan");
    for (const words of [
      "1 already asked,",
      "3 waiting for your approval",
      "1 settled",
      "1 missing, removed or merged",
      "1 held by an unfinished save or conversion",
      "2 that cannot be asked about",
    ]) {
      expect(entry(0)).toHaveTextContent(words);
    }
    fireEvent.click(within(entry(0)).getByRole("button", { name: /^Cancel waiting requests/ }));
    await waitFor(() => expect(calls).toEqual([{ url: "/api/research/after-scan/cancel-waiting", body: { scanId: "s1" } }]));
    expect(spy).not.toHaveBeenCalled();
  });

  it("has no Cancel when none waits, and leads to the group", async () => {
    const { entry } = await open(
      [{ state: "done", queued: 2, batchId: "after1", leftOut: none }],
      [batch("after1", 0)],
    );
    expect(within(entry(0)).queryByRole("button", { name: /Cancel waiting/ })).toBeNull();
    fireEvent.click(within(entry(0)).getByRole("button", { name: /Show the requests/ }));
    expect(document.activeElement).toHaveAttribute("data-batch-id", "after1");
    expect(document.activeElement).toHaveAccessibleName("2 research requests sent after a scan");
  });

  it("gives the one reason nothing was sent, or what it waits for", async () => {
    const skipped = (reason: string, queued = 0) => ({ state: "skipped", reason, queued, leftOut: none });
    const { entry } = await open([
      skipped("off"),
      skipped("paused"),
      skipped("assistant_scan"),
      { state: "owed", waitingReason: "lookups_incomplete", queued: 0, leftOut: none },
      { state: "done", queued: 0, leftOut: { ...none, settled: 3 } },
    ]);
    expect(entry(0)).toHaveTextContent("Nothing sent to research: research after scans was off.");
    expect(entry(1)).toHaveTextContent("Nothing sent to research: research after scans was paused.");
    expect(entry(2)).toHaveTextContent("Nothing sent to research: an assistant started this scan.");
    expect(entry(3)).toHaveTextContent("Not sent to research yet: the lookups could not finish");
    expect(entry(4)).toHaveTextContent("Nothing sent to research. Left out: 3 settled.");
  });

  it("tells checks still to run from checks that could not finish", async () => {
    const owed = (waitingReason: string) => ({ state: "owed", waitingReason, queued: 0, leftOut: none });
    const { entry } = await open([owed("checks_running"), owed("checks_incomplete"), owed("the_moon")]);
    expect(entry(0)).toHaveTextContent("Not sent to research yet: some checks have not finished.");
    expect(entry(1)).toHaveTextContent("Not sent to research yet: some checks could not finish.");
    expect(entry(2)).toHaveTextContent("Not sent to research yet.");
  });
});
