import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useNavigationType, useSearchParams } from "react-router-dom";
import { Activity as ActivityIcon, CheckCircle2, Eye, EyeOff, Inbox, Sparkles, Trash2, X, Zap } from "lucide-react";

import { BulkQuickFixDialog } from "@/components/BulkQuickFixDialog";
import { ApprovalRow } from "@/components/ApprovalRow";
import { FindingRow } from "@/components/FindingRow";
import { SourceNotice } from "@/components/SourceNotice";
import { DeleteConfirmDialog, type PendingDelete } from "@/components/JobRow";
import { ReviewAlbumRow } from "@/components/ReviewAlbumRow";
import WaitingNotice from "@/components/WaitingNotice";
import AlbumChangesDialog from "@/components/AlbumChangesDialog";
import BatchDialog, { type BatchRequest } from "@/components/BatchDialog";
import BatchEntry from "@/components/BatchEntry";
import { closeAlbumChanges, openAlbumChanges, useAlbumChanges } from "@/lib/albumChanges";
import { ReviewGroupRow } from "@/components/ReviewGroupRow";
import AutomationRunNowDialog from "@/components/AutomationRunNowDialog";
import CoverListDialog from "@/components/CoverListDialog";
import { useAutomationStatus } from "@/hooks/useAutomation";
import { useCoverRuleStatus } from "@/hooks/useCoverRule";
import ResearchAllDialog, { type ResearchRequest } from "@/components/ResearchAllDialog";
import { useAgentApprovals } from "@/hooks/useAgents";
import { useAlbumsSnapshot } from "@/hooks/useAlbumsSnapshot";
import { useMatchingAlbums } from "@/hooks/useMatchingAlbums";
import { useScanAlbums, useScanAlbumsRead, useScanRecords } from "@/hooks/useScanRecords";
import { newInScan } from "@/lib/scanSummary";
import { useChecks, useFindings, useIgnoredFindings } from "@/hooks/useChecks";
import { useCleanupMode } from "@/hooks/useCleanupMode";
import { useCheckSweepStatus } from "@/hooks/useCheckSweepStatus";
import { useDelegatedWork } from "@/hooks/useDelegatedWork";
import { useEligibleNames } from "@/hooks/useEligibleNames";
import { useJobs, useQueueState } from "@/hooks/useJobs";
import { usePageTitle } from "@/hooks/usePageTitle";
import { useReviewSnapshot } from "@/hooks/useReviewSnapshot";
import { useRowWindow } from "@/hooks/useRowWindow";
import { openActivityPanel, type ActivitySection } from "@/lib/activityPanel";
import { batchOptions, type BatchOption } from "@/lib/albumBatch";
import { displayArtist } from "@/lib/albumFields";
import { consequenceFor } from "@/lib/fixConsequences";
import { onScreen } from "@/lib/listGeometry";
import { allWithheld, reviewState, type Running } from "@/lib/reviewEmpty";
import { clearPass, renamedTo, skipRow, unskipRows, useSkippedRows } from "@/lib/reviewPass";
import { groupRowId, itemKey, type RowContext } from "@/lib/reviewRows";
import {
  bulkOffer,
  groupMatchesFilter,
  JOBS_LIST_LIMIT,
  matchesFilter,
  researchOffer,
  reviewScope,
  selectedOffer,
  scanLimit,
  type ReviewAddress,
  type ReviewLists,
  type StaleName,
} from "@/lib/reviewScope";
import {
  clearSelection,
  pruneSelection,
  selectAll,
  selectFor,
  toggleSelected,
  useSelectedAlbums,
} from "@/lib/reviewSelection";
import type { AlbumDecision, GroupDecision, RequestItem, RowItem } from "@/lib/reviewSnapshot";
import { isScanActive, useScanActivity } from "@/lib/scanActivity";
import { sourceStateOf, type SourceState, type SourceStatus } from "@/lib/sourceState";
import type { Album, CheckSummary, Finding, Job, ResearchFilter } from "@/lib/types";

/**
 * Review: what needs the collector, one row per album, read from one
 * snapshot (hooks/useReviewSnapshot).
 *
 * Permission requests come first, then album rows and rows for findings
 * about several albums, most pressing first as the snapshot orders them. The
 * heading counts albums (the navigation shows the same number) and the
 * requests beside them; a filter says "M of N albums". An album row has one
 * next action and opens to every finding and request on it; a request's
 * details are read only then. The findings list is read once, for the
 * controls only, never for rows or counts.
 *
 * Left, the filters: All open, assistant requests, suggestions, failed
 * research and each check, each number labelled with its unit (a check's is
 * findings). An album filter (`?album=<id>`) narrows any of them. Ignored
 * findings have a view of their own, and research in progress or cancelled
 * is in the Activity panel.
 *
 * The URL holds the state, so Back from an album returns to it:
 * `?check=<id>`, `?kind=proposed|failed|approvals`, `?album=<id>`,
 * `?show=ignored`, `?ignored=1` (a check's ignored findings listed with it),
 * `?finding=<id>` and
 * `?job=<id>` (a deep link: the row opens at the item; a request that waits,
 * was cancelled or is finished opens the Activity panel instead). `?all=1`
 * from older builds is accepted and means nothing now.
 * `?show=running|history` from older builds opens the Activity panel too.
 * The scroll position and the row last opened are restored on Back. Old
 * Needs attention, Health and Jobs links are translated by
 * `reviewRedirects.tsx`.
 *
 * Rows have one closed height and are drawn a window at a time
 * (hooks/useRowWindow). "Skip for now" hides a row until the collector
 * leaves Review (lib/reviewPass). A focused row that leaves hands focus to
 * the next row, else the heading, and a status says why.
 *
 * In Assisted mode a batch of plain changes can be previewed and approved
 * (spec 016), for all matching albums, the filter's, those on screen or the
 * ticked ones.
 *
 * Checks run on their own, so there is nothing to run from here.
 */

type Filter = { kind: "all" } | { kind: "check"; id: string } | { kind: "proposed" | "failed" | "approvals" };
type View = { kind: "inbox"; filter: Filter } | { kind: "ignored" };

type Row =
  | { id: string; rank: number; kind: "album"; album: AlbumDecision; items: readonly RowItem[] }
  | { id: string; rank: number; kind: "group"; group: GroupDecision };

const SCROLL_KEY = "mm.review.scroll";
const ITEM_KEY = "mm.review.item";
const QUIET_BUTTON =
  "h-7 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 transition inline-flex items-center gap-1.5";

