/**
 * The Review list's window: of all its rows only those around the view are
 * drawn, plus the ones that must stay (the focused one, the opened one, the
 * one a link names), with spacers standing in for the rest. Closed rows have
 * one height; one opened row is measured. The arithmetic is
 * `lib/virtualRange.ts`, the page is read through `lib/listGeometry.ts`.
 */
import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";

import { readGeometry, readHeight, sameGeometry, scrollWindow, UNMEASURED } from "@/lib/listGeometry";
import { drawnRange, pageRows, revealOffset, rowTop, type Geometry } from "@/lib/virtualRange";

export type WindowPart = { index: number } | { gap: number; before: number };

/** The rows to draw, with a spacer for each run left out. */
function windowParts(drawn: readonly number[], total: number, shape: Geometry): WindowPart[] {
  if (!shape.known) return drawn.map((index) => ({ index }));
  const top = (i: number) => rowTop(i, shape) - shape.padTop;
  const bottom = (i: number) => top(i) + (shape.expanded?.index === i ? shape.expanded.height : shape.entryHeight);
  const parts: WindowPart[] = [];
  let next = 0;
  for (const index of drawn) {
    if (index > next) parts.push({ gap: top(index) - top(next), before: index });
    parts.push({ index });
    next = index + 1;
  }
  if (next < total) parts.push({ gap: bottom(total - 1) - top(next), before: total });
  return parts;
}

export function useRowWindow({
  scroller,
  list,
  ids,
  openId,
  keep,
}: {
  scroller: RefObject<HTMLElement | null>;
  list: RefObject<HTMLElement | null>;
  /** Every row's id, in order. */
  ids: readonly string[];
  /** The opened row, if any. */
  openId: string | null;
  /** Rows that stay drawn wherever they are. */
  keep: readonly (string | null)[];
}) {
  const [geometry, setGeometry] = useState<Geometry>(UNMEASURED);
  /** Layout has been looked at, whether or not it could be measured. */
  const [measured, setMeasured] = useState(false);
  const [openHeight, setOpenHeight] = useState(0);
  const [scrollTop, setScrollTop] = useState(0);
  const [, setResizes] = useState(0);

  const openIndex = openId === null ? -1 : ids.indexOf(openId);
  const shape: Geometry = {
    ...geometry,
    columns: 1,
    expanded: geometry.known && openIndex >= 0 && openHeight > 0 ? { index: openIndex, height: openHeight } : undefined,
  };
  const range = drawnRange({ view: "rows", entries: ids.length, geometry: shape, scrollTop });

  // After every commit: measure. Each update is guarded by what it changes.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    const el = scroller.current;
    const rows = list.current;
    if (!el || !rows) return;
    // With no plain row drawn there is nothing new to learn.
    if (rows.querySelector(":scope > :not([data-pinned])")) {
      const next = readGeometry(el, rows, 1);
      // Before paint, so that the first frame has its true height.
      // eslint-disable-next-line react-hooks/set-state-in-effect
      if (next.known && !sameGeometry(next, geometry)) setGeometry(next);
    }
    if (ids.length > 0) setMeasured(true);
    const open = openId === null ? null : rows.querySelector(`[data-review-row="${CSS.escape(openId)}"]`);
    const height = open ? readHeight(open) : 0;
    // Outside the drawn rows it cannot be read: what was read stands.
    if (open && Math.abs(height - openHeight) >= 0.5) setOpenHeight(height);
  });

  const hasRows = ids.length > 0;
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    let frame: number | null = null;
    const onScroll = () => {
      frame ??= requestAnimationFrame(() => {
        frame = null;
        setScrollTop(el.scrollTop);
      });
    };
    el.addEventListener("scroll", onScroll, { passive: true });
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => setResizes((n) => n + 1));
    observer?.observe(el);
    if (list.current) observer?.observe(list.current);
    return () => {
      el.removeEventListener("scroll", onScroll);
      observer?.disconnect();
      if (frame !== null) cancelAnimationFrame(frame);
    };
    // The list itself comes and goes with its rows.
  }, [scroller, list, hasRows]);

  const latest = useRef({ ids, shape });
  useLayoutEffect(() => {
    latest.current = { ids, shape };
  });

  /** Scroll the row into the window, at once. */
  const reveal = (id: string) => {
    const el = scroller.current;
    const { ids, shape } = latest.current;
    const index = ids.indexOf(id);
    if (!el || index < 0 || !shape.known) return;
    setScrollTop(scrollWindow(el, revealOffset(index, ids.length, shape, el.scrollTop)));
  };
  /** Draw for the offset just set on the scroller. */
  const sync = () => {
    if (scroller.current) setScrollTop(scroller.current.scrollTop);
  };

  const drawn = new Set<number>();
  for (let i = range.firstIndex; i <= range.lastIndex; i++) drawn.add(i);
  for (const id of [openId, ...keep]) {
    const i = id === null ? -1 : ids.indexOf(id);
    if (i >= 0) drawn.add(i);
  }
  const parts = windowParts([...drawn].sort((x, y) => x - y), ids.length, shape);

  return {
    parts,
    measured,
    reveal,
    sync,
    page: geometry.known ? pageRows(shape) : 10,
  };
}
