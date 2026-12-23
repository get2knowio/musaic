/**
 * Keeping one's place in the Library list: the album held on to while the
 * list's layout or content changes, and the value remembered per view. Pure.
 * Contract: specs/010-virtualized-album-list/contracts/place-keeping.md.
 */
import { clampScroll, rowPitch, rowTop, type Geometry } from "./virtualRange";

export interface Marker {
  id: string;
  /** From the top of the window to the top of the album's row. */
  offset: number;
  /** From the bottom of the row to the bottom of the window, negative when the
   *  row was cut off there. */
  below?: number;
}

export function chooseMarker({
  geometry: g,
  scrollTop,
  ids,
  indexOf,
  focusedId,
  openId,
}: {
  geometry: Geometry;
  scrollTop: number;
  ids: readonly string[];
  indexOf: ReadonlyMap<string, number>;
  focusedId?: string | null;
  openId?: string | null;
}): Marker | null {
  if (!g.known || ids.length === 0) return null;
  const at = (id: string): Marker => {
    const offset = rowTop(indexOf.get(id)!, g) - scrollTop;
    return { id, offset, below: g.windowHeight - offset - g.entryHeight };
  };
  // The focused album, else the open one, when at least partly in view.
  for (const id of [focusedId, openId]) {
    const index = id ? indexOf.get(id) : undefined;
    if (index === undefined) continue;
    const top = rowTop(index, g);
    if (top + g.entryHeight > scrollTop && top < scrollTop + g.windowHeight) return at(id!);
  }
  // At the very start the start is the place, whatever a scan puts there.
  if (scrollTop <= 0) return null;
  // Else the first entry fully in view from the top.
  const row = Math.max(0, Math.ceil((scrollTop - g.padTop) / rowPitch(g)));
  const index = Math.min(ids.length - 1, row * g.columns);
  // Scrolled past the albums, among a scan's placeholders: none to hold.
  if (rowTop(index, g) + g.entryHeight <= scrollTop) return null;
  return at(ids[index]);
}

/**
 * The scroll offset that puts the marker back, or null when its album left.
 * The same place in the window, unless a window or an entry of another height
 * would leave less of the album in view there: then all of it is shown.
 */
export function applyMarker(
  marker: Pick<Marker, "id" | "offset" | "below">,
  indexOf: ReadonlyMap<string, number>,
  entries: number,
  g: Geometry,
): number | null {
  const index = indexOf.get(marker.id);
  if (index === undefined) return null;
  let offset = marker.offset;
  const below = g.windowHeight - offset - g.entryHeight;
  if (below < Math.min(0, marker.below ?? 0) - 0.5) offset = Math.max(0, g.windowHeight - g.entryHeight);
  else if (offset + g.entryHeight < 1) offset = 0;
  return clampScroll(rowTop(index, g) - offset, entries, g);
}

export interface Position {
  id?: string;
  offset?: number;
  below?: number;
  /** The scroll offset, used when the album is not in the results. */
  top: number;
  /** The search, collection and sort it was left in. */
  results?: string;
}

export const formatPosition = (p: Position) =>
  JSON.stringify({ v: 1, id: p.id, offset: p.offset, below: p.below, top: p.top, results: p.results });

export function parsePosition(raw: string | null): Position | null {
  if (!raw) return null;
  // Written before this format: a bare number.
  if (/^\d+(\.\d+)?$/.test(raw)) return { top: Number(raw) };
  try {
    const value = JSON.parse(raw) as Record<string, unknown> | null;
    if (!value || value.v !== 1 || typeof value.top !== "number") return null;
    const results = typeof value.results === "string" ? { results: value.results } : {};
    return typeof value.id === "string" && typeof value.offset === "number"
      ? {
          id: value.id,
          offset: value.offset,
          ...(typeof value.below === "number" ? { below: value.below } : {}),
          top: value.top,
          ...results,
        }
      : { top: value.top, ...results };
  } catch {
    return null;
  }
}
