/**
 * What approving would write, by what it affects, and the one control that
 * approves. Nothing else approves: not Enter in a field, not a tick, not the
 * choice of an edition.
 */
import { useId } from "react";

import type { Blocked, ChangePlan } from "@/lib/types";

const BLOCKED: Record<Blocked, string> = {
  album_missing: "The album's folder is not there.",
  save_unfinished: "An interrupted save of this album is not finished.",
  stale: "This is out of date.",
  nothing_selected: "Nothing is selected.",
};

/** Why the preview on screen cannot be approved, or `null` when it can. */
export function whyNot(plan: ChangePlan | null, current: boolean, stale: boolean): string | null {
  if (stale) return BLOCKED.stale;
  if (!plan || !current) return "The changes are still being worked out.";
  if (plan.blocked) return BLOCKED[plan.blocked];
  return plan.approval ? null : BLOCKED.nothing_selected;
}

export function ApprovalSummary({ plan }: { plan: ChangePlan }) {
  const id = useId();
  const { catalog, tags, names, beside } = plan.effects;
  const fetched = plan.changes.some(
    (c) => c.kind === "cover" && c.ticked && c.source !== "collector" && c.cover?.new,
  );
  return (
    <section aria-labelledby={id} className="border border-line rounded-md bg-panel-2 px-3 py-2 text-sm space-y-1">
      <h3 id={id} className="font-semibold">
        What approving saves
      </h3>
      <ul>
        <li>Catalog entries: {catalog}</li>
        <li>Music files with changed tags or artwork: {tags}</li>
        <li>Files renamed: {names}</li>
        <li>Files beside the music: {beside}</li>
      </ul>
      <p className="text-fg-2">A catalog backup cannot undo changes to music files.</p>
      {fetched && <p className="text-fg-2">The full-size cover is fetched when you approve.</p>}
    </section>
  );
}

export function ApproveButton({
  unavailable,
  pending,
  onApprove,
}: {
  unavailable: string | null;
  pending: boolean;
  onApprove: () => void;
}) {
  const id = useId();
  const off = unavailable !== null || pending;
  return (
    <>
      {unavailable !== null && (
        <span id={id} className="text-xs text-fg-3 mr-auto min-w-0">
          {unavailable}
        </span>
      )}
      <button
        type="button"
        className="h-8 px-3 rounded bg-accent text-accent-fg text-sm font-medium hover:opacity-90 aria-disabled:opacity-60 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
        aria-disabled={off}
        aria-describedby={unavailable !== null ? id : undefined}
        // A held key repeats; one press is one approval.
        onKeyDown={(e) => {
          if (e.repeat) e.preventDefault();
        }}
        onClick={() => {
          if (!off) onApprove();
        }}
      >
        {pending ? "Approving…" : "Approve"}
      </button>
    </>
  );
}
