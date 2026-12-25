/**
 * Says, politely, how research moved between two reads of the work list
 * (spec 017, FR-014). It moves nothing. Mounted once; what another surface
 * already says is left to it.
 */
import { useState } from "react";
import { useLocation } from "react-router-dom";

import { useDelegatedWork } from "@/hooks/useDelegatedWork";
import type { DelegatedWorkItem } from "@/lib/api";
import { wasOwnCancel } from "@/lib/ownCancels";
import { counted } from "@/lib/researchWords";

/** What counts as a change: the state, and for a queued one whether it waits. */
const stateOf = (i: DelegatedWorkItem) => (i.state === "queued" && i.waitingForAgent ? "waiting" : i.state);

function phrase(i: DelegatedWorkItem, one: boolean): string {
  switch (stateOf(i)) {
    case "waiting":
      return "waiting for a prompt";
    case "claimed":
      return one && i.holder ? `claimed by ${i.holder}` : "claimed";
    case "awaiting_review":
      if (i.outcome === "no_match") return "without a match";
      if (i.outcome === "needs_input") return "with a question for you";
      return i.outcome === "proposal" && one ? "suggestion ready to review" : "ready to review";
    case "cancelled":
      return i.endReason === "stale_context" ? "cancelled because the album changed" : "cancelled";
    default:
      return i.state;
  }
}

function sentence(changed: DelegatedWorkItem[]): string {
  if (changed.length === 1) {
    const i = changed[0]!;
    return `${i.albumLabel ?? "An album"}: ${phrase(i, true)}.`;
  }
  const counts = new Map<string, number>();
  for (const i of changed) counts.set(phrase(i, false), (counts.get(phrase(i, false)) ?? 0) + 1);
  return `${[...counts]
    .map(([what, n], at) => (at === 0 ? `${counted(n, "request")} ${what}` : `${n} ${what}`))
    .join(", ")}.`;
}

export default function WorkAnnouncer() {
  const { data } = useDelegatedWork();
  const { pathname } = useLocation();
  const [seen, setSeen] = useState<{ data: unknown; states: Map<string, string> } | null>(null);
  // Numbered: the same words for another change are a new line, or the live
  // region, unchanged, would say nothing.
  const [said, setSaid] = useState({ n: 0, text: "" });

  if (Array.isArray(data) && data !== seen?.data) {
    setSeen({ data, states: new Map(data.map((i) => [i.workId, stateOf(i)])) });
    // New requests are said by whoever made them; decided ones leave the list.
    const changed = data.filter((i) => {
      const before = seen?.states.get(i.workId);
      if (before === undefined || before === stateOf(i)) return false;
      // A request with a card of its own has a toast when it ends.
      if (!i.batchId && (i.state === "awaiting_review" || i.state === "failed")) return false;
      // Review says a returned suggestion itself.
      if (pathname === "/review" && i.state === "awaiting_review") return false;
      return !(i.state === "cancelled" && i.endReason !== "stale_context" && wasOwnCancel(i.batchId));
    });
    if (changed.length > 0) setSaid({ n: said.n + 1, text: sentence(changed) });
  }

  return (
    <p role="status" aria-label="Research progress" aria-live="polite" className="sr-only">
      {said.text && <span key={said.n}>{said.text}</span>}
    </p>
  );
}
