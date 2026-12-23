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
  const at = (id: string): Marker => ({ id, offset: rowTop(indexOf.get(id)!, g) - scrollTop });
  // The focused album, else the open one, when at least partly in view.
  for (const id of [focusedId, openId]) {
    const index = id ? indexOf.get(id) : undefined;
    if (index === undefined) continue;
    const top = rowTop(index, g);
    if (top + g.entryHeight > scrollTop && top < scrollTop + g.windowHeight) return at(id!);
  }
  // Else the first entry fully in view from the top.
  const row = Math.max(0, Math.ceil((scrollTop - g.padTop) / rowPitch(g)));
  return at(ids[Math.min(ids.length - 1, row * g.columns)]);
}

/** The scroll offset that puts the marker back, or null when its album left. */
export function applyMarker(
  marker: Marker,
  indexOf: ReadonlyMap<string, number>,
  entries: number,
  g: Geometry,
): number | null {
  const index = indexOf.get(marker.id);
  if (index === undefined) return null;
  // A window now shorter than the offset would leave the album below it.
  const offset = Math.min(marker.offset, Math.max(0, g.windowHeight - g.entryHeight));
  return clampScroll(rowTop(index, g) - offset, entries, g);
}

export interface Position {
  id?: string;
  offset?: number;
  /** The scroll offset, used when the album is not in the results. */
  top: number;
}

export const formatPosition = (p: Position) => JSON.stringify({ v: 1, id: p.id, offset: p.offset, top: p.top });

export function parsePosition(raw: string | null): Position | null {
  if (!raw) return null;
  // Written before this format: a bare number.
  if (/^\d+(\.\d+)?$/.test(raw)) return { top: Number(raw) };
  try {
    const value = JSON.parse(raw) as Record<string, unknown> | null;
    if (!value || value.v !== 1 || typeof value.top !== "number") return null;
    return typeof value.id === "string" && typeof value.offset === "number"
      ? { id: value.id, offset: value.offset, top: value.top }
      : { top: value.top };
  } catch {
    return null;
  }
}
