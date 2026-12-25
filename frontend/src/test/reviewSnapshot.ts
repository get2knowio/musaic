/**
 * Builds Review snapshots for tests the way the server folds them: ranks,
 * next actions and counts follow from the rows given.
 */
import type {
  AlbumDecision,
  FindingItem,
  GroupDecision,
  RequestItem,
  ReviewSnapshot,
  RowItem,
  Severity,
} from "@/lib/reviewSnapshot";
import type { AgentApproval, DelegatedWorkItem } from "@/lib/api";
import type { Album, Finding, Job } from "@/lib/types";

export const findingItem = (
  id: number,
  checkId: string,
  severity: Severity = "warn",
  summary = `finding ${id}`,
): FindingItem => ({ type: "finding", id, checkId, severity, summary });

export const requestItem = (
  id: string,
  state: RequestItem["state"],
  over: Partial<RequestItem> = {},
): RequestItem => ({
  type: "request",
  id,
  groupId: id,
  kind: "metadata.identify",
  state,
  asksQuestion: false,
  ...over,
});

export function itemRank(i: RowItem): number {
  if (i.type === "finding") return i.severity === "error" ? 3 : i.severity === "warn" ? 4 : 5;
  if (i.state === "failed") return 0;
  if (i.state === "awaiting_review") return i.asksQuestion ? 1 : 2;
  return 6;
}

export function albumRow(
  albumId: string,
  items: RowItem[],
  over: Partial<AlbumDecision> = {},
): AlbumDecision {
  const sorted = [...items].sort((a, b) => itemRank(a) - itemRank(b));
  const first = sorted[0];
  const next: AlbumDecision["next"] = over.missing
    ? { kind: "open_album", ref: albumId }
    : first.type === "finding"
      ? { kind: "finding", ref: String(first.id) }
      : {
          kind: first.state === "failed" ? "failed_request" : first.asksQuestion ? "question" : "suggestion",
          ref: first.id,
        };
  return {
    albumId,
    title: `Title ${albumId}`,
    artist: `Artist ${albumId}`,
    missing: false,
    rank: itemRank(first),
    next,
    items: sorted,
    inProgress: items.filter((i) => i.type === "request" && itemRank(i) === 6).length,
    ...over,
  };
}

export const groupRow = (findingId: number, over: Partial<GroupDecision> = {}): GroupDecision => ({
  findingId,
  checkId: "inconsistent-artist-sort",
  severity: "info",
  summary: `group ${findingId}`,
  rank: 5,
  members: [],
  anchorAlbumId: null,
  ...over,
});

let revision = 0;

export function snapshot(over: Partial<ReviewSnapshot> = {}): ReviewSnapshot {
  const albums = over.albums ?? [];
  const groups = over.groups ?? [];
  const requests = over.requests ?? [];
  const byCheck: Record<string, number> = {};
  for (const id of [...albums.flatMap((a) => a.items), ...groups]) {
    if ("type" in id && id.type !== "finding") continue;
    const check = (id as { checkId: string }).checkId;
    byCheck[check] = (byCheck[check] ?? 0) + 1;
  }
  const withState = (state: (i: RowItem) => boolean) => albums.filter((a) => a.items.some(state)).length;
  return {
    revision: ++revision,
    incomplete: [],
    checksFailed: [],
    needsNetwork: [],
    working: albums.some((a) => a.inProgress > 0),
    ...over,
    albums,
    groups,
    requests,
    counts: {
      albums: albums.length + groups.length,
      requests: requests.length,
      byCheck,
      suggestions: withState((i) => i.type === "request" && i.state === "awaiting_review"),
      failures: withState((i) => i.type === "request" && i.state === "failed"),
      waiting: 0,
      ...over.counts,
    },
  };
}

