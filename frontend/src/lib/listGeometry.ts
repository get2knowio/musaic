/**
 * The only place the Library list and the Review list read layout from the
 * page. Everything else works with the numbers (`lib/virtualRange.ts`); tests
 * fake these reads (`test/layout.ts`).
 */
import type { Geometry } from "./virtualRange";

export const UNMEASURED: Geometry = {
  windowHeight: 0,
  windowWidth: 0,
  entryHeight: 0,
  gap: 0,
  padTop: 0,
  padBottom: 0,
  columns: 0,
  known: false,
};

/** The size of the scrolling element: cheap, for spotting a resize in flight. */
export function windowSize(scroller: HTMLElement): { width: number; height: number } {
  return { width: scroller.clientWidth, height: scroller.clientHeight };
}

/** Scroll, and say where the browser put it. */
export function scrollWindow(scroller: HTMLElement, top: number): number {
  scroller.scrollTop = top;
  return scroller.scrollTop;
}

/** The height of one element: the opened row of the Review list. */
export function readHeight(el: Element): number {
  return el.getBoundingClientRect().height;
}

export function readGeometry(
  scroller: HTMLElement,
  list: HTMLElement,
  /** 1 in rows view, the collector's choice, or null for the grid's own count. */
  fixedColumns: number | null,
): Geometry {
  const { width, height } = windowSize(scroller);
  // Not the focused entry held outside the range: it is placed on its own.
  const entry = list.querySelector<HTMLElement>(":scope > :not([data-pinned])");
  const entryHeight = entry?.getBoundingClientRect().height ?? 0;
  const style = getComputedStyle(list);
  const gap = parseFloat(style.rowGap) || 0;
  // The resolved template lists one length per column the browser made.
  const tracks = style.gridTemplateColumns ?? "";
  const columns = fixedColumns ?? (/^(\s*[\d.]+px)+\s*$/.test(tracks) ? tracks.trim().split(/\s+/).length : 0);
  const box = list.getBoundingClientRect();
  const padTop = Math.max(0, box.top - scroller.getBoundingClientRect().top + scroller.scrollTop);
  const padBottom = Math.max(0, scroller.scrollHeight - padTop - box.height);
  return {
    windowHeight: height,
    windowWidth: width,
    entryHeight,
    gap,
    padTop,
    padBottom,
    columns,
    known: height > 0 && entryHeight > 0 && columns > 0,
  };
}

export function sameGeometry(a: Geometry, b: Geometry): boolean {
  return (Object.keys(a) as (keyof Geometry)[]).every((k) =>
    typeof a[k] === "number" ? Math.abs((a[k] as number) - (b[k] as number)) < 0.5 : a[k] === b[k],
  );
}

/** Those of `elements` seen in `scroller` now; all of them where nothing can
 *  be measured. */
export function onScreen(scroller: HTMLElement, elements: Iterable<HTMLElement>): HTMLElement[] {
  const view = scroller.getBoundingClientRect();
  return [...elements].filter((el) => {
    if (view.height <= 0) return true;
    const at = el.getBoundingClientRect();
    return at.bottom > view.top && at.top < view.bottom;
  });
}
