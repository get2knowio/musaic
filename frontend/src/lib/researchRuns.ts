/**
 * The one confirmation of "Research all" that may be under way (spec 015), kept
 * apart from the dialog that started it, so that closing the dialog does not
 * end it. Like `bulkRuns`, it owns the stream; the lists refresh on the `work`
 * events (rule 5).
 */
import { useSyncExternalStore } from "react";

import { confirmResearch } from "@/lib/api";
import type { ResearchConfirmResult } from "@/lib/types";

export type ResearchPhase =
  | "running"
  | "done"
  /** The collector pressed Stop. */
  | "stopped"
  /** The connection was lost: how far it got is not known to the end. */
  | "interrupted"
  /** Refused before anything was queued. */
  | "refused";

export interface ResearchRun {
  id: number;
  /** The title of the dialog that started it. */
  title: string;
  body: { preview_id: string; removed: string[]; hint: string | null };
  phase: ResearchPhase;
  /** The stream's `start` arrived. */
  started: boolean;
  done: number;
  total: number;
  result: ResearchConfirmResult | null;
  error: string | null;
}

let run: ResearchRun | null = null;
let abort: AbortController | null = null;
let seq = 0;
const listeners = new Set<() => void>();

function set(next: ResearchRun | null) {
  run = next;
  for (const l of listeners) l();
}

/** Apply a change, unless that run is no longer the one going on. */
function update(id: number, patch: Partial<ResearchRun>) {
  if (run?.id === id && run.phase === "running") set({ ...run, ...patch });
}

export const runningResearchRun = (): ResearchRun | null => (run?.phase === "running" ? run : null);

/** Start a confirmation and return its id; while one runs, that one's. */
export function startResearchRun(title: string, body: ResearchRun["body"]): number {
  if (run?.phase === "running") return run.id;
  const id = ++seq;
  const ctrl = new AbortController();
  abort = ctrl;
  set({ id, title, body, phase: "running", started: false, done: 0, total: 0, result: null, error: null });
  const lost = () => update(id, { phase: "interrupted" });
  confirmResearch(
    body,
    {
      onStart: (total) => update(id, { started: true, total }),
      onProgress: (done, total) => update(id, { done, total }),
      onDone: (result) => update(id, { phase: "done", result }),
    },
    ctrl.signal,
  ).then(lost, (error: Error & { status?: number }) => {
    // A status before the first event is a refusal: nothing was queued.
    if (error.status && !(run?.id === id && run.started)) {
      update(id, { phase: "refused", error: error.message });
    } else lost();
  });
  return id;
}

/** No further request is made; what was queued stays. */
export function stopResearchRun(id: number) {
  if (run?.id !== id || run.phase !== "running") return;
  abort?.abort();
  update(id, { phase: "stopped" });
}

export function useResearchRun(id: number | null): ResearchRun | null {
  const current = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => run,
  );
  return current && current.id === id ? current : null;
}

/** Test hook. */
export function resetResearchRuns() {
  abort?.abort();
  abort = null;
  set(null);
}
