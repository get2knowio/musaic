/**
 * What a Review address may show and offer (spec 008,
 * contracts/review-address.md). One pure function, so every combination of
 * filter, link, cap and stale name is decided, and tested, in one place.
 *
 * A bulk action exists only for a whole check. Nothing is stale while a list
 * needed to decide is loading, and a list that failed proves nothing.
 *
 * A view limited to a scan (`?scan=`) lists only that scan's new albums, and
 * nothing at all until the app has said which they are.
 */
import type { AlbumDecision, GroupDecision, RowItem } from "@/lib/reviewSnapshot";
import { FINDINGS_LIST_LIMIT, type SourceState } from "@/lib/sourceState";
import type { ResearchFilter, ResearchScope } from "@/lib/types";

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
  /** The scan the view is limited to. */
  scan?: string | null;
}

/** The new albums of the scan a view is limited to, as far as they are known. */
export interface ScanAlbums {
  state: "loading" | "ok" | "gone" | "unavailable";
  ids: readonly string[];
}

/**
 * The albums a view may name: null when it is not limited. A scan whose albums
 * are not known names none, never all.
 */
export function scanLimit(scan: string | null | undefined, albums: ScanAlbums | undefined): ReadonlySet<string> | null {
  if (!scan) return null;
  return new Set(albums?.state === "ok" ? albums.ids : []);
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
  /** Needed only when the address names a scan. */
  scan?: ScanAlbums;
}

export type StaleName = "album" | "check" | "finding" | "request" | "scan";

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
  /** Present when the view is limited to a scan. */
  scan?: string;
  /** What the address names that no longer exists. */
  stale: StaleName[];
}

export function reviewScope(address: ReviewAddress, lists: ReviewLists): ViewScope {
  const { show, kind, check, album, finding, job } = address;
  const scan = address.scan || null;
  const base = { check, album, finding, job, stale: [] as StaleName[], ...(scan ? { scan } : {}) };
  // What a scan found is needed by every view limited to it.
  if (scan) {
    const state = lists.scan?.state ?? "loading";
    if (state === "gone") return { ...base, kind: "stale", stale: ["scan"] };
    if (state !== "ok") return { ...base, kind: state };
  }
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

  // Limited to a scan, no view is a whole check: nothing acts on the library.
  if (scan || album || finding || job) return { ...base, kind: "narrowed" };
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

/** Whether a row's item is what the filter asks for. */
export function matchesFilter(i: RowItem, filter: Pick<ResearchFilter, "kind" | "check">): boolean {
  switch (filter.kind) {
    case "all":
      return true;
    case "check":
      return i.type === "finding" && i.checkId === filter.check;
    case "suggestions":
      return i.type === "request" && i.state === "awaiting_review";
    case "failed":
      return i.type === "request" && i.state === "failed";
  }
}

/** Whether a group row is listed under the filter: a finding, never a request. */
export function groupMatchesFilter(g: GroupDecision, filter: ResearchFilter): boolean {
  if (filter.album && g.anchorAlbumId !== filter.album && !g.members.some((m) => m.albumId === filter.album)) {
    return false;
  }
  return filter.kind === "all" || (filter.kind === "check" && g.checkId === filter.check);
}

/**
 * The albums of the rows a filter lists, each once, in the page's order: the
 * album rows and the member albums of the group rows. The server's preview
 * does the same (`ops::review::matching_albums`), and both run the cases of
 * `rust/testdata/review-filter-cases.json`. Rows skipped for now still match.
 *
 * `only` limits them to the new albums of one scan: a group row is then listed
 * when a member is new, and only its new members count.
 */
export function matchingAlbums(
  albums: readonly AlbumDecision[],
  groups: readonly GroupDecision[],
  filter: ResearchFilter,
  only: ReadonlySet<string> | null = null,
): string[] {
  const within = (id: string) => !only || only.has(id);
  const rows = [
    ...albums
      .filter(
        (a) =>
          within(a.albumId) &&
          (!filter.album || a.albumId === filter.album) &&
          a.items.some((i) => matchesFilter(i, filter)),
      )
      .map((a) => ({ rank: a.rank, ids: [a.albumId] })),
    ...groups
      .filter((g) => groupMatchesFilter(g, filter))
      .map((g) => ({ rank: g.rank, ids: g.members.map((m) => m.albumId).filter(within) })),
  ].sort((a, b) => a.rank - b.rank);
  return [...new Set(rows.flatMap((r) => r.ids))];
}

export interface ResearchOffer {
  label: string;
  scope: ResearchScope;
}

const albumsWord = (n: number) => (n === 1 ? "album" : "albums");

/**
 * The research action of the view: everything when unfiltered, else the
 * filter's albums by number. `filter` is null where no action belongs (another
 * view, a link to something gone, the assistant requests).
 */
export function researchOffer(
  filter: ResearchFilter | null,
  matching: number,
  scan: string | null = null,
): ResearchOffer | null {
  if (!filter) return null;
  if (filter.kind === "all" && !filter.album && !scan) {
    return { label: "Research all unresolved albums", scope: { kind: "all" } };
  }
  if (matching === 0) return null;
  return {
    label: `Research the ${matching} matching ${albumsWord(matching)}`,
    scope: { kind: "matching", filter, ...(scan ? { scan } : {}) },
  };
}

export function selectedOffer(ids: readonly string[], scan: string | null = null): ResearchOffer | null {
  if (ids.length === 0) return null;
  return {
    label: `Research the ${ids.length} selected ${albumsWord(ids.length)}`,
    scope: { kind: "selected", album_ids: [...ids], ...(scan ? { scan } : {}) },
  };
}
