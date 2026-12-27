/**
 * The scan status region (spec 009): announced once, never moves focus,
 * starts a scan only from "Scan again".
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";

const toast = vi.hoisted(() =>
  Object.assign(vi.fn(), { warning: vi.fn(), error: vi.fn(), success: vi.fn() }),
);
vi.mock("sonner", () => ({ toast }));

import ScanStatus, { useScanStatus } from "@/components/ScanStatus";
import { noteChecksFinished, noteScanEvent, resetScanActivity } from "@/lib/scanActivity";
import { resetScanSession } from "@/lib/scanSession";
import { installScanServer, scanPosts, starts, type ScanServer } from "@/test/scanServer";
import { coverRun, scanCovers } from "@/test/covers";
import type { ScanEvent, ScanRecordInfo, ScanSummaryResponse } from "@/lib/types";
import type { ReviewSnapshot } from "@/lib/reviewSnapshot";
import { albumRow, findingItem, snapshot } from "@/test/reviewSnapshot";

let server: ScanServer;
const onRefused = vi.fn();

beforeEach(() => {
  sessionStorage.clear();
  resetScanActivity();
  resetScanSession();
  onRefused.mockClear();
  toast.error.mockClear();
  server = installScanServer();
});
afterEach(() => vi.unstubAllGlobals());

function Region() {
  const shown = useScanStatus({ albumCount: 2, scannedAt: "x", folder: "/music" });
  return <ScanStatus shown={shown} onRefused={onRefused} />;
}

function mount() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["check-sweep-status"], { status: "idle" });
  qc.setQueryData(["checks"], []);
  qc.setQueryData(["review"], snapshot());
  const view = render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/library"]}>
        <Routes>
          <Route
            path="/library"
            element={
              <>
                <button type="button">elsewhere</button>
                <Region />
              </>
            }
          />
          <Route path="/review" element={<div>REVIEW PAGE</div>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { ...view, client: qc };
}

/** What is shown; an empty element while there is no status. */
const region = () => screen.queryByRole("group", { name: "Scan status" }) ?? document.createElement("div");
const announcer = () => screen.getByRole("status", { name: "Scan announcements" });
const note = (ev: ScanEvent) => act(() => noteScanEvent(ev));
const start: ScanEvent = { type: "start", library_dir: "/music", total: 9, cached_count: 0, force: false };
const done = (skipped?: number): ScanEvent => ({
  type: "done",
  count: 2,
  marked_missing_count: 0,
  scanned_at: "x",
  skipped_non_utf8_count: skipped,
});
const doneAs = (scan_id: string): ScanEvent => ({ type: "done", count: 2, marked_missing_count: 0, scanned_at: "x", scan_id });
const cancelled: ScanEvent = {
  type: "cancelled",
  reason: "cancelled",
  phase: "albums",
  scanned: 1,
  total: 9,
  detail: "cancelled",
};
const dismiss = () => screen.queryByRole("button", { name: "Dismiss" });

