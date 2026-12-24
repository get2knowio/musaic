/**
 * Review at size, with a fake layout (jsdom lays nothing out): only a window
 * of rows is drawn whatever their number, scrolling asks the server nothing,
 * every row is reachable by keyboard and an opened row leaves no gap.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn(), warning: vi.fn() }),
}));

import { clearPass } from "@/lib/reviewPass";
import { albumRow, findingItem, snapshot } from "@/test/reviewSnapshot";
import { expand, renderReview, rows } from "@/test/reviewHarness";

const ROW = 72;
const OPEN = 400;
const HEIGHT = 600;
const TOP = 100;

let restore: () => void = () => {};
let frames: FrameRequestCallback[] = [];

beforeEach(() => {
  sessionStorage.clear();
  const scroller = (el: Element) => el.hasAttribute("data-review-scroll");
  const isList = (el: Element) => el.getAttribute("aria-label") === "Review items";
  const childHeight = (c: Element) =>
    c.hasAttribute("data-spacer")
      ? parseFloat((c as HTMLElement).style.height)
      : c.querySelector('button[aria-expanded="true"]')
        ? OPEN
        : ROW;
  const listHeight = (list: Element) => [...list.children].reduce((n, c) => n + childHeight(c), 0);
  const spies = [
    vi.spyOn(Element.prototype, "clientWidth", "get").mockImplementation(function (this: Element) {
      return scroller(this) ? 900 : 0;
    }),
    vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(function (this: Element) {
      return scroller(this) ? HEIGHT : 0;
    }),
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function (this: Element) {
      const list = scroller(this) ? this.querySelector('[aria-label="Review items"]') : null;
      return list ? TOP + listHeight(list) : 0;
    }),
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const rect = (top: number, height: number) =>
        ({ top, height, bottom: top + height, left: 0, right: 900, width: 900, x: 0, y: top }) as DOMRect;
      if (isList(this)) return rect(TOP - (this.closest("[data-review-scroll]")?.scrollTop ?? 0), listHeight(this));
      if (this.parentElement && isList(this.parentElement)) return rect(0, childHeight(this));
      return rect(0, scroller(this) ? HEIGHT : 0);
    }),
  ];
  frames = [];
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  restore = () => spies.forEach((s) => s.mockRestore());
});
afterEach(() => {
  restore();
  clearPass();
  vi.unstubAllGlobals();
});

const id = (i: number) => `m${String(i).padStart(5, "0")}`;
const many = (n: number) =>
  snapshot({ albums: Array.from({ length: n }, (_, i) => albumRow(id(i), [findingItem(i + 1, "track-gaps", "warn", "Gap")])) });

const scroller = () => document.querySelector<HTMLElement>("[data-review-scroll]")!;
const scrollTo = (top: number) => {
  act(() => {
    scroller().scrollTop = top;
    fireEvent.scroll(scroller());
  });
  act(() => frames.splice(0).forEach((f) => f(0)));
};
/** The list's full height: rows drawn plus spacers. */
const listHeight = () =>
  document.querySelector('[aria-label="Review items"]')!.getBoundingClientRect().height;
const title = (i: number) =>
  document.querySelector<HTMLElement>(`[data-review-row="${id(i)}"] a[data-row-title]`)!;

describe("a large Review", () => {
  it.each([300, 3000])("draws the same window of %i rows, at the top, middle and end", (n) => {
    const h = renderReview(many(n), { findings: [] });
    // 10 rows fit (with the cut one), and half as many again on each side.
    expect(rows().length).toBeLessThanOrEqual(22);
    expect(listHeight()).toBe(n * ROW);
    scrollTo((n / 2) * ROW);
    expect(rows().length).toBeLessThanOrEqual(22);
    expect(rows()[0]!.getAttribute("aria-setsize")).toBe(String(n));
    scrollTo(n * ROW);
    expect(rows().at(-1)!.getAttribute("data-review-row")).toBe(id(n - 1));
    scrollTo(0);
    expect(rows()[0]!.getAttribute("data-review-row")).toBe(id(0));
    expect(h.sent).toEqual([]);
  });

  it("reaches the last row by keyboard, and back", async () => {
    renderReview(many(3000), { findings: [] });
    act(() => title(0).focus());
    fireEvent.keyDown(title(0), { key: "End" });
    await waitFor(() => expect(document.activeElement).toBe(title(2999)));
    fireEvent.keyDown(title(2999), { key: "Home" });
    await waitFor(() => expect(document.activeElement).toBe(title(0)));
  });

  it("keeps the focused row drawn, and tabs from it to the next row", async () => {
    renderReview(many(3000), { findings: [] });
    act(() => title(0).focus());
    scrollTo(1500 * ROW);
    expect(title(0)).toBeTruthy();
    const controls = title(0).closest("li")!.querySelectorAll<HTMLElement>("a[href], button:not([disabled])");
    fireEvent.keyDown(controls[controls.length - 1]!, { key: "Tab" });
    await waitFor(() => expect(title(1).closest("li")!.contains(document.activeElement)).toBe(true));
  });

  it("leaves no gap or overlap around an opened row", () => {
    renderReview(many(3000), { findings: [] });
    expand(id(2));
    expect(listHeight()).toBe(3000 * ROW + (OPEN - ROW));
    scrollTo(1500 * ROW);
    // Still drawn, so that what is open in it is not lost.
    expect(title(2)).toBeTruthy();
    expect(listHeight()).toBe(3000 * ROW + (OPEN - ROW));
    scrollTo(0);
    expect(listHeight()).toBe(3000 * ROW + (OPEN - ROW));
  });

  it("returns to the top under a filter", () => {
    renderReview(many(3000), { findings: [] });
    scrollTo(1500 * ROW);
    fireEvent.click(within(screen.getByRole("navigation", { name: "Filters" })).getByRole("button", { name: /^Track gaps/ }));
    expect(scroller().scrollTop).toBe(0);
    expect(rows()[0]!.getAttribute("data-review-row")).toBe(id(0));
  });
});

describe("a row with its checkbox", () => {
  it("keeps the one closed height, and as many rows are drawn", () => {
    renderReview(many(500), { findings: [] });
    const boxes = rows().map((r) => r.querySelector<HTMLInputElement>('input[type="checkbox"]'));
    expect(boxes.every(Boolean)).toBe(true);
    expect(rows().length).toBeLessThan(40);
    // The height is the box's own, so the checkbox sits inside it, on the
    // title's line.
    for (const b of boxes) {
      expect(b!.closest("[data-review-row] > div")!.className).toContain("h-[6.75rem]");
    }
  });
});
