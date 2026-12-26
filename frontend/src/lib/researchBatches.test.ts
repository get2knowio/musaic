import { describe, expect, it } from "vitest";

import { batchTitle, requestedBy } from "@/lib/researchBatches";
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

describe("the three origins", () => {
  it("titles a scan's batch as such, and never calls another one Fix all", () => {
    const b = batch({ origin: "after_scan", checkId: null });
    expect(batchTitle(b, "")).toBe("12 research requests sent after a scan");
    expect(batchTitle({ ...b, size: 1 }, "")).toBe("1 research request sent after a scan");
    expect(batchTitle(batch({ origin: "something_new" as never, checkId: null }), "")).toBe("12 research requests");
  });

  it("says who asked for a request", () => {
    expect(requestedBy("fix_all")).toBe("Research requested by Fix all");
    expect(requestedBy("research_all")).toBe("Research requested by Research all");
    expect(requestedBy("after_scan")).toBe("Research requested after a scan");
    expect(requestedBy(null)).toBe("Research requested in a batch");
  });
});
