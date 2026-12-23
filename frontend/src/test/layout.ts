/**
 * A fake layout for the Library list (jsdom lays nothing out): a window size,
 * one row height and one tile height, a column count, a `ResizeObserver` the
 * test fires and animation frames the test runs. It answers the reads of
 * `lib/listGeometry.ts`; scroll offsets are jsdom's own.
 */
import { act, fireEvent } from "@testing-library/react";
import { vi } from "vitest";

export interface LayoutOptions {
  width: number;
  height: number;
  rowHeight: number;
  tileHeight: number;
  tileGap: number;
  /** Columns the grid makes when its count is automatic. */
  autoColumns: number;
  /** Above the list: the padding, and in rows view the column header too. */
  rowsTop: number;
  tilesTop: number;
  padBottom: number;
}

const DEFAULTS: LayoutOptions = {
  width: 1280,
  height: 700,
  rowHeight: 44,
  tileHeight: 280,
  tileGap: 16,
  autoColumns: 5,
  rowsTop: 49,
  tilesTop: 16,
  padBottom: 16,
};

export function installLayout(initial: Partial<LayoutOptions> = {}) {
  const layout: LayoutOptions = { ...DEFAULTS, ...initial };
  const observers = new Set<{ cb: ResizeObserverCallback; els: Set<Element> }>();
  let frames: Array<{ id: number; cb: FrameRequestCallback }> = [];
  let nextFrame = 1;

  class FakeResizeObserver {
    private entry: { cb: ResizeObserverCallback; els: Set<Element> };
    constructor(cb: ResizeObserverCallback) {
      this.entry = { cb, els: new Set() };
      observers.add(this.entry);
    }
    observe(el: Element) {
      this.entry.els.add(el);
    }
    unobserve(el: Element) {
      this.entry.els.delete(el);
    }
    disconnect() {
      this.entry.els.clear();
    }
  }
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
    frames.push({ id: nextFrame, cb });
    return nextFrame++;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => {
    frames = frames.filter((f) => f.id !== id);
  });

  const scroller = (el: Element) => el.hasAttribute("data-library-list");
  const viewOf = (el: Element) => el.getAttribute("data-virtual-list") as "rows" | "tiles" | null;
  const columnsOf = (list: HTMLElement) => {
    if (viewOf(list) === "rows") return 1;
    const fixed = /repeat\((\d+),/.exec(list.style.gridTemplateColumns);
    return fixed ? Number(fixed[1]) : layout.autoColumns;
  };
  const listHeight = (list: HTMLElement) => {
    const rows = viewOf(list) === "rows";
    const drawn = list.querySelectorAll(":scope > :not([data-pinned])").length;
    const lines = Math.ceil(drawn / columnsOf(list));
    const gap = rows ? 0 : layout.tileGap;
    const content = lines ? lines * ((rows ? layout.rowHeight : layout.tileHeight) + gap) - gap : 0;
    return content + (parseFloat(list.style.paddingTop) || 0) + (parseFloat(list.style.paddingBottom) || 0);
  };
  const topOf = (list: Element) => (viewOf(list) === "rows" ? layout.rowsTop : layout.tilesTop);

  const spies = [
    vi.spyOn(Element.prototype, "clientWidth", "get").mockImplementation(function (this: Element) {
      return scroller(this) ? layout.width : 0;
    }),
    vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(function (this: Element) {
      return scroller(this) ? layout.height : 0;
    }),
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function (this: Element) {
      if (!scroller(this)) return 0;
      const list = this.querySelector<HTMLElement>("[data-virtual-list]");
      return list ? topOf(list) + listHeight(list) + layout.padBottom : 0;
    }),
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const rect = (top: number, height: number) =>
        ({ top, height, bottom: top + height, left: 0, right: layout.width, width: layout.width, x: 0, y: top }) as DOMRect;
      const view = viewOf(this);
      if (view) {
        const area = this.closest("[data-library-list]");
        return rect(topOf(this) - (area?.scrollTop ?? 0), listHeight(this as HTMLElement));
      }
      const parent = this.parentElement && viewOf(this.parentElement);
      if (parent) return rect(0, parent === "rows" ? layout.rowHeight : layout.tileHeight);
      return rect(0, scroller(this) ? layout.height : 0);
    }),
  ];
  const computed = window.getComputedStyle.bind(window);
  spies.push(
    vi.spyOn(window, "getComputedStyle").mockImplementation((el: Element, pseudo?: string | null) => {
      const style = computed(el, pseudo);
      const view = viewOf(el);
      if (!view) return style;
      return new Proxy(style, {
        get(target, key) {
          if (key === "rowGap") return view === "rows" ? "normal" : `${layout.tileGap}px`;
          if (key === "gridTemplateColumns") {
            return view === "rows" ? "none" : Array(columnsOf(el as HTMLElement)).fill("200px").join(" ");
          }
          const value = Reflect.get(target, key);
          return typeof value === "function" ? value.bind(target) : value;
        },
      });
    }) as never,
  );

  /** Run the animation frames asked for, and those they ask for in turn. */
  const frame = () => {
    act(() => {
      for (let i = 0; i < 4 && frames.length; i++) {
        const due = frames;
        frames = [];
        for (const f of due) f.cb(performance.now());
      }
    });
  };
  /** Tell every observer that what it watches changed size. */
  const resize = (change: Partial<LayoutOptions> = {}) => {
    Object.assign(layout, change);
    act(() => {
      for (const o of observers) {
        const entries = [...o.els].map(
          (target) => ({ target, contentRect: { width: layout.width, height: layout.height } }) as unknown as ResizeObserverEntry,
        );
        if (entries.length) o.cb(entries, o as unknown as ResizeObserver);
      }
    });
    frame();
  };
  const area = () => document.querySelector<HTMLElement>("[data-library-list]")!;
  const scrollTo = (top: number) => {
    act(() => {
      area().scrollTop = top;
      fireEvent.scroll(area());
    });
    frame();
  };
  const restore = () => {
    for (const spy of spies) spy.mockRestore();
    vi.unstubAllGlobals();
  };
  /** Every element some observer still watches. */
  const observed = () => [...observers].flatMap((o) => [...o.els]);
  return { layout, frame, resize, scrollTo, observed, restore };
}
