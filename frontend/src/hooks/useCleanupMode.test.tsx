/** The mode's control in Settings (spec 014, FR-030 to FR-034). */
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import CleanupModePanel from "@/pages/SettingsCleanupMode";
import { afterScanStatus } from "@/test/researchAfterScan";

afterEach(() => vi.unstubAllGlobals());

function setup(cleanup_mode: string) {
  const sent: { method: string; url: string; body: unknown }[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      sent.push({ method: init?.method ?? "GET", url, body: init?.body ? JSON.parse(String(init.body)) : null });
      if (url === "/api/research/after-scan") return Response.json(afterScanStatus());
      if (url === "/api/research/batches") return Response.json([]);
      return new Response(JSON.stringify({ mode: "manual", cleanup_mode }), {
        headers: { "content-type": "application/json" },
      });
    }),
  );
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  qc.setQueryData(["settings"], { cleanup_mode });
  render(
    <QueryClientProvider client={qc}>
      <CleanupModePanel />
    </QueryClientProvider>,
  );
  return { sent, qc, invalidate };
}

describe("the cleanup mode control", () => {
  it("shows both modes and an automatic one that cannot be chosen", () => {
    setup("assisted");
    expect(screen.getByRole("radio", { name: "Assisted" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "Manual" })).not.toBeChecked();
    const automatic = screen.getByRole("radio", { name: "Automatic" });
    expect(automatic).toBeDisabled();
    expect(automatic).toHaveAccessibleDescription(/not available yet/i);
  });

  it("writes the choice and leaves the refresh to the event", async () => {
    const { sent, invalidate } = setup("assisted");
    fireEvent.click(screen.getByRole("radio", { name: "Manual" }));
    await waitFor(() =>
      // Beside the write, the panel only reads (research after scans).
      expect(sent.filter((s) => s.method !== "GET")).toEqual([
        { method: "PUT", url: "/api/settings/cleanup-mode", body: { mode: "manual" } },
      ]),
    );
    expect(invalidate).not.toHaveBeenCalled();
  });
});
