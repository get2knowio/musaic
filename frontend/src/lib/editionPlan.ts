/**
 * The collector's ticks in a preview of changes. The set holds what they do
 * not want, so another edition starts empty. Unticking takes every dependent
 * along (from `requires`); ticking a prerequisite again brings its dependents
 * back unticked (FR-024, FR-025).
 */
import { changeName } from "@/lib/editionWords";
import type { PlanChange, RemovedChange } from "@/lib/types";

export type Ticks = ReadonlySet<string>;

export const NO_TICKS: Ticks = new Set();

/** The ticks after `id` is ticked or unticked, given the changes on screen. */
export function toggle(ticks: Ticks, id: string, ticked: boolean, changes: readonly PlanChange[]): Ticks {
  const next = new Set(ticks);
  if (ticked) {
    const requires = changes.find((c) => c.id === id)?.requires ?? [];
    if (!requires.some((r) => next.has(r))) next.delete(id);
    return next;
  }
  next.add(id);
  for (let grew = true; grew; ) {
    grew = false;
    for (const c of changes) {
      if (!next.has(c.id) && c.requires.some((r) => next.has(r))) {
        next.add(c.id);
        grew = true;
      }
    }
  }
  return next;
}

/** The same in Manual, where the set holds what they do want: ticking takes
 *  what the change needs along, unticking what depends on it. */
export function toggleOnly(ticks: Ticks, id: string, ticked: boolean, changes: readonly PlanChange[]): Ticks {
  const next = new Set(ticks);
  if (ticked) {
    const add = (wanted: string) => {
      if (next.has(wanted)) return;
      next.add(wanted);
      for (const r of changes.find((c) => c.id === wanted)?.requires ?? []) add(r);
    };
    add(id);
    return next;
  }
  const drop = (gone: string) => {
    if (!next.delete(gone)) return;
    for (const c of changes) if (c.requires.includes(gone)) drop(c.id);
  };
  drop(id);
  return next;
}

/** As the request sends it: sorted, so one selection has one query key. */
export function untickedFor(ticks: Ticks): string[] {
  return [...ticks].sort();
}

/** One sentence per change the server left out: what went, and what it needed.
 *  `changes` are the rows of the answer, where the prerequisite still is. */
export function removedSentence(removed: readonly RemovedChange[], changes: readonly PlanChange[]): string[] {
  return removed.map((r) => {
    const needed = changes.find((c) => c.id === r.needed) ?? removed.find((c) => c.id === r.needed);
    return `Removed the ${changeName(r)}: it needs the ${needed ? changeName(needed) : "change you unticked"}.`;
  });
}
