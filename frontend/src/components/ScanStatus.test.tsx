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
import type { ScanEvent } from "@/lib/types";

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
  qc.setQueryData(["findings"], []);
  qc.setQueryData(["checks"], []);
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["agent", "approvals", "pending"], []);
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

const region = () => screen.getByRole("status", { name: "Scan status" });
const note = (ev: ScanEvent) => act(() => noteScanEvent(ev));
const start: ScanEvent = { type: "start", library_dir: "/music", total: 9, cached_count: 0, force: false };
const done = (skipped?: number): ScanEvent => ({
  type: "done",
  count: 2,
  marked_missing_count: 0,
  scanned_at: "x",
  skipped_non_utf8_count: skipped,
});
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
    const first = region();
    note(start);
    note({ type: "progress", scanned: 3, total: 9 });
    const progress = screen.getByText("3 of 9 folders read.");
    expect(progress.closest("[aria-live]")).toHaveAttribute("aria-live", "off");
    const announced = () => {
      const copy = region().cloneNode(true) as HTMLElement;
      copy.querySelectorAll('[aria-live="off"]').forEach((e) => e.remove());
      return copy.textContent;
    };
    const before = announced();
    note({ type: "progress", scanned: 4, total: 9 });
    expect(announced()).toBe(before);
    note(done());
    expect(region()).toBe(first);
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
      view.client.setQueryData(["findings"], []);
    });
    await waitFor(() => expect(region()).toHaveTextContent("Checks found nothing to review."));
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
      expect(server.requests.filter((r) => r.includes("/api/scan/"))).toEqual(["POST /api/scan/cancel"]),
    );
    expect(region()).toHaveTextContent("Cancelling…");
  });
});

function mountWithFinding() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["check-sweep-status"], { status: "idle" });
  qc.setQueryData(
    ["findings"],
    [
      {
        id: 1,
        check_id: "track-gaps",
        album_id: "a1",
        severity: "warn",
        summary: "gap",
        detail: null,
        first_seen_at: "2026-01-01T00:00:00Z",
        last_seen_at: "2026-01-01T00:00:00Z",
        resolved_at: null,
        ignored_at: null,
        ignored_reason: null,
      },
    ],
  );
  qc.setQueryData(["checks"], []);
  qc.setQueryData(["jobs"], []);
  qc.setQueryData(["agent", "approvals", "pending"], []);
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <Region />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}
