/**
 * Says, politely, how research moved between two reads of the work list
 * (spec 017, FR-014). It moves nothing. Mounted once; what another surface
 * already says is left to it.
 */
import { useState } from "react";
import { useLocation } from "react-router-dom";

import { useAutomationRuns } from "@/hooks/useAutomation";
import { useCoverRuleStatus, useCoverRuns } from "@/hooks/useCoverRule";
import { useDelegatedWork } from "@/hooks/useDelegatedWork";
import { useResearchAfterScan } from "@/hooks/useResearchAfterScan";
import { useScanRecords } from "@/hooks/useScanRecords";
import { PAUSED_WORDS } from "@/lib/afterScanWords";
import type { DelegatedWorkItem } from "@/lib/api";
import { albumsText, notConfirmedOf, totalOf } from "@/lib/automationWords";
import type { AutomationRun, CoverRun } from "@/lib/types";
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

/**
 * What research after scans says for itself (spec 019): requests sent after a
 * scan, which nobody pressed a button for, and a pause. The first read of
 * each is only remembered, so a reload says nothing.
 */
function useAfterScanNews(say: (text: string) => void) {
  const records = useScanRecords().data;
  const status = useResearchAfterScan().data;
  const [sent, setSent] = useState<{ records: unknown; ids: ReadonlySet<string> } | null>(null);
  const [state, setState] = useState<string | null>(null);

  if (records && Array.isArray(records.records) && records !== sent?.records) {
    const done = records.records.filter((r) => r.current && r.research?.state === "done");
    setSent({ records, ids: new Set([...(sent?.ids ?? []), ...done.map((r) => r.id)]) });
    const queued = done
      .filter((r) => sent && !sent.ids.has(r.id))
      .reduce((n, r) => n + (r.research?.queued ?? 0), 0);
    if (queued > 0) say(`${counted(queued, "research request")} sent after the scan, waiting for an assistant.`);
  }
  if (typeof status?.state === "string" && status.state !== state) {
    setState(status.state);
    if (state !== null && status.state === "paused") {
      const why = status.pausedReason ? `: ${PAUSED_WORDS[status.pausedReason]}` : "";
      say(`Research after scans is paused${why}.`);
    }
  }
}

/**
 * What the automation rule says for itself (spec 020): a run that ends or is
 * paused, and a list that waits for approval. The first read is only
 * remembered, so a reload says nothing.
 */
function useAutomationNews(say: (text: string) => void) {
  const data = useAutomationRuns().data;
  const [seen, setSeen] = useState<{ data: unknown; states: Map<string, string> } | null>(null);
  if (!data || !Array.isArray(data.runs) || data === seen?.data) return;
  const key = (r: AutomationRun) => (r.waiting === "paused" ? "paused" : r.state);
  setSeen({ data, states: new Map(data.runs.map((r) => [r.id, key(r)])) });
  if (!seen) return;
  for (const r of data.runs) {
    const before = seen.states.get(r.id);
    if (before === key(r)) continue;
    const { confirmed, wouldConfirm, pending } = r.counts;
    if (key(r) === "done" && totalOf(r.counts) > 0) {
      say(`The automation rule finished: ${albumsText(confirmed)} confirmed, ${notConfirmedOf(r.counts)} not confirmed.`);
    } else if (key(r) === "paused" && pending > 0) {
      say(`The automation rule is paused: ${albumsText(confirmed)} confirmed so far.`);
    } else if (key(r) === "awaiting_approval") {
      say(`Run now is ready to approve: ${albumsText(wouldConfirm)} would be confirmed.`);
    }
  }
}

/**
 * What the cover rule says for itself (spec 021): a run that ends, pauses or is
 * interrupted, and a list that waits for approval. The first read is only
 * remembered, so a reload says nothing.
 */
function useCoverNews(say: (text: string) => void) {
  const data = useCoverRuns().data;
  const state = useCoverRuleStatus().data?.state;
  const [seen, setSeen] = useState<{ data: unknown; rule: unknown; states: Map<string, string> } | null>(null);
  if (!data || !Array.isArray(data.runs) || !state) return;
  if (data === seen?.data && state === seen?.rule) return;
  const key = (r: CoverRun) => (r.state === "running" && state === "paused" ? "paused" : r.state);
  setSeen({ data, rule: state, states: new Map(data.runs.map((r) => [r.id, key(r)])) });
  if (!seen) return;
  for (const r of data.runs) {
    const before = seen.states.get(r.id);
    const now = key(r);
    if (before === now) continue;
    const { written, leftOut, partlyDone, eligible } = r.counts;
    const wrote = `${albumsText(written)} written`;
    const writing = before === "running" || before === "paused";
    if (now === "done" && (writing || before === "awaiting_approval")) {
      const rest = [leftOut ? `${leftOut} left out` : null, partlyDone ? `${partlyDone} partly done` : null];
      say(`The cover run finished: ${[wrote, ...rest].filter(Boolean).join(", ")}.`);
    } else if (now === "paused") {
      say(`The cover run is paused: ${wrote} so far.`);
    } else if (now === "interrupted" && writing) {
      say(`The cover run was interrupted: ${wrote}.`);
    } else if (now === "awaiting_approval") {
      say(`A covers list is ready to approve: ${albumsText(eligible)}.`);
    }
  }
}

export default function WorkAnnouncer() {
  const { data } = useDelegatedWork();
  const { pathname } = useLocation();
  const [seen, setSeen] = useState<{ data: unknown; states: Map<string, string> } | null>(null);
  // Numbered: the same words for another change are a new line, or the live
  // region, unchanged, would say nothing.
  const [said, setSaid] = useState({ n: 0, text: "" });
  useAfterScanNews((text) => setSaid((s) => ({ n: s.n + 1, text })));
  useAutomationNews((text) => setSaid((s) => ({ n: s.n + 1, text })));
  useCoverNews((text) => setSaid((s) => ({ n: s.n + 1, text })));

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
