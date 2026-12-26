/**
 * Words and counts for a batch of research requests, shared by the
 * Review and Activity entries (components/ResearchBatch.tsx).
 */
import type { BatchSummary, ResearchBatchState } from "./api";

/** Items of an open batch listed before "Show all N". */
export const BATCH_ITEM_LIMIT = 50;

export const KIND_LABEL: Record<string, string> = {
  "metadata.identify": "Identify album",
  "metadata.correct": "Correct metadata",
  "cover.research": "Find cover",
};

/** Who asked for a request made in a batch, by the batch's origin. */
export function requestedBy(origin: BatchSummary["origin"] | null): string {
  const by =
    origin === "fix_all"
      ? "by Fix all"
      : origin === "research_all"
        ? "by Research all"
        : origin === "after_scan"
          ? "after a scan"
          : "in a batch";
  return `Research requested ${by}`;
}

/** "120 research requests from Fix all · Unidentified album", "12 research
 *  requests from Research all" or "12 research requests sent after a scan",
 *  the last two of which have no check. */
export function batchTitle(batch: BatchSummary, checkLabel: string): string {
  const n = batch.size;
  const requests = `${n} research ${n === 1 ? "request" : "requests"}`;
  if (batch.origin === "research_all") return `${requests} from Research all`;
  if (batch.origin === "after_scan") return `${requests} sent after a scan`;
  return batch.origin === "fix_all" ? `${requests} from Fix all · ${checkLabel}` : requests;
}

/** The non-zero counts by state, those waiting for a prompt apart from the
 * other queued ones, e.g. "5 waiting for a prompt · 1 claimed · 3 finished". */
export function batchCountsText(batch: BatchSummary): string {
  const of = (state: ResearchBatchState) => batch.counts[state] ?? 0;
  const counts: [number, string][] = [
    [of("queued") - batch.waiting, "queued"],
    [batch.waiting, "waiting for a prompt"],
    [of("claimed"), "claimed"],
    [of("running"), "running"],
    [of("awaiting_review"), "awaiting review"],
    [of("applied") + of("discarded"), "finished"],
    [of("failed"), "failed"],
    [of("cancelled"), "cancelled"],
  ];
  return counts
    .filter(([n]) => n > 0)
    .map(([n, label]) => `${n} ${label}`)
    .join(" · ");
}

/** How many items a cancel would cancel: those waiting or held. */
export function cancellableCount(batch: BatchSummary): number {
  const c = batch.counts;
  return (c.queued ?? 0) + (c.claimed ?? 0) + (c.running ?? 0);
}
