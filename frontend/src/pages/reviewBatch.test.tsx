/**
 * Where Review offers a batch, what each scope covers, and the ticks that make
 * the selection (spec 016, User Story 5).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { clearPass } from "@/lib/reviewPass";
import { clearSelection } from "@/lib/reviewSelection";
import { albumRow, findingItem, groupRow, snapshot } from "@/test/reviewSnapshot";
import { renderReview, rowOf, type HarnessOptions } from "@/test/reviewHarness";
import { acceptance } from "@/test/batches";
import type { ReviewSnapshot } from "@/lib/reviewSnapshot";

beforeEach(() => sessionStorage.clear());
afterEach(async () => {
  cleanup();
  await act(async () => void (await new Promise((r) => setTimeout(r, 15))));
  clearPass();
  clearSelection();
  vi.unstubAllGlobals();
});

const albums = () => [
  albumRow("a", [findingItem(1, "no-cover-art")]),
  albumRow("b", [findingItem(2, "no-cover-art")]),
  albumRow("c", [findingItem(3, "track-gaps")]),
];
const data = (over: Partial<ReviewSnapshot> = {}) =>
  snapshot({
    albums: albums(),
    groups: [groupRow(9, { members: [{ albumId: "d", label: "D" }] })],
    ...over,
  });

const open = (opts: HarnessOptions = {}, s = data()) =>
  renderReview(s, { answers: { "/api/review/batches": acceptance() }, ...opts });

const button = () => screen.queryByRole("button", { name: "Preview batch" });
const more = () => screen.queryByRole("button", { name: "Choose what to preview" });
const sent = () =>
  vi
    .mocked(fetch)
    .mock.calls.filter((c) => c[0] === "/api/review/batches")
    .map((c) => JSON.parse(String(c[1]!.body)));
const menu = async () => {
  fireEvent.pointerDown(more()!, { button: 0, ctrlKey: false });
  return within(await screen.findByRole("menu"));
};
const offered = async () => (await menu()).getAllByRole("menuitem").map((i) => i.textContent);
const box = (id: string) => within(rowOf(id)).getByRole("checkbox") as HTMLInputElement;
const said = () => document.querySelector("[data-selection-status]")!.textContent;

describe("the entry", () => {
  it("is one press for every matching album when the results are complete", async () => {
    const h = open();
    fireEvent.click(button()!);
    await screen.findByRole("dialog");
    await waitFor(() => expect(sent()).toEqual([{ scope: "all" }]));
    expect(h.sent.filter((s) => s.includes("quick-fix"))).toHaveLength(0);
  });

  it("offers each scope with its number", async () => {
    open({ url: "/review?check=no-cover-art" });
    fireEvent.click(box("a"));
    expect(await offered()).toEqual([
      "All matching albums",
      "This category: No cover art (2 albums)",
      "The 2 albums on screen",
      "Selected albums (1)",
    ]);
  });

  it("prepares the scope chosen from the menu", async () => {
    open({ url: "/review?check=no-cover-art" });
    fireEvent.click((await menu()).getByRole("menuitem", { name: /^This category/ }));
    await waitFor(() => expect(sent()).toEqual([{ scope: "category", filter: "check:no-cover-art" }]));
  });

  it("names the albums on screen and the ticked ones, never a group", async () => {
    open();
    fireEvent.click(box("c"));
    fireEvent.click((await menu()).getByRole("menuitem", { name: "The 3 albums on screen" }));
    await waitFor(() => expect(sent()).toEqual([{ scope: "page", album_ids: ["a", "b", "c"] }]));
  });

  it.each([
    ["a check has not completed", { checksFailed: ["track-gaps"] }, {}],
    ["part of Review could not be read", { incomplete: ["findings"] }, {}],
  ])("withholds all matching while %s, says so, and prepares the category", async (why, over, opts) => {
    open(opts, data(over));
    expect(screen.getByText(`All matching albums aren't offered: ${why}.`)).toBeInTheDocument();
    expect(await offered()).not.toContain("All matching albums");
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    fireEvent.click(button()!);
    await waitFor(() => expect(sent()).toEqual([{ scope: "category", filter: "all_open" }]));
  });

  it("is there when Review lists nothing", async () => {
    open({}, snapshot());
    fireEvent.click(button()!);
    await waitFor(() => expect(sent()).toEqual([{ scope: "all" }]));
  });

  it("is not offered in Manual, and nothing asks for a batch", () => {
    const h = open({ mode: "manual" });
    expect(button()).toBeNull();
    expect(more()).toBeNull();
    fireEvent.click(box("a"));
    expect(h.sent.filter((s) => s.includes("batches"))).toHaveLength(0);
  });

  it("opens the dialog with the scopes, and returns focus to the entry", async () => {
    open({ url: "/review?check=no-cover-art" });
    button()!.focus();
    fireEvent.click(button()!);
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(within(dialog).getByRole("combobox", { name: "Scope" })).toHaveValue("all"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    await waitFor(() => expect(button()).toHaveFocus());
  });

  it("returns focus to the menu's button when the scope was chosen there", async () => {
    open();
    fireEvent.click((await menu()).getByRole("menuitem", { name: "All matching albums" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    await waitFor(() => expect(more()).toHaveFocus());
  });

  it("prepares anew, saying the selection was reset, when the filter behind it changes", async () => {
    const h = open({ url: "/review?check=no-cover-art" });
    fireEvent.click(button()!);
    await screen.findByRole("list", { name: "Albums in this batch" });
    h.navigate("/review?check=track-gaps");
    await waitFor(() => expect(sent()).toHaveLength(2));
    expect(screen.getByRole("dialog")).toHaveTextContent("The selection was reset");
  });
});

describe("ticks", () => {
  it("are made on album rows only, and send nothing", () => {
    const h = open();
    fireEvent.click(box("a"));
    expect(box("a")).toBeChecked();
    expect(within(rowOf("group:9")).queryByRole("checkbox")).toBeNull();
    expect(h.sent).toHaveLength(0);
  });

  it("survive Review's refreshes, and a row that leaves drops its tick and says so", async () => {
    const h = open();
    fireEvent.click(box("a"));
    fireEvent.click(box("b"));
    await h.refresh(data());
    expect(box("a")).toBeChecked();
    await h.refresh(data({ albums: albums().slice(1) }));
    expect(box("b")).toBeChecked();
    await waitFor(() => expect(said()).toBe("1 selected album is no longer listed, so it was unticked."));
  });

  it("are cleared by another filter, which is said", async () => {
    const h = open();
    fireEvent.click(box("a"));
    h.navigate("/review?check=no-cover-art");
    await waitFor(() => expect(box("a")).not.toBeChecked());
    expect(said()).toBe("The filter changed, so the selection was cleared.");
  });
});
