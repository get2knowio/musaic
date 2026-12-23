/**
 * The scan of an app opening: decided once per page load, whatever page is
 * open (spec 009, FR-012).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { StrictMode, type ReactNode } from "react";

import { useStartupScan } from "@/hooks/useStartupScan";
import { resetScanSession, startScan } from "@/lib/scanSession";
import { resetScanActivity, scanFollowWanted } from "@/lib/scanActivity";
import { installScanServer, scanPosts, starts, type ScanServer } from "@/test/scanServer";

let server: ScanServer;
beforeEach(() => {
  resetScanSession();
  resetScanActivity();
  server = installScanServer();
});
afterEach(() => vi.unstubAllGlobals());

function mount(path: string, config = { library_dir: "/music", exists: true }, strict = false) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["config"], config);
  const wrapper = ({ children }: { children: ReactNode }) => {
    const tree = (
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={[path]}>{children}</MemoryRouter>
      </QueryClientProvider>
    );
    return strict ? <StrictMode>{tree}</StrictMode> : tree;
  };
  return { qc, hook: renderHook(() => useStartupScan(), { wrapper }) };
}

const settle = () => act(() => new Promise<void>((r) => setTimeout(r, 15)));

describe("useStartupScan", () => {
  for (const path of ["/library", "/library/abc", "/review", "/settings"]) {
    it(`starts one scan when the app opens on ${path}`, async () => {
      mount(path);
      await waitFor(() => expect(starts(server)).toHaveLength(1));
      await settle();
      expect(scanPosts(server)).toHaveLength(1);
    });
  }

  it("starts one under StrictMode's double mount", async () => {
    mount("/library", undefined, true);
    await waitFor(() => expect(starts(server)).toHaveLength(1));
    await settle();
    expect(starts(server)).toHaveLength(1);
  });

  it("starts none when the server has scanned already", async () => {
    server.status = { status: "done", total: 1, scanned: 1, error: null };
    mount("/library");
    await waitFor(() => expect(server.requests).toContain("GET /api/scan/status"));
    await settle();
    expect(scanPosts(server)).toHaveLength(0);
  });

  it("joins a running scan", async () => {
    server.status = { status: "running", total: 4, scanned: 1, error: null };
    mount("/review");
    await waitFor(() => expect(scanFollowWanted()).toBe(true));
    expect(scanPosts(server)).toHaveLength(0);
  });

  it("starts none while the folder is unreachable, also once it is back", async () => {
    const { qc } = mount("/library", { library_dir: "/music", exists: false });
    await settle();
    act(() => void qc.setQueryData(["config"], { library_dir: "/music", exists: true }));
    await settle();
    expect(scanPosts(server)).toHaveLength(0);
  });

  it("choosing a folder later is one start in all", async () => {
    const { qc } = mount("/library", { library_dir: null as unknown as string, exists: false });
    await settle();
    act(() => void qc.setQueryData(["config"], { library_dir: "/music", exists: true }));
    await act(async () => void (await startScan("folder-chosen")));
    await settle();
    expect(starts(server)).toHaveLength(1);
  });
});
