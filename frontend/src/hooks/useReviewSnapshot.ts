/**
 * The one read of what needs the collector (`GET /api/review`), under
 * `["review"]`. The navigation, Review and the scan sentence all read it, so
 * their numbers are the same numbers.
 *
 * `staleTime: Infinity`: the event streams say when it changed
 * (useLibraryEventsStream, useChecksStream).
 *
 * Each snapshot carries a `revision` that rises with the data, so an answer
 * older than the one held (two refreshes answering out of order) is dropped.
 * The number restarts with the app: `forgetReviewRevision`, on a reopened
 * event stream, lets a restarted app's lower number in.
 */
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";

import { getReview } from "@/lib/api";
import type { ReviewSnapshot } from "@/lib/reviewSnapshot";
import { sourceStateOf, type SourceState } from "@/lib/sourceState";

export const REVIEW_QUERY_KEY = ["review"] as const;

const forgotten = new WeakSet<QueryClient>();

export function forgetReviewRevision(qc: QueryClient): void {
  forgotten.add(qc);
}

const owed = new WeakSet<QueryClient>();

/**
 * Read the snapshot again because an event said it changed. A read already
 * running may predate the change, so another follows it; it is not cancelled,
 * since a steady stream of events would then never let one finish. However
 * many events arrive meanwhile, one read is owed.
 */
export function refreshReview(qc: QueryClient): void {
  if (owed.has(qc)) return;
  const filters = { queryKey: REVIEW_QUERY_KEY };
  if (!qc.isFetching(filters)) {
    void qc.invalidateQueries(filters);
    return;
  }
  owed.add(qc);
  void qc.invalidateQueries(filters, { cancelRefetch: false }).finally(() => {
    owed.delete(qc);
    void qc.invalidateQueries(filters);
  });
}

export interface ReviewRead {
  /** The last snapshot taken; absent until one was read. */
  snapshot: ReviewSnapshot | undefined;
  state: SourceState;
  /** What could not be read: the snapshot's own list, plus `review` when the
   *  read itself failed. Not empty means a count is a lower bound. */
  incomplete: string[];
  retry: () => void;
  retrying: boolean;
  /** When the held snapshot arrived. */
  updatedAt: number;
}

export function useReviewSnapshot(): ReviewRead {
  const qc = useQueryClient();
  const q = useQuery<ReviewSnapshot>({
    queryKey: REVIEW_QUERY_KEY,
    queryFn: async ({ signal }) => {
      const next = await getReview(signal);
      const held = qc.getQueryData<ReviewSnapshot>(REVIEW_QUERY_KEY);
      // A cancelled read's answer is thrown away, so it decides nothing.
      if (signal.aborted) return next;
      if (held && !forgotten.has(qc) && next.revision < held.revision) return held;
      forgotten.delete(qc);
      return next;
    },
    staleTime: Infinity,
  });
  const state = sourceStateOf(q);
  const own = state === "stale" || state === "unavailable" ? ["review"] : [];
  return {
    snapshot: q.data,
    state,
    incomplete: [...(q.data?.incomplete ?? []), ...own],
    retry: () => void q.refetch(),
    retrying: q.isFetching,
    updatedAt: q.dataUpdatedAt,
  };
}
