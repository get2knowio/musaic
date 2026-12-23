/**
 * One visit to Review (a pass): the rows put aside with "Skip for now", and
 * the albums renamed meanwhile, so that a row follows its album. Held in
 * memory only: never stored, never sent, and gone on leaving Review.
 */
import { useSyncExternalStore } from "react";

let skipped: ReadonlySet<string> = new Set();
const renames = new Map<string, string>();
const listeners = new Set<() => void>();

function set(next: ReadonlySet<string>) {
  skipped = next;
  for (const l of listeners) l();
}

export const skippedRows = (): ReadonlySet<string> => skipped;

export function skipRow(id: string) {
  set(new Set([...skipped, id]));
}

/** Bring back the rows named. */
export function unskipRows(ids: Iterable<string>) {
  const next = new Set(skipped);
  for (const id of ids) next.delete(id);
  set(next);
}

/** An album was renamed or merged into another. */
export function noteRename(from: string, to: string) {
  if (!from || !to || from === to) return;
  renames.set(from, to);
  // Renamed back: the old name is a row again.
  renames.delete(to);
  if (skipped.has(from)) set(new Set([...skipped].map((id) => (id === from ? to : id))));
}

/** The id a row goes by now, or null when it was not renamed. */
export function renamedTo(id: string): string | null {
  let to = renames.get(id) ?? null;
  for (let i = 0; to && renames.has(to) && i < renames.size; i++) to = renames.get(to)!;
  return to;
}

export function clearPass() {
  renames.clear();
  if (skipped.size > 0) set(new Set());
}

export function useSkippedRows(): ReadonlySet<string> {
  return useSyncExternalStore((l) => {
    listeners.add(l);
    return () => listeners.delete(l);
  }, skippedRows);
}
