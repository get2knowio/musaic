/**
 * The albums the collector selected in Review (spec 015), by album id and never
 * by what is drawn. Held in memory, in the manner of `reviewPass`: it follows a
 * renamed album, is cleared by another filter and is gone on leaving Review.
 */
import { useSyncExternalStore } from "react";

let selected: ReadonlySet<string> = new Set();
/** The view the selection was made in. */
let view: string | null = null;
const listeners = new Set<() => void>();

function set(next: ReadonlySet<string>) {
  selected = next;
  for (const l of listeners) l();
}

export const selectedAlbums = (): ReadonlySet<string> => selected;

export function toggleSelected(id: string) {
  const next = new Set(selected);
  if (!next.delete(id)) next.add(id);
  set(next);
}

export function selectAll(ids: Iterable<string>) {
  set(new Set([...selected, ...ids]));
}

export function clearSelection() {
  view = null;
  if (selected.size > 0) set(new Set());
}

/** An album was renamed, or merged into another: two become one. */
export function noteSelectionRename(from: string, to: string) {
  if (!from || !to || from === to || !selected.has(from)) return;
  set(new Set([...selected].map((id) => (id === from ? to : id))));
}

/** Drop the albums the view no longer lists. */
export function pruneSelection(keep: ReadonlySet<string>) {
  if ([...selected].some((id) => !keep.has(id))) set(new Set([...selected].filter((id) => keep.has(id))));
}

/** The view shown: another one than before clears the selection. */
export function selectFor(key: string) {
  if (view !== null && view !== key && selected.size > 0) set(new Set());
  view = key;
}

export function useSelectedAlbums(): ReadonlySet<string> {
  return useSyncExternalStore((l) => {
    listeners.add(l);
    return () => listeners.delete(l);
  }, selectedAlbums);
}
