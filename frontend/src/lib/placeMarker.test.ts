import { describe, expect, it } from "vitest";

import { applyMarker, chooseMarker, formatPosition, parsePosition } from "./placeMarker";
import { rowTop, totalHeight, type Geometry } from "./virtualRange";

const g: Geometry = {
  windowHeight: 700,
  windowWidth: 1280,
  entryHeight: 44,
  gap: 0,
  padTop: 16,
  padBottom: 16,
  columns: 1,
  known: true,
};
const ids = Array.from({ length: 1000 }, (_, i) => `a${i}`);
const index = (list: string[]) => new Map(list.map((id, i) => [id, i]));
const scrollTop = rowTop(500, g) - 10;
const choose = (over: { focusedId?: string; openId?: string }) =>
  chooseMarker({ geometry: g, scrollTop, ids, indexOf: index(ids), ...over });

describe("the place marker", () => {
  it("is the focused album, else the open one, while at least partly in view", () => {
    expect(choose({ focusedId: "a505", openId: "a503" })?.id).toBe("a505");
    expect(choose({ focusedId: "a9", openId: "a503" })?.id).toBe("a503");
    // Row 499 shows its lowest 34 px.
    expect(choose({ focusedId: "a499" })).toMatchObject({ id: "a499", offset: -34 });
  });

  it("else the first album fully in view", () => {
    expect(choose({ openId: "a9" })).toMatchObject({ id: "a500", offset: 10 });
    expect(chooseMarker({ geometry: { ...g, known: false }, scrollTop, ids, indexOf: index(ids) })).toBeNull();
  });

  it("is none at the very start, or past the albums among placeholders, but for a focused one", () => {
    const at = (scrollTop: number, focusedId?: string) =>
      chooseMarker({ geometry: g, scrollTop, ids, indexOf: index(ids), focusedId });
    expect(at(0)).toBeNull();
    expect(at(0, "a3")?.id).toBe("a3");
    expect(at(rowTop(1000, g))).toBeNull();
    expect(at(rowTop(1000, g) - 1)?.id).toBe("a999");
  });

  it.each<[string, Partial<Geometry>]>([
    ["width", { windowWidth: 700 }],
    ["height", { windowHeight: 300 }],
    ["columns", { columns: 3, gap: 16, entryHeight: 280 }],
    ["entry height", { entryHeight: 60 }],
  ])("is put back at the same offset after a change of %s", (_name, change) => {
    const marker = choose({})!;
    const next = { ...g, ...change };
    const top = applyMarker(marker, index(ids), ids.length, next)!;
    expect(rowTop(500, next) - top).toBe(marker.offset);
  });

  it("stays in view in a window that became shorter than its offset", () => {
    const marker = { id: ids[500], offset: 600 };
    const low = { ...g, windowHeight: 400 };
    const top = applyMarker(marker, index(ids), ids.length, low)!;
    expect(rowTop(500, low) - top).toBe(400 - low.entryHeight);
    // The offset itself is kept: the window grows back and so does it.
    expect(rowTop(500, g) - applyMarker(marker, index(ids), ids.length, g)!).toBe(600);
  });

  it("keeps an album cut off at the bottom as it is, until a change would show less of it", () => {
    const marker = { id: ids[500], offset: 676, below: -20 };
    const put = (change: Partial<Geometry>, m: Parameters<typeof applyMarker>[0] = marker) => {
      const next = { ...g, ...change };
      return rowTop(500, next) - applyMarker(m, index(ids), ids.length, next)!;
    };
    expect(put({})).toBe(676);
    expect(put({ windowHeight: 720 })).toBe(676);
    expect(put({ windowHeight: 680 })).toBe(680 - 44);
    // Cut off at the top, and then too short to reach into the window.
    expect(put({ entryHeight: 30 }, { id: ids[500], offset: -40, below: 696 })).toBe(0);
    expect(put({ entryHeight: 60 }, { id: ids[500], offset: -40, below: 696 })).toBe(-40);
  });

  it("follows albums inserted and removed above it", () => {
    const marker = choose({})!;
    const more = ["new", ...ids];
    expect(applyMarker(marker, index(more), more.length, g)).toBe(scrollTop + 44);
    const fewer = ids.slice(100);
    expect(applyMarker(marker, index(fewer), fewer.length, g)).toBe(scrollTop - 100 * 44);
  });

  it("is clamped to the list, and gone with its album", () => {
    const marker = choose({})!;
    const short = ids.slice(490, 502);
    expect(applyMarker(marker, index(short), short.length, g)).toBe(Math.max(0, totalHeight(12, g) - 700));
    expect(applyMarker(marker, index([]), 0, g)).toBeNull();
  });
});

describe("the remembered position", () => {
  it("round-trips, and reads a bare number as the offset", () => {
    const p = { id: "a1", offset: -4, top: 120 };
    expect(parsePosition(formatPosition(p))).toEqual(p);
    expect(parsePosition(formatPosition({ top: 7 }))).toEqual({ top: 7 });
    expect(parsePosition(formatPosition({ ...p, results: "q" }))).toEqual({ ...p, results: "q" });
    expect(parsePosition(formatPosition({ ...p, below: -3 }))).toEqual({ ...p, below: -3 });
    expect(parsePosition("300")).toEqual({ top: 300 });
    expect(parsePosition("0")).toEqual({ top: 0 });
  });

  it.each([null, "", "nonsense", "{", '{"v":2,"top":1}', "null"])("reads %s as nothing", (raw) => {
    expect(parsePosition(raw)).toBeNull();
  });
});
