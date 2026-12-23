import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { installLayout } from "@/test/layout";
import { readGeometry, sameGeometry, UNMEASURED } from "./listGeometry";

let fake: ReturnType<typeof installLayout>;
beforeEach(() => {
  fake = installLayout({ width: 900, height: 600 });
});
afterEach(() => {
  fake.restore();
  document.body.replaceChildren();
});

function page(view: "rows" | "tiles", entries: number) {
  const scroller = document.createElement("div");
  scroller.setAttribute("data-library-list", "");
  const list = document.createElement("div");
  list.setAttribute("data-virtual-list", view);
  for (let i = 0; i < entries; i++) list.append(document.createElement("div"));
  scroller.append(list);
  document.body.append(scroller);
  return { scroller, list };
}

describe("readGeometry", () => {
  it("reads the window, the entry, the gap, the columns and the space above", () => {
    const { scroller, list } = page("tiles", 12);
    scroller.scrollTop = 100;
    expect(readGeometry(scroller, list, null)).toEqual({
      windowHeight: 600,
      windowWidth: 900,
      entryHeight: 280,
      gap: 16,
      padTop: 16,
      padBottom: 16,
      columns: 5,
      known: true,
    });
  });

  it("takes a fixed column count, and one column of rows", () => {
    const tiles = page("tiles", 3);
    expect(readGeometry(tiles.scroller, tiles.list, 3).columns).toBe(3);
    document.body.replaceChildren();
    const rows = page("rows", 3);
    expect(readGeometry(rows.scroller, rows.list, 1)).toMatchObject({ entryHeight: 44, gap: 0, padTop: 49 });
  });

  it.each([
    ["no entry", 0, {}],
    ["no window", 3, { height: 0 }],
    ["no entry height", 3, { rowHeight: 0 }],
  ])("is unknown with %s", (_n, entries, change) => {
    Object.assign(fake.layout, change);
    const { scroller, list } = page("rows", entries);
    expect(readGeometry(scroller, list, 1).known).toBe(false);
  });

  it("tells whether anything changed", () => {
    expect(sameGeometry(UNMEASURED, { ...UNMEASURED })).toBe(true);
    expect(sameGeometry(UNMEASURED, { ...UNMEASURED, windowWidth: 3 })).toBe(false);
  });
});
