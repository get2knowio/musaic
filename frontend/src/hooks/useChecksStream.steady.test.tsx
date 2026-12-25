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
});
