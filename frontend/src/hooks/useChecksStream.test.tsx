/**
 * Which check frames change what Review reads: a run's start and end and
 * ignore / unignore do ("state"); the sweep's progress does not.
 */
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { useChecksStream } from "@/hooks/useChecksStream";
import { MockEventSource } from "@/test/setup";

function setup() {
  const qc = new QueryClient();
  const invalidate = vi.spyOn(qc, "invalidateQueries").mockResolvedValue(undefined);
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
  renderHook(() => useChecksStream(), { wrapper });
  const keys = () => invalidate.mock.calls.map((c) => (c[0] as { queryKey: unknown[] }).queryKey);
  return { es: MockEventSource.last!, keys };
}

describe("useChecksStream", () => {
  it("a state frame refreshes the Review snapshot", () => {
    const { es, keys } = setup();
    es.emit("state", { checks: [] });
    expect(keys()).toContainEqual(["review"]);
  });

  it("a sweep frame does not", () => {
    const { es, keys } = setup();
    es.emit("sweep", { status: "running" });
    expect(keys()).toEqual([]);
  });
});
