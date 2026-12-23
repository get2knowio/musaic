/**
 * One read of `GET /api/review` for every reader (spec 011): an older answer
 * never replaces a newer one, and a failed read keeps the last one.
 */
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { forgetReviewRevision, REVIEW_QUERY_KEY, useReviewSnapshot } from "@/hooks/useReviewSnapshot";
import type { ReviewSnapshot } from "@/lib/reviewSnapshot";
import { elevenFindings } from "@/test/reviewSnapshot";

afterEach(() => vi.unstubAllGlobals());

const answer = (s: ReviewSnapshot) =>
  new Response(JSON.stringify(s), { status: 200, headers: { "content-type": "application/json" } });

function setup(...answers: (ReviewSnapshot | "fail")[]) {
  const queue = [...answers];
  const fetch = vi.fn(async (_path: string) => {
    const next = queue.shift();
    return !next || next === "fail" ? new Response("{}", { status: 500 }) : answer(next);
  });
  vi.stubGlobal("fetch", fetch);
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  );
  const view = renderHook(() => useReviewSnapshot(), { wrapper });
  const again = () => act(() => qc.invalidateQueries({ queryKey: REVIEW_QUERY_KEY }));
  return { ...view, qc, fetch, again };
}

const base = elevenFindings();
const at = (revision: number, rows = base.albums.length): ReviewSnapshot => ({
  ...base,
  revision,
  albums: base.albums.slice(0, rows),
});

describe("useReviewSnapshot", () => {
  it("drops an older revision and takes an equal or higher one", async () => {
    const { result, again, fetch } = setup(at(5), at(4, 1), at(5, 2), at(6, 3));
    await waitFor(() => expect(result.current.snapshot?.albums).toHaveLength(5));
    expect(fetch.mock.calls[0][0]).toBe("/api/review");
    await again();
    expect(fetch).toHaveBeenCalledTimes(2);
    expect(result.current.snapshot?.revision).toBe(5);
    expect(result.current.snapshot?.albums).toHaveLength(5);
    await again();
    await waitFor(() => expect(result.current.snapshot?.albums).toHaveLength(2));
    await again();
    await waitFor(() => expect(result.current.snapshot?.revision).toBe(6));
  });

  it("the same answer twice, or in reverse, leaves the same rows", async () => {
    const { result, again } = setup(at(9), at(9), at(8, 0));
    await waitFor(() => expect(result.current.snapshot).toBeDefined());
    const rows = result.current.snapshot!.albums;
    await again();
    await again();
    expect(result.current.snapshot!.albums).toBe(rows);
    expect(rows).toHaveLength(5);
  });

  it("takes a restarted app's lower number once the stream reopened", async () => {
    const { result, again, qc } = setup(at(40), at(1, 2), at(1, 2));
    await waitFor(() => expect(result.current.snapshot?.revision).toBe(40));
    await again();
    expect(result.current.snapshot?.revision).toBe(40);
    forgetReviewRevision(qc);
    await again();
    await waitFor(() => expect(result.current.snapshot?.revision).toBe(1));
  });

  it("keeps the last snapshot as stale when a later read fails", async () => {
    const { result, again } = setup(at(3), "fail");
    await waitFor(() => expect(result.current.state).toBe("ok"));
    expect(result.current.incomplete).toEqual([]);
    await again();
    await waitFor(() => expect(result.current.state).toBe("stale"));
    expect(result.current.snapshot?.albums).toHaveLength(5);
    expect(result.current.incomplete).toEqual(["review"]);
  });

  it("a first read that fails is unavailable, not zero", async () => {
    const { result } = setup("fail");
    await waitFor(() => expect(result.current.state).toBe("unavailable"));
    expect(result.current.snapshot).toBeUndefined();
    expect(result.current.incomplete).toEqual(["review"]);
  });
});
