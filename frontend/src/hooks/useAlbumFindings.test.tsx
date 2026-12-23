/**
 * An album's findings for its panel: from the list of all findings, and read
 * for the album alone when that list cannot answer.
 */
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { useAlbumFindings } from "@/hooks/useChecks";
import { FINDINGS_LIST_LIMIT } from "@/lib/sourceState";
import type { Finding } from "@/lib/types";

afterEach(() => vi.unstubAllGlobals());

const finding = (id: number, album: string, ignored = false): Finding => ({
  id,
  check_id: "track-gaps",
  album_id: album,
  severity: "warn",
  summary: `gap ${id}`,
  detail: null,
  first_seen_at: "2026-01-01T00:00:00Z",
  last_seen_at: "2026-01-01T00:00:00Z",
  resolved_at: null,
  ignored_at: ignored ? "2026-01-02T00:00:00Z" : null,
  ignored_reason: null,
});

function setup(all: Finding[], own: Finding[], named: number | null) {
  const fetch = vi.fn(
    async (_url: string) =>
      new Response(JSON.stringify({ findings: own }), { headers: { "content-type": "application/json" } }),
  );
  vi.stubGlobal("fetch", fetch);
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["findings"], all);
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
  const { result } = renderHook(() => useAlbumFindings("a", named), { wrapper });
  return { fetch, ids: () => result.current.findings.map((f) => f.id) };
}

describe("useAlbumFindings", () => {
  it("reads nothing more when the list answers", () => {
    const { fetch, ids } = setup([finding(1, "a"), finding(2, "b")], [], 1);
    expect(ids()).toEqual([1]);
    expect(fetch).not.toHaveBeenCalled();
  });

  it("reads the album's own when the list was cut off before it, without the ignored ones", async () => {
    const all = Array.from({ length: FINDINGS_LIST_LIMIT }, (_, i) => finding(i + 1, "b"));
    const { fetch, ids } = setup(all, [finding(20_001, "a"), finding(20_002, "a", true)], null);
    await waitFor(() => expect(ids()).toEqual([20_001]));
    expect(fetch.mock.calls.map((c) => c[0])).toEqual(["/api/checks/findings?album_id=a&include_ignored=true"]);
  });

  it("includes the ignored ones when the named finding is one of them", async () => {
    const { ids } = setup([finding(1, "a")], [finding(1, "a"), finding(7, "a", true)], 7);
    await waitFor(() => expect(ids()).toEqual([1, 7]));
  });
});
