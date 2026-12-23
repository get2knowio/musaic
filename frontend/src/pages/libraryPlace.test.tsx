/** Keeping one's place (spec 010, contracts/place-keeping.md). */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { applyServerTileColumns } from "@/hooks/useTileColumns";
import { noteScanStarting, requestScanFollow, resetScanActivity } from "@/lib/scanActivity";
import { rowTop, totalHeight, type Geometry, type ViewKind } from "@/lib/virtualRange";
import { albumId, makeAlbums } from "@/test/albums";
import { makeAlbum } from "@/test/fixtures";
import { installLayout } from "@/test/layout";
import { link, loaded, panel, press, region, renderLibrary } from "@/test/libraryHarness";
import { MockEventSource } from "@/test/setup";

let layout: ReturnType<typeof installLayout>;
beforeEach(() => {
  layout = installLayout();
});
afterEach(() => {
  layout.restore();
  applyServerTileColumns(null);
  resetScanActivity();
  vi.restoreAllMocks();
});

const MANY = makeAlbums(10_000);
let view: ViewKind = "rows";
const url = (of: ViewKind = view, extra = "", path = "/library") =>
  `${path}?sort=artist-asc${of === "rows" ? "&view=list" : ""}${extra}`;

/** The geometry the fake layout answers now. */
function geometry(of: ViewKind = view, columns?: number): Geometry {
  const l = layout.layout;
  return {
    windowHeight: l.height,
    windowWidth: l.width,
    entryHeight: of === "rows" ? l.rowHeight : l.tileHeight,
    gap: of === "rows" ? 0 : l.tileGap,
    padTop: of === "rows" ? l.rowsTop : l.tilesTop,
    padBottom: l.padBottom,
    columns: of === "rows" ? 1 : (columns ?? l.autoColumns),
    known: true,
  };
}
const offsetOf = (n: number, columns?: number) => rowTop(n - 1, geometry(view, columns)) - region().scrollTop;
const stored = (of: ViewKind = view) =>
  JSON.parse(sessionStorage.getItem(`mm.library.scroll.${of === "rows" ? "list" : "tiles"}`) ?? "null");
const scrollToAlbum = (n: number, above = 100) => layout.scrollTo(rowTop(n - 1, geometry()) - above);

