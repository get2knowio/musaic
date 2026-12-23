/** The window of the list: semantics, the focused entry, scrolling, reveal and Tab. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, waitFor } from "@testing-library/react";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { revealAlbum } from "@/components/DetailSheet/panelFocus";
import { rowTop, type Geometry, type ViewKind } from "@/lib/virtualRange";
import { albumId, makeAlbums } from "@/test/albums";
import { installLayout } from "@/test/layout";
import { itemOf, link, links, loaded, press, region, renderLibrary } from "@/test/libraryHarness";

let layout: ReturnType<typeof installLayout>;
beforeEach(() => {
  layout = installLayout();
});
afterEach(() => {
  layout.restore();
});

const MANY = makeAlbums(10_000);
const url = (view: ViewKind) => `/library?sort=artist-asc${view === "rows" ? "&view=list" : ""}`;
const top = (view: ViewKind, n: number) =>
  rowTop(n - 1, {
    entryHeight: view === "rows" ? 44 : 280,
    gap: view === "rows" ? 0 : 16,
    padTop: view === "rows" ? 49 : 16,
    columns: view === "rows" ? 1 : 5,
  } as Geometry);
const active = () => (document.activeElement as HTMLElement).dataset.albumId;
const focusEntry = (n: number) => act(() => link(albumId(n))!.focus());

describe.each<ViewKind>(["rows", "tiles"])("the list's window (%s)", (view) => {
  const open = async () => {
    renderLibrary(url(view), MANY);
    await loaded();
  };

  it("is a list of items that know their place among all the results", async () => {
    await open();
    const list = document.querySelector('[role="list"][data-virtual-list]')!;
    expect(list).not.toBeNull();
    layout.scrollTo(top(view, 9500));
    const item = itemOf(albumId(9500));
    expect(item.getAttribute("role")).toBe("listitem");
    expect([item.getAttribute("aria-posinset"), item.getAttribute("aria-setsize")]).toEqual(["9500", "10000"]);
    expect(link(albumId(9500))!.textContent).toContain("Album 09500");
    expect(link(albumId(9500))!.getAttribute("href")).toBe(`/library/${albumId(9500)}?sort=artist-asc${view === "rows" ? "&view=list" : ""}`);
    expect(list.firstElementChild!.parentElement).toBe(list);
  });

  it("keeps the focused entry, the same element, when scrolled out of the drawn rows", async () => {
    await open();
    layout.scrollTo(top(view, 500));
    const before = links().length;
    focusEntry(500);
    const element = document.activeElement;
    for (const [n, order] of [[8000, "first"], [1, "last"]] as const) {
      layout.scrollTo(top(view, n));
      expect(document.activeElement).toBe(element);
      expect(links().length).toBeLessThanOrEqual(before + 1);
      expect(links()[order === "first" ? 0 : links().length - 1]).toBe(element);
    }
  });

  it("stops watching the size of entries it no longer draws", async () => {
    await open();
    const list = document.querySelector("[data-virtual-list]")!;
    const entries = () => layout.observed().filter((el) => el.parentElement === list || !el.isConnected);
    for (const n of [500, 4000, 9000, 20]) {
      layout.scrollTo(top(view, n));
      expect(entries().length).toBe(1);
      expect(entries()[0].isConnected).toBe(true);
    }
  });

  it("does not redraw while the drawn rows stay the same", async () => {
    await open();
    layout.scrollTo(top(view, 500));
    const list = document.querySelector("[data-virtual-list]")!;
    const changes: MutationRecord[] = [];
    const observer = new MutationObserver((records) => changes.push(...records));
    observer.observe(list, { childList: true, subtree: true, attributes: true });
    layout.scrollTo(top(view, 500) + 3);
    await Promise.resolve();
    observer.disconnect();
    expect(changes).toEqual([]);
  });

  it("reveals an album without animation, then focuses it without a second scroll", async () => {
    await open();
    const focus = vi.spyOn(HTMLElement.prototype, "focus");
    const scrollTo = vi.fn();
    region().scrollTo = scrollTo;
    act(() => {
      expect(revealAlbum(albumId(7000), { focus: true })).toBe("shown");
    });
    expect(active()).toBe(albumId(7000));
    expect(focus).toHaveBeenLastCalledWith({ preventScroll: true });
    expect(scrollTo).not.toHaveBeenCalled();
    expect(top(view, 7000)).toBeGreaterThanOrEqual(region().scrollTop);
    expect(revealAlbum("gone")).toBe("absent");
    focus.mockRestore();
  });

  it("travels past the drawn rows with Tab and Shift+Tab, one album at a time", async () => {
    await open();
    focusEntry(1);
    for (let n = 2; n <= 101; n++) {
      expect(press("Tab")).toBe(false);
      expect(active()).toBe(albumId(n));
    }
    for (let n = 100; n >= 1; n--) {
      expect(press("Tab", { shiftKey: true })).toBe(false);
      expect(active()).toBe(albumId(n));
    }
  });

  it("goes on from the focused album after the list was scrolled far away", async () => {
    await open();
    focusEntry(3);
    layout.scrollTo(10_000_000);
    press("Tab");
    expect(active()).toBe(albumId(4));
    expect(top(view, 4) - region().scrollTop).toBeGreaterThanOrEqual(0);
  });

  it("leaves Tab to the browser at the ends, and every key that is not its own", async () => {
    await open();
    focusEntry(1);
    expect(press("Tab", { shiftKey: true })).toBe(true);
    // `/`, `?` and `,` are the app's shortcuts (libraryKeyboard.test).
    for (const key of ["F6", "Escape", "ArrowDown", "ArrowUp", "a"]) expect(press(key)).toBe(true);
    for (const modifier of ["ctrlKey", "metaKey"]) expect(press("Tab", { [modifier]: true })).toBe(true);
    expect(active()).toBe(albumId(1));
    expect(press("Tab", { altKey: true })).toBe(false);
    expect(active()).toBe(albumId(2));
    expect(press("Tab", { altKey: true, shiftKey: true })).toBe(false);
    expect(active()).toBe(albumId(1));
    press("End");
    expect(active()).toBe(albumId(10_000));
    expect(press("Tab")).toBe(true);
  });
});

it("without a measured layout, a reveal draws and focuses the entry and scrolls nothing", async () => {
  layout.restore();
  renderLibrary(url("rows"), MANY);
  await waitFor(() => expect(links().length).toBe(24));
  act(() => {
    expect(revealAlbum(albumId(9000), { focus: true })).toBe("shown");
  });
  expect(active()).toBe(albumId(9000));
  expect(links().length).toBe(25);
  expect(region().scrollTop).toBe(0);
  fireEvent.scroll(region());
});
