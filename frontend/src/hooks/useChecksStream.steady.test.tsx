/** A batch writes albums one after another, and each write sends the checks'
 *  state: the findings must not be asked for again before they are answered. */
import { describe, expect, it } from "vitest";
import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";

import { useChecksStream } from "@/hooks/useChecksStream";
import { MockEventSource } from "@/test/setup";

describe("the checks' state, again and again", () => {
  it("starts no second read of the findings while one runs", async () => {
    const qc = new QueryClient();
    const answers: ((v: number) => void)[] = [];
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={qc}>{children}</QueryClientProvider>
    );
    renderHook(
      () => {
        useChecksStream();
        return useQuery({
          queryKey: ["findings"],
          queryFn: () => new Promise<number>((r) => answers.push(r)),
          staleTime: Infinity,
        });
      },
      { wrapper },
    );
    await act(async () => answers[0]!(0));
    const es = MockEventSource.last!;
    act(() => {
      for (let i = 0; i < 20; i++) es.emit("state", { checks: [] });
    });
    expect(answers).toHaveLength(2);
    await act(async () => answers[1]!(1));
    await waitFor(() => expect(answers).toHaveLength(3));
  });

  it("puts the same state back over an older answer that a read left", () => {
    const qc = new QueryClient();
    renderHook(() => useChecksStream(), {
      wrapper: ({ children }: { children: ReactNode }) => (
        <QueryClientProvider client={qc}>{children}</QueryClientProvider>
      ),
    });
    const es = MockEventSource.last!;
    const now = { checks: [{ id: "c", state: "idle" }] };
    act(() => es.emit("state", now));
    const kept = qc.getQueryData(["checks"]);
    act(() => es.emit("state", now));
    expect(qc.getQueryData(["checks"]), "the same is not taken again").toBe(kept);
    qc.setQueryData(["checks"], [{ id: "c", state: "running" }]);
    act(() => es.emit("state", now));
    expect(qc.getQueryData(["checks"])).toEqual(now.checks);
  });
});
