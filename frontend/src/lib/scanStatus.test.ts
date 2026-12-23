/**
 * The status above the list (spec 009, contracts/scan-status.md): one of
 * them at a time, true to what was saved.
 */
import { describe, expect, it } from "vitest";

import { shownStatus, type ScanStatusInput } from "@/lib/scanStatus";
import { IDLE_SCAN, type ScanActivity } from "@/lib/scanActivity";

const record = (r: Partial<ScanActivity>): ScanActivity => ({ ...IDLE_SCAN, endedAt: 100, ...r });

function input(over: Partial<ScanStatusInput> = {}): ScanStatusInput {
  return {
    record: record({ phase: "done" }),
    albumCount: 2,
    scannedAt: "2026-01-01T00:00:00Z",
    sweep: "idle",
    review: { albums: 0, requests: 0, atLeast: false, allClear: true },
    firstScan: false,
    dismissed: null,
    folder: "/music",
    ...over,
  };
}
const review = (albums: number, requests = 0, atLeast = false) => ({
  albums,
  requests,
  atLeast,
  allClear: albums + requests === 0 && !atLeast,
});

describe("shownStatus", () => {
  it("scanning: progress apart from the headline, Cancel, not dismissible", () => {
    const s = shownStatus(input({ record: record({ phase: "running", scanned: 3, total: 9 }) }));
    expect(s).toMatchObject({
      kind: "scanning",
      headline: "Scanning your music…",
      progress: "3 of 9 folders read.",
      action: "cancel",
      dismissible: false,
    });
    expect(shownStatus(input({ record: record({ phase: "starting" }) })).progress).toBeNull();
    expect(shownStatus(input({ record: record({ phase: "cancelling" }) })).headline).toBe("Cancelling…");
  });

  it("checking: saved, checks running, review once there is something", () => {
    const s = shownStatus(input({ sweep: "running" }));
    expect(s).toMatchObject({
      kind: "checking",
      headline: "Scan complete: 2 albums in your library.",
      detail: "Checks are running in the background; what they find is listed in Review.",
      action: null,
      dismissible: true,
    });
    expect(shownStatus(input({ sweep: "waiting", review: review(2) })).action).toBe("review");
  });

  it("complete: the count and what the checks found", () => {
    expect(shownStatus(input({ albumCount: 1 }))).toMatchObject({
      kind: "complete",
      headline: "Scan complete: 1 album in your library.",
      detail: "Checks found nothing to review.",
      action: null,
      dismissible: true,
    });
    expect(shownStatus(input({ review: review(1) }))).toMatchObject({
      detail: "1 album needs a look.",
      action: "review",
    });
    expect(shownStatus(input({ firstScan: true })).headline).toBe(
      "First scan complete: 2 albums in your library.",
    );
  });

  it("verified empty: after a saved scan, or a stored scan with no album", () => {
    for (const r of [record({ phase: "done" }), record({ phase: "idle", endedAt: null })]) {
      expect(shownStatus(input({ record: r, albumCount: 0 }))).toMatchObject({
        kind: "verified-empty",
        headline: "No FLAC albums in this folder",
        action: "choose-folder",
        dismissible: false,
      });
    }
    const never = input({ record: record({ phase: "idle", endedAt: null }), albumCount: 0, scannedAt: null });
    expect(shownStatus(never).kind).toBe("none");
    // The list not loaded yet: nothing is known.
    expect(shownStatus(input({ albumCount: null })).kind).toBe("none");
  });

  it("counts albums, not findings, and says when the count is a lower bound", () => {
    const detail = (r: ScanStatusInput["review"]) => shownStatus(input({ review: r })).detail;
    expect(detail(review(5))).toBe("5 albums need a look.");
    expect(detail(review(5, 0, true))).toBe("At least 5 albums need a look.");
    expect(detail(review(5, 2))).toBe("5 albums need a look. 2 requests wait for you.");
    expect(detail(review(0, 1))).toBe("1 request waits for you.");
    expect(detail(review(0, 0, true))).toBeNull();
    expect(shownStatus(input({ review: review(0, 1) })).action).toBe("review");
  });

  it("partial: skipped items, never complete, wins over checking", () => {
    const s = shownStatus(input({ record: record({ phase: "done", skipped: 3 }), sweep: "running" }));
    expect(s).toMatchObject({
      kind: "partial",
      headline: "Scan saved: 2 albums. 3 items were skipped.",
      action: null,
      dismissible: true,
    });
    expect(s.detail).toContain("app's log");
    expect(shownStatus(input({ record: record({ phase: "done", skipped: 1 }) })).headline).toBe(
      "Scan saved: 2 albums. 1 item was skipped.",
    );
  });

  it("cancelled: nothing saved, Scan again", () => {
    const s = shownStatus(input({ record: record({ phase: "cancelled", message: "Scan cancelled" }) }));
    expect(s).toMatchObject({
      kind: "cancelled",
      headline: "Scan cancelled. Nothing was saved.",
      detail: "The library still shows its previous scan (2 albums).",
      action: "scan-again",
      dismissible: false,
    });
    expect(
      shownStatus(input({ record: record({ phase: "cancelled" }), albumCount: 0 })).detail,
    ).toBeNull();
  });

  it("failed: an error", () => {
    const s = shownStatus(input({ record: record({ phase: "error", message: "disk on fire" }) }));
    expect(s).toMatchObject({
      kind: "failed",
      headline: "The scan failed. Nothing was saved.",
      detail: "disk on fire. No album was marked missing. The library still shows its previous scan (2 albums).",
      action: "scan-again",
      dismissible: false,
    });
  });

  it("failed: stopped without saving", () => {
    const s = shownStatus(input({ record: record({ phase: "aborted", message: "Too many vanished." }) }));
    expect(s).toMatchObject({
      kind: "failed",
      headline: "Scan stopped without saving.",
      detail:
        "Too many vanished. No album was marked missing. The library still shows its previous scan (2 albums). Check that the drive is connected, then scan again.",
      action: "scan-again",
    });
  });

  it("lost contact: Check again, nothing claimed", () => {
    expect(shownStatus(input({ record: record({ phase: "lost" }) }))).toMatchObject({
      kind: "lost-contact",
      headline: "Lost contact with the scan.",
      detail: "It may still be running. Nothing is started to find out.",
      action: "check-again",
      dismissible: false,
    });
  });

  it("none: no scan, or a saved scan that was dismissed", () => {
    expect(shownStatus(input({ record: record({ phase: "idle", endedAt: null }) })).kind).toBe("none");
    for (const over of [{}, { sweep: "running" as const }, { record: record({ phase: "done", skipped: 2 }) }]) {
      expect(shownStatus(input({ ...over, dismissed: 100 })).kind).toBe("none");
    }
    // A newer scan shows its own; an unsaved end is not dismissible.
    expect(shownStatus(input({ record: record({ phase: "done", endedAt: 200 }), dismissed: 100 })).kind).toBe(
      "complete",
    );
    expect(shownStatus(input({ record: record({ phase: "cancelled" }), dismissed: 100 })).kind).toBe("cancelled");
  });

  it("never says complete for a scan that did not save or skipped items", () => {
    for (const r of [
      record({ phase: "cancelled" }),
      record({ phase: "aborted" }),
      record({ phase: "error" }),
      record({ phase: "lost" }),
      record({ phase: "running" }),
      record({ phase: "done", skipped: 1 }),
    ]) {
      expect(shownStatus(input({ record: r, firstScan: true })).headline).not.toMatch(/complete/i);
    }
  });
});
