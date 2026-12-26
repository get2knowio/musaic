/**
 * The status above the list (spec 009, contracts/scan-status.md): one of
 * them at a time, true to what was saved.
 */
import { describe, expect, it } from "vitest";

import { shownStatus, type ScanFound, type ScanStatusInput } from "@/lib/scanStatus";
import { IDLE_SCAN, type ScanActivity } from "@/lib/scanActivity";
import { scanAutomation } from "@/test/automation";
import { research } from "@/test/researchAfterScan";
import { scanCovers } from "@/test/covers";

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

const found = (over: Partial<ScanFound> = {}): ScanFound => ({
  scan: {
    id: "s1",
    committedAt: "2026-05-03T10:00:00Z",
    firstScan: false,
    albumCount: 9,
    counts: { new: 3, changed: 1, returned: 2, missing: 0 },
  },
  latestId: "s1",
  state: "final",
  unfinished: [],
  needReview: 1,
  ...over,
});
const counts = (n: number, changed = 0, returned = 0, missing = 0) =>
  found({ scan: { ...found().scan, counts: { new: n, changed, returned, missing } } });
const idle = record({ phase: "idle", endedAt: null });

describe("shownStatus with the scan's record", () => {
  it("counts each kind, with the new albums that need review and the total beside them", () => {
    const s = shownStatus(input({ found: found(), review: review(5) }));
    expect(s.headline).toBe("3 new albums · 1 needs review · 1 changed · 2 folders returned");
    expect(s.detail).toBe("5 albums need a look.");
    expect(s).toMatchObject({ kind: "complete", reviewNew: { id: "s1", count: 1 }, action: "review", dismissible: true });
  });

  it("offers only the albums there are to review, and nothing while that is unknown or none", () => {
    expect(shownStatus(input({ found: found({ needReview: 0 }) })).reviewNew).toBeNull();
    expect(shownStatus(input({ found: found({ needReview: null }) })).reviewNew).toBeNull();
    expect(shownStatus(input({ found: found({ needReview: 2 }) })).reviewNew).toEqual({ id: "s1", count: 2 });
  });

  it("is singular and plural, and leaves out a kind with none", () => {
    expect(shownStatus(input({ found: { ...counts(1), needReview: 0 } })).headline).toBe(
      "1 new album · none needs review",
    );
    expect(shownStatus(input({ found: { ...counts(2, 0, 1, 1), needReview: 2 } })).headline).toBe(
      "2 new albums · 2 need review · 1 folder returned · 1 folder missing",
    );
  });

  it("says when nothing was found, with no Review new", () => {
    const s = shownStatus(input({ found: { ...counts(0), needReview: 0 } }));
    expect(s.headline).toBe("Nothing new or changed.");
    expect(s.reviewNew).toBeNull();
  });

  it("is shown after a restart while no scan has run, unless there is nothing in it", () => {
    expect(shownStatus(input({ record: idle, found: found() })).headline).toContain("3 new albums");
    expect(shownStatus(input({ record: idle, found: { ...counts(0), needReview: 0 } })).kind).toBe("none");
  });

  it("names a later scan that found nothing beside the one that did", () => {
    const s = shownStatus(input({ found: found({ latestId: "s2" }) }));
    expect(s.headline).toBe("Nothing new or changed in the last scan.");
    expect(s.detail).toContain("3 new albums · 1 needs review · 1 changed · 2 folders returned");
    expect(s.reviewNew).toEqual({ id: "s1", count: 1 });
  });

  it("does not show for a cancelled, aborted or failed scan", () => {
    for (const phase of ["cancelled", "aborted", "error"] as const) {
      const s = shownStatus(input({ record: record({ phase }), found: found() }));
      expect(s.headline).not.toContain("new album");
      expect(s.reviewNew ?? null).toBeNull();
    }
  });

  it("calls the count not final while checks run", () => {
    const s = shownStatus(input({ found: found({ state: "running" }) }));
    expect(s.kind).toBe("checking");
    expect(s.headline).toContain("1 needs review so far");
    expect(s.detail).toContain("Checks are still running for the new albums, so the count is not final.");
  });

  it("says at least, names what could not run and offers Retry", () => {
    const s = shownStatus(input({ found: found({ state: "incomplete", unfinished: ["Tags out of sync"] }) }));
    expect(s.headline).toContain("at least 1 needs review");
    expect(s.detail).toContain("Could not finish: Tags out of sync.");
    expect(s.retry).toBe("s1");
  });

  it("after a first scan says how many were added and offers only Review", () => {
    const s = shownStatus(
      input({ found: found({ scan: { ...found().scan, firstScan: true, counts: { new: 9, changed: 0, returned: 0, missing: 0 } } }), review: review(2) }),
    );
    expect(s.headline).toBe("First scan complete: 9 albums added.");
    expect(s.detail).toBe("2 albums need a look.");
    expect(s.reviewNew).toBeNull();
    expect(s.action).toBe("review");
  });

  it("stays dismissed for that scan only; a newer empty one says so once", () => {
    expect(shownStatus(input({ found: found(), dismissedScans: ["s1"] })).kind).toBe("none");
    const later = shownStatus(input({ found: found({ latestId: "s2" }), dismissedScans: ["s1"] }));
    expect(later.headline).toBe("Nothing new or changed in the last scan.");
    expect(later.dismissIds).toEqual(["s2"]);
    expect(later.reviewNew).toBeNull();
    expect(shownStatus(input({ found: found({ latestId: "s2" }), dismissedScans: ["s1", "s2"] })).kind).toBe("none");
    // Dismissing both sentences at once dismisses both scans.
    expect(shownStatus(input({ found: found({ latestId: "s2" }) })).dismissIds).toEqual(["s1", "s2"]);
    expect(shownStatus(input({ found: found({ scan: { ...found().scan, id: "s3" }, latestId: "s3" }), dismissedScans: ["s1"] })).kind).toBe("complete");
  });
});

