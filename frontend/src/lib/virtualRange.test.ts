import { describe, expect, it } from "vitest";

import {
  drawnRange,
  marginRows,
  pageRows,
  revealOffset,
  rowCount,
  rowHeight,
  rowPitch,
  rowTop,
  totalHeight,
  visibleRows,
  type Geometry,
  type ViewKind,
} from "./virtualRange";

const geometry = (view: ViewKind, windowHeight: number, columns: number): Geometry => ({
  windowHeight,
  windowWidth: 1280,
  entryHeight: view === "rows" ? 44 : 280,
  gap: view === "rows" ? 0 : 16,
  padTop: 16,
  padBottom: 16,
  columns,
  known: true,
});

/** contracts/drawn-range.md: view, window, columns, visibleRows, margin, most links. */
const TABLE: [ViewKind, number, number, number, number, number][] = [
  ["rows", 700, 1, 17, 9, 35],
  ["rows", 300, 1, 8, 4, 16],
  ["tiles", 700, 5, 4, 2, 40],
  ["tiles", 300, 3, 3, 2, 21],
];

const drawn = (view: ViewKind, entries: number, g: Geometry, scrollTop: number) => {
  const r = drawnRange({ view, entries, geometry: g, scrollTop });
  return { ...r, count: r.lastIndex - r.firstIndex + 1 };
};

describe("drawn range", () => {
  it.each(TABLE)("%s in a %i px window, %i columns", (view, height, columns, visible, margin, most) => {
    const g = geometry(view, height, columns);
    expect(visibleRows(g)).toBe(visible);
    expect(marginRows(visible, view)).toBe(margin);
    expect((visible + 2 * margin) * columns).toBe(most);
    const middle = drawn(view, 10_000, g, 100 * rowPitch(g) + g.padTop);
    expect(middle.count).toBe(most);
    expect(drawn(view, 1_000, g, 100 * rowPitch(g) + g.padTop).count).toBe(most);
  });

  it("pages by the rows that fit beside the margin, never by none", () => {
    const rows = (view: ViewKind, height: number) => pageRows(geometry(view, height, 1));
    expect([rows("rows", 700), rows("rows", 448), rows("rows", 447), rows("rows", 20)]).toEqual([15, 10, 9, 1]);
    expect([rows("tiles", 700), rows("tiles", 584), rows("tiles", 583), rows("tiles", 100)]).toEqual([2, 2, 1, 1]);
  });

  it.each([0, 1, 7, 1000, 10_000])("%i entries: rows, indexes and paddings add up", (entries) => {
    for (const columns of [1, 3, 4, 5, 6, 7]) {
      const view: ViewKind = columns === 1 ? "rows" : "tiles";
      const g = geometry(view, 700, columns);
      const end = totalHeight(entries, g);
      for (const offset of [-50, 0, end / 2, end - g.windowHeight, end + 5000]) {
        const r = drawn(view, entries, g, offset);
        if (entries === 0) {
          expect(r.count).toBe(0);
          continue;
        }
        const visible = visibleRows(g);
        expect(r.count).toBeGreaterThan(0);
        expect(r.count).toBeLessThanOrEqual((visible + 2 * marginRows(visible, view)) * columns);
        expect(r.firstIndex).toBe(r.firstRow * columns);
        expect(r.lastIndex).toBeLessThan(entries);
        const rows = r.lastRow - r.firstRow + 1;
        expect(r.padBefore + rows * rowPitch(g) - g.gap + r.padAfter + g.padTop + g.padBottom).toBe(end);
      }
    }
  });

  it("holds the partial last row", () => {
    const g = geometry("tiles", 700, 3);
    const r = drawn("tiles", 7, g, 0);
    expect([r.lastRow, r.lastIndex]).toEqual([2, 6]);
  });

  it("draws the first batch while layout is unknown", () => {
    const unknown = { ...geometry("rows", 700, 1), known: false };
    expect(drawn("rows", 10_000, unknown, 5000).count).toBe(24);
    expect(drawn("rows", 5, unknown, 0).count).toBe(5);
    expect(drawn("tiles", 10_000, { ...unknown, columns: 0 }, 0).count).toBe(28);
    expect(drawn("tiles", 10_000, { ...unknown, columns: 3 }, 0).count).toBe(12);
    expect(drawn("rows", 10_000, unknown, 5000).padAfter).toBe(0);
  });

  it("draws one row in a window lower than an entry", () => {
    expect(drawn("tiles", 100, geometry("tiles", 10, 3), 0).count).toBeGreaterThanOrEqual(3);
  });

  it.each(TABLE)("%s %i px: never over the limit while scrolling 10,000", (view, height, columns, _v, _m, most) => {
    const g = geometry(view, height, columns);
    const end = totalHeight(10_000, g) - height;
    let worst = 0;
    for (let top = 0; top <= end; top += rowPitch(g) / 3) worst = Math.max(worst, drawn(view, 10_000, g, top).count);
    expect(worst).toBe(most);
  });

  it.each(TABLE)("%s %i px: every album can be revealed", (view, height, columns) => {
    const g = geometry(view, height, columns);
    let top = 0;
    const bad: number[] = [];
    for (let i = 0; i < 10_000; i++) {
      top = revealOffset(i, 10_000, g, top);
      const r = drawn(view, 10_000, g, top);
      const fits = rowTop(i, g) >= top && rowTop(i, g) + g.entryHeight <= top + height;
      if (!fits || i < r.firstIndex || i > r.lastIndex) bad.push(i);
    }
    expect(bad).toEqual([]);
  });

  it("does not move for an entry already in view, and clamps to the ends", () => {
    const g = geometry("rows", 700, 1);
    expect(revealOffset(3, 100, g, 0)).toBe(0);
    expect(revealOffset(0, 100, g, 900)).toBe(rowTop(0, g) - 8);
    expect(revealOffset(99, 100, g, 0)).toBe(totalHeight(100, g) - 700 - 8);
    expect(revealOffset(50, 100, g, 0, "start")).toBe(rowTop(50, g) - 8);
    expect(rowCount(10_000, 3)).toBe(3334);
  });
});

