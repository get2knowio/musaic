import { describe, expect, it } from "vitest";

import { batchTitle } from "@/lib/researchBatches";
import type { BatchSummary } from "@/lib/api";

const batch = (over: Partial<BatchSummary>): BatchSummary => ({
  batchId: "b",
  origin: "fix_all",
  checkId: "no-cover-art",
  startedAt: "2026-01-01T00:00:00Z",
  finishedAt: null,
  unfinished: false,
  waiting: 0,
  size: 12,
  counts: {},
  ...over,
});

describe("a batch's title", () => {
  it("names Research all, which has no check", () => {
    const b = batch({ origin: "research_all", checkId: null });
    expect(batchTitle(b, "")).toBe("12 research requests from Research all");
    expect(batchTitle({ ...b, size: 1 }, "")).toBe("1 research request from Research all");
  });

  it("keeps the Fix all title", () => {
    expect(batchTitle(batch({}), "No cover art")).toBe("12 research requests from Fix all · No cover art");
  });
});