/** Eight albums, eleven findings on five of them, three without a cover. */
export function elevenFindings(): ReviewSnapshot {
  const cover = (id: number) => findingItem(id, "no-cover-art", "info", "No cover art");
  const tag = (id: number, n = "A") => findingItem(id, "tags-out-of-sync", "warn", `Tag ${n}`);
  const gap = (id: number) => findingItem(id, "track-gaps", "warn", "Gap");
  return snapshot({
    albums: [
      albumRow("a1", [tag(1), tag(2, "B"), cover(3)]),
      albumRow("a2", [tag(4), cover(5)]),
      albumRow("a3", [tag(6), cover(7)]),
      albumRow("a4", [tag(8), gap(9)]),
      albumRow("a5", [tag(10), gap(11)]),
    ],
  });
}

/** The findings list matching a snapshot, which the page uses for controls. */
export function findingsOf(s: ReviewSnapshot): Finding[] {
  const make = (id: number, checkId: string, albumId: string | null, severity: Severity, summary: string) => ({
    id,
    check_id: checkId,
    album_id: albumId,
    severity,
    summary,
    detail: null,
    first_seen_at: "2026-01-01T00:00:00Z",
    last_seen_at: "2026-01-01T00:00:00Z",
    resolved_at: null,
    ignored_at: null,
    ignored_reason: null,
  });
  return [
    ...s.albums.flatMap((a) =>
      a.items.flatMap((i) =>
        i.type === "finding" ? [make(i.id, i.checkId, a.albumId, i.severity, i.summary)] : [],
      ),
    ),
    ...s.groups.map((g) => make(g.findingId, g.checkId, g.anchorAlbumId, g.severity, g.summary)),
  ];
}

/**
 * The snapshot the server would fold from these lists, for page tests that
 * seed both: open findings and requests by album, artist-sort findings and
 * findings with no album as groups, ordered by urgency.
 */
export function snapshotOf(source: {
  findings?: readonly Finding[];
  jobs?: readonly Job[];
  work?: readonly DelegatedWorkItem[];
  approvals?: readonly AgentApproval[];
  albums?: readonly Album[];
  incomplete?: string[];
  checksFailed?: string[];
}): ReviewSnapshot {
  const albums = new Map((source.albums ?? []).map((a) => [a.id, a]));
  const items = new Map<string, RowItem[]>();
  const add = (albumId: string, item: RowItem) => items.set(albumId, [...(items.get(albumId) ?? []), item]);
  const groups: GroupDecision[] = [];
  for (const f of source.findings ?? []) {
    if (f.ignored_at || f.resolved_at) continue;
    if (!f.album_id || f.check_id === "inconsistent-artist-sort") {
      groups.push(
        groupRow(f.id, {
          checkId: f.check_id,
          severity: f.severity,
          summary: f.summary,
          rank: itemRank(findingItem(f.id, f.check_id, f.severity)),
          anchorAlbumId: f.album_id,
        }),
      );
    } else add(f.album_id, findingItem(f.id, f.check_id, f.severity, f.summary));
  }
  for (const j of source.jobs ?? []) {
    if (j.status !== "completed" && j.status !== "failed") continue;
    add(j.album_id, requestItem(j.id, j.status === "failed" ? "failed" : "awaiting_review"));
  }
  for (const w of source.work ?? []) {
    if (w.batchId === null) continue;
    if (w.state !== "awaiting_review" && w.state !== "failed") continue;
    add(w.albumId, requestItem(w.workId, w.state));
  }
  const rows = [...items].map(([id, list]) => {
    const album = albums.get(id);
    return albumRow(id, list, {
      ...(album ? { title: album.title ?? album.dir_name } : {}),
      missing: !!album?.missing_since,
    });
  });
  rows.sort((a, b) => a.rank - b.rank || a.title.localeCompare(b.title));
  const requests = (source.approvals ?? [])
    .filter((a) => a.state === "pending")
    .map((a) => ({ id: a.id, title: a.albumLabel ?? a.action, albumId: a.albumId, expiresAt: a.expiresAt }));
  return snapshot({
    albums: rows,
    groups,
    requests,
    incomplete: source.incomplete ?? [],
    checksFailed: source.checksFailed ?? [],
  });
}
