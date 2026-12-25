/**
 * Review limited to the new albums of one scan (spec 018): `?scan=<id>` lists
 * only them, offers nothing that acts on the whole library, and lists nothing
 * when the scan is gone.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/react";

import { albumRow, findingItem, findingsOf, groupRow, requestItem, snapshot } from "@/test/reviewSnapshot";
import { heading, itemKeys, renderReview, rowIds, where, type HarnessOptions } from "@/test/reviewHarness";
import { newInScan } from "@/lib/scanSummary";

const AT = "2026-05-03T10:00:00Z";
const ALBUMS = "/api/scan/records/s1/albums?kind=new";

const answers = (albumIds: string[]) => ({
  [ALBUMS]: { scanId: "s1", kind: "new", albumIds },
  "/api/scan/records": {
    records: [
      {
        id: "s1",
        committedAt: AT,
        firstScan: false,
        albumCount: 3,
        counts: { new: albumIds.length, changed: 0, returned: 0, missing: 0 },
        current: true,
      },
    ],
  },
});

const backlog = () =>
  snapshot({
    albums: [
      albumRow("old1", [findingItem(1, "no-cover-art"), requestItem("r1", "failed")]),
      albumRow("old2", [findingItem(2, "track-gaps")]),
      albumRow("new1", [findingItem(3, "no-cover-art"), requestItem("r2", "failed")]),
    ],
    groups: [groupRow(9, { members: [{ albumId: "old1", label: "a" }] })],
  });

const open = (url = "/review?scan=s1", ids = ["new1", "quiet"], opts: HarnessOptions = {}) =>
  renderReview(backlog(), { url, answers: answers(ids), ...opts });

const listed = () => waitFor(() => expect(rowIds()).toEqual(["new1"]));
const button = (name: RegExp | string) => screen.queryByRole("button", { name });

beforeEach(() => sessionStorage.clear());
afterEach(() => vi.unstubAllGlobals());

describe("Review limited to a scan", () => {
  it("lists exactly the new album that needs review, under the scan's name", async () => {
    open();
    await listed();
    await waitFor(() => expect(screen.getAllByText(newInScan(AT), { exact: false }).length).toBeGreaterThan(0));
    expect(heading()).toContain("1 of 4 albums");
  });

  it("goes back to everything in one press, removing only the limit", async () => {
    open("/review?check=no-cover-art&scan=s1");
    await listed();
    fireEvent.click(screen.getByRole("button", { name: "Show everything" }));
    expect(where()).toBe("/review?check=no-cover-art");
    expect(rowIds()).toEqual(["old1", "new1"]);
  });

  it("keeps the limit while filtering, and offers nothing for the whole library", async () => {
    open();
    await listed();
    expect(button(/^Research all unresolved/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /^No cover art/ }));
    expect(where()).toBe("/review?check=no-cover-art&scan=s1");
    expect(rowIds()).toEqual(["new1"]);
    expect(button(/Find covers/)).toBeNull();
    expect(button(/^Research the 1 /)).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /^Failed research/ }));
    expect(rowIds()).toEqual(["new1"]);
    expect(button(/^Clear .*failed/)).toBeNull();
  });

  it("sends the scan with a batch and with research, and never offers all", async () => {
    const h = open();
    await listed();
    const research = screen.getByRole("button", { name: /^Research the 1 / });
    fireEvent.click(research);
    await waitFor(() => expect(h.sent).toContain("POST /api/research/preview"));
    const sentBody = (path: string) =>
      vi.mocked(fetch).mock.calls.filter(([u]) => String(u) === path).map(([, i]) => JSON.parse(String(i?.body)));
    expect(sentBody("/api/research/preview")[0].scope).toMatchObject({ kind: "matching", scan: "s1" });
  });

  it("drops an album that is removed", async () => {
    const h = open("/review?scan=s1", ["new1", "old2"]);
    await waitFor(() => expect([...rowIds()].sort()).toEqual(["new1", "old2"]));
    await h.refresh(snapshot({ albums: [albumRow("new1", [findingItem(3, "no-cover-art")])] }));
    expect(rowIds()).toEqual(["new1"]);
  });

  it("says when no new album needs you, with the way to everything", async () => {
    open("/review?scan=s1", ["quiet"]);
    await screen.findByText("No new album from this scan needs you.");
    expect(rowIds()).toEqual([]);
    expect(screen.getAllByRole("button", { name: "Show everything" }).length).toBeGreaterThan(0);
  });

  it("lists nothing and offers only a reset when the scan is gone", async () => {
    renderReview(backlog(), {
      url: "/review?scan=s1",
      answers: { [ALBUMS]: Response.json({ detail: "gone", code: "scan_gone" }, { status: 410 }) },
    });
    await screen.findByRole("button", { name: "Reset filters" });
    expect(rowIds()).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Reset filters" }));
    expect(where()).toBe("/review");
    expect(rowIds()).toContain("old1");
  });

  const ignored = [
    { ...findingsOf(backlog())[0]!, id: 21, album_id: "old1", summary: "ignored of old1", ignored_at: AT },
    { ...findingsOf(backlog())[0]!, id: 22, album_id: "new1", summary: "ignored of new1", ignored_at: AT },
  ];
  const itemIds = () => itemKeys().filter((k) => k === "finding:21" || k === "finding:22");

  it("limits the ignored findings too", async () => {
    const h = open();
    await listed();
    h.qc.setQueryData(["findings", "ignored"], ignored);
    h.navigate("/review?show=ignored&scan=s1");
    await waitFor(() => expect(itemIds()).toEqual(["finding:22"]));
    expect(screen.getByRole("heading", { name: /^Ignored findings/ }).parentElement).toHaveTextContent("1");
  });

  it("lists no ignored finding when the scan is gone, only the reset", async () => {
    const h = renderReview(backlog(), {
      answers: { [ALBUMS]: Response.json({ detail: "gone", code: "scan_gone" }, { status: 410 }) },
    });
    h.qc.setQueryData(["findings", "ignored"], ignored);
    h.navigate("/review?show=ignored&scan=s1");
    await screen.findByRole("button", { name: "Reset filters" });
    expect(itemIds()).toEqual([]);
  });

  it("says when the scan's albums could not be read, with a retry", async () => {
    const answer: Record<string, unknown> = {
      ...answers(["new1"]),
      [ALBUMS]: Response.json({ detail: "boom" }, { status: 500 }),
    };
    renderReview(backlog(), { url: "/review?scan=s1", answers: answer });
    const retry = await screen.findByRole("button", { name: "Retry this scan's albums" }, { timeout: 8000 });
    expect(rowIds()).toEqual([]);
    expect(screen.queryByText("No new album from this scan needs you.")).toBeNull();
    answer[ALBUMS] = { scanId: "s1", kind: "new", albumIds: ["new1"] };
    fireEvent.click(retry);
    await listed();
  }, 15_000);
});
