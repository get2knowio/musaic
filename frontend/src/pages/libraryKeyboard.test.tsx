/**
 * Every album by keyboard, and focus never lost (spec 010,
 * contracts/keyboard-focus.md).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, waitFor } from "@testing-library/react";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { noteScanStarting, requestScanFollow, resetScanActivity } from "@/lib/scanActivity";
import { rowTop, type Geometry, type ViewKind } from "@/lib/virtualRange";
import { albumId, makeAlbums } from "@/test/albums";
import { makeJob } from "@/test/fixtures";
import { installLayout } from "@/test/layout";
import { itemOf, link, links, loaded, panel, press, region, renderLibrary, where } from "@/test/libraryHarness";
import { MockEventSource } from "@/test/setup";

let layout: ReturnType<typeof installLayout>;
beforeEach(() => {
  layout = installLayout();
});
afterEach(() => {
  layout.restore();
  resetScanActivity();
});

const MANY = makeAlbums(10_000);
const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select, textarea, [tabindex]:not([tabindex="-1"])';

/** The control Tab (or Shift+Tab) reaches from the focused element by page order. */
function neighbour(direction: 1 | -1): HTMLElement {
  const all = [...document.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((e) => !e.closest("[inert]"));
  return all[all.indexOf(document.activeElement as HTMLElement) + direction];
}
const active = () => (document.activeElement as HTMLElement).dataset.albumId;
const notLost = () => expect(document.activeElement).not.toBe(document.body);
const key = (name: string, modifiers: Partial<KeyboardEventInit> = {}) => {
  const left = press(name, modifiers);
  layout.frame();
  notLost();
  return left;
};
const focusEntry = (n: number) => {
  layout.scrollTo(top(n));
  act(() => link(albumId(n))!.focus());
};

let view: ViewKind = "rows";
const url = (extra = "") => `/library?sort=artist-asc${view === "rows" ? "&view=list" : ""}${extra}`;
const geometry = () =>
  ({
    windowHeight: 700,
    entryHeight: view === "rows" ? 44 : 280,
    gap: view === "rows" ? 0 : 16,
    padTop: view === "rows" ? 49 : 16,
    columns: view === "rows" ? 1 : 5,
  }) as Geometry;
const top = (n: number) => rowTop(n - 1, geometry()) - 8;
const inView = (n: number) => {
  const at = rowTop(n - 1, geometry());
  expect(at).toBeGreaterThanOrEqual(region().scrollTop);
  expect(at + geometry().entryHeight).toBeLessThanOrEqual(region().scrollTop + 700);
};
const heading = () => document.querySelector<HTMLElement>("[data-panel-heading]")!;

describe.each<[ViewKind, number]>([
  // One window of albums: the rows that fit × columns.
  ["rows", 15],
  ["tiles", 10],
])("by keyboard (%s)", (kind, page) => {
  beforeEach(() => {
    view = kind;
  });
  const open = async (extra = "", path = "/library") => {
    const rendered = renderLibrary(url(extra).replace("/library", path), MANY);
    await loaded();
    // An open album's entry is brought into view a frame later.
    layout.frame();
    return rendered;
  };

  it("moves by Home, End and the Page keys, and leaves every other key", async () => {
    await open();
    focusEntry(1);
    expect(key("End")).toBe(false);
    expect(active()).toBe(albumId(10_000));
    expect(itemOf(albumId(10_000))).toHaveAttribute("aria-posinset", "10000");
    inView(10_000);
    key("Home");
    expect(active()).toBe(albumId(1));
    key("PageDown");
    expect(active()).toBe(albumId(1 + page));
    inView(1 + page);
    key("PageUp");
    expect(active()).toBe(albumId(1));
    key("End");
    key("PageDown");
    expect(active()).toBe(albumId(10_000));
    for (const name of ["Home", "End", "PageUp", "PageDown"]) {
      for (const modifier of ["ctrlKey", "altKey", "metaKey", "shiftKey"]) expect(key(name, { [modifier]: true })).toBe(true);
    }
    for (const name of ["ArrowDown", "ArrowUp", "ArrowLeft", "ArrowRight"]) expect(key(name)).toBe(true);
    act(() => region().focus());
    for (const name of ["End", "Home", "PageDown", "Tab"]) expect(key(name)).toBe(true);
  });

  it("shows every album on the way when paging down, and up again", async () => {
    await open();
    focusEntry(1);
    const g = geometry();
    const rows = () => ({
      first: Math.ceil((region().scrollTop - g.padTop) / (g.entryHeight + g.gap)),
      last: Math.floor((region().scrollTop + 700 - g.padTop - g.entryHeight) / (g.entryHeight + g.gap)),
    });
    for (const name of ["PageDown", "PageUp"]) {
      for (let i = 0; i < 8; i++) {
        const before = rows();
        key(name);
        if (name === "PageDown") expect(rows().first).toBeLessThanOrEqual(before.last + 1);
        else expect(rows().last).toBeGreaterThanOrEqual(before.first - 1);
      }
    }
    expect(active()).toBe(albumId(1));
  });

  it("leaves the list from a deep album by /, End then Tab, or Home then Shift+Tab", async () => {
    await open("", `/library/${albumId(2)}`);
    await waitFor(() => expect(panel()).not.toBeNull());
    for (const alt of [false, true]) {
      focusEntry(5000);
      for (const name of ["/", "?", ",", "F6", "Escape"]) {
        // The list takes none of them; fire them where they would not act.
        const event = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true });
        let prevented: boolean | null = null;
        const probe = (e: Event) => {
          prevented = e.defaultPrevented;
          e.stopPropagation();
        };
        document.querySelector("main")!.addEventListener("keydown", probe);
        act(() => void document.activeElement!.dispatchEvent(event));
        document.querySelector("main")!.removeEventListener("keydown", probe);
        expect([name, prevented]).toEqual([name, false]);
      }
      key("End");
      expect(key("Tab", { altKey: alt })).toBe(true);
      expect(panel()!.contains(neighbour(1))).toBe(true);
      key("Home");
      expect(key("Tab", { shiftKey: true, altKey: alt })).toBe(true);
      const before = neighbour(-1);
      expect(region().contains(before)).toBe(false);
      expect(before.compareDocumentPosition(region()) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      focusEntry(5000);
      key("/");
      expect(document.activeElement).toBe(document.querySelector('input[aria-keyshortcuts="/"]'));
    }
  });

  it.each(["travel", "a direct link"])("returns to album 9,500 after it was opened (%s)", async (how) => {
    await open("", how === "travel" ? "/library" : `/library/${albumId(9500)}`);
    if (how === "travel") {
      focusEntry(1);
      key("End");
      for (let n = 10_000; n > 9500; n--) press("Tab", { shiftKey: true });
      expect(active()).toBe(albumId(9500));
      fireEvent.click(document.activeElement!, { detail: 0 });
    } else {
      await waitFor(() => expect(link(albumId(9500))).not.toBeNull());
      layout.frame();
      act(() => link(albumId(9500))!.focus());
      fireEvent.click(document.activeElement!, { detail: 0 });
    }
    await waitFor(() => expect(document.activeElement).toBe(heading()));
    layout.scrollTo(0);
    key("Escape");
    expect(panel()).toBeNull();
    expect(active()).toBe(albumId(9500));
    inView(9500);
    // 500 key presses, each a redraw: about 3 s here, over the default 5 s on a slow runner.
  }, 30_000);

  it("moves between the panel and the list with F6", async () => {
    await open("", `/library/${albumId(9500)}`);
    await waitFor(() => expect(panel()).not.toBeNull());
    layout.scrollTo(0);
    act(() => heading().focus());
    key("F6");
    expect(active()).toBe(albumId(9500));
    inView(9500);
    key("F6");
    expect(document.activeElement).toBe(heading());
  });

  it("takes F6 to the first album in view when the open one is filtered out, else to the list", async () => {
    const page = await open("&q=album+000", `/library/${albumId(9500)}`);
    await waitFor(() => expect(panel()).not.toBeNull());
    act(() => heading().focus());
    key("F6");
    expect(active()).toBe(albumId(1));
    act(() => heading().focus());
    page.navigate(url("&q=nothing").replace("/library", `/library/${albumId(9500)}`));
    act(() => heading().focus());
    key("F6");
    expect(document.activeElement).toBe(region());
  });

  it("moves to the list region when the focused album leaves the results", async () => {
    const page = await open();
    focusEntry(5000);
    await page.snapshot(MANY.filter((a) => a.id !== albumId(5000)));
    expect(document.activeElement).toBe(region());
    focusEntry(40);
    page.navigate(url("&filter=compilations"));
    notLost();
    expect(document.activeElement).toBe(region());
  });

  it("keeps focus through a refresh, a badge, a scan result and scrolling", async () => {
    const page = await open();
    focusEntry(5000);
    const element = document.activeElement;
    await page.snapshot(MANY.map((a) => ({ ...a })));
    await act(async () => {
      page.qc.setQueryData(["jobs"], [makeJob({ album_id: albumId(5000) })]);
    });
    await act(async () => {
      noteScanStarting();
      requestScanFollow();
    });
    const follow = () => MockEventSource.instances.find((e) => e.url === "/api/scan/follow")!;
    await waitFor(() => expect(follow()).toBeTruthy());
    await act(async () => {
      follow().emit("start", { total: 10_000 });
      follow().emit("album", { ...MANY[0], _status: "cached" });
    });
    layout.scrollTo(0);
    expect(document.activeElement).toBe(element);
    expect(region().querySelector("[aria-live]")).toBeNull();
  });

  it("goes to the panel's heading when the panel covers the list", async () => {
    await open("", `/library/${albumId(3)}`);
    await waitFor(() => expect(panel()).not.toBeNull());
    act(() => link(albumId(3))!.focus());
    layout.resize({ width: 500 });
    expect(document.activeElement).toBe(heading());
    expect(where()).toContain(albumId(3));
  });

  it.each([true, false])("returns to a directly linked album in view when the panel covered the list from the start (albums there at once: %s)", async (seeded) => {
    layout.resize({ width: 500 });
    const page = renderLibrary(url().replace("/library", `/library/${albumId(9500)}`), MANY, { seeded });
    if (!seeded) await page.snapshot(MANY);
    await loaded();
    layout.frame();
    await waitFor(() => expect(panel()).not.toBeNull());
    expect(document.querySelector("[data-library-list]")).toHaveAttribute("inert");
    act(() => heading().focus());
    key("Escape");
    expect(panel()).toBeNull();
    expect(active()).toBe(albumId(9500));
    inView(9500);
    // Only it and the window around it: nothing is left behind.
    layout.scrollTo(0);
    act(() => region().focus());
    layout.frame();
    expect(link(albumId(9500))).toBeNull();
  });

  it("is entered at a drawn album from either side", async () => {
    await open("", `/library/${albumId(3)}`);
    await waitFor(() => expect(panel()).not.toBeNull());
    const all = [...document.querySelectorAll<HTMLElement>(FOCUSABLE)];
    const drawn = links();
    const first = all.findIndex((e) => region().contains(e));
    expect(all[first]).toBe(drawn[0]);
    const last = all.map((e) => region().contains(e)).lastIndexOf(true);
    expect(all[last]).toBe(drawn[drawn.length - 1]);
  });
});