describe.each<ViewKind>(["rows", "tiles"])("keeping one's place (%s)", (kind) => {
  beforeEach(() => {
    view = kind;
  });
  const open = async (path = url(), albums = MANY, options = {}) => {
    const page = renderLibrary(path, albums, options);
    await loaded();
    return page;
  };

  /** Album 9,500 is drawn, where it was in the window (or as near as the ends allow). */
  function held(offset: number, columns?: number, n = 9500) {
    const g = geometry(view, columns);
    const want = Math.max(0, Math.min(rowTop(n - 1, g) - offset, totalHeight(10_000, g) - g.windowHeight));
    expect(region().scrollTop).toBe(want);
    expect(link(albumId(n))).not.toBeNull();
  }

  it("through the panel docking, covering and closing, and the window changing", async () => {
    await open();
    scrollToAlbum(9500);
    const entry = link(albumId(9500))!;
    act(() => entry.focus());
    fireEvent.click(entry, { detail: 0 });
    await waitFor(() => expect(panel()).not.toBeNull());
    held(100);
    layout.resize({ width: 900, autoColumns: 4 });
    held(100);
    layout.resize({ width: 500, autoColumns: 2 });
    expect(document.querySelector("[data-library-list]")).toHaveAttribute("inert");
    layout.resize({ width: 1280, autoColumns: 5 });
    held(100);
    layout.resize({ height: 640 });
    held(100);
    layout.resize({ height: 700 });
    press("Escape");
    layout.frame();
    expect(panel()).toBeNull();
    held(100);
    expect(document.activeElement).toBe(link(albumId(9500)));
  });

  it("through a taller entry (enlarged text), and columns or a narrow layout", async () => {
    await open();
    // 420 × n + 1 starts a row at 3, 4, 5 and 7 columns.
    scrollToAlbum(8401, 0);
    layout.resize({ rowHeight: 60, tileHeight: 330 });
    held(0, undefined, 8401);
    layout.resize({ rowHeight: 44, tileHeight: 280 });
    if (view === "rows") {
      layout.resize({ width: 420 });
      held(0, undefined, 8401);
      layout.resize({ width: 1280 });
      held(0, undefined, 8401);
    } else {
      for (const columns of [3, 7, null]) {
        act(() => applyServerTileColumns(columns));
        layout.frame();
        held(0, columns ?? 5, 8401);
      }
    }
  });

  it("holds the focused album, else the open one, else the first fully in view", async () => {
    await open();
    scrollToAlbum(9001, 100);
    const n = view === "rows" ? 9005 : 9006;
    act(() => link(albumId(n))!.focus());
    const offset = offsetOf(n);
    layout.resize({ rowHeight: 50, tileHeight: 300 });
    expect(offsetOf(n)).toBe(offset);
    act(() => link(albumId(n))!.blur());
    await act(async () => {});
    act(() => region().focus());
    const first = view === "rows" ? Math.ceil((region().scrollTop - 49) / 50) + 1 : Math.ceil((region().scrollTop - 16) / 316) * 5 + 1;
    const before = offsetOf(first);
    layout.resize({ rowHeight: 44, tileHeight: 280 });
    expect(offsetOf(first)).toBe(before);
  });

  it("when a scan result, or a removal, changes what is above", async () => {
    const page = await open();
    scrollToAlbum(9501);
    const before = region().scrollTop;
    await act(async () => {
      noteScanStarting();
      requestScanFollow();
    });
    const follow = () => MockEventSource.instances.find((e) => e.url === "/api/scan/follow")!;
    await waitFor(() => expect(follow()).toBeTruthy());
    const early = makeAlbum({ id: "early", artist: "Aaron", album_artist: "Aaron", title: "Early" });
    await act(async () => {
      follow().emit("start", { total: 10_001 });
      follow().emit("album", { ...early, _status: "fresh" });
    });
    layout.frame();
    const row = view === "rows" ? 44 : 0;
    // In tiles one album more moves the marker a slot, not a row.
    expect(region().scrollTop).toBe(before + row);
    const writes = vi.spyOn(Storage.prototype, "setItem");
    await act(async () => {
      follow().emit("done", { scanned_at: "2026-01-01T00:00:00Z", total: 10_001 });
    });
    await page.snapshot([early, ...MANY]);
    const settled = region().scrollTop;
    await page.snapshot([early, ...MANY].map((a) => ({ ...a })));
    expect(region().scrollTop).toBe(settled);
    expect(writes).not.toHaveBeenCalled();
    await page.snapshot(MANY.slice(5));
    const g = geometry();
    // Held all along: album 9,501, the first in view when the scan began.
    expect(rowTop(9495, g) - region().scrollTop).toBe(100);
    expect(link(albumId(9501))).not.toBeNull();
  });

  /** A scan that sends `total` albums, one event each. */
  async function scan(total: number) {
    await act(async () => {
      noteScanStarting();
      requestScanFollow();
    });
    const follow = () => MockEventSource.instances.find((e) => e.url === "/api/scan/follow")!;
    await waitFor(() => expect(follow()).toBeTruthy());
    await act(async () => follow().emit("start", { total }));
    return async (n: number, artist: string) => {
      const album = makeAlbum({ id: `new-${n}`, artist, album_artist: artist, title: `New ${String(n).padStart(3, "0")}` });
      await act(async () => follow().emit("album", { ...album, _status: "fresh" }));
      layout.frame();
    };
  }

  it("when a scan adds many albums above, one at a time", async () => {
    await open();
    scrollToAlbum(9501);
    const add = await scan(10_020);
    for (let n = 1; n <= 20; n++) {
      await add(n, "Aaron");
      expect(rowTop(9500 + n, geometry()) - region().scrollTop).toBe(100);
    }
    expect(link(albumId(9501))).not.toBeNull();
  });

  it("stays at the start, and among a scan's placeholders, while albums arrive above", async () => {
    await open(url(), makeAlbums(8));
    const add = await scan(10_000);
    layout.frame();
    for (let n = 1; n <= 12; n++) await add(n, "Aaron");
    expect(region().scrollTop).toBe(0);
    layout.scrollTo(30_000);
    for (let n = 13; n <= 24; n++) await add(n, "Aaron");
    expect(region().scrollTop).toBe(30_000);
  });

  it("does not undo a scroll whose event is still to come when an album arrives", async () => {
    await open();
    scrollToAlbum(3001, 0);
    const add = await scan(10_001);
    region().scrollTop = rowTop(6000, geometry());
    await add(1, "Aaron");
    expect(rowTop(6001, geometry()) - region().scrollTop).toBe(0);
    expect(link(albumId(6001))).not.toBeNull();
  });

  it("when the held album leaves, or the results become short", async () => {
    const page = await open();
    scrollToAlbum(9500, 0);
    const before = region().scrollTop;
    await page.snapshot(MANY.filter((a) => a.id !== albumId(9500)));
    expect(region().scrollTop).toBe(before);
    await page.snapshot(MANY.slice(0, 100));
    expect(region().scrollTop).toBe(Math.max(0, totalHeight(100, geometry()) - 700));
    expect(link(albumId(100))).not.toBeNull();
  });

  it("goes to the start for the collector's own change, or to the open album", async () => {
    const page = await open();
    scrollToAlbum(9500);
    page.navigate(url(view, "&q=album+10000"));
    expect(region().scrollTop).toBe(0);
    page.navigate(url(view));
    expect(region().scrollTop).toBe(0);
    for (const change of ["&q=album+09", "&q=artist+00", ""]) {
      scrollToAlbum(50);
      page.navigate(url(view, change));
      expect(region().scrollTop).toBe(0);
    }
    scrollToAlbum(9500);
    page.navigate(url(view).replace("artist-asc", "title-asc"));
    expect(region().scrollTop).toBe(0);
    page.navigate(url(view, "", `/library/${albumId(9500)}`));
    layout.frame();
    page.navigate(url(view, "&q=album+09", `/library/${albumId(9500)}`));
    layout.frame();
    expect(link(albumId(9500))).not.toBeNull();
    const at = rowTop(499 + (view === "rows" ? 0 : 0), geometry());
    expect(at).toBeGreaterThanOrEqual(region().scrollTop);
    expect(at).toBeLessThan(region().scrollTop + 700);
  });

  it("gives 0 for a filter that leaves 12 albums", async () => {
    const albums = MANY.map((a, i) => (i < 12 ? { ...a, missing_since: "2026-01-01T00:00:00Z" } : a));
    const page = await open(url(), albums);
    scrollToAlbum(9500);
    page.navigate(url(view, "&filter=missing"));
    expect(region().scrollTop).toBe(0);
  });

  it("is remembered per view, across views and other pages, at another width too", async () => {
    const page = await open();
    scrollToAlbum(2941);
    const other: ViewKind = view === "rows" ? "tiles" : "rows";
    page.navigate(url(other));
    expect(region().scrollTop).toBe(0);
    layout.scrollTo(rowTop(6300, geometry(other)) - 40);
    for (let i = 0; i < 2; i++) {
      page.navigate(url(view));
      layout.frame();
      expect(offsetOf(2941)).toBe(100);
      page.navigate(url(other));
      layout.frame();
      expect(rowTop(6300, geometry(other)) - region().scrollTop).toBe(40);
    }
    page.navigate("/review");
    layout.resize({ width: 900, autoColumns: 4 });
    fireEvent.click(screen.getByText("to the library"));
    page.navigate(url(view));
    await loaded();
    layout.frame();
    expect(offsetOf(2941)).toBe(100);
    expect(link(albumId(2941))).not.toBeNull();
  });

  it("moves nothing when albums arrive above a focused album cut off at the bottom", async () => {
    const page = await open();
    // Its last 20 px are below the window.
    scrollToAlbum(9501, 700 - geometry().entryHeight + 20);
    act(() => link(albumId(9501))!.focus());
    const offset = offsetOf(9501);
    await page.snapshot(MANY.map((a) => ({ ...a })));
    expect(offsetOf(9501)).toBe(offset);
    await page.snapshot(MANY.slice(5));
    expect(offsetOf(9496)).toBe(offset);
    // A shorter window does bring it in whole.
    layout.resize({ height: 500 });
    expect(offsetOf(9496)).toBe(500 - geometry().entryHeight);
  });

  it("returns to the album in view when the window got shorter meanwhile", async () => {
    const page = await open();
    scrollToAlbum(9501, 700 - geometry().entryHeight);
    act(() => link(albumId(9501))!.focus());
    layout.scrollTo(region().scrollTop + 10);
    page.navigate("/review");
    layout.resize({ height: 400 });
    page.navigate(url());
    await loaded();
    layout.frame();
    expect(offsetOf(9501)).toBe(400 - geometry().entryHeight);
  });

  it("holds an album cut off at the top when its entry gets shorter", async () => {
    await open();
    layout.resize({ rowHeight: 60, tileHeight: 330 });
    scrollToAlbum(9501, -50 - (geometry().entryHeight - 60));
    act(() => link(albumId(9501))!.focus());
    layout.resize({ rowHeight: 44, tileHeight: 280 });
    expect(offsetOf(9501) + geometry().entryHeight).toBeGreaterThan(0);
  });

  it("starts at the start in results changed in the other view, or from another page", async () => {
    const page = await open();
    const other: ViewKind = view === "rows" ? "tiles" : "rows";
    scrollToAlbum(9500);
    page.navigate(url(other));
    page.navigate(url(other, "&q=artist+00"));
    page.navigate(url(view, "&q=artist+00"));
    layout.frame();
    expect(region().scrollTop).toBe(0);
    expect(link(albumId(1))).not.toBeNull();
    page.navigate(url(view));
    scrollToAlbum(9500);
    page.navigate("/review");
    page.navigate(url(view, "&q=artist+00"));
    await loaded();
    layout.frame();
    expect(region().scrollTop).toBe(0);
    // Back in the results it was left in, the position holds.
    page.navigate("/review");
    page.navigate(url(view));
    await loaded();
    layout.frame();
    expect(offsetOf(9500)).toBe(100);
  });

  it.each(["Back", "F6"])("remembers the album %s returned to", async (how) => {
    const page = await open();
    scrollToAlbum(9500);
    const entry = link(albumId(9500))!;
    act(() => entry.focus());
    fireEvent.click(entry, { detail: 0 });
    await waitFor(() => expect(panel()!.contains(document.activeElement)).toBe(true));
    layout.scrollTo(0);
    if (how === "Back") page.navigate(-1 as never);
    else press("F6");
    layout.frame();
    expect(document.activeElement).toBe(link(albumId(9500)));
    expect(stored()).toMatchObject({ id: albumId(9500), top: region().scrollTop });
  });

  it.each(["End", "PageDown", "Tab"])("remembers where %s took one, too", async (name) => {
    const page = await open();
    scrollToAlbum(3001, 0);
    act(() => link(albumId(3001))!.focus());
    for (let i = 0; i < 30; i++) {
      press(name);
      layout.frame();
    }
    const at = (document.activeElement as HTMLElement).dataset.albumId!;
    expect(at).not.toBe(albumId(3001));
    const top = region().scrollTop;
    act(() => (document.activeElement as HTMLElement).blur());
    page.navigate(url(view === "rows" ? "tiles" : "rows"));
    page.navigate(url(view));
    layout.frame();
    expect(region().scrollTop).toBe(top);
  });

  it("restores a bare number, and the offset when the album is gone", async () => {
    const key = `mm.library.scroll.${view === "rows" ? "list" : "tiles"}`;
    for (const [value, want] of [
      ["300", 300],
      [JSON.stringify({ v: 1, id: "gone", offset: 5, top: 777 }), 777],
    ] as const) {
      const realClear = sessionStorage.clear.bind(sessionStorage);
      const clear = vi.spyOn(Storage.prototype, "clear").mockImplementation(() => {
        realClear();
        sessionStorage.setItem(key, value);
      });
      const page = await open();
      expect(region().scrollTop).toBe(want);
      clear.mockRestore();
      page.unmount();
    }
  });

  it("is written neither while the list is empty or covered, nor by a direct link until scrolled or closed", async () => {
    const page = await open(url(view, "", `/library/${albumId(9500)}`));
    layout.frame();
    expect(link(albumId(9500))).not.toBeNull();
    expect(stored()).toBeNull();
    layout.resize({ width: 500 });
    layout.scrollTo(10);
    expect(stored()).toBeNull();
    layout.resize({ width: 1280 });
    fireEvent.click(screen.getByRole("button", { name: "Close album panel" }));
    expect(stored()).toMatchObject({ v: 1, id: albumId(9500) });
    const kept = JSON.stringify(stored());
    page.navigate(url(view, "&q=nothing"));
    fireEvent.scroll(region());
    expect(JSON.stringify(stored())).toBe(kept);
  });

  it("keeps the album in view through the whole sequence", async () => {
    const page = await open();
    scrollToAlbum(9500);
    const entry = link(albumId(9500))!;
    act(() => entry.focus());
    fireEvent.click(entry, { detail: 0 });
    await waitFor(() => expect(panel()).not.toBeNull());
    const inView = () => {
      layout.frame();
      const columns = view === "rows" ? 1 : (Number(/repeat\((\d+)/.exec(document.querySelector<HTMLElement>("[data-virtual-list]")!.style.gridTemplateColumns)?.[1]) || layout.layout.autoColumns);
      const offset = offsetOf(9500, columns);
      expect(offset).toBeGreaterThanOrEqual(0);
      expect(offset).toBeLessThan(layout.layout.height);
      expect(link(albumId(9500))).not.toBeNull();
    };
    layout.resize({ width: 900, autoColumns: 4 });
    inView();
    layout.resize({ height: 500 });
    inView();
    if (view === "tiles") {
      act(() => applyServerTileColumns(3));
      inView();
    }
    const other: ViewKind = view === "rows" ? "tiles" : "rows";
    page.navigate(url(other, "", `/library/${albumId(9500)}`));
    layout.frame();
    page.navigate(url(view, "", `/library/${albumId(9500)}`));
    inView();
    page.navigate("/review");
    fireEvent.click(screen.getByText("to the library"));
    page.navigate(url(view, "", `/library/${albumId(9500)}`));
    await loaded();
    inView();
    fireEvent.click(screen.getByRole("button", { name: "Close album panel" }));
    inView();
  });
});