function readSession(key: string): string | null {
  try {
    return sessionStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeSession(key: string, value: string) {
  try {
    sessionStorage.setItem(key, value);
  } catch {
    // Without storage Back just starts at the top.
  }
}

function viewKey(v: View, album: string | null, scan: string | null): string {
  const base =
    v.kind !== "inbox"
      ? v.kind
      : v.filter.kind === "check"
        ? `check.${v.filter.id}`
        : v.filter.kind;
  const narrowed = album && v.kind === "inbox" ? `${base}@${album}` : base;
  return scan ? `${narrowed}#${scan}` : narrowed;
}

function sameView(a: View, b: View): boolean {
  return viewKey(a, null, null) === viewKey(b, null, null);
}

const FILTER_TITLE: Record<"all" | "proposed" | "failed" | "approvals", string> = {
  all: "All open",
  proposed: "Suggestions",
  failed: "Failed research",
  approvals: "Assistant requests",
};

const STALE_WHAT: Record<StaleName, string> = {
  album: "an album that is no longer in your library",
  check: "a check that is no longer available",
  finding: "a finding that is no longer open",
  request: "a request that is no longer there",
  scan: "a scan whose results are no longer kept",
};

const PART_NAME: Record<string, string> = {
  findings: "findings",
  requests: "research requests",
  approvals: "assistant requests",
  runs: "check runs",
};

interface Wanted {
  row: string;
  /** The item to focus, or null for the row itself. */
  item: string | null;
  /** The row's last control, coming back up with Shift+Tab. */
  end?: boolean;
  say: string | null;
}

const FOCUSABLE = "a[href], button:not([disabled]), input:not([disabled]), summary, [tabindex]:not([tabindex='-1'])";

/** A request the collector acts on; any other is in Activity. */
const decides = (i: RequestItem) => i.state === "failed" || i.state === "awaiting_review";

const count = (n: number, one: string) => `${n} ${n === 1 ? one : `${one}s`}`;

function albumName(a: Album | undefined, id: string): string {
  if (!a) return `album ${id.slice(0, 8)}`;
  const title = (a.title || a.dir_name || "").trim();
  const artist = a.is_compilation ? "Various Artists" : displayArtist(a);
  return artist && title ? `${title} — ${artist}` : title || a.id;
}

/** The page's filter as the research operations take it; the assistant
 *  requests list no albums. */
function researchFilterOf(filter: Filter, albumId: string | null): ResearchFilter | null {
  const about = albumId ? { album: albumId } : {};
  switch (filter.kind) {
    case "all":
      return { kind: "all", ...about };
    case "check":
      return { kind: "check", check: filter.id, ...about };
    case "proposed":
      return { kind: "suggestions", ...about };
    case "failed":
      return { kind: "failed", ...about };
    case "approvals":
      return null;
  }
}

/** Album and group rows in the order shown: by rank, albums first. */
function listRows(
  albums: readonly AlbumDecision[],
  groups: readonly GroupDecision[],
  filter: Filter,
  albumId: string | null,
  only: ReadonlySet<string> | null,
): Row[] {
  const wanted = researchFilterOf(filter, albumId);
  if (!wanted) return [];
  const matches = (i: RowItem) => matchesFilter(i, wanted);
  const rows: Row[] = [];
  for (const a of albums) {
    if (albumId && a.albumId !== albumId) continue;
    if (only && !only.has(a.albumId)) continue;
    const found = a.items.filter(matches);
    if (found.length === 0) continue;
    const items = filter.kind === "all" ? a.items : [...found, ...a.items.filter((i) => !matches(i))];
    rows.push({ id: a.albumId, rank: a.rank, kind: "album", album: a, items });
  }
  for (const g of groups) {
    if (!groupMatchesFilter(g, wanted)) continue;
    // One finding about several albums: listed whole if any of them is.
    if (only && !g.members.some((m) => only.has(m.albumId))) continue;
    rows.push({ id: groupRowId(g.findingId), rank: g.rank, kind: "group", group: g });
  }
  return rows.sort((a, b) => a.rank - b.rank);
}

/** The row holding what a link names, and the item to focus in it. */
function namedRow(rows: readonly Row[], finding: string | null, job: string | null) {
  for (const r of rows) {
    if (r.kind === "group") {
      if (!job && finding === String(r.group.findingId)) {
        return { row: r.id, item: `finding:${finding}`, text: `Showing the finding: ${r.group.summary}` };
      }
      continue;
    }
    for (const i of r.album.items) {
      if (job ? i.type === "request" && decides(i) && (i.id === job || i.groupId === job) : i.type === "finding" && String(i.id) === finding) {
        const text = i.type === "finding" ? `Showing the finding: ${i.summary}` : `Showing the request for ${r.album.title}`;
        return { row: r.id, item: itemKey(i), text };
      }
    }
  }
  return null;
}

export default function ReviewPage() {
  usePageTitle("Review");
  const [params, setParams] = useSearchParams();

  const review = useReviewSnapshot();
  const snapshot = review.snapshot;
  const checksQ = useChecks();
  const findingsQ = useFindings();
  const jobsQ = useJobs();
  const albumsQ = useAlbumsSnapshot();
  const workQ = useDelegatedWork();
  const eligible = useEligibleNames(Array.isArray(workQ.data) && workQ.data.some((w) => w.waitingForAgent));
  const approvalsQ = useAgentApprovals("pending");
  const sweepQ = useCheckSweepStatus();
  const scan = useScanActivity();
  const checks = useMemo(() => checksQ.data ?? [], [checksQ.data]);
  const allJobs = useMemo(() => jobsQ.data ?? [], [jobsQ.data]);
  const albums = useMemo(() => albumsQ.data ?? [], [albumsQ.data]);
  const work = useMemo(() => (Array.isArray(workQ.data) ? workQ.data : []), [workQ.data]);
  const albumsById = useMemo(() => new Map<string, Album>(albums.map((a) => [a.id, a])), [albums]);
  const checksById = useMemo(() => new Map(checks.map((c) => [c.meta.id, c])), [checks]);
  const jobsById = useMemo(() => new Map<string, Job>(allJobs.map((j) => [j.id, j])), [allJobs]);
  const findingsById = useMemo(
    () => new Map<number, Finding>((findingsQ.data ?? []).map((f) => [f.id, f])),
    [findingsQ.data],
  );
  const checkLabel = (id: string) => checksById.get(id)?.meta.label ?? id;
  // The confirmation belongs to the view it was opened from.
  const [bulk, setBulk] = useState<{ check: CheckSummary; notShown: number; view: string } | null>(null);
  const [pendingDelete, setPendingDelete] = useState<PendingDelete | null>(null);
  // What "Clear failed" removes, counted by the server (the jobs stream's
  // queue_state): failed and cancelled requests, batched ones included, and
  // history-only records, which the rows here do not all show.
  const { data: queue } = useQueueState();
  const clearableFailed = queue?.clearable_failed ?? 0;

  // ---- the view, from the URL ----
  const album = params.get("album");
  const linkedJobId = params.get("job");
  const findingParam = params.get("finding");
  const show = params.get("show");
  const kindParam = params.get("kind");
  const checkParam = params.get("check");
  // Limited to the new albums of one scan (spec 018): none until the app has
  // said which they are.
  const scanId = params.get("scan") || null;
  const scanAlbums = useScanAlbums(scanId);
  const scanAlbumsQ = useScanAlbumsRead(scanId);
  const only = useMemo(() => scanLimit(scanId, scanAlbums), [scanId, scanAlbums]);
  const records = useScanRecords(scanId !== null);
  const committedAt = records.data?.records?.find((r) => r.id === scanId)?.committedAt;
  const scanName = scanId === null ? null : committedAt ? newInScan(committedAt) : "New albums of a scan";
  const view: View =
    show === "ignored"
      ? { kind: "ignored" }
      : checkParam
        ? { kind: "inbox", filter: { kind: "check", id: checkParam } }
        : kindParam === "proposed" || kindParam === "failed" || kindParam === "approvals"
          ? { kind: "inbox", filter: { kind: kindParam } }
          : { kind: "inbox", filter: { kind: "all" } };
  const filter: Filter = view.kind === "inbox" ? view.filter : { kind: "all" };
  const key = viewKey(view, album, scanId);
  // Dropped the moment the view differs, so it cannot come back with it.
  // Manual offers nothing that changes several albums at once (spec 014).
  const cleanupMode = useCleanupMode();
  const manual = cleanupMode === "manual";
  const intelligent = cleanupMode === "intelligent";
  if (bulk && (bulk.view !== key || manual)) setBulk(null);

  const albumDecisions = snapshot?.albums ?? [];
  const groups = snapshot?.groups ?? [];
  const requestItems = albumDecisions.flatMap((a) => a.items.filter((i): i is RequestItem => i.type === "request"));

  // Which of the lists that decide what the address names can be trusted.
  const stateOfPart = (part: string): SourceState =>
    review.state === "loading"
      ? "loading"
      : review.state !== "ok" || review.incomplete.includes(part)
        ? "unavailable"
        : "ok";
  const jobsState = sourceStateOf(jobsQ);
  const address: ReviewAddress = {
    show,
    kind: view.kind === "inbox" && view.filter.kind !== "check" && view.filter.kind !== "all" ? view.filter.kind : null,
    check: checkParam,
    album,
    finding: findingParam,
    job: linkedJobId,
    scan: scanId,
  };
  const lists: ReviewLists = {
    scan: scanAlbums,
    checks: { state: sourceStateOf(checksQ), data: checks.map((c) => c.meta.id) },
    albums: { state: sourceStateOf(albumsQ), data: albums.map((a) => a.id) },
    findings: {
      state: stateOfPart("findings"),
      // The snapshot holds every open finding.
      cut: false,
      data: [
        ...albumDecisions.flatMap((a) =>
          a.items.flatMap((i) => (i.type === "finding" ? [{ id: i.id, check_id: i.checkId, album_id: a.albumId }] : [])),
        ),
        // A finding about several albums belongs to each of them.
        ...groups.map((g) => ({
          id: g.findingId,
          check_id: g.checkId,
          album_id: album && g.members.some((m) => m.albumId === album) ? album : g.anchorAlbumId,
        })),
      ],
    },
    requests: {
      state: stateOfPart("requests") === "ok" ? jobsState : stateOfPart("requests"),
      cut: allJobs.length >= JOBS_LIST_LIMIT,
      data: [...requestItems.flatMap((i) => [i.id, i.groupId]), ...allJobs.map((j) => j.id)],
    },
    // A Fix all batch's requests have no job card; a link to one still names
    // something that exists.
    work: {
      state: sourceStateOf(workQ),
      data: work.flatMap((w) => (w.groupId ? [w.workId, w.groupId] : [w.workId])),
    },
  };
  const asLinked = reviewScope(address, lists);

  // ---- what is listed ----
  const inbox = view.kind === "inbox";
  const all = inbox ? listRows(albumDecisions, groups, filter, album, only) : [];
  // Permission requests are not about what a scan found.
  const requests =
    inbox && !scanId && (filter.kind === "all" || filter.kind === "approvals")
      ? (snapshot?.requests ?? []).filter((r) => !album || r.albumId === album)
      : [];

  // The item a link names, once listed.
  const link = linkedJobId ? `job:${linkedJobId}` : findingParam ? `finding:${findingParam}` : null;
  // A named row that was listed here and then went was fixed, ignored or
  // removed while the page was open: the link did its work and is not stale.
  // Its name is dropped and the rest of the view stays.
  const [listedLink, setListedLink] = useState<string | null>(null);
  const linkDone =
    link !== null &&
    link === listedLink &&
    asLinked.kind === "stale" &&
    asLinked.stale.every((n) => n === "finding" || n === "request");
  const scope = linkDone ? reviewScope({ ...address, finding: null, job: null }, lists) : asLinked;
  useEffect(() => {
    if (!linkDone) return;
    const p = new URLSearchParams(params);
    p.delete("finding");
    p.delete("job");
    setParams(p, { replace: true });
  }, [linkDone, params, setParams]);
  // A link that names something gone lists nothing and offers only the reset.
  const stale = scope.kind === "stale";
  const matching = stale ? [] : all;
  const skipped = useSkippedRows();
  const rows = matching.filter((r) => !skipped.has(r.id));
  const skippedHere = matching.length - rows.length;
  // The pass ends when the collector leaves Review.
  useEffect(() => clearPass, []);
  const shownRequests = stale ? [] : requests;
  const named = stale || linkDone || !link ? null : namedRow(rows, findingParam, linkedJobId);
  if (named && listedLink !== link) setListedLink(link);

  // A request that waits, was cancelled or is finished is not Review's: a
  // link to it, or an old `show=running|history`, opens the Activity panel.
  const activitySection: ActivitySection | null = (() => {
    if (show === "running") return "jobs";
    if (show === "history") return "history";
    if (!linkedJobId || !snapshot) return null;
    const item = requestItems.find((i) => i.id === linkedJobId || i.groupId === linkedJobId);
    if (item) return decides(item) ? null : "jobs";
    const job = jobsById.get(linkedJobId);
    if (job?.status === "queued" || job?.status === "running") return "jobs";
    if (job?.status === "acted_on") return "history";
    const held = work.filter((w) => w.workId === linkedJobId || w.groupId === linkedJobId);
    if (held.length > 0 && held.every((w) => w.state === "cancelled")) return "history";
    if (held.some((w) => w.state === "queued" || w.state === "claimed" || w.state === "running")) return "jobs";
    // Of an album removed since, or of an earlier folder: only the history
    // has it. Not one that was listed here and has just been dealt with.
    if (job && link !== listedLink && !review.retrying && stateOfPart("requests") === "ok") return "history";
    return null;
  })();
  useEffect(() => {
    if (!activitySection) return;
    openActivityPanel({ section: activitySection, job: linkedJobId });
    const p = new URLSearchParams(params);
    p.delete("show");
    p.delete("job");
    setParams(p, { replace: true });
  }, [activitySection, linkedJobId, params, setParams]);

  const select = (next: View) => {
    const p = new URLSearchParams();
    if (next.kind === "inbox") {
      if (next.filter.kind === "check") p.set("check", next.filter.id);
      else if (next.filter.kind !== "all") p.set("kind", next.filter.kind);
      // The album filter narrows whichever type is chosen.
      if (album) p.set("album", album);
    } else {
      p.set("show", next.kind);
    }
    if (scanId) p.set("scan", scanId);
    setParams(p, { replace: true });
  };
  // A named finding belongs to the narrowing its link made, so it goes with
  // the album filter.
  const clearAlbum = () => {
    const p = new URLSearchParams(params);
    p.delete("album");
    p.delete("finding");
    setParams(p, { replace: true });
  };
  const setParam = (name: string, value: string | null) => {
    const p = new URLSearchParams(params);
    if (value === null) p.delete(name);
    else p.set(name, value);
    setParams(p, { replace: true });
  };
  // A filter reset keeps the limit, unless the scan is what is gone.
  const reset = () =>
    setParams(scanId && scanAlbums?.state !== "gone" ? new URLSearchParams({ scan: scanId }) : new URLSearchParams(), {
      replace: true,
    });
  const showEverything = () => setParam("scan", null);

  // Ignored findings are never counted. A check's own are listed with it
  // on request; all of them have a view of their own.
  const showIgnored = view.kind === "inbox" && view.filter.kind === "check" && params.get("ignored") === "1";
  const ignoredQ = useIgnoredFindings(showIgnored || view.kind === "ignored");
  const ignoredFindings = (ignoredQ.data ?? []).filter((f) => !only || (!!f.album_id && only.has(f.album_id)));

  // ---- asking an assistant ----
  // A filter's action needs the lists that say what the address names.
  const researchFilter =
    inbox && !stale && (!scanId || scanAlbums?.state === "ok") && (scope.kind !== "loading" && scope.kind !== "unavailable" || (filter.kind === "all" && !album))
      ? researchFilterOf(filter, album)
      : null;
  const matchingIds = useMatchingAlbums(snapshot, researchFilter, only);
  const offered = researchOffer(researchFilter, matchingIds.length, scanId);
  const selected = useSelectedAlbums();
  const selection = useMemo(
    () => selectedOffer(matchingIds.filter((id) => selected.has(id)), scanId),
    [matchingIds, selected, scanId],
  );
  const researchTitle = (label: string) => (scanName ? `${label} · ${scanName}` : label);
  useEffect(() => clearSelection, []);
  const selectionStatus = useRef<HTMLParagraphElement>(null);
  const saySelection = (text: string) => {
    if (selectionStatus.current) selectionStatus.current.textContent = text;
  };
  useEffect(() => {
    if (selectFor(key)) saySelection("The filter changed, so the selection was cleared.");
  }, [key]);
  // A list that could not be read proves nothing about what left it.
  const listKnown = !!snapshot && snapshot.incomplete.length === 0 && researchFilter !== null;
  const stillListed = useMemo(() => matchingIds.join("\n"), [matchingIds]);
  useEffect(() => {
    if (!listKnown) return;
    const dropped = pruneSelection(new Set(stillListed.split("\n")));
    if (dropped > 0) {
      saySelection(
        dropped === 1
          ? "1 selected album is no longer listed, so it was unticked."
          : `${dropped} selected albums are no longer listed, so they were unticked.`,
      );
    }
  }, [listKnown, stillListed]);
  // The dialog belongs to the page: a row leaves the DOM when scrolled away.
  const [research, setResearch] = useState<(ResearchRequest & { row?: string }) | null>(null);
  const researched = useRef<string | null>(null);
  const openResearch = (request: ResearchRequest & { row?: string }) => {
    researched.current = request.row ?? null;
    setResearch(request);
  };

  // ---- the automation rule, over the selection (spec 020) ----
  // Read only when it can be offered: an active rule and something selected.
  const ruleStatus = useAutomationStatus(intelligent && selection !== null).data;
  const ruleActive = ruleStatus?.status === "active";
  const [ruleRun, setRuleRun] = useState<string[] | null>(null);
  // ---- the cover rule, over the selection (spec 021) ----
  // Read from the cache only: WorkAnnouncer, mounted with the app, keeps the
  // status, and ticking an album asks the server nothing.
  const coversActive = useCoverRuleStatus(false).data?.state === "active";
  const [coverScope, setCoverScope] = useState<string[] | null>(null);

  // ---- a batch ----
  // The dialog belongs to the page, as the comparison of editions does.
  const [batch, setBatch] = useState<BatchRequest | null>(null);

  // ---- one row open at a time, and only a window of rows drawn ----
  const [openRow, setOpenRow] = useState<string | null>(null);
  // A link to one album's suggestion opens its row, once.
  const albumLink = album && filter.kind === "proposed" && !link && !stale ? key : null;
  const [openedFor, setOpenedFor] = useState<string | null>(null);
  if (albumLink && openedFor !== albumLink && rows.length === 1) {
    setOpenedFor(albumLink);
    setOpenRow(rows[0]!.id);
  }
  // The comparison of editions belongs to the page: a row leaves the DOM when
  // scrolled away or when its last finding goes.
  const changes = useAlbumChanges();
  useEffect(() => () => closeAlbumChanges(), []);
  const [compared, setCompared] = useState<string | null>(null);
  const [wanted, setWanted] = useState<Wanted | null>(null);
  const [focusRow, setFocusRow] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);

  const rowIds = rows.map((r) => r.id);
  const navType = useNavigationType();
  const [returnedRow] = useState(() => (navType === "POP" ? readSession(`${ITEM_KEY}.${key}`) : null));
  const win = useRowWindow({
    scroller,
    list,
    ids: rowIds,
    openId: openRow,
    keep: [focusRow, wanted?.row ?? null, named?.row ?? null, returnedRow],
  });
  const { sync: syncWindow, reveal } = win;

  // ---- Back: the scroll position and the row last opened ----
  const ready = review.state !== "loading";
  const restored = useRef<string | null>(null);
  const measured = win.measured || rows.length === 0;
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el || !ready || !measured || restored.current === key) return;
    restored.current = key;
    el.scrollTop = navType === "POP" ? parseInt(readSession(`${SCROLL_KEY}.${key}`) ?? "", 10) || 0 : 0;
    syncWindow();
  }, [ready, measured, key, navType, syncWindow]);
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const onScroll = () => {
      if (restored.current === key) writeSession(`${SCROLL_KEY}.${key}`, String(el.scrollTop));
    };
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }, [key]);
  // Coming Back (the page mounts again), the row the user opened is marked,
  // as long as it is still listed and no other link has been followed since.
  const [returned] = useState(() =>
    navType === "POP" ? { view: key, link, item: readSession(`${ITEM_KEY}.${key}`) } : null,
  );
  // Ignored findings are rows too, though not rows of the inbox.
  const ignoredKeys =
    showIgnored || view.kind === "ignored" ? ignoredFindings.map((f) => `finding:${f.id}`) : [];
  const returnedItem =
    returned?.view === key &&
    returned.item !== null &&
    returned.link === link &&
    (rows.some((r) => r.id === returned.item) ||
      shownRequests.some((r) => `request:${r.id}` === returned.item) ||
      ignoredKeys.includes(returned.item))
      ? returned.item
      : null;
  const remember = (e: React.MouseEvent) => {
    const el = (e.target as Element).closest<HTMLElement>("[data-review-row], [data-review-item]");
    const id = el?.closest<HTMLElement>("[data-review-row]")?.dataset.reviewRow ?? el?.dataset.reviewItem;
    if (id) writeSession(`${ITEM_KEY}.${key}`, id);
  };
  // ... and, once listed, focused again: its title (the way the user left),
  // else its first control, so the keyboard picks up where it was.
  const refocused = useRef(false);
  useEffect(() => {
    if (refocused.current || !ready || !returnedItem) return;
    const id = CSS.escape(returnedItem);
    const row = scroller.current?.querySelector(`[data-review-row="${id}"], [data-review-item="${id}"]`);
    if (!row) return;
    refocused.current = true;
    const target =
      row.querySelector<HTMLElement>("a[data-row-title]") ??
      row.querySelector<HTMLElement>("[data-finding-title]") ??
      row.querySelector<HTMLElement>('a[href^="/library/"]') ??
      row.querySelector<HTMLElement>("a[href], button");
    target?.focus({ preventScroll: true });
  }, [ready, returnedItem]);

  // ---- the item to focus ----
  const announcement = useRef<HTMLParagraphElement>(null);
  const say = (text: string) => {
    if (announcement.current) announcement.current.textContent = text;
  };
  // A linked finding or request is brought into view, focused and said,
  // once: a list that refreshes must not take focus back. Coming Back, the
  // row the user left wins.
  const focusedLink = useRef<string | null>(null);
  const namedRowId = named?.row ?? null;
  const namedItem = named?.item ?? null;
  const namedText = named?.text ?? null;
  useEffect(() => {
    if (!link || !namedRowId || !namedItem || returnedItem || focusedLink.current === link) return;
    focusedLink.current = link;
    setOpenRow(namedRowId);
    setWanted({ row: namedRowId, item: namedItem, say: namedText });
  }, [link, namedRowId, namedItem, namedText, returnedItem]);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!wanted || !measured) return;
    const row = scroller.current?.querySelector<HTMLElement>(`[data-review-row="${CSS.escape(wanted.row)}"]`);
    const item = wanted.item
      ? row?.querySelector<HTMLElement>(`[data-review-item="${CSS.escape(wanted.item)}"]`)
      : null;
    // The row may be drawn only after it has been scrolled to.
    if (!row || (wanted.item && !item)) {
      reveal(wanted.row);
      return;
    }
    let target: HTMLElement | null | undefined;
    if (item) {
      // A request's card takes focus itself; a finding's focus goes to its title.
      const card = item.querySelector<HTMLElement>("[data-job-id]");
      (card ?? item).scrollIntoView?.({ block: "nearest" });
      // One whose details are not read yet has neither: the item itself then.
      target = card ?? item.querySelector<HTMLElement>("[data-finding-title], a[href], button") ?? item;
    } else {
      reveal(wanted.row);
      const controls = row.querySelectorAll<HTMLElement>(FOCUSABLE);
      target = wanted.end ? controls[controls.length - 1] : (row.querySelector<HTMLElement>("a[data-row-title]") ?? controls[0]);
      target ??= row.querySelector<HTMLElement>("[tabindex]");
    }
    target?.focus({ preventScroll: true });
    if (wanted.say) say(wanted.say);
    setWanted(null);
    // No dependency list: the item may be drawn only after a later render
    // (its row opening, its finding being read).
  });

  // ---- focus stays with the list ----
  const requestIds = shownRequests.map((r) => `request:${r.id}`);
  const listedIds = [...requestIds, ...rowIds];
  const lastFocus = useRef<{ id: string; index: number; title: string; view: string; el: Element } | null>(null);
  const onListFocus = (e: React.FocusEvent) => {
    const row = (e.target as Element).closest<HTMLElement>("[data-review-row]");
    // Focus in a dialog opened from a row is not a move to another row.
    const id = row?.dataset.reviewRow;
    if (!id) return;
    const title = row.querySelector("[data-row-title]")?.textContent ?? "A request";
    lastFocus.current = { id, index: listedIds.indexOf(id), title, view: key, el: e.target };
    setFocusRow(id);
  };
  // A busy button or a closing popover drops focus to the page by itself,
  // so only a press outside the list says that the collector let go.
  useEffect(() => {
    const onPointerDown = (e: PointerEvent) => {
      const at = e.target as Element;
      if (at.closest?.('[data-review-list], [role="dialog"], [role="menu"]')) return;
      lastFocus.current = null;
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    return () => document.removeEventListener("pointerdown", onPointerDown, true);
  }, []);
  // After every commit: see whether the focused row is still listed.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    const last = lastFocus.current;
    if (!last || !snapshot) return;
    if (last.view !== key) {
      lastFocus.current = null;
      return;
    }
    const at = listedIds.indexOf(last.id);
    if (at >= 0) {
      last.index = at;
      // The row stays but what had focus in it went (an ignored finding).
      if (!last.el.isConnected && document.activeElement === document.body) {
        const id = last.id;
        lastFocus.current = null;
        setWanted({ row: id, item: null, say: null });
      }
      return;
    }
    lastFocus.current = null;
    const active = document.activeElement;
    if (active && active !== document.body) return;
    const renamed = renamedTo(last.id);
    const followed = renamed !== null && listedIds.includes(renamed);
    const why = skipped.has(last.id)
      ? `Skipped ${last.title} for now.`
      : followed
        ? `${last.title} was renamed or merged.`
        : `${last.title} no longer needs you.`;
    if (followed && openRow === last.id) setOpenRow(renamed);
    const next = followed ? renamed : (listedIds[last.index] ?? null);
    if (next === null) {
      heading.current?.focus();
      say(why);
    } else {
      setWanted({ row: next, item: null, say: why });
    }
  });

  // Keys that cross rows which are not drawn.
  const onListKeyDown = (e: React.KeyboardEvent) => {
    const target = e.target as HTMLElement;
    // A row's checkbox types nothing, so the list's keys work from it too.
    if (e.altKey || e.ctrlKey || e.metaKey || target.closest("input:not([type=checkbox]), textarea, select")) return;
    const row = target.closest<HTMLElement>("[data-review-row]");
    const from = row ? rowIds.indexOf(row.dataset.reviewRow ?? "") : -1;
    if (!row || from < 0 || !e.currentTarget.contains(row)) return;
    const last = rowIds.length - 1;
    let to: number;
    let end = false;
    if (e.key === "Tab") {
      const controls = row.querySelectorAll<HTMLElement>(FOCUSABLE);
      end = e.shiftKey;
      if (target !== controls[e.shiftKey ? 0 : controls.length - 1]) return;
      to = from + (e.shiftKey ? -1 : 1);
      if (to < 0 || to > last) return;
      const drawn = e.currentTarget.querySelector(`[data-review-row="${CSS.escape(rowIds[to]!)}"]`);
      if (drawn) return;
    } else if (e.shiftKey) return;
    else if (e.key === "Home") to = 0;
    else if (e.key === "End") to = last;
    else if (e.key === "PageDown") to = Math.min(last, from + win.page);
    else if (e.key === "PageUp") to = Math.max(0, from - win.page);
    else return;
    e.preventDefault();
    setWanted({ row: rowIds[to]!, item: null, end, say: null });
  };

  // A returned suggestion is said, politely, and nothing moves.
  const suggested = useRef<Set<string> | null>(null);
  useEffect(() => {
    // Requests that could not be read have not gone, nor come back after.
    if (!snapshot || snapshot.incomplete.includes("requests")) return;
    // By request: an album may get a second one, or a new id with a rename.
    const now = snapshot.albums.flatMap((a) =>
      a.items.flatMap((i) => (i.type === "request" && i.state === "awaiting_review" ? [{ id: i.id, album: a }] : [])),
    );
    const before = suggested.current;
    suggested.current = new Set(now.map((r) => r.id));
    if (!before) return;
    const fresh = [...new Set(now.filter((r) => !before.has(r.id)).map((r) => r.album))];
    if (fresh.length === 1) say(`A suggestion is ready for ${fresh[0]!.title}.`);
    else if (fresh.length > 1) say(`Suggestions are ready for ${fresh.length} albums.`);
  }, [snapshot]);

  // These lists only decide what the address names; when one it needs has
  // failed, that is why nothing library-wide is offered.
  const source = (
    label: string,
    q: { status: "pending" | "error" | "success"; data: unknown; isFetched?: boolean; isFetching: boolean; refetch: () => unknown },
  ): SourceStatus => ({ label, state: sourceStateOf(q), retry: () => void q.refetch(), retrying: q.isFetching });
  const sources: SourceStatus[] = [
    { label: "the review list", state: review.state, retry: review.retry, retrying: review.retrying },
    source("findings", findingsQ),
    source("assistant requests", approvalsQ),
    ...(scanId && scanAlbums?.state !== "gone" ? [source("this scan's albums", scanAlbumsQ)] : []),
    ...(checkParam ? [source("checks", checksQ)] : []),
    ...(album ? [source("albums", albumsQ)] : []),
    ...(linkedJobId && !jobsById.has(linkedJobId) ? [source("delegated work", workQ)] : []),
  ];
  const unread = (snapshot?.incomplete ?? []).map((p) => PART_NAME[p] ?? p);
  const unfinished = (snapshot?.checksFailed ?? []).map(checkLabel);
  // Offline: what a check has not looked at. The number is the library's in
  // every view, as the sentence says.
  const offline = (snapshot?.needsNetwork ?? []).map((n) => ({
    id: n.checkId,
    text: `Musaic is offline: “${checkLabel(n.checkId)}” has not been checked for ${count(n.albums, "album")} in your library. It needs MusicBrainz.`,
  }));
  // Said once, when it appears: the number changes with every album edited.
  const offlineStatus = useRef<HTMLParagraphElement>(null);
  const offlineText = checksQ.isPending ? "" : offline.map((o) => o.text).join(" ");
  useEffect(() => {
    const said = offlineStatus.current;
    if (said && (!offlineText || !said.textContent)) said.textContent = offlineText;
  }, [offlineText]);

  // ---- the header ----
  const atLeast = review.incomplete.length > 0;
  const total = snapshot?.counts.albums ?? 0;
  const waiting = snapshot?.counts.requests ?? 0;
  const atLeastText = atLeast ? "At least " : "";
  const filtered = inbox && (filter.kind !== "all" || !!album || !!scanId);
  const filterName = [
    filter.kind === "check" ? checkLabel(filter.id) : filter.kind !== "all" ? FILTER_TITLE[filter.kind] : null,
    album ? albumName(albumsById.get(album), album) : null,
    scanName,
  ]
    .filter(Boolean)
    .join(" · ");
  const albumsText =
    filtered && !stale && (!only || scanAlbums?.state === "ok") && filter.kind !== "approvals"
      ? `${atLeastText}${rows.length} of ${count(total, "album")} · ${filterName}`
      : total > 0
        ? `${atLeastText}${count(total, "album")} ${total === 1 && !atLeast ? "needs" : "need"} you`
        : atLeast
          ? "How many albums need you isn't known"
          : "No albums need you";
  const summary = !snapshot
    ? review.state === "loading"
      ? "Loading…"
      : "How many albums need you isn't known"
    : waiting > 0
      ? `${albumsText} · ${count(waiting, "request")}`
      : albumsText;

  // ---- rows ----
  const approvalsById = new Map((approvalsQ.data ?? []).map((a) => [a.id, a]));
  const siblings = new Map<string, Finding[]>();
  const findingIds = (r: Row) =>
    r.kind === "group" ? [r.group.findingId] : r.items.flatMap((i) => (i.type === "finding" ? [i.id] : []));
  for (const id of rows.flatMap(findingIds)) {
    const f = findingsById.get(id);
    // Appended in place: copying per finding is quadratic over a large library.
    if (!f) continue;
    const same = siblings.get(f.check_id);
    if (same) same.push(f);
    else siblings.set(f.check_id, [f]);
  }
  const waitingWork = work.filter(
    (w) => w.waitingForAgent && (!album || w.albumId === album) && (!only || only.has(w.albumId)),
  );
  const ctx: RowContext = {
    work: new Map(work.map((w) => [w.workId, w])),
    eligible,
    checks: checksById,
    checkLabel,
    findings: findingsById,
    siblings,
    jobs: jobsById,
    viewAlbumId: album,
  };

  const rowList = () => (
    <div data-review-list onFocus={onListFocus} onKeyDown={onListKeyDown} onClickCapture={remember}>
      {shownRequests.length > 0 && (
        <ul
          aria-label="Assistant requests waiting"
          className="mb-2 rounded-md border border-line bg-panel-2 overflow-hidden divide-y divide-line"
        >
          {shownRequests.map((r) => {
            const id = `request:${r.id}`;
            const approval = approvalsById.get(r.id);
            return (
              <li key={id} data-review-row={id} data-current={id === returnedItem ? "true" : undefined}>
                <div data-review-item={`approval:${r.id}`}>
                  {approval ? (
                    <ApprovalRow approval={approval} />
                  ) : (
                    // Focusable: an answered request may lose its buttons before it leaves.
                    <p
                      tabIndex={-1}
                      className="px-3 py-2.5 text-sm text-fg-3 focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
                    >
                      {r.title}: a request is waiting for your answer.
                    </p>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}
      {rows.length > 0 && (
        <ul ref={list} aria-label="Review items" className="@container rounded-md border border-line bg-panel-2 overflow-hidden">
          {win.parts.map((part) => {
            if ("gap" in part) {
              return (
                <li key={`gap-${part.before}`} data-pinned data-spacer aria-hidden="true" style={{ height: part.gap }} />
              );
            }
            const r = rows[part.index]!;
            const place = { position: part.index + 1, total: rows.length, onSkip: () => skipRow(r.id) };
            return r.kind === "group" ? (
              <ReviewGroupRow
                key={r.id}
                group={r.group}
                missing={!!r.group.anchorAlbumId && !!albumsById.get(r.group.anchorAlbumId)?.missing_since}
                current={r.id === returnedItem || r.id === namedRowId}
                ctx={ctx}
                {...place}
              />
            ) : (
              <ReviewAlbumRow
                key={r.id}
                row={r.album}
                items={r.items}
                album={albumsById.get(r.album.albumId) ?? null}
                expanded={openRow === r.id}
                highlightItem={namedRowId === r.id ? namedItem : null}
                current={r.id === returnedItem}
                onToggle={() => setOpenRow(openRow === r.id ? null : r.id)}
                selected={selected.has(r.id)}
                onSelect={() => toggleSelected(r.id)}
                onResearch={() =>
                  openResearch({
                    scope: { kind: "album", album_id: r.album.albumId },
                    title: "Research this album",
                    row: r.id,
                  })
                }
                onCompare={() => {
                  setCompared(r.id);
                  openAlbumChanges(r.album.albumId);
                }}
                onOpenAt={(item) => {
                  setOpenRow(r.id);
                  setWanted({ row: r.id, item, say: null });
                }}
                ctx={ctx}
                {...place}
              />
            );
          })}
        </ul>
      )}
    </div>
  );

  const ignoredRow = (f: Finding, list: Finding[]) => {
    const id = `finding:${f.id}`;
    return (
      <div
        key={f.id}
        data-review-item={id}
        data-current={id === returnedItem ? "true" : undefined}
        className={id === returnedItem ? "bg-accent-soft" : undefined}
        onClickCapture={remember}
      >
        <FindingRow
          checkId={f.check_id}
          finding={f}
          fixKind={checksById.get(f.check_id)?.meta.fix_kind ?? "none"}
          album={f.album_id ? albumsById.get(f.album_id) ?? null : null}
          siblings={list}
          viewAlbumId={album}
        />
      </div>
    );
  };

  // ---- what runs, and the batch's scopes ----
  const running: Running = {
    scanning: isScanActive(scan.phase),
    sweep: sweepQ.data?.status ?? (sweepQ.isPending ? "waiting" : null),
    checkRunning: checksQ.data ? checks.some((c) => c.last_run?.status === "running") : checksQ.isPending || null,
  };
  const withheld = scanId
    ? "the view is limited to one scan"
    : allWithheld({ snapshot, incomplete: review.incomplete, running });
  const albumRows = rows.filter((r) => r.kind === "album").map((r) => r.id);
  const category = () => {
    if (!researchFilter || album || view.kind !== "inbox") return null;
    const skippedIds = matchingIds.filter((id) => skipped.has(id));
    const albums = matchingIds.length - skippedIds.length;
    switch (filter.kind) {
      case "all":
        return { filter: "all_open", name: "All open", albums, skippedIds };
      case "check":
        return { filter: `check:${filter.id}`, name: checkLabel(filter.id), albums, skippedIds };
      case "proposed":
        return { filter: "proposed", name: "Proposed changes", albums, skippedIds };
      case "failed":
        return { filter: "failed", name: "Failed research", albums, skippedIds };
      case "approvals":
        return null;
    }
  };
  const scopesWith = (onScreenIds: readonly string[], ticked: readonly string[]): BatchOption[] => {
    const of = category();
    return batchOptions({
      withheld,
      filter: of,
      onScreen: onScreenIds,
      selected: ticked,
      skipped: of?.skippedIds ?? [],
      scan: scanId && scanName ? { id: scanId, name: scanName } : null,
    });
  };
  const batchScopes = () => {
    const drawn = scroller.current
      ? onScreen(scroller.current, scroller.current.querySelectorAll<HTMLElement>("[data-review-row]"))
      : [];
    const seen = new Set(drawn.map((el) => el.dataset.reviewRow));
    return scopesWith(
      albumRows.filter((id) => seen.has(id)),
      matchingIds.filter((id) => selected.has(id)),
    );
  };
  const batchAvailable = withheld === null || !!category()?.albums || albumRows.length > 0;
  // Another filter behind an open preview: that batch goes, and this view's
  // scope is prepared anew. What was on screen or ticked belonged to the other.
  if (batch && manual) setBatch(null);
  else if (batch && batch.view !== key && scope.kind !== "loading") {
    const options = scopesWith([], []);
    const initial = options.find((o) => o.key === batch.initial) ?? options[0];
    setBatch(initial ? { options, initial: initial.key, view: key, reset: true } : null);
  }

  // ---- the selected view ----
  const everythingButton = (
    <button type="button" className={QUIET_BUTTON} onClick={showEverything}>
      Show everything
    </button>
  );
  const emptyState = () => {
    const state = reviewState({
      snapshot,
      incomplete: review.incomplete,
      running,
      filtered,
      shown: filter.kind === "approvals" ? shownRequests.length : rows.length,
      skipped: skippedHere,
    });
    // Nothing of this scan's is left, whatever else waits.
    if (scanId && filter.kind === "all" && !album && (state === "filtered" || state === "clear")) {
      return <Empty title="No new album from this scan needs you.">{everythingButton}</Empty>;
    }
    switch (state) {
      case "rows":
        return null;
      case "loading":
        return <Quiet>Loading…</Quiet>;
      case "filtered":
        return (
          <Empty title="No album matches this filter.">
            <button type="button" className={QUIET_BUTTON} onClick={reset}>
              Clear filter
            </button>
          </Empty>
        );
      case "requests":
        return (
          <Quiet>
            {atLeast ? "Whether any album needs you isn't known." : "No albums need you."} A request is waiting for
            your answer above.
          </Quiet>
        );
      case "working":
        return (
          <Empty title="Still working.">
            <p className="mb-3">Checks or research are still running. What they find will be listed here.</p>
            <button type="button" className={QUIET_BUTTON} onClick={() => openActivityPanel()}>
              Open Activity
            </button>
          </Empty>
        );
      case "skipped":
        return (
          <Quiet>Everything listed here is skipped for now.</Quiet>
        );
      case "incomplete":
        return (
          <Empty title="This list may be incomplete.">
            <p>
              Nothing is listed, but not everything could be read or checked, so this is not an all-clear. See above
              for what is missing.
            </p>
          </Empty>
        );
      case "clear":
        return (
          <div className="px-8 py-14 text-center">
            <CheckCircle2 className="w-9 h-9 mx-auto mb-3 text-ok" />
            <h2 className="text-md font-medium mb-1.5">All clear.</h2>
            <p className="text-sm text-fg-3 max-w-md mx-auto">
              Checks run on their own in the background. Anything they find, any change proposed for an album and
              any research request that fails will be listed here.
            </p>
          </div>
        );
    }
  };

  // Where nothing can be listed: the address names something gone, or what it
  // needs is not known.
  let unlisted: React.ReactNode = null;
  if (stale) {
    unlisted = (
      <div role="status" className="rounded-md border border-warn/40 bg-warn-soft px-4 py-4 text-sm">
        <p className="text-fg-2">This link points to {scope.stale.map((n) => STALE_WHAT[n]).join(" and ")}.</p>
        <button type="button" onClick={reset} className={`mt-3 ${QUIET_BUTTON} bg-panel`}>
          Reset filters
        </button>
      </div>
    );
  } else if (scope.kind === "loading") {
    unlisted = <Quiet>Loading…</Quiet>;
  } else if (scanAlbums?.state === "unavailable") {
    unlisted = <Empty title="Which albums this scan added isn't known.">{everythingButton}</Empty>;
  }

  const inboxDetail = () => {
    const check = filter.kind === "check" ? checksById.get(filter.id) : undefined;
    const title = filter.kind === "check" ? checkLabel(filter.id) : FILTER_TITLE[filter.kind];
    const ignored =
      filter.kind === "check" && showIgnored
        ? ignoredFindings.filter((f) => f.check_id === filter.id && (!album || f.album_id === album))
        : [];
    const clearFailed =
      filter.kind === "failed" && !album && !scanId && !scope.job && !stale ? clearableFailed : 0;
    const offer = bulkOffer(scope, {
      openCount: check?.open_count,
      label: check?.meta.bulk_action_label,
      hasStatement: !!check && !!consequenceFor(check.meta.id),
      // Findings of this check in the rows drawn.
      rowsShown:
        filter.kind === "check"
          ? rows.reduce(
              (n, r) =>
                n + (r.kind === "group" ? 1 : r.items.filter((i) => i.type === "finding" && i.checkId === filter.id).length),
              0,
            )
          : 0,
    });

    let body: React.ReactNode = unlisted;
    if (!body) {
      body = (
        <>
          {skippedHere > 0 && (
            <p className="mb-2 flex flex-wrap items-center gap-2 text-xs text-fg-3">
              {skippedHere} skipped for now.
              <button type="button" className={QUIET_BUTTON} onClick={() => unskipRows(matching.map((r) => r.id))}>
                Show skipped ({skippedHere})
              </button>
            </p>
          )}
          {matchingIds.length > 0 && rows.length > 0 && (
            <div role="group" aria-label="Selection" className="mb-2 flex flex-wrap items-center gap-2 text-xs text-fg-3">
              <button type="button" className={QUIET_BUTTON} onClick={() => selectAll(matchingIds)}>
                {matchingIds.length === 1 ? "Select the 1 album" : `Select all ${matchingIds.length} albums`}
              </button>
              {selection && (
                <>
                  <button
                    type="button"
                    className={`${QUIET_BUTTON} h-auto min-h-7 py-1`}
                    onClick={() => openResearch({ scope: selection.scope, title: researchTitle(selection.label) })}
                  >
                    {selection.label}
                  </button>
                  {ruleActive && selection.scope.kind === "selected" && (
                    <button
                      type="button"
                      className={`${QUIET_BUTTON} h-auto min-h-7 py-1`}
                      onClick={() => setRuleRun(selection.scope.kind === "selected" ? selection.scope.album_ids : [])}
                    >
                      Run the rule on the selected…
                    </button>
                  )}
                  {coversActive && selection.scope.kind === "selected" && (
                    <button
                      type="button"
                      className={`${QUIET_BUTTON} h-auto min-h-7 py-1`}
                      onClick={() => setCoverScope(selection.scope.kind === "selected" ? selection.scope.album_ids : [])}
                    >
                      Add covers to the selected…
                    </button>
                  )}
                  <button type="button" className={QUIET_BUTTON} onClick={clearSelection}>
                    Clear selection
                  </button>
                </>
              )}
            </div>
          )}
          {(filter.kind === "all" || filter.kind === "approvals") && (
            <WaitingNotice count={waitingWork.length} className="mb-2 text-sm" />
          )}
          {rows.length + shownRequests.length > 0 && rowList()}
          {emptyState()}
        </>
      );
    }

    return (
      <section id={filter.kind === "check" ? `check-${filter.id}` : undefined} aria-labelledby="review-detail-heading">
        <DetailHead
          title={title}
          description={check?.meta.description}
          actions={
            <>
              {!manual && !stale && (
                <BatchEntry
                  available={batchAvailable}
                  options={batchScopes}
                  onOpen={(options, initial) => setBatch({ options, initial, view: key })}
                />
              )}
              {offered && (
                <button
                  type="button"
                  className={`${QUIET_BUTTON} h-auto min-h-7 py-1`}
                  onClick={() => openResearch({ scope: offered.scope, title: researchTitle(offered.label) })}
                >
                  <Sparkles className="w-3 h-3 shrink-0" />
                  <span>{offered.label}</span>
                </button>
              )}
              {filter.kind === "check" && !stale && (
                <button
                  type="button"
                  aria-pressed={showIgnored}
                  onClick={() => setParam("ignored", showIgnored ? null : "1")}
                  className={QUIET_BUTTON}
                >
                  {showIgnored ? <EyeOff className="w-3 h-3" /> : <Eye className="w-3 h-3" />}
                  {showIgnored ? "Hide ignored" : "Show ignored"}
                </button>
              )}
              {offer.kind === "offer" && check && !manual && (
                <button
                  type="button"
                  onClick={() => setBulk({ check, notShown: offer.notShown, view: key })}
                  className={`${QUIET_BUTTON} h-auto min-h-7 py-1`}
                >
                  <Zap className="w-3 h-3 shrink-0" />
                  <span>
                    {check.meta.bulk_action_label} ({offer.count})
                    {offer.notShown > 0 && ` · includes ${offer.notShown} not shown here`}
                  </span>
                </button>
              )}
              {clearFailed > 0 && (
                <button
                  type="button"
                  onClick={() =>
                    setPendingDelete({ kind: "bulk", statuses: ["failed"], label: "failed", count: clearFailed })
                  }
                  className={QUIET_BUTTON}
                >
                  <Trash2 className="w-3 h-3" />
                  Clear {clearFailed} failed
                </button>
              )}
            </>
          }
          note={
            offer.kind === "withheld" && !manual
              ? `${check?.meta.bulk_action_label} isn't offered: the number of open findings isn't known.`
              : null
          }
        />
        {withheld && !manual && !stale && !scanId && (
          <p className="-mt-2 mb-3 text-xs text-fg-3">All matching albums aren't offered: {withheld}.</p>
        )}
        {body}
        {showIgnored && !stale && (!only || scanAlbums?.state === "ok") && (
          <div className="mt-4">
            <h3 className="text-xs text-fg-3 mb-1.5">Ignored ({ignoredQ.isLoading ? "…" : ignored.length})</h3>
            {ignoredQ.isLoading ? (
              <Quiet>Loading…</Quiet>
            ) : ignored.length === 0 ? (
              <Quiet>Nothing ignored for this check.</Quiet>
            ) : (
              <div className="rounded-md border border-line bg-panel-2 overflow-hidden divide-y divide-line">
                {ignored.map((f) => ignoredRow(f, ignored))}
              </div>
            )}
          </div>
        )}
      </section>
    );
  };

  const detail = () => {
    if (view.kind === "inbox") return inboxDetail();

    // Ignored findings.
    const byCheck = new Map<string, Finding[]>();
    for (const f of ignoredFindings) {
      const same = byCheck.get(f.check_id);
      if (same) same.push(f);
      else byCheck.set(f.check_id, [f]);
    }
    return (
      <section aria-labelledby="review-detail-heading">
        <DetailHead
          title="Ignored findings"
          count={ignoredQ.data && !unlisted ? ignoredFindings.length : undefined}
          description="Findings you chose to ignore. They are not counted anywhere and stay ignored until you restore them."
        />
        {unlisted ? (
          unlisted
        ) : ignoredQ.isLoading ? (
          <Quiet>Loading…</Quiet>
        ) : byCheck.size === 0 ? (
          <Quiet>{scanId ? "Nothing is ignored on this scan's new albums." : "Nothing is ignored."}</Quiet>
        ) : (
          <div className="space-y-4">
            {[...byCheck.entries()].map(([checkId, list]) => (
              <div key={checkId}>
                <h3 className="text-xs text-fg-3 mb-1.5">{checkLabel(checkId)}</h3>
                <div className="rounded-md border border-line bg-panel-2 overflow-hidden divide-y divide-line">
                  {list.map((f) => ignoredRow(f, list))}
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
    );
  };

  // ---- the rail ----
  const byCheck = snapshot?.counts.byCheck ?? {};
  // Registry order (the checks' display order); unknown checks last.
  const order = new Map(checks.map((c, i) => [c.meta.id, i]));
  const checkIds = Object.keys(byCheck).sort((a, b) => (order.get(a) ?? 1e9) - (order.get(b) ?? 1e9));
  // A check opened by link with nothing open keeps its entry.
  if (view.kind === "inbox" && view.filter.kind === "check" && !checkIds.includes(view.filter.id)) {
    checkIds.push(view.filter.id);
  }
  const current = (kind: Filter["kind"]) => view.kind === "inbox" && view.filter.kind === kind;
  const everything: View = { kind: "inbox", filter: { kind: "all" } };
  const byType = [
    { kind: "approvals" as const, n: waiting, unit: "request" },
    { kind: "proposed" as const, n: snapshot?.counts.suggestions ?? 0, unit: "album" },
    { kind: "failed" as const, n: snapshot?.counts.failures ?? 0, unit: "album" },
  ];

  return (
    <div className="@container flex-1 min-h-0 flex flex-col">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 px-4 min-h-[var(--filterbar-h)] border-b border-line bg-panel-2 text-sm shrink-0">
        <Inbox className="w-3.5 h-3.5 text-fg-2" />
        <h1 ref={heading} tabIndex={-1} className="font-medium rounded outline-none focus-visible:ring-2 focus-visible:ring-accent">
          Review
        </h1>
        <span className="text-fg-3 tabular-nums" aria-live="polite" data-review-summary>
          {summary}
        </span>
        {scanId && !stale && (
          <span className="inline-flex flex-wrap items-center gap-2 text-xs text-fg-2" data-review-scan>
            <span className="font-medium">{scanName}</span>
            {everythingButton}
          </span>
        )}
        {album && view.kind === "inbox" && (
          <span className="inline-flex items-center gap-1 h-6 pl-2 pr-1 rounded-full border border-line text-xs text-fg-2 max-w-[22rem]">
            <span className="truncate">Album: {albumName(albumsById.get(album), album)}</span>
            <button
              type="button"
              onClick={clearAlbum}
              aria-label="Clear the album filter"
              className="w-4 h-4 grid place-items-center rounded-full hover:bg-bg-3"
            >
              <X className="w-3 h-3" />
            </button>
          </span>
        )}
      </div>

      <SourceNotice sources={sources} className="mx-4 mt-3 mb-1" />
      {(unread.length > 0 || unfinished.length > 0) && (
        <div role="status" data-review-incomplete className="mx-4 mt-3 mb-1 rounded-md border border-warn/40 bg-warn-soft px-3 py-2 text-sm text-fg-2">
          {unread.length > 0 && <p>The {unread.join(" and ")} could not be read, so this list may be incomplete.</p>}
          {unfinished.length > 0 && (
            <p>Not finished on this library: {unfinished.join(", ")}. This list may be incomplete.</p>
          )}
        </div>
      )}

      <p ref={offlineStatus} aria-live="polite" data-offline-announcement className="sr-only" />
      {offline.length > 0 && (
        <div
          data-review-offline
          className="mx-4 mt-3 mb-1 rounded-md border border-line bg-panel-2 px-3 py-2 text-sm text-fg-2"
        >
          {offline.map((o) => (
            <p key={o.id}>{o.text}</p>
          ))}
        </div>
      )}

      {/* The rail goes beside the list only when the page (not the window) has
          room for both: at a 768 px window the sidebar leaves 544 px. */}
      <div className="flex-1 min-h-0 flex flex-col @2xl:flex-row">
        <nav
          aria-label="Filters"
          className="shrink-0 max-h-[40%] @2xl:max-h-none @2xl:w-[200px] @4xl:w-[248px] overflow-y-auto border-b @2xl:border-b-0 @2xl:border-r border-line bg-panel-2 px-2 py-3"
        >
          {scanId && <p className="px-2 pb-2 text-xs text-fg-4">These numbers are for all albums.</p>}
          <RailRow
            label="All open"
            count={snapshot ? total : undefined}
            unit="album"
            atLeast={atLeast}
            active={sameView(view, everything)}
            onSelect={() => select(everything)}
          />
          <RailGroup label="By type">
            {byType.map(
              ({ kind, n, unit }) =>
                (n > 0 || current(kind)) && (
                  <RailRow
                    key={kind}
                    label={FILTER_TITLE[kind]}
                    count={n}
                    unit={unit}
                    atLeast={atLeast}
                    active={current(kind)}
                    onSelect={() => select({ kind: "inbox", filter: { kind } })}
                  />
                ),
            )}
            {checkIds.map((id) => (
              <RailRow
                key={id}
                label={checkLabel(id)}
                count={byCheck[id] ?? 0}
                unit="finding"
                atLeast={atLeast}
                active={view.kind === "inbox" && view.filter.kind === "check" && view.filter.id === id}
                onSelect={() => select({ kind: "inbox", filter: { kind: "check", id } })}
              />
            ))}
          </RailGroup>
          <RailGroup label="Not counted">
            <RailRow
              label="Ignored findings"
              active={view.kind === "ignored"}
              onSelect={() => select({ kind: "ignored" })}
            />
            {/* Jobs in progress and their history are activity, not
                decisions: they live in the Activity panel. */}
            <button
              type="button"
              onClick={() => openActivityPanel({ section: "jobs" })}
              aria-haspopup="dialog"
              className={
                "w-full h-7 px-2 rounded flex items-center gap-2 text-left text-sm transition text-fg-2 hover:bg-bg-3 hover:text-fg " +
                "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
              }
            >
              <span className="truncate flex-1">Research requests and history</span>
              <ActivityIcon className="w-3 h-3 text-fg-4" aria-hidden />
            </button>
          </RailGroup>
        </nav>
        <div ref={scroller} data-review-scroll tabIndex={-1} className="flex-1 min-h-0 min-w-0 overflow-y-auto outline-none px-5 py-4">
          <p ref={announcement} aria-live="polite" data-announcement className="sr-only" />
          <p ref={selectionStatus} aria-live="polite" data-selection-status className="sr-only" />
          {detail()}
        </div>
      </div>

      <AlbumChangesDialog
        albumId={changes?.albumId ?? null}
        source={changes?.source}
        onClose={closeAlbumChanges}
        fallbackFocus={() => {
          if (compared !== null && rowIds.includes(compared)) setWanted({ row: compared, item: null, say: null });
          else heading.current?.focus();
        }}
      />
      <BatchDialog
        request={batch}
        onClose={() => setBatch(null)}
        fallbackFocus={() => heading.current?.focus()}
      />
      <AutomationRunNowDialog
        open={ruleRun !== null}
        scope={{ albums: ruleRun ?? [] }}
        count={ruleRun?.length ?? 0}
        onClose={() => setRuleRun(null)}
      />
      <CoverListDialog
        open={coverScope !== null}
        runId={null}
        scope={{ albums: coverScope ?? [] }}
        onClose={() => setCoverScope(null)}
      />
      <ResearchAllDialog
        request={research}
        onClose={() => setResearch(null)}
        onCompare={(albumId) => {
          setResearch(null);
          setCompared(albumId);
          openAlbumChanges(albumId);
        }}
        fallbackFocus={() => {
          const row = researched.current;
          if (row && rowIds.includes(row)) setWanted({ row, item: null, say: null });
          else heading.current?.focus();
        }}
      />
      <DeleteConfirmDialog pending={pendingDelete} onClose={() => setPendingDelete(null)} />
      {bulk && bulk.view === key && (
        <BulkQuickFixDialog
          open
          onClose={() => setBulk(null)}
          checkId={bulk.check.meta.id}
          checkLabel={bulk.check.meta.label}
          bulkActionLabel={bulk.check.meta.bulk_action_label ?? "Run bulk fix"}
          fixKind={bulk.check.meta.fix_kind}
          totalFindings={bulk.check.open_count}
          notShown={bulk.notShown}
        />
      )}
    </div>
  );
}

function Empty({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="px-8 py-14 text-center">
      <h2 className="text-md font-medium mb-1.5">{title}</h2>
      <div className="text-sm text-fg-3 max-w-md mx-auto">{children}</div>
    </div>
  );
}

function RailGroup({ label, note, children }: { label: string; note?: string; children: React.ReactNode }) {
  return (
    <div className="mt-4">
      <div className="flex items-baseline gap-2 px-2 mb-1 text-xs text-fg-3">
        <span className="font-medium">{label}</span>
        {note && <span className="ml-auto text-fg-4">{note}</span>}
      </div>
      {children}
    </div>
  );
}

/** One filter. Exactly one is current. */
function RailRow({
  label,
  count,
  unit,
  atLeast = false,
  active,
  onSelect,
}: {
  label: string;
  /** Absent where the number is not known without asking (ignored findings). */
  count?: number;
  /** What the number counts: "album", "finding", "request". */
  unit?: string;
  /** The number is a lower bound. */
  atLeast?: boolean;
  active: boolean;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-current={active ? "true" : undefined}
      title={label}
      className={
        "w-full h-7 px-2 rounded flex items-center gap-2 text-left text-sm transition " +
        "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent " +
        (active ? "bg-accent-soft text-accent font-medium" : "text-fg-2 hover:bg-bg-3 hover:text-fg")
      }
    >
      <span className="truncate flex-1">{label}</span>
      {count !== undefined && (
        <span className={"text-xs tabular-nums whitespace-nowrap " + (active ? "" : "text-fg-4")}>
          {count}
          {atLeast ? "+" : ""}
          {unit && <span> {count === 1 && !atLeast ? unit : `${unit}s`}</span>}
        </span>
      )}
    </button>
  );
}

function DetailHead({
  title,
  count,
  note,
  description,
  actions,
}: {
  title: string;
  count?: number;
  note?: string | null;
  description?: string;
  actions?: React.ReactNode;
}) {
  return (
    <header className="mb-4">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <h2 id="review-detail-heading" className="text-lg font-medium leading-tight">
          {title}
        </h2>
        {count !== undefined && <span className="text-sm text-fg-3 tabular-nums">{count}</span>}
        <div className="flex-1" />
        <div className="flex flex-wrap items-center gap-1.5">{actions}</div>
      </div>
      {note && (
        <p data-bulk-withheld className="mt-1 text-xs text-fg-3">
          {note}
        </p>
      )}
      {description && <p className="mt-2 text-sm text-fg-2 max-w-[68ch] leading-relaxed">{description}</p>}
    </header>
  );
}

function Quiet({ children }: { children: React.ReactNode }) {
  return <p className="rounded-md border border-dashed border-line px-3 py-6 text-sm text-fg-3">{children}</p>;
}
