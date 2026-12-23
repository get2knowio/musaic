/**
 * The Library list draws a window of the results, not all of them: as many
 * entries for 10,000 albums as for 1,000, with every album still reached,
 * counted and focused (spec 010).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { applyServerTileColumns } from "@/hooks/useTileColumns";
import { noteScanStarting, requestScanFollow, resetScanActivity } from "@/lib/scanActivity";
import { drawnRange, rowTop, type Geometry, type ViewKind } from "@/lib/virtualRange";
import { albumId, makeAlbums } from "@/test/albums";
import { installLayout } from "@/test/layout";
import { itemOf, link, links, loaded, panel, press, region, renderLibrary, where } from "@/test/libraryHarness";
import { MockEventSource } from "@/test/setup";

let layout: ReturnType<typeof installLayout>;
beforeEach(() => {
  layout = installLayout();
});
afterEach(() => {
  layout.restore();
  applyServerTileColumns(null);
  resetScanActivity();
});

const MANY = makeAlbums(10_000);
const SOME = makeAlbums(1_000);
const url = (view: ViewKind, extra = "") => `/library?sort=artist-asc${view === "rows" ? "&view=list" : ""}${extra}`;

/** The window the list is measured in, as the fake layout answers it. */
function geometry(view: ViewKind, columns: number): Geometry {
  return {
    windowHeight: layout.layout.height,
    windowWidth: layout.layout.width,
    entryHeight: view === "rows" ? 44 : 280,
    gap: view === "rows" ? 0 : 16,
    padTop: view === "rows" ? 49 : 16,
    padBottom: 16,
    columns,
    known: true,
  };
}

const count = (view: ViewKind, entries: number, g: Geometry, scrollTop: number) => {
  const r = drawnRange({ view, entries, geometry: g, scrollTop });
  return r.lastIndex - r.firstIndex + 1;
};

/** contracts/drawn-range.md: view, width, height, columns, most links. */
const TABLE: [ViewKind, number, number, number, number][] = [
  ["rows", 1280, 700, 1, 35],
  ["rows", 720, 300, 1, 16],
  ["tiles", 1280, 700, 5, 40],
  ["tiles", 720, 300, 3, 21],
];

describe("how many entries are drawn", () => {
  it.each(TABLE)("%s %i × %i: the same for 1,000 albums and 10,000", async (view, width, height, columns, most) => {
    const seen: number[][] = [];
    for (const albums of [SOME, MANY]) {
      layout.restore();
      layout = installLayout({ width, height, autoColumns: columns });
      const page = renderLibrary(url(view), albums);
      await loaded();
      const g = geometry(view, columns);
      const at = (index: number) => {
        layout.scrollTo(rowTop(index, g));
        return links().length;
      };
      const counts = [at(0), at(500)];
      expect(counts[0]).toBe(count(view, albums.length, g, rowTop(0, g)));
      expect(counts[1]).toBe(most);
      if (albums === MANY) {
        expect(at(5000)).toBe(most);
        layout.scrollTo(10_000_000);
        expect(links().length).toBe(count(view, albums.length, g, 10_000_000));
        expect(links().length).toBeLessThanOrEqual(most);
      }
      seen.push(counts);
      page.unmount();
    }
    expect(seen[0]).toEqual(seen[1]);
  });
});