describe("one opened row", () => {
  const g: Geometry = {
    windowHeight: 500,
    windowWidth: 800,
    entryHeight: 50,
    gap: 0,
    padTop: 20,
    padBottom: 10,
    columns: 1,
    known: true,
  };
  const open = (index: number, height = 450): Geometry => ({ ...g, expanded: { index, height } });

  it.each([0, 7, 500, 999])("at %i: every row's place and the total height follow", (index) => {
    const o = open(index);
    expect(totalHeight(1000, o)).toBe(totalHeight(1000, g) + 400);
    expect(rowTop(index, o)).toBe(rowTop(index, g));
    if (index < 999) expect(rowTop(index + 1, o)).toBe(rowTop(index, o) + 450);
    if (index > 0) expect(rowTop(index - 1, o)).toBe(rowTop(index - 1, g));
  });

  it.each([
    [0, 0],
    [7, 0],
    [7, 370],
    [7, 600],
    [500, 10_000],
    [999, 49_000],
  ])("at %i, scrolled to %i: the drawn rows cover the window with no gap", (index, scrollTop) => {
    const o = open(index);
    const r = drawnRange({ view: "rows", entries: 1000, geometry: o, scrollTop });
    const top = Math.min(scrollTop, totalHeight(1000, o) - o.windowHeight);
    expect(o.padTop + r.padBefore).toBe(rowTop(r.firstIndex, o));
    expect(rowTop(r.firstIndex, o)).toBeLessThanOrEqual(Math.max(top, o.padTop));
    const lastBottom = rowTop(r.lastIndex, o) + rowHeight(r.lastIndex, o);
    expect(lastBottom).toBeGreaterThanOrEqual(Math.min(top + o.windowHeight, totalHeight(1000, o) - o.padBottom));
    expect(lastBottom + r.padAfter + o.padBottom).toBe(totalHeight(1000, o));
  });

  it("is revealed by its own height", () => {
    const o = open(7);
    // Fully in view: left alone.
    expect(revealOffset(7, 1000, o, rowTop(7, o) - 10)).toBe(rowTop(7, o) - 10);
    // Below the window: its bottom is brought in.
    expect(revealOffset(7, 1000, o, 0)).toBe(rowTop(7, o) + 450 + 8 - 500);
    expect(revealOffset(20, 1000, o, 0)).toBe(rowTop(20, o) + 50 + 8 - 500);
  });
});
