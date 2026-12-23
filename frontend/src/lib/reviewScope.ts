/**
 * What a Review address may show and offer (spec 008,
 * contracts/review-address.md). One pure function, so every combination of
 * filter, link, cap and stale name is decided, and tested, in one place.
 *
 * A bulk action exists only for a whole check. Nothing is stale while a list
 * needed to decide is loading, and a list that failed proves nothing.
 */
import { FINDINGS_LIST_LIMIT, type SourceState } from "@/lib/sourceState";

/** The jobs endpoint's row limit: a list that reaches it may be missing
 *  requests, so an absent one is then not proven gone. */
export const JOBS_LIST_LIMIT = 200;

export interface ReviewAddress {
  show: string | null;
  kind: "proposed" | "failed" | "approvals" | null;
  check: string | null;
  album: string | null;
  finding: string | null;
  job: string | null;
}

export interface Listed<T> {
  state: SourceState;
  data: readonly T[];
  /** The list stopped at its row limit, so what it lacks may still exist.
   *  Absent: judged by the number of rows held. */
  cut?: boolean;
}

export interface ReviewLists {
  /** Check ids. */
  checks: Listed<string>;
  /** Album ids, Missing albums included: they are in the library. */
  albums: Listed<string>;
  /** Open findings (not ignored, not resolved). */
  findings: Listed<{ id: number; check_id: string; album_id: string | null }>;
  /** Job ids: the requests that have a card. */
  requests: Listed<string>;
  /** Ids of the delegated work, where a Fix all batch's requests are: they
   *  have no card. Needed only for a request that is not among the jobs. */
  work: Listed<string>;
}

export type StaleName = "album" | "check" | "finding" | "request";

export interface ViewScope {
  kind:
    | "whole-check"
    | "narrowed"
    | "all-open"
    | "kind-list"
    | "ignored"
    | "stale"
    | "loading"
    | "unavailable";
  check: string | null;
  album: string | null;
  finding: string | null;
  job: string | null;
  /** What the address names that no longer exists. */
  stale: StaleName[];
}

export function reviewScope(address: ReviewAddress, lists: ReviewLists): ViewScope {
  const { show, kind, check, album, finding, job } = address;
  const base = { check, album, finding, job, stale: [] as StaleName[] };
  if (show === "ignored") return { ...base, kind: "ignored" };

  const needed: Listed<unknown>[] = [];
  if (check) needed.push(lists.checks);
  if (check || finding) needed.push(lists.findings);
  if (album) needed.push(lists.albums);
  const noCard = !!job && !lists.requests.data.includes(job);
  if (job) needed.push(lists.requests);
  if (noCard) needed.push(lists.work);
  if (needed.some((l) => l.state === "loading")) return { ...base, kind: "loading" };
  if (needed.some((l) => l.state !== "ok")) return { ...base, kind: "unavailable" };

  const stale: StaleName[] = [];
  const albumGone = !!album && !lists.albums.data.includes(album);
  const checkGone = !!check && !lists.checks.data.includes(check);
  if (albumGone) stale.push("album");
  if (checkGone) stale.push("check");
  if (finding) {
    const found = lists.findings.data.find((f) => String(f.id) === finding);
    const elsewhere =
      !!found &&
      ((!!check && !checkGone && found.check_id !== check) ||
        (!!album && !albumGone && found.album_id !== album));
    const closed = !found && !(lists.findings.cut ?? lists.findings.data.length >= FINDINGS_LIST_LIMIT);
    if (elsewhere || closed) stale.push("finding");
  }
  const requestsCut = lists.requests.cut ?? lists.requests.data.length >= JOBS_LIST_LIMIT;
  if (noCard && !lists.work.data.includes(job) && !requestsCut) {
    stale.push("request");
  }
  if (stale.length > 0) return { ...base, kind: "stale", stale };

  if (album || finding || job) return { ...base, kind: "narrowed" };
  if (check) return { ...base, kind: "whole-check" };
  return { ...base, kind: kind ? "kind-list" : "all-open" };
}

export type BulkOffer =
  | { kind: "offer"; count: number; notShown: number }
  | { kind: "withheld"; reason: "count-unknown" }
  | { kind: "none" };

export function bulkOffer(
  scope: ViewScope,
  check: {
    openCount: number | undefined;
    label: string | null | undefined;
    /** The check has a statement of what its fix does. */
    hasStatement: boolean;
    rowsShown: number;
  },
): BulkOffer {
  const { openCount, label, hasStatement, rowsShown } = check;
  if (scope.kind !== "whole-check" || !label || !hasStatement) return { kind: "none" };
  if (typeof openCount !== "number" || openCount >= FINDINGS_LIST_LIMIT) {
    return { kind: "withheld", reason: "count-unknown" };
  }
  if (openCount <= 0) return { kind: "none" };
  return { kind: "offer", count: openCount, notShown: Math.max(0, openCount - rowsShown) };
}