describe.each<[string, ViewKind, number | null]>([
  ["rows", "rows", null],
  ["tiles, automatic columns", "tiles", null],
  ["tiles, 3 columns", "tiles", 3],
  ["tiles, 7 columns", "tiles", 7],
])("%s", (_name, view, fixed) => {
  const columns = view === "rows" ? 1 : (fixed ?? 5);
  beforeEach(() => applyServerTileColumns(fixed));
  const g = () => geometry(view, columns);

  it("holds nothing of the albums it does not draw, and reaches the last and the first", async () => {
    renderLibrary(url(view), MANY);
    await loaded();
    expect(links().length).toBeLessThan(100);
    const titles = document.querySelector("main")!.innerHTML.match(/Album \d{5}(?! \[)/g)!;
    expect(new Set(titles).size).toBe(links().length);
    layout.scrollTo(rowTop(9999, g()));
    expect(link(albumId(10_000))).not.toBeNull();
    expect(itemOf(albumId(10_000))).toHaveAttribute("aria-posinset", "10000");
    expect(itemOf(albumId(10_000))).toHaveAttribute("aria-setsize", "10000");
    layout.scrollTo(0);
    expect(link(albumId(1))).not.toBeNull();
  });

  it("searches all of the results, and returns to the start when cleared", async () => {
    const page = renderLibrary(url(view), MANY);
    await loaded();
    layout.scrollTo(rowTop(9000, g()));
    page.navigate(url(view, "&q=album+10000"));
    expect(links().map((l) => l.dataset.albumId)).toEqual([albumId(10_000)]);
    expect(itemOf(albumId(10_000))).toHaveAttribute("aria-setsize", "1");
    expect(region().scrollTop).toBe(0);
    expect(document.querySelector("main")!.textContent).toContain("10000 albums·1 shown");
    page.navigate(url(view));
    expect(region().scrollTop).toBe(0);
    expect(link(albumId(1))).not.toBeNull();
  });

  it("counts a filter, a search and each sort order as the whole array does", async () => {
    const albums = MANY.map((a, i) => (i % 100 === 0 ? { ...a, missing_since: "2026-01-01T00:00:00Z" } : a));
    const page = renderLibrary(url(view, "&filter=missing"), albums);
    await loaded();
    const size = () => links()[0].closest('[role="listitem"]')!.getAttribute("aria-setsize");
    expect(size()).toBe("100");
    page.navigate(url(view, "&filter=missing&q=artist+001"));
    expect(size()).toBe("1");
    for (const sort of ["title-asc", "year-desc", "artist-asc"]) {
      page.navigate(`/library?sort=${sort}${view === "rows" ? "&view=list" : ""}`);
      expect(size()).toBe("10000");
    }
  });

  it("draws placeholders of a running scan inside the window, uncounted", async () => {
    const few = makeAlbums(8);
    renderLibrary(url(view), few);
    await loaded();
    await act(async () => {
      noteScanStarting();
      requestScanFollow();
    });
    const follow = () => MockEventSource.instances.find((e) => e.url === "/api/scan/follow")!;
    await waitFor(() => expect(follow()).toBeTruthy());
    await act(async () => {
      follow().emit("start", { total: 10_000 });
    });
    layout.frame();
    const list = document.querySelector("[data-virtual-list]")!;
    expect(list.children.length).toBeLessThan(60);
    expect(list.querySelectorAll('[aria-hidden="true"]:not([role])').length).toBeGreaterThan(0);
    expect(links().length).toBe(8);
    expect(itemOf(albumId(8))).toHaveAttribute("aria-setsize", "8");
  });

  it.each([0, 1, 5])("draws all of %i albums, with nothing standing in", async (n) => {
    renderLibrary(url(view), makeAlbums(n));
    await waitFor(() => expect(links().length).toBe(n));
    const list = document.querySelector<HTMLElement>("[data-virtual-list]");
    if (list) {
      expect([list.style.paddingTop, list.style.paddingBottom]).toEqual(["0px", "0px"]);
      expect(region().scrollHeight).toBeLessThanOrEqual(layout.layout.height);
    }
  });

  it("draws the one result of a search, and says when there is none", async () => {
    const page = renderLibrary(url(view, "&q=album+00007"), MANY);
    await waitFor(() => expect(links().length).toBe(1));
    page.navigate(url(view, "&q=nothing"));
    expect(links().length).toBe(0);
    expect(screen.getByRole("heading", { name: /No albums match/ })).toBeTruthy();
  });

  it("opens album 9,500 from its address, beside the panel and in view", async () => {
    renderLibrary(`/library/${albumId(9500)}?sort=artist-asc${view === "rows" ? "&view=list" : ""}`, MANY);
    await waitFor(() => expect(panel()).not.toBeNull());
    layout.frame();
    const top = region().scrollTop;
    expect(link(albumId(9500))).not.toBeNull();
    expect(rowTop(9499, g())).toBeGreaterThanOrEqual(top);
    expect(rowTop(9499, g()) + g().entryHeight).toBeLessThanOrEqual(top + 700);
  });

  it("brings album 9,500 into view when the collection arrives after its address", async () => {
    const page = renderLibrary(`/library/${albumId(9500)}?sort=artist-asc${view === "rows" ? "&view=list" : ""}`, MANY, {
      seeded: false,
    });
    await page.snapshot(MANY);
    await loaded();
    layout.frame();
    expect(rowTop(9499, g())).toBeGreaterThanOrEqual(region().scrollTop);
    expect(rowTop(9499, g()) + g().entryHeight).toBeLessThanOrEqual(region().scrollTop + 700);
    expect(link(albumId(9500))).not.toBeNull();
  });

  it.each(["Escape", "the close button", "Back"])(
    "returns focus to album 9,500 when closed by %s, after scrolling away",
    async (how) => {
      const page = renderLibrary(url(view), MANY);
      await loaded();
      layout.scrollTo(rowTop(9499, g()) - 8);
      const entry = link(albumId(9500))!;
      entry.focus();
      fireEvent.click(entry, { detail: 0 });
      await waitFor(() => expect(panel()!.contains(document.activeElement)).toBe(true));
      layout.scrollTo(0);
      if (how === "Escape") press("Escape");
      else if (how === "the close button") fireEvent.click(screen.getByRole("button", { name: "Close album panel" }));
      else page.navigate(-1 as never);
      layout.frame();
      expect(panel()).toBeNull();
      expect(where()).toBe(url(view));
      expect(document.activeElement).toBe(link(albumId(9500)));
      const top = region().scrollTop;
      expect(rowTop(9499, g())).toBeGreaterThanOrEqual(top);
      expect(rowTop(9499, g()) + g().entryHeight).toBeLessThanOrEqual(top + 700);
    },
  );

  it("closes to the list region when the open album is filtered out; covered, nothing is focusable", async () => {
    renderLibrary(`/library/${albumId(9500)}?q=album+00001`, MANY);
    await waitFor(() => expect(panel()).not.toBeNull());
    const close = screen.getByRole("button", { name: "Close album panel" });
    close.focus();
    press("Escape");
    expect(document.activeElement).toBe(region());
  });

  it("leaves the list inert while the panel covers it", async () => {
    layout.restore();
    layout = installLayout({ width: 500 });
    renderLibrary(`/library/${albumId(3)}?sort=artist-asc${view === "rows" ? "&view=list" : ""}`, MANY);
    await waitFor(() => expect(panel()).not.toBeNull());
    layout.resize();
    expect(document.querySelector("[data-library-list]")).toHaveAttribute("inert");
  });
});
