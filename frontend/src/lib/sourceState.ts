/**
 * The state of one data source, kept apart so that a request that failed
 * never reads as "nothing there".
 */

/** The findings endpoint's default row limit (10000). A list that reaches
 *  it may be missing findings. */
export const FINDINGS_LIST_LIMIT = 10_000;

export type SourceState = "loading" | "ok" | "unavailable" | "stale";

export interface SourceStatus {
  /** What the source is, for copy: "findings", "assistant requests". */
  label: string;
  state: SourceState;
  /** Ask the source again (a refetch of its query). */
  retry: () => void;
  /** A retry (or any refetch) is in flight. */
  retrying: boolean;
}

/** The state of one query, as the four cases above. A failed query that is
 *  asked again is pending once more; it stays unavailable until it answers.
 *  Calling it loading would take the rows away and put them back, and each
 *  time their own reads of the same query would ask again, without end. */
export function sourceStateOf(q: {
  status: "pending" | "error" | "success";
  data: unknown;
  isFetched?: boolean;
}): SourceState {
  if (q.status === "success") return "ok";
  if (q.status === "error") return q.data === undefined ? "unavailable" : "stale";
  return q.isFetched ? "unavailable" : "loading";
}
