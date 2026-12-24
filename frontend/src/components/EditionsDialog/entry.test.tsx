/** Where the comparison is reached from, and what closing it does. */
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";

import { expand, renderReview, rowOf } from "@/test/reviewHarness";
import { albumRow, findingItem, requestItem, snapshot } from "@/test/reviewSnapshot";
import { held } from "@/test/editions";
import { resetActivityPanel } from "@/lib/activityPanel";

vi.mock("sonner", () => ({ toast: { error: vi.fn(), success: vi.fn() } }));

afterEach(() => {
  vi.unstubAllGlobals();
  sessionStorage.clear();
  resetActivityPanel();
});

const ENTRY = "Compare editions";
const answers = { "/api/albums/a1/editions": held() };

const SNAP = () =>
  snapshot({
    albums: [
      albumRow("a1", [findingItem(1, "tags-out-of-sync")]),
      albumRow("a2", [findingItem(2, "unidentified-album")]),
      albumRow("a3", [requestItem("g3", "awaiting_review", { asksQuestion: true })]),
      albumRow("a4", [findingItem(4, "track-gaps")]),
      albumRow("a5", [requestItem("g5", "awaiting_review")]),
    ],
  });

describe("the entry in Review", () => {
  it.each([
    ["a1", true],
    ["a2", true],
    ["a3", true],
    ["a4", false],
    ["a5", false],
  ])("the opened row of %s offers it: %s", (id, offered) => {
    renderReview(SNAP(), { answers });
    expect(within(rowOf(id)).queryByRole("button", { name: ENTRY })).toBeNull();
    expand(id);
    expect(within(rowOf(id)).queryByRole("button", { name: ENTRY }) !== null).toBe(offered);
  });

  it.each(["Skip", "Done"])("%s leaves the row and the counts, and focus returns", async (leave) => {
    const harness = renderReview(SNAP(), { answers });
    expand("a1");
    const opener = within(rowOf("a1")).getByRole("button", { name: ENTRY });
    opener.focus();
    fireEvent.click(opener);
    await screen.findByRole("table", { name: "Editions beside your files" });
    const heading = () => document.querySelector("h1")!.parentElement!.textContent;
    const before = heading();
    fireEvent.click(screen.getByRole("button", { name: leave }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(opener));
    expect(rowOf("a1")).toBeTruthy();
    expect(heading()).toBe(before);
    expect(harness.sent.filter((s) => !s.startsWith("GET "))).toEqual([]);
  });

  it("Escape closes it", async () => {
    renderReview(SNAP(), { answers });
    expand("a1");
    fireEvent.click(within(rowOf("a1")).getByRole("button", { name: ENTRY }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.keyDown(dialog, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("stays open when its row leaves the list, and focus lands on the page", async () => {
    const harness = renderReview(SNAP(), { answers });
    expand("a1");
    fireEvent.click(within(rowOf("a1")).getByRole("button", { name: ENTRY }));
    await screen.findByRole("table", { name: "Editions beside your files" });
    await harness.refresh({ ...snapshot({ albums: [albumRow("a2", [findingItem(2, "unidentified-album")])] }), revision: 2 });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(document.activeElement).not.toBe(document.body));
  });
});