describe("ScanStatus", () => {
  it("is one polite region; progress is not announced and focus does not move", () => {
    mount();
    const button = screen.getByRole("button", { name: "elsewhere" });
    button.focus();
    expect(screen.getAllByRole("status")).toHaveLength(1);
    const first = announcer();
    note(start);
    note({ type: "progress", scanned: 3, total: 9 });
    expect(region()).toHaveTextContent("3 of 9 folders read.");
    const before = announcer().textContent;
    expect(before).toContain("Scanning your music…");
    expect(before).not.toContain("folders read");
    note({ type: "progress", scanned: 4, total: 9 });
    expect(announcer().textContent).toBe(before);
    note(done());
    expect(announcer()).toBe(first);
    expect(announcer()).toHaveTextContent("Scan complete: 2 albums in your library.");
    expect(region()).toHaveTextContent("Scan complete: 2 albums in your library.");
    expect(document.activeElement).toBe(button);
    expect(screen.queryByText("REVIEW PAGE")).toBeNull();
  });

  it("a saved scan can be dismissed, for that scan only, across remounts", async () => {
    for (const skipped of [undefined, 2]) {
      sessionStorage.clear();
      resetScanActivity();
      const view = mount();
      note(start);
      note(done(skipped));
      fireEvent.click(dismiss()!);
      expect(region()).toHaveTextContent("");
      view.unmount();
      const again = mount();
      expect(region()).toHaveTextContent("");
      await act(() => new Promise<void>((r) => setTimeout(r, 2)));
      note(start);
      note(done(skipped));
      expect(dismiss()).not.toBeNull();
      again.unmount();
    }
  });

  it("the other ends offer no Dismiss", () => {
    mount();
    note(start);
    expect(dismiss()).toBeNull();
    note(cancelled);
    expect(dismiss()).toBeNull();
    note({ type: "aborted", reason: "x", detail: "gone", vanish_count: 1, cached_count: 1 });
    expect(dismiss()).toBeNull();
    note({ type: "error", detail: "boom" });
    expect(dismiss()).toBeNull();
    note({ type: "error", detail: "Scan stream error", lost: true });
    expect(dismiss()).toBeNull();
  });

  it("Scan again makes one start", async () => {
    mount();
    note(cancelled);
    const again = screen.getByRole("button", { name: "Scan again" });
    fireEvent.click(again);
    fireEvent.click(again);
    await waitFor(() => expect(starts(server)).toHaveLength(1));
    await act(() => new Promise<void>((r) => setTimeout(r, 10)));
    expect(scanPosts(server)).toHaveLength(1);
  });

  it("a refused Scan again shows the reason and is not retried", async () => {
    server.refusal = "Library folder not found";
    mount();
    note(cancelled);
    fireEvent.click(screen.getByRole("button", { name: "Scan again" }));
    await waitFor(() => expect(onRefused).toHaveBeenCalledWith("Library folder not found"));
    expect(toast.error).toHaveBeenCalledWith("Couldn't start the scan", {
      description: "Library folder not found",
    });
    expect(scanPosts(server)).toHaveLength(1);
  });

  it("Check again re-reads the state and starts nothing", async () => {
    mount();
    note(start);
    note({ type: "error", detail: "Scan stream error", lost: true });
    fireEvent.click(screen.getByRole("button", { name: "Check again" }));
    await waitFor(() => expect(server.requests).toContain("GET /api/scan/status"));
    expect(scanPosts(server)).toHaveLength(0);
  });

  it("says nothing was found only once the checks have reported after the scan", async () => {
    const view = mount();
    note(start);
    note(done());
    // What is cached was read before this scan: it proves nothing.
    expect(region()).toHaveTextContent("Scan complete: 2 albums in your library.");
    expect(region()).not.toHaveTextContent("nothing to review");
    act(() => {
      noteChecksFinished();
      view.client.setQueryData(["review"], snapshot());
    });
    await waitFor(() => expect(region()).toHaveTextContent("Checks found nothing to review."));
  });

  it("claims nothing while a check's last run failed", async () => {
    const view = mount();
    view.client.setQueryData(["checks"], [
      { meta: { id: "track-gaps", label: "Track gaps" }, open_count: 0, last_run: { status: "failed" } },
    ]);
    note(start);
    note(done());
    act(() => {
      noteChecksFinished();
      view.client.setQueryData(["review"], snapshot());
    });
    await act(() => new Promise<void>((r) => setTimeout(r, 10)));
    expect(region()).toHaveTextContent("Scan complete");
    expect(region()).not.toHaveTextContent("nothing to review");
  });

  it("announces each status of a scan once, however the numbers and the checks move after it", async () => {
    const view = mountWithFinding();
    const heard: string[] = [];
    const observer = new MutationObserver((ms) => {
      for (const m of ms) heard.push(m.target.textContent ?? "");
    });
    observer.observe(announcer(), { childList: true, characterData: true, subtree: true });
    const sweep = (status: string) =>
      act(async () => {
        view.client.setQueryData(["check-sweep-status"], { status });
        await new Promise((r) => setTimeout(r, 5));
      });
    note(start);
    await sweep("running");
    note(done());
    await sweep("idle");
    expect(announcer()).toHaveTextContent("1 album needs a look.");
    await sweep("idle");
    heard.length = 0;

    await act(async () => {
      view.client.setQueryData(["review"], withAlbums(2));
      await new Promise((r) => setTimeout(r, 5));
    });
    expect(region()).toHaveTextContent("2 albums need a look.");
    await sweep("running");
    expect(region()).toHaveTextContent("Checks are running");
    await sweep("idle");
    expect(heard).toEqual([]);

    // A newer scan is news again.
    note(start);
    expect(announcer()).toHaveTextContent("Scanning your music…");
    observer.disconnect();
  });

  it("a status already there when the page opens is shown, not announced", () => {
    note(start);
    note(cancelled);
    mount();
    expect(region()).toHaveTextContent("Scan cancelled.");
    expect(announcer()).toHaveTextContent("");
  });

  it("Review findings is a link to Review", () => {
    mount().unmount();
    sessionStorage.clear();
    mountWithFinding();
    note(start);
    note(done());
    const link = screen.getByRole("link", { name: "Review findings" });
    expect(link).toHaveAttribute("href", "/review");
    expect(screen.queryByText("REVIEW PAGE")).toBeNull();
  });

  it("Cancel sends one cancel", async () => {
    mount();
    note(start);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(server.requests.filter((r) => r.startsWith("POST"))).toEqual(["POST /api/scan/cancel"]),
    );
    expect(region()).toHaveTextContent("Cancelling…");
  });
});

