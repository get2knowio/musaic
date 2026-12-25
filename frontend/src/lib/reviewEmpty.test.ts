/**
 * The one decision of what an empty Review says, shared with the scan
 * sentence (spec 011, User Story 4).
 */
import { describe, expect, it } from "vitest";

import { allWithheld, nothingLeft, reviewState, type ReviewStateInput, type Running } from "@/lib/reviewEmpty";
import { albumRow, findingItem, snapshot } from "@/test/reviewSnapshot";

const IDLE: Running = { scanning: false, sweep: "idle", checkRunning: false };

function input(over: Partial<ReviewStateInput> = {}): ReviewStateInput {
  return { snapshot: snapshot(), incomplete: [], running: IDLE, filtered: false, shown: 0, skipped: 0, ...over };
}

const one = () => albumRow("a", [findingItem(1, "track-gaps")]);
const request = { id: "p1", title: "A", albumId: null, expiresAt: "2030-01-01T00:00:00Z" };

describe("reviewState", () => {
  it("is loading until something answered, and rows when there are rows", () => {
    expect(reviewState(input({ snapshot: undefined }))).toBe("loading");
    expect(reviewState(input({ snapshot: undefined, incomplete: ["review"] }))).toBe("incomplete");
    expect(reviewState(input({ snapshot: snapshot({ albums: [one()] }), shown: 1 }))).toBe("rows");
  });

  it("is all clear only when nothing is left, nothing runs and nothing is missing", () => {
    expect(reviewState(input())).toBe("clear");
    for (const running of [
      { ...IDLE, scanning: true },
      { ...IDLE, sweep: "running" as const },
      { ...IDLE, sweep: "waiting" as const },
      { ...IDLE, checkRunning: true },
    ]) {
      expect(reviewState(input({ running })), JSON.stringify(running)).toBe("working");
    }
    expect(reviewState(input({ snapshot: snapshot({ working: true }) }))).toBe("working");
    expect(reviewState(input({ incomplete: ["findings"] }))).toBe("incomplete");
    expect(reviewState(input({ snapshot: snapshot({ checksFailed: ["track-gaps"] }) }))).toBe("incomplete");
    // A sweep that cannot be read is not known to be idle.
    expect(reviewState(input({ running: { ...IDLE, sweep: null } }))).toBe("incomplete");
  });

  it("says the first that holds: filter, working, incomplete, all clear", () => {
    const busy = { ...IDLE, checkRunning: true };
    expect(reviewState(input({ filtered: true, running: busy, incomplete: ["runs"] }))).toBe("filtered");
    expect(reviewState(input({ filtered: true }))).toBe("filtered");
    expect(reviewState(input({ running: busy, incomplete: ["runs"] }))).toBe("working");
  });

  it("claims nothing about a filter when nothing was read, and skipped rows did match it", () => {
    expect(reviewState(input({ snapshot: undefined, incomplete: ["review"], filtered: true }))).toBe("incomplete");
    expect(reviewState(input({ snapshot: snapshot({ albums: [one()] }), filtered: true, skipped: 1 }))).toBe("skipped");
  });

  it("checks that could not be read are not known to be idle", () => {
    expect(reviewState(input({ running: { ...IDLE, checkRunning: null } }))).toBe("incomplete");
    expect(nothingLeft(snapshot(), [], { ...IDLE, checkRunning: null })).toBe(false);
  });

  it("requests with no album, and rows all skipped, are never all clear", () => {
    const only = snapshot({ requests: [request] });
    expect(reviewState(input({ snapshot: only }))).toBe("requests");
    const skipped = snapshot({ albums: [one()] });
    expect(reviewState(input({ snapshot: skipped, skipped: 1 }))).toBe("skipped");
    expect(nothingLeft(only, [], IDLE)).toBe(false);
    expect(nothingLeft(skipped, [], IDLE)).toBe(false);
    expect(nothingLeft(snapshot(), [], IDLE)).toBe(true);
    expect(nothingLeft(undefined, [], IDLE)).toBe(false);
  });
});

describe("whether every matching album can be named (spec 016)", () => {
  const withheld = (over: Partial<Parameters<typeof allWithheld>[0]> = {}) =>
    allWithheld({ snapshot: snapshot(), incomplete: [], running: IDLE, ...over });

  it("offers it when everything is read and nothing runs", () => {
    expect(withheld()).toBeNull();
    // Queued research does not withhold it, unlike the all-clear.
    expect(withheld({ snapshot: snapshot({ working: true }) })).toBeNull();
  });

  it("says why it is withheld", () => {
    expect(withheld({ running: { ...IDLE, scanning: true } })).toBe("a scan is running");
    expect(withheld({ running: { ...IDLE, checkRunning: true } })).toBe("a check is running");
    expect(withheld({ running: { ...IDLE, sweep: "running" } })).toBe("checks are still running");
    expect(withheld({ running: { ...IDLE, sweep: "waiting" } })).toBe("checks are still running");
    expect(withheld({ running: { ...IDLE, sweep: null } })).toBe("what the checks are doing is not known");
    expect(withheld({ running: { ...IDLE, checkRunning: null } })).toBe("what the checks are doing is not known");
    expect(withheld({ snapshot: snapshot({ checksFailed: ["track-gaps"] }) })).toBe("a check has not completed");
    expect(withheld({ incomplete: ["findings"] })).toBe("part of Review could not be read");
    expect(withheld({ snapshot: undefined })).toBe("Review has not been read");
  });
});
