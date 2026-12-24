/**
 * Where Review offers "Research all": the whole library, a filter's albums, a
 * selection and one album, each with its number (spec 015).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { clearPass } from "@/lib/reviewPass";
import { clearSelection, noteSelectionRename } from "@/lib/reviewSelection";
import { resetResearchRuns } from "@/lib/researchRuns";
import { albumRow, findingItem, groupRow, requestItem, snapshot } from "@/test/reviewSnapshot";
import { expand, renderReview, rowOf, type HarnessOptions } from "@/test/reviewHarness";
import { preview } from "@/components/ResearchAllDialog/harness";

beforeEach(() => sessionStorage.clear());
afterEach(() => {
  clearPass();
  clearSelection();
  resetResearchRuns();
  vi.unstubAllGlobals();
});

const data = () =>
  snapshot({
    albums: [
      albumRow("a", [findingItem(1, "no-cover-art")]),
      albumRow("b", [findingItem(2, "no-cover-art"), requestItem("w", "failed")]),
      albumRow("c", [findingItem(3, "track-gaps")]),
    ],
    groups: [groupRow(9, { members: [{ albumId: "d", label: "D" }, { albumId: "e", label: "E" }] })],
  });

const open = (opts: HarnessOptions = {}) =>
  renderReview(data(), { answers: { "/api/research/preview": preview() }, ...opts });

const entry = (name: RegExp | string) => screen.queryByRole("button", { name });
const previewsSent = (sent: string[]) => sent.filter((s) => s === "POST /api/research/preview");
const lastBody = () =>
  JSON.parse(
    String(
      vi
        .mocked(fetch)
        .mock.calls.filter((c) => c[0] === "/api/research/preview")
        .at(-1)![1]!.body,
    ),
  );
const box = (id: string) => within(rowOf(id)).getByRole("checkbox") as HTMLInputElement;

describe("the entries", () => {
  it("unfiltered Review offers the whole library, beside no change of its own", async () => {
    const h = open();
    fireEvent.click(entry("Research all unresolved albums")!);
    await screen.findByRole("dialog", { name: "Research all unresolved albums" });
    await waitFor(() => expect(previewsSent(h.sent)).toHaveLength(1));
    expect(lastBody().scope).toEqual({ kind: "all" });
  });

  it("a filter names its matching albums, whether or not they are drawn", async () => {
    open({ url: "/review?check=no-cover-art" });
    expect(entry("Research all unresolved albums")).toBeNull();
    fireEvent.click(entry("Research the 2 matching albums")!);
    await screen.findByRole("dialog", { name: "Research the 2 matching albums" });
    await waitFor(() =>
      expect(lastBody().scope).toEqual({ kind: "matching", filter: { kind: "check", check: "no-cover-art" } }),
    );
  });

  it("the failed filter's matching albums are asked as failed research", async () => {
    open({ url: "/review?kind=failed" });
    fireEvent.click(entry("Research the 1 matching album")!);
    await waitFor(() => expect(lastBody().scope).toEqual({ kind: "matching", filter: { kind: "failed" } }));
  });

  it("keeps the fix-all action beside it, unchanged", () => {
    open({ url: "/review?check=no-cover-art" });
    expect(entry(/^Find covers \(3\)/)).toBeInTheDocument();
    expect(entry(/^Research the 2 matching albums/)).toBeInTheDocument();
  });

  it.each([
    ["an empty set", "/review?check=tags-out-of-sync"],
    ["a stale link", "/review?check=gone-check"],
    ["the ignored view", "/review?show=ignored"],
    ["the assistant requests", "/review?kind=approvals"],
  ])("offers none for %s", (_name, url) => {
    open({ url });
    expect(entry(/^Research (this|the|all)/)).toBeNull();
  });

  it("an opened row asks about its album alone", async () => {
    open();
    expect(entry("Research this album")).toBeNull();
    expand("a");
    fireEvent.click(within(rowOf("a")).getByRole("button", { name: "Research this album" }));
    await screen.findByRole("dialog", { name: "Research this album" });
    await waitFor(() => expect(lastBody().scope).toEqual({ kind: "album", album_id: "a" }));
  });
});

describe("selecting", () => {
  it("a click and Space select; the selection names its number and sends its albums", async () => {
    const h = open();
    expect(entry(/selected album/)).toBeNull();
    fireEvent.click(box("a"));
    expect(entry("Research the 1 selected album")).toBeInTheDocument();
    // A native checkbox: Space presses it, which jsdom shows as a click.
    expect(box("c").type).toBe("checkbox");
    box("c").focus();
    fireEvent.click(box("c"));
    fireEvent.click(entry("Research the 2 selected albums")!);
    await waitFor(() => expect(lastBody().scope).toEqual({ kind: "selected", album_ids: ["a", "c"] }));
    expect(previewsSent(h.sent)).toHaveLength(1);
  });

  it("comes first in its row's Tab order, named for the album", () => {
    open();
    const controls = [...rowOf("a").querySelectorAll("input, a[href], button")];
    expect(controls[0]).toBe(box("a"));
    expect(box("a")).toHaveAccessibleName("Select Title a — Artist a");
    expect(box("a").tabIndex).toBe(0);
  });

  it("takes all of the filter's albums, a group's members too, and clears", () => {
    open();
    fireEvent.click(entry("Select all 5 albums")!);
    expect(entry("Research the 5 selected albums")).toBeInTheDocument();
    expect(box("a").checked).toBe(true);
    fireEvent.click(entry("Clear selection")!);
    expect(entry(/selected album/)).toBeNull();
  });

  it("a group row has no checkbox", () => {
    open();
    expect(within(rowOf("group:9")).queryByRole("checkbox")).toBeNull();
  });

  it("stays through a refresh, follows a rename and is cleared by another filter", async () => {
    const h = open();
    fireEvent.click(box("a"));
    fireEvent.click(box("c"));
    act(() => noteSelectionRename("a", "a2"));
    await h.refresh(
      snapshot({ albums: [albumRow("a2", [findingItem(1, "no-cover-art")]), albumRow("b", [findingItem(2, "no-cover-art")])] }),
    );
    expect(box("a2").checked).toBe(true);
    // "c" is no longer listed, so it is not selected any more.
    expect(entry("Research the 1 selected album")).toBeInTheDocument();
    h.navigate("/review?check=no-cover-art");
    await waitFor(() => expect(entry(/selected album/)).toBeNull());
  });
});
