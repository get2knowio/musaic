/**
 * Going through Review: Skip for now, the four distinct actions, where focus
 * goes when a row leaves, and links and Back through the drawn window.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { resetActivityPanel } from "@/lib/activityPanel";
import type { AgentApproval } from "@/lib/api";
import { clearPass, noteRename } from "@/lib/reviewPass";
import { makeJob } from "@/test/fixtures";
import { albumRow, findingItem, requestItem, snapshot } from "@/test/reviewSnapshot";
import { expand, heading, renderReview, rowIds, rowOf, where } from "@/test/reviewHarness";

beforeEach(() => sessionStorage.clear());
afterEach(() => {
  clearPass();
  resetActivityPanel();
  vi.unstubAllGlobals();
});

const gap = (id: number) => findingItem(id, "track-gaps", "warn", `Gap ${id}`);
const three = () => snapshot({ albums: [albumRow("a", [gap(1)]), albumRow("b", [gap(2)]), albumRow("c", [gap(3)])] });
const title = (id: string) => rowOf(id).querySelector<HTMLElement>("a[data-row-title]")!;
const status = () => document.querySelector("[data-announcement]")!.textContent;
const skip = (id: string) => {
  const button = within(rowOf(id)).getByRole("button", { name: /^Skip for now/ });
  act(() => button.focus());
  fireEvent.click(button);
};
const badge = () => document.querySelector("[data-badge]")?.textContent;

describe("Skip for now", () => {
  it("takes the row out of the pass, moves on to the next, and sends nothing", async () => {
    const h = renderReview(three());
    skip("a");
    expect(rowIds()).toEqual(["b", "c"]);
    await waitFor(() => expect(document.activeElement).toBe(title("b")));
    expect(status()).toBe("Skipped Title a — Artist a for now.");
    expect(h.sent).toEqual([]);
    expect(badge()).toBe("3 albums");
    expect(heading()).toBe("3 albums need you");
    fireEvent.click(screen.getByRole("button", { name: "Show skipped (1)" }));
    expect(rowIds()).toEqual(["a", "b", "c"]);
    expect(screen.queryByRole("button", { name: /Show skipped/ })).toBeNull();
  });

  it("brings back only the skipped rows the filter matches", () => {
    const s = snapshot({
      albums: [albumRow("a", [gap(1)]), albumRow("b", [findingItem(2, "no-cover-art", "info", "No cover")])],
    });
    const h = renderReview(s);
    skip("a");
    skip("b");
    expect(screen.getByText("Everything listed here is skipped for now.")).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "All clear." })).toBeNull();
    h.navigate("/review?check=track-gaps");
    // Still the same visit.
    fireEvent.click(screen.getByRole("button", { name: "Show skipped (1)" }));
    expect(rowIds()).toEqual(["a"]);
    h.navigate("/review");
    expect(rowIds()).toEqual(["a"]);
  });

  it("is forgotten on leaving Review", () => {
    const h = renderReview(three());
    skip("a");
    h.navigate("/library/b");
    h.navigate("/review");
    expect(rowIds()).toEqual(["a", "b", "c"]);
  });
});

describe("ignore, dismiss, cancel and skip", () => {
  it("are named distinctly", async () => {
    const item = { kind: "metadata.identify", state: "awaiting_review", revision: 1, validation: null, digest: "d", note: null, result: null, historicalResult: null };
    renderReview(snapshot({ albums: [albumRow("a", [gap(1), requestItem("g1", "awaiting_review")])] }), {
      answers: { "/api/research/groups/g1": [{ ...item, id: "g1" }, { ...item, id: "c1", kind: "cover.research", state: "queued" }] },
    });
    expand("a");
    const row = rowOf("a");
    expect(await within(row).findByRole("button", { name: "Discard result" })).toBeTruthy();
    expect(within(row).getByRole("button", { name: "Cancel request" })).toBeTruthy();
    expect(within(row).getByRole("button", { name: "Ignore" })).toBeTruthy();
    expect(within(row).getByRole("button", { name: /^Skip for now/ })).toBeTruthy();
  });

  it("an album keeps its row while one finding is left, and leaves with the last", async () => {
    const h = renderReview(snapshot({ albums: [albumRow("a", [gap(1), findingItem(2, "no-cover-art", "info", "No cover")])] }));
    const summary = () => rowOf("a").querySelector("[data-row-summary]")!.textContent;
    expect(summary()).toBe("Track gaps · No cover art");
    await h.refresh(snapshot({ albums: [albumRow("a", [gap(1)])] }));
    expect(summary()).toBe("Track gaps");
    await h.refresh(snapshot({}));
    expect(rowIds()).toEqual([]);
    // Restore brings it back.
    await h.refresh(snapshot({ albums: [albumRow("a", [gap(1)])] }));
    expect(rowIds()).toEqual(["a"]);
  });
});

describe("a focused row that leaves", () => {
  const ask = (id: string) => ({ id, title: id, albumId: null, expiresAt: "2999-01-01T00:00:00Z" });
  const approval = (id: string): AgentApproval => ({
    id, pairingId: "x", pairingName: "Helper", action: "fix_apply", albumId: null, albumLabel: id, kinds: ["tags.write"],
    state: "pending", reason: null, createdAt: "2026-01-01T00:00:00Z", expiresAt: "2999-01-01T00:00:00Z", decidedAt: null,
    diff: { tags: [], files: [] },
  });

  it("hands focus to the next row and says why", async () => {
    const h = renderReview(three());
    act(() => title("b").focus());
    await h.refresh(snapshot({ albums: [albumRow("a", [gap(1)]), albumRow("c", [gap(3)])] }));
    await waitFor(() => expect(document.activeElement).toBe(title("c")));
    expect(status()).toBe("Title b — Artist b no longer needs you.");
  });

  it("hands it to the heading when there is no next one, never to the page", async () => {
    const h = renderReview(snapshot({ albums: [albumRow("a", [gap(1)])] }));
    act(() => title("a").focus());
    await h.refresh(snapshot({}));
    expect(screen.getByRole("heading", { name: "All clear." })).toBeTruthy();
    expect(document.activeElement).toBe(screen.getByRole("heading", { level: 1 }));
  });

  it("hands it to the next permission request when no album is listed", async () => {
    const h = renderReview(snapshot({ requests: [ask("p1"), ask("p2")] }), { approvals: [approval("p1"), approval("p2")] });
    act(() => within(rowOf("request:p1")).getByRole("button", { name: /^Approve/ }).focus());
    await h.refresh(snapshot({ requests: [ask("p2")] }));
    await waitFor(() => expect(rowOf("request:p2").contains(document.activeElement)).toBe(true));
  });

  it("hands it on when the answered request leaves the list of requests before the snapshot", async () => {
    const h = renderReview(snapshot({ requests: [ask("p1"), ask("p2")] }), { approvals: [approval("p1"), approval("p2")] });
    act(() => within(rowOf("request:p1")).getByRole("button", { name: /^Approve/ }).focus());
    await act(async () => {
      h.qc.setQueryData(["agent", "approvals", "pending"], [approval("p2")]);
      await new Promise((r) => setTimeout(r, 10));
    });
    await h.refresh(snapshot({ requests: [ask("p2")] }));
    await waitFor(() => expect(rowOf("request:p2").contains(document.activeElement)).toBe(true));
  });

  // What a button does while it is busy, or a closing popover: focus drops
  // to the page although the collector let go of nothing.
  it("still moves on when focus had dropped to the page before the row left", async () => {
    const h = renderReview(three());
    act(() => title("b").focus());
    act(() => title("b").blur());
    await h.refresh(snapshot({ albums: [albumRow("a", [gap(1)]), albumRow("c", [gap(3)])] }));
    await waitFor(() => expect(document.activeElement).toBe(title("c")));
  });

  it("takes nothing from a collector who clicked elsewhere", async () => {
    const h = renderReview(three());
    act(() => title("b").focus());
    fireEvent.pointerDown(screen.getByRole("heading", { level: 1 }));
    act(() => title("b").blur());
    await h.refresh(snapshot({ albums: [albumRow("a", [gap(1)]), albumRow("c", [gap(3)])] }));
    expect(document.activeElement).toBe(document.body);
  });

  it("keeps focus in a row whose focused item went", async () => {
    const two = () => snapshot({ albums: [albumRow("a", [gap(1), findingItem(2, "no-cover-art", "info", "No cover")])] });
    const h = renderReview(two());
    expand("a");
    const ignore = within(document.querySelector<HTMLElement>('[data-review-item="finding:2"]')!).getByRole("button", {
      name: "Ignore",
    });
    act(() => ignore.focus());
    await h.refresh(snapshot({ albums: [albumRow("a", [gap(1)])] }));
    await waitFor(() => expect(document.activeElement).toBe(title("a")));
  });

  it("follows a renamed album", async () => {
    const h = renderReview(three());
    act(() => title("b").focus());
    noteRename("b", "z");
    await h.refresh(snapshot({ albums: [albumRow("a", [gap(1)]), albumRow("c", [gap(3)]), albumRow("z", [gap(2)])] }));
    await waitFor(() => expect(document.activeElement).toBe(title("z")));
    expect(status()).toContain("renamed or merged");
  });

  it("leaves focus alone when it is elsewhere, and a refresh never moves it or the list", async () => {
    const h = renderReview(three());
    act(() => title("b").focus());
    const rail = within(screen.getByRole("navigation", { name: "Filters" })).getByRole("button", { name: /^All open/ });
    act(() => rail.focus());
    const list = document.querySelector<HTMLElement>("[data-review-scroll]")!;
    list.scrollTop = 40;
    await h.refresh(snapshot({ albums: [albumRow("a", [gap(1)]), albumRow("c", [gap(3)])] }));
    expect(document.activeElement).toBe(rail);
    expect(list.scrollTop).toBe(40);
  });
});

describe("links into the list", () => {
  const many = () =>
    snapshot({
      albums: Array.from({ length: 80 }, (_, i) => albumRow(`m${String(i).padStart(2, "0")}`, [gap(i + 1)])),
    });

  it("open a row far outside the drawn rows, focus the finding and say so once", async () => {
    renderReview(many(), { url: "/review?finding=70" });
    await waitFor(() => expect(rowOf("m69")).toBeTruthy());
    await waitFor(() => expect(rowOf("m69").contains(document.activeElement)).toBe(true));
    expect(status()).toContain("Gap 70");
    expect(rowOf("m69").getAttribute("aria-posinset")).toBe("70");
  });

  it("take the named finding even before its details are read", async () => {
    renderReview(many(), { url: "/review?finding=70", findings: [] });
    await waitFor(() => expect(document.activeElement).toBe(document.querySelector('[data-review-item="finding:70"]')));
    expect(status()).toContain("Gap 70");
  });

  it("Back from an album restores focus to its row", async () => {
    const h = renderReview(many(), { url: "/review?all=1" });
    fireEvent.click(title("m03"));
    expect(where()).toContain("/library/m03");
    h.navigate(-1 as unknown as string);
    await waitFor(() => expect(document.activeElement).toBe(title("m03")));
  });
});

describe("a link to a request the library no longer has an album for", () => {
  const old = () => makeJob({ id: "old", album_id: "gone", status: "failed", result: { delegated: true } });

  it("opens it in the history instead of an unrelated list", async () => {
    const h = renderReview(three());
    h.qc.setQueryData(["jobs"], [old()]);
    h.navigate("/review?job=old");
    const panel = await screen.findByRole("dialog", { name: "Activity" });
    expect(panel.querySelector('[data-activity-job="old"]')!.getAttribute("data-current")).toBe("true");
    expect(rowIds()).toEqual(["a", "b", "c"]);
  });

  it("does not open it for one that was listed here and has been dealt with", async () => {
    const s = snapshot({ albums: [albumRow("a", [requestItem("old", "failed")]), albumRow("b", [gap(2)])] });
    const h = renderReview(s, { url: "/review?job=old" });
    act(() => {
      h.qc.setQueryData(["jobs"], [old()]);
    });
    await h.refresh(snapshot({ albums: [albumRow("b", [gap(2)])] }));
    expect(rowIds()).toEqual(["b"]);
    expect(screen.queryByRole("dialog", { name: "Activity" })).toBeNull();
  });
});
