/**
 * Review while Musaic is offline: one plain line says which check has not
 * looked at how many albums, in every view, said once, and in no number.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor } from "@testing-library/react";

import { nothingLeft } from "@/lib/reviewEmpty";
import { albumRow, findingItem, snapshot } from "@/test/reviewSnapshot";
import { heading, renderReview, rowIds } from "@/test/reviewHarness";
import type { ReviewSnapshot } from "@/lib/reviewSnapshot";

const CHECK = "tags-out-of-sync";
const LINE =
  "Musaic is offline: “Tags out of sync” has not been checked for 12 albums in your library. It needs MusicBrainz.";

const review = (albums: number, over: Partial<ReviewSnapshot> = {}) =>
  snapshot({
    albums: [albumRow("a1", [findingItem(1, "track-gaps")]), albumRow("a2", [findingItem(2, CHECK)])],
    needsNetwork: albums > 0 ? [{ checkId: CHECK, albums }] : [],
    ...over,
  });

const line = () => document.querySelector("[data-review-offline]")?.textContent ?? null;
const said = () => document.querySelector('[data-offline-announcement][aria-live="polite"]')!.textContent;

beforeEach(() => sessionStorage.clear());
afterEach(() => vi.unstubAllGlobals());

describe("Review while offline", () => {
  it("says which check has not looked at how many albums, and counts none of them", () => {
    renderReview(review(12));
    expect(line()).toBe(LINE);
    expect(heading()).toBe("2 albums need you");
    expect(rowIds()).toHaveLength(2);
  });

  it("says nothing when every album was checked", () => {
    renderReview(review(0));
    expect(line()).toBeNull();
    expect(said()).toBe("");
  });

  it("speaks of one album as one", () => {
    renderReview(review(1));
    expect(line()).toContain("has not been checked for 1 album in your library.");
  });

  it("says the same in a view limited to a scan, an album or a check", async () => {
    const h = renderReview(review(12), {
      url: "/review?scan=s1",
      answers: {
        "/api/scan/records/s1/albums?kind=new": { scanId: "s1", kind: "new", albumIds: ["a1"] },
        "/api/scan/records": { records: [] },
      },
    });
    await waitFor(() => expect(rowIds()).toEqual(["a1"]));
    expect(line()).toBe(LINE);
    for (const url of ["/review?album=a1", `/review?check=${CHECK}`, "/review?kind=failed"]) {
      h.navigate(url);
      expect(line()).toBe(LINE);
    }
  });

  it("is announced once, not on every count, and goes when the albums were checked", async () => {
    const h = renderReview(review(12));
    expect(said()).toBe(LINE);
    await h.refresh(review(11));
    expect(line()).toContain("for 11 albums");
    expect(said()).toBe(LINE);
    await h.refresh(review(0));
    expect(line()).toBeNull();
    expect(said()).toBe("");
    await h.refresh(review(3));
    expect(said()).toContain("for 3 albums");
  });

  it("is not an all-clear when nothing else is listed", () => {
    const empty = review(12, { albums: [] });
    renderReview(empty);
    expect(screen.getByText("This list may be incomplete.")).toBeInTheDocument();
    const idle = { scanning: false, sweep: "idle", checkRunning: false } as const;
    expect(nothingLeft(empty, [], idle)).toBe(false);
    expect(nothingLeft(review(0, { albums: [] }), [], idle)).toBe(true);
  });

  it("does not offer all matching albums", () => {
    renderReview(review(12));
    expect(screen.getByText(/^All matching albums aren't offered: Musaic is offline/)).toBeInTheDocument();
  });
});
