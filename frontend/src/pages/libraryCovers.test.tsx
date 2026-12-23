/** Covers and live updates land on their album, and browsing starts nothing (spec 010). */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent } from "@testing-library/react";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

/** How often each album's entry was drawn: its artist is read once a drawing. */
const drawings = new Map<string, number>();
vi.mock("@/lib/albumFields", async (original) => {
  const actual = await original<typeof import("@/lib/albumFields")>();
  return {
    ...actual,
    displayArtist: (...args: Parameters<typeof actual.displayArtist>) => {
      const album = args[0] as { id?: string };
      // The page's own reads (sorting, searching) go through other calls.
      if (album.id && args[1] === "Unknown artist") drawings.set(album.id, (drawings.get(album.id) ?? 0) + 1);
      return actual.displayArtist(...args);
    },
  };
});

import { coverUrl } from "@/lib/api";
import { rowTop, type Geometry, type ViewKind } from "@/lib/virtualRange";
import { albumId, makeAlbums } from "@/test/albums";
import { makeJob } from "@/test/fixtures";
import { installLayout } from "@/test/layout";
import { link, links, loaded, renderLibrary, requests } from "@/test/libraryHarness";
import { MockEventSource } from "@/test/setup";

let layout: ReturnType<typeof installLayout>;
beforeEach(() => {
  layout = installLayout();
  drawings.clear();
});
afterEach(() => {
  layout.restore();
});

const MANY = makeAlbums(10_000).map((a, i) =>
  i === 2
    ? { ...a, has_embedded_cover: false, cover_file: null }
    : i === 3
      ? { ...a, missing_since: "2026-01-02T00:00:00Z" }
      : a,
);

describe.each<ViewKind>(["rows", "tiles"])("covers and markings (%s)", (view) => {
  const url = (extra = "") => `/library?sort=artist-asc${view === "rows" ? "&view=list" : ""}${extra}`;
  const top = (n: number) =>
    rowTop(n - 1, {
      entryHeight: view === "rows" ? 44 : 280,
      gap: view === "rows" ? 0 : 16,
      padTop: view === "rows" ? 49 : 16,
      columns: view === "rows" ? 1 : 5,
    } as Geometry);
  const img = (n: number) => link(albumId(n))!.querySelector("img");
  const open = async () => {
    const page = renderLibrary(url(), MANY);
    await loaded();
    return page;
  };

  it("has an image only in a drawn entry, each at its album's own address", async () => {
    await open();
    for (const n of [1, 5000, 10_000]) {
      layout.scrollTo(top(n));
      const images = [...document.querySelectorAll<HTMLImageElement>("[data-virtual-list] img")];
      expect(images.length).toBeGreaterThan(0);
      for (const image of images) {
        const id = image.closest("[data-album-id]")!.getAttribute("data-album-id")!;
        expect(image.getAttribute("src")).toBe(coverUrl(MANY.find((a) => a.id === id)!));
      }
    }
  });

  it("shows a failed cover's placeholder on that album only, also after scrolling away and back", async () => {
    await open();
    fireEvent.error(img(2)!);
    expect(img(2)).toBeNull();
    expect(img(1)).not.toBeNull();
    layout.scrollTo(top(5000));
    layout.scrollTo(0);
    expect(img(2)).toBeNull();
    expect(img(1)).not.toBeNull();
    expect(img(3)).toBeNull();
  });

  it("ignores a late load or error of an entry no longer drawn", async () => {
    await open();
    const late = img(1)!;
    const later = img(2)!;
    layout.scrollTo(top(5000));
    fireEvent.error(later);
    fireEvent.load(late);
    fireEvent.error(late);
    for (const l of links()) expect(l.querySelector("img")).not.toBeNull();
    layout.scrollTo(0);
    expect(img(1)).not.toBeNull();
    expect(img(2)).not.toBeNull();
  });

  it.each([true, false])("tries a replaced cover again (entry drawn: %s)", async (drawn) => {
    const page = await open();
    fireEvent.error(img(2)!);
    if (!drawn) layout.scrollTo(top(5000));
    const next = MANY.map((a) => (a.id === albumId(2) ? { ...a, dir_mtime: a.dir_mtime + 5 } : a));
    await page.snapshot(next);
    if (!drawn) layout.scrollTo(0);
    expect(img(2)!.getAttribute("src")).toBe(coverUrl(next[1]));
  });

  it("keeps the placeholder without artwork, and the markings with their album", async () => {
    await open();
    for (let pass = 0; pass < 2; pass++) {
      expect(img(3)).toBeNull();
      expect(link(albumId(3))!.textContent).toContain("no art");
      expect(link(albumId(4))!.textContent).toContain("Folder missing");
      expect(links().filter((l) => l.textContent!.includes("Folder missing"))).toHaveLength(1);
      layout.scrollTo(top(5000));
      expect(links().filter((l) => l.textContent!.includes("Folder missing"))).toHaveLength(0);
      layout.scrollTo(0);
    }
  });

  it("puts a badge on its album and redraws no other entry, nor at a keystroke", async () => {
    const page = await open();
    act(() => link(albumId(2))!.focus());
    const focused = document.activeElement;
    drawings.clear();
    await act(async () => {
      page.qc.setQueryData(["jobs"], [makeJob({ album_id: albumId(5) })]);
      await new Promise((r) => setTimeout(r, 20));
    });
    expect(link(albumId(5))!.textContent).toContain("Queued");
    expect([...drawings.keys()]).toEqual([albumId(5)]);
    expect(document.activeElement).toBe(focused);
    drawings.clear();
    // Still among the results: the first hundred.
    page.navigate(url("&q=album+000"));
    expect(link(albumId(5))).not.toBeNull();
    expect([...drawings.keys()]).toEqual([]);
    fireEvent.load(img(2)!);
    expect(document.activeElement).toBe(focused);
  });

  it("requests nothing but what was asked before while scrolling through everything and back", async () => {
    await open();
    const made = () => [...requests.map((r) => `${r.method} ${r.url}`), ...MockEventSource.instances.map((e) => e.url)];
    // The page's own first requests are all out once none follows for a while.
    let before: string[] = [];
    while (before.length !== made().length) {
      before = made();
      await act(async () => new Promise((r) => setTimeout(r, 200)));
    }
    const end = top(10_000);
    for (let i = 0; i <= 200; i++) layout.scrollTo((end * i) / 200);
    expect(link(albumId(10_000))).not.toBeNull();
    for (let i = 200; i >= 0; i--) layout.scrollTo((end * i) / 200);
    await act(async () => new Promise((r) => setTimeout(r, 50)));
    expect(made()).toEqual(before);
    expect(requests.every((r) => r.method === "GET")).toBe(true);
    // Hundreds of positions of a large list.
  }, 30_000);
});
