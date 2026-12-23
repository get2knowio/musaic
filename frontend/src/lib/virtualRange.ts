/**
 * The arithmetic of the Library list's drawn range: which entries of the
 * results are in the page for a window and a scroll offset, and where a row
 * is. Pure; layout is read only in `lib/listGeometry.ts`.
 * Contract: specs/010-virtualized-album-list/contracts/drawn-range.md.
 */
export type ViewKind = "rows" | "tiles";

export interface Geometry {
  /** The scrolling element's client size. */
  windowHeight: number;
  windowWidth: number;
  /** One row, or one tile. */
  entryHeight: number;
  /** Space between rows. */
  gap: number;
  /** Space above the first row and below the last, inside the scrolling element. */
  padTop: number;
  padBottom: number;
  columns: number;
  /** False until layout has been measured; the first batch is drawn meanwhile. */
  known: boolean;
  /** One entry opened to its own height (the Review list, one column). */
  expanded?: { index: number; height: number };
}

export interface DrawnRange {
  /** Inclusive; `lastRow` < `firstRow` when nothing is drawn. */
  firstRow: number;
  lastRow: number;
  firstIndex: number;
  lastIndex: number;
  /** Heights standing in for the rows not drawn. */
  padBefore: number;
  padAfter: number;
}

/** Rows drawn before layout is known. */
export const FIRST_ROWS: Record<ViewKind, number> = { rows: 24, tiles: 4 };
/** Automatic tile columns not yet resolved count as the largest fixed count. */
export const UNRESOLVED_COLUMNS = 7;
/** Room kept beside a revealed entry, for its focus ring. */
const REVEAL_MARGIN = 8;

export const rowPitch = (g: Geometry) => g.entryHeight + g.gap;

export const rowCount = (entries: number, columns: number) => Math.ceil(entries / Math.max(1, columns));

/** One more than fit, for a row cut at both edges. */
export const visibleRows = (g: Geometry) => Math.ceil(g.windowHeight / rowPitch(g)) + 1;

/** How far Page Up and Page Down go: only the rows that fit beside a revealed
 *  entry's margin, so that no row between two pages goes by unseen. */
export const pageRows = (g: Geometry) =>
  Math.max(1, Math.floor((g.windowHeight - REVEAL_MARGIN + g.gap) / rowPitch(g)));

export function marginRows(visible: number, view: ViewKind): number {
  return Math.min(visible, Math.max(view === "rows" ? 3 : 1, Math.ceil(visible / 2)));
}

/** What the opened row adds to the list's height. */
const extra = (g: Geometry) => (g.expanded ? g.expanded.height - g.entryHeight : 0);
const expandedRow = (g: Geometry) => (g.expanded ? Math.floor(g.expanded.index / Math.max(1, g.columns)) : -1);

/** The height of the row holding `index`. */
export const rowHeight = (index: number, g: Geometry) =>
  g.expanded && Math.floor(index / g.columns) === expandedRow(g) ? g.expanded.height : g.entryHeight;

export function rowTop(index: number, g: Geometry): number {
  const row = Math.floor(index / g.columns);
  return g.padTop + row * rowPitch(g) + (g.expanded && row > expandedRow(g) ? extra(g) : 0);
}

/** The row at `y` below the top of the first. */
function rowAt(y: number, g: Geometry): number {
  const pitch = rowPitch(g);
  const open = expandedRow(g);
  if (open < 0 || y < open * pitch) return Math.floor(y / pitch);
  if (y < open * pitch + g.expanded!.height + g.gap) return open;
  return Math.floor((y - extra(g)) / pitch);
}

export function totalHeight(entries: number, g: Geometry): number {
  const rows = rowCount(entries, g.columns);
  return g.padTop + (rows ? rows * rowPitch(g) - g.gap + extra(g) : 0) + g.padBottom;
}

export function clampScroll(offset: number, entries: number, g: Geometry): number {
  return Math.max(0, Math.min(offset, totalHeight(entries, g) - g.windowHeight));
}

export function drawnRange({
  view,
  entries,
  geometry: g,
  scrollTop,
}: {
  view: ViewKind;
  /** Albums and placeholders. */
  entries: number;
  geometry: Geometry;
  scrollTop: number;
}): DrawnRange {
  const columns = g.columns > 0 ? g.columns : UNRESOLVED_COLUMNS;
  const rows = rowCount(entries, columns);
  if (rows === 0) return { firstRow: 0, lastRow: -1, firstIndex: 0, lastIndex: -1, padBefore: 0, padAfter: 0 };
  let firstRow = 0;
  let lastRow = Math.min(rows, FIRST_ROWS[view]) - 1;
  if (g.known) {
    const visible = visibleRows(g);
    const margin = marginRows(visible, view);
    const top = clampScroll(scrollTop, entries, g);
    const first = Math.max(0, Math.min(rows - 1, rowAt(top - g.padTop, g)));
    firstRow = Math.max(0, first - margin);
    lastRow = Math.min(rows - 1, first + visible - 1 + margin);
  }
  return {
    firstRow,
    lastRow,
    firstIndex: firstRow * columns,
    lastIndex: Math.min(entries, (lastRow + 1) * columns) - 1,
    padBefore: g.known ? rowTop(firstRow * columns, { ...g, columns }) - g.padTop : 0,
    padAfter: g.known
      ? (rows - 1 - lastRow) * rowPitch(g) + (expandedRow(g) > lastRow ? extra(g) : 0)
      : 0,
  };
}

/**
 * The scroll offset that brings `index` into view: `nearest` leaves an entry
 * that is fully in view alone, `start` puts its row at the top.
 */
export function revealOffset(
  index: number,
  entries: number,
  g: Geometry,
  scrollTop: number,
  align: "nearest" | "start" = "nearest",
): number {
  const top = rowTop(index, g);
  const bottom = top + rowHeight(index, g);
  if (align === "nearest" && top >= scrollTop && bottom <= scrollTop + g.windowHeight) return scrollTop;
  const above = align === "start" || top < scrollTop;
  const wanted = above
    ? top - REVEAL_MARGIN
    : Math.min(top - REVEAL_MARGIN, bottom + REVEAL_MARGIN - g.windowHeight);
  return clampScroll(wanted, entries, g);
}
