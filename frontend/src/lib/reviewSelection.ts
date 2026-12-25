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

/** Drop the albums the view no longer lists; answers how many. */
export function pruneSelection(keep: ReadonlySet<string>): number {
  const dropped = [...selected].filter((id) => !keep.has(id)).length;
  if (dropped > 0) set(new Set([...selected].filter((id) => keep.has(id))));
  return dropped;
}

/** The view shown: another one than before clears the selection; answers
 *  whether it did. */
export function selectFor(key: string): boolean {
  const cleared = view !== null && view !== key && selected.size > 0;
  if (cleared) set(new Set());
  view = key;
  return cleared;
}

export function useSelectedAlbums(): ReadonlySet<string> {
  return useSyncExternalStore((l) => {
    listeners.add(l);
    return () => listeners.delete(l);
  }, selectedAlbums);
}
