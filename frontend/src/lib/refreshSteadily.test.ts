/** Event-driven refreshes that let a running read finish: what a view shows
 *  after the last event, and reads nothing on screen waits for. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { QueryClient, QueryObserver } from "@tanstack/react-query";

import { refreshSteadily } from "@/lib/refreshSteadily";

const KEY = ["tracks", "a1"];

/** A query whose reads are answered by hand; it takes no abort signal, so a
 *  read goes on when nothing shows it any more. */
function world() {
  const qc = new QueryClient();
  const answers: ((v: number) => void)[] = [];
  const observer = new QueryObserver<number>(qc, {
    queryKey: KEY,
    queryFn: () => new Promise<number>((r) => answers.push(r)),
    staleTime: Infinity,
  });
  const close = observer.subscribe(() => {});
  return { qc, answers, observer, close };
}

describe("refreshSteadily", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("does not spin while a read runs that nothing on screen waits for", async () => {
    const { qc, answers, close } = world();
    // The album is closed while its tracks are still being read.
    close();
    expect(qc.isFetching({ queryKey: KEY })).toBe(1);
    const asked = vi.spyOn(qc, "invalidateQueries").mockImplementation(() => {
      // Ends the loop this is about, which no timer could.
      if (asked.mock.calls.length > 100) throw new Error("spinning");
      return Promise.resolve();
    });
    refreshSteadily(qc, KEY);
    await vi.advanceTimersByTimeAsync(0);
    expect(asked.mock.calls.length).toBeLessThan(3);
    asked.mockRestore();
    // The answer may predate the event, so it does not count as current.
    answers[0]!(1);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(qc.getQueryState(KEY)?.isInvalidated).toBe(true);
  });

  it("reads once more for an event during the rest after a slow read", async () => {
    const { qc, answers, observer } = world();
    answers[0]!(0);
    await vi.advanceTimersByTimeAsync(0);
    refreshSteadily(qc, KEY);
    await vi.advanceTimersByTimeAsync(300);
    answers[1]!(1);
    await vi.advanceTimersByTimeAsync(0);
    // The last event of all, and nothing after it.
    refreshSteadily(qc, KEY);
    expect(answers).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(answers).toHaveLength(3);
    answers[2]!(2);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(observer.getCurrentResult().data).toBe(2);
    expect(answers).toHaveLength(3);
    expect(vi.getTimerCount()).toBe(1); // the client's own: nothing left waiting
  });

  it("refreshes again after a read that failed", async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    let reads = 0;
    const observer = new QueryObserver<number>(qc, {
      queryKey: KEY,
      queryFn: async () => {
        if (++reads === 2) throw new Error("no");
        return reads;
      },
      staleTime: Infinity,
    });
    observer.subscribe(() => {});
    await vi.advanceTimersByTimeAsync(0);
    refreshSteadily(qc, KEY);
    refreshSteadily(qc, KEY);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(observer.getCurrentResult().data).toBe(3);
  });
});