describe("the sentence about research after the scan (spec 019)", () => {
  const found = (over: Partial<ScanFound> = {}): ScanFound => ({
    scan: {
      id: "s1",
      committedAt: "2026-05-03T10:00:00Z",
      firstScan: false,
      albumCount: 9,
      counts: { new: 2, changed: 0, returned: 0, missing: 0 },
    },
    latestId: "s1",
    state: "final",
    unfinished: [],
    needReview: 0,
    ...over,
  });
  const detail = (f: Partial<ScanFound>) => shownStatus(input({ found: found(f) })).detail ?? "";

  it("is one sentence for owed, sent, nothing to send and paused", () => {
    expect(detail({ research: research({ state: "owed", queued: 0 }) })).toContain(
      "The new albums are waiting to be sent to research.",
    );
    expect(detail({ research: research(), researchWaiting: 2 })).toContain(
      "2 research requests are waiting for an assistant.",
    );
    expect(detail({ research: research({ queued: 1 }), researchWaiting: 1 })).toContain(
      "1 research request is waiting for an assistant.",
    );
    expect(detail({ research: research(), researchWaiting: 0 })).toContain("2 research requests were sent after this scan.");
    expect(detail({ research: research({ queued: 0 }) })).toContain("No new album needed to be sent to research.");
    // One that could not be asked about may well have needed it.
    const leftOut = { ...research().leftOut!, notAskable: 1 };
    expect(detail({ research: research({ queued: 0, leftOut }) })).toContain("No new album was sent to research.");
    for (const reason of ["paused", "consent_lapsed"] as const) {
      expect(detail({ research: research({ state: "skipped", reason, queued: 0 }) })).toContain(
        "Research after scans was turned off or paused, so nothing was sent.",
      );
    }
    // Stopped part-way: what was sent stays sent.
    const partly = detail({ research: research({ state: "skipped", reason: "consent_lapsed", queued: 1 }), researchWaiting: 1 });
    expect(partly).toContain("1 research request is waiting for an assistant.");
    expect(partly).not.toContain("nothing was sent");
    for (const f of [research(), research({ state: "owed", queued: 0 })]) {
      expect(detail({ research: f, researchWaiting: 2 })).not.toMatch(/being (worked|researched)/i);
    }
  });

  it("says nothing when it is off, or the scan was not the collector's", () => {
    for (const reason of ["off", "assistant_scan", "scan_gone"] as const) {
      expect(detail({ research: research({ state: "skipped", reason, queued: 0 }) })).not.toMatch(/research/i);
    }
    expect(detail({ research: research({ state: "none" }) })).not.toMatch(/research/i);
    expect(detail({})).not.toMatch(/research/i);
  });
});

describe("the sentence about the automation rule after the scan (spec 020)", () => {
  const detail = (over: Partial<ScanFound>) =>
    shownStatus(input({ found: found(over) })).detail ?? "";

  it("says what the rule did in one sentence with true counts", () => {
    expect(detail({ automation: scanAutomation({ confirmed: 1, notConfirmed: 2 }) })).toContain(
      "The automation rule confirmed 1 album and left 2 unconfirmed.",
    );
  });

  it("says nothing without a run", () => {
    expect(detail({ automation: null })).not.toMatch(/automation/i);
  });
});

describe("the cover rule in the scan's sentence", () => {
  const found = (covers: ScanFound["covers"]): ScanFound => ({
    scan: {
      id: "s1",
      committedAt: "2030-01-02T10:00:00Z",
      firstScan: false,
      albumCount: 6,
      counts: { new: 6, changed: 0, missing: 0, returned: 0 },
    },
    latestId: "s1",
    state: "final",
    unfinished: [],
    needReview: 5,
    covers,
  });
  const shown = (covers: ScanFound["covers"]) => shownStatus(input({ found: found(covers), albumCount: 6 }));

  it("says a list is ready, and offers it", () => {
    const s = shown(scanCovers());
    expect(s.detail).toContain(
      "1 new album is ready for a cover and 5 were left out. Nothing is written until you approve the list.",
    );
    expect(s.coverList).toBe("c1");
  });

  it("says when none is eligible, and offers no list", () => {
    const s = shown(scanCovers({ state: "done", eligible: 0, leftOut: 6 }));
    expect(s.detail).toContain("No new album was ready for a cover; 6 were left out.");
    expect(s.coverList).toBeNull();
  });

  it.each(["owed", "evaluating"] as const)("says a list is being prepared (%s)", (state) => {
    const s = shown(scanCovers({ state, eligible: 0, leftOut: 0 }));
    expect(s.detail).toContain("Preparing a list of the new albums that could get a cover.");
    expect(s.coverList).toBeNull();
  });

  it("says nothing without a run", () => {
    expect(shown(null).detail ?? "").not.toMatch(/cover/i);
  });
});