const withAlbums = (n: number): ReviewSnapshot =>
  snapshot({ albums: Array.from({ length: n }, (_, i) => albumRow(`a${i}`, [findingItem(i + 1, "track-gaps")])) });

function mountWithFinding() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["check-sweep-status"], { status: "idle" });
  qc.setQueryData(["review"], withAlbums(1));
  qc.setQueryData(["checks"], []);
  const view = render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <Region />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { ...view, client: qc };
}

const record: ScanRecordInfo = {
  id: "s1",
  committedAt: "2026-05-03T10:00:00Z",
  firstScan: false,
  albumCount: 2,
  counts: { new: 2, changed: 1, returned: 0, missing: 0 },
};
const summaryOf = (over: Partial<ScanSummaryResponse> = {}): ScanSummaryResponse => ({
  scan: record,
  checks: { state: "final", incomplete: [] },
  latest: { id: record.id, committedAt: record.committedAt },
  ...over,
});

/** The scan server, with the record's routes. */
function serveRecords(
  answer: () => ScanSummaryResponse,
  retry: () => Response = () => Response.json({ ran: [] }),
  batches: unknown[] = [],
) {
  const base = fetch;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const u = String(url);
      if (u.startsWith("/api/scan/summary") || u.startsWith("/api/scan/records")) {
        server.requests.push(`${init?.method ?? "GET"} ${u}`);
        if (u.endsWith("/retry-checks")) return retry();
        if (u === "/api/scan/summary") return Response.json(answer());
        return Response.json({ scanId: "s1", kind: "new", albumIds: ["a0", "a1"] });
      }
      if (u === "/api/review") return Response.json(withAlbums(1));
      if (u === "/api/research/batches") return Response.json(batches);
      return base(url, init);
    }),
  );
}

describe("ScanStatus with the scan's record", () => {
  beforeEach(() => localStorage.clear());

  it("shows the record after a restart, with a link to its new albums and to everything", async () => {
    serveRecords(() => summaryOf());
    mountWithFinding();
    await waitFor(() => expect(region()).toHaveTextContent("2 new albums · 1 needs review · 1 changed"));
    expect(screen.getByRole("link", { name: "Review 1 new album" })).toHaveAttribute("href", "/review?scan=s1");
    expect(screen.getByRole("link", { name: "Review everything" })).toHaveAttribute("href", "/review");
  });

  it("says what was sent to research and that it waits", async () => {
    serveRecords(() => summaryOf({ research: { state: "done", queued: 2, batchId: "after1" } }), undefined, [
      { batchId: "after1", counts: { queued: 2 } },
    ]);
    mountWithFinding();
    await waitFor(() => expect(region()).toHaveTextContent("2 research requests are waiting for an assistant."));
    expect(region()).not.toHaveTextContent(/being worked on/i);
    expect(screen.getByRole("button", { name: "Dismiss" })).toBeVisible();
  });

  it("Retry sends one request and reports a refusal", async () => {
    serveRecords(
      () => summaryOf({ checks: { state: "incomplete", incomplete: [{ check: "track-gaps", reason: "failed" }] } }),
      () => Response.json({ detail: "A scan is running." }, { status: 409 }),
    );
    mountWithFinding();
    const retry = await screen.findByRole("button", { name: "Retry" });
    fireEvent.click(retry);
    fireEvent.click(retry);
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("Couldn't retry the checks", { description: "A scan is running." }),
    );
    expect(server.requests.filter((r) => r.startsWith("POST"))).toEqual(["POST /api/scan/records/s1/retry-checks"]);
  });

  it("Dismiss hides that scan only, sends nothing, and holds after a remount and in another window", async () => {
    let answer = summaryOf();
    serveRecords(() => answer);
    const first = mountWithFinding();
    await screen.findByRole("link", { name: "Review 1 new album" });
    const before = server.requests.length;
    fireEvent.click(dismiss()!);
    expect(region()).toHaveTextContent("");
    expect(server.requests.length).toBe(before);
    first.unmount();

    const again = mountWithFinding();
    await act(() => new Promise<void>((r) => setTimeout(r, 20)));
    expect(region()).toHaveTextContent("");
    again.unmount();

    answer = summaryOf({ scan: { ...record, id: "s2" }, latest: { id: "s2", committedAt: record.committedAt } });
    const third = mountWithFinding();
    await screen.findByRole("link", { name: "Review 1 new album" });
    // Dismissed in another window.
    act(() => {
      localStorage.setItem("mm.library.dismissedScans", JSON.stringify(["s1", "s2"]));
      window.dispatchEvent(new StorageEvent("storage", { key: "mm.library.dismissedScans" }));
    });
    expect(region()).toHaveTextContent("");
    third.unmount();
  });

  it("Dismiss after a later empty scan stays dismissed", async () => {
    serveRecords(() => summaryOf({ latest: { id: "s2", committedAt: record.committedAt } }));
    const first = mountWithFinding();
    await screen.findByRole("link", { name: "Review 1 new album" });
    fireEvent.click(dismiss()!);
    first.unmount();
    mountWithFinding();
    await act(() => new Promise<void>((r) => setTimeout(r, 20)));
    expect(region()).toHaveTextContent("");
  });

  it("works when storage throws", async () => {
    serveRecords(() => summaryOf());
    const set = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("full");
    });
    mountWithFinding();
    await screen.findByRole("link", { name: "Review 1 new album" });
    fireEvent.click(dismiss()!);
    expect(region()).toHaveTextContent("");
    set.mockRestore();
  });

  it("waits for the record of the scan that just ended, and announces it once", async () => {
    let answer = summaryOf({ scan: { ...record, id: "old" }, latest: { id: "old", committedAt: record.committedAt } });
    serveRecords(() => answer);
    const view = mountWithFinding();
    await screen.findByRole("link", { name: "Review 1 new album" });
    note(start);
    answer = summaryOf({ scan: { ...record, id: "s2" }, latest: { id: "s2", committedAt: record.committedAt } });
    note(doneAs("s2"));
    // The held record is the older one: not shown as this scan's.
    expect(region()).not.toHaveTextContent("new albums");
    await act(() => view.client.invalidateQueries({ queryKey: ["scan-summary"] }));
    await waitFor(() => expect(region()).toHaveTextContent("2 new albums"));
    await waitFor(() => expect(announcer()).toHaveTextContent("2 new albums · 1 needs review · 1 changed"));
    const heard: string[] = [];
    const observer = new MutationObserver((ms) => {
      for (const m of ms) heard.push(m.target.textContent ?? "");
    });
    observer.observe(announcer(), { childList: true, characterData: true, subtree: true });
    note(doneAs("s2"));
    await act(() => view.client.invalidateQueries({ queryKey: ["scan-summary"] }));
    expect(heard).toEqual([]);
    observer.disconnect();
  });

  it("is final only once Review has been read after the checks ended", async () => {
    let answer = summaryOf({ checks: { state: "running", incomplete: [] } });
    let held: ReviewSnapshot = snapshot();
    let release: () => void = () => {};
    let gate: Promise<void> = Promise.resolve();
    serveRecords(() => answer);
    const scan = fetch;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string, init?: RequestInit) => {
        if (String(url) !== "/api/review") return scan(url, init);
        await gate;
        return Response.json(held);
      }),
    );
    const view = mountWithFinding();
    act(() => void view.client.setQueryData(["review"], snapshot()));
    await waitFor(() => expect(region()).toHaveTextContent("none needs review so far"));

    // The checks end, and what they found is not in the Review held.
    gate = new Promise((r) => (release = r));
    held = { ...withAlbums(1), revision: 1_000 };
    answer = summaryOf();
    await act(() => view.client.invalidateQueries({ queryKey: ["scan-summary"] }));
    await act(() => new Promise<void>((r) => setTimeout(r, 20)));
    expect(region()).toHaveTextContent("none needs review so far");
    expect(announcer()).not.toHaveTextContent(/none needs review(?! so far)/);

    await act(async () => release());
    await waitFor(() => expect(region()).toHaveTextContent("2 new albums · 1 needs review · 1 changed"));
    await waitFor(() => expect(announcer()).toHaveTextContent("1 needs review · 1 changed"));
  });
});

describe("the covers list of a scan (spec 021)", () => {
  beforeEach(() => localStorage.clear());

  it("is offered from the status and opens the list", async () => {
    serveRecords(() => summaryOf({ coverRule: scanCovers() }));
    const view = mountWithFinding();
    await act(async () => void view.client.setQueryData(["cover-runs"], { runs: [coverRun()] }));
    const button = await screen.findByRole("button", { name: "Review the covers list…" });
    expect(region()).toHaveTextContent(/ready for a cover/);
    fireEvent.click(button);
    expect(await screen.findByRole("dialog")).toHaveTextContent("After a scan");
  });
});
