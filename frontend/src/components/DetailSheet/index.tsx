import { AlertTriangle, ArrowLeft, CheckCircle2, CloudOff, Loader2, Sparkles, Trash2, X } from "lucide-react";
import { useEffect, useId, useRef, useState, type Ref } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import { toast } from "sonner";

import AlbumHero from "./AlbumHero";
import { useCurrentSave } from "@/hooks/useAlbumSaves";
import { researchItems, stageEditionCover } from "@/lib/api";
import { reviewUrl } from "@/lib/reviewLinks";
import { openAlbumChanges } from "@/lib/albumChanges";
import PropTable from "./PropTable";
import AudioAnalysis from "./AudioAnalysis";
import TrackList from "./TrackList";
import CorrectionsDiff from "./CorrectionsDiff";
import { resolverOffersCover, useCorrections } from "./corrections";
import FindingsSection from "./FindingsSection";
import { useAlbumFindings } from "@/hooks/useChecks";
import MoreMenu from "./MoreMenu";
import MyTagsSection from "./MyTagsSection";
import Section from "./Section";
import { ResearchGroup } from "../ResearchGroup";
import ResearchAllDialog from "../ResearchAllDialog";
import HintDialog from "./HintDialog";
import LookupSection from "./LookupSection";
import MissingEditions from "./MissingEditions";
import RemoveAlbumDialog from "./RemoveAlbumDialog";
import { subscribePanelFocus, takePanelFocusRequest } from "./panelFocus";
import { PANEL_MIN_WIDTH, panelFillsRow } from "./layout";

import { useTracks } from "@/hooks/useTracks";
import {
  useActiveJobForAlbum,
  useCancelResearchGroup,
  useEnqueueJob,
  useJobs,
  usePriorCoverAttempts,
} from "@/hooks/useJobs";
import { DELEGATED_WORK_QUERY_KEY, useDelegatedWork } from "@/hooks/useDelegatedWork";
import CopyInstructions from "@/components/CopyInstructions";
import WaitingNotice from "@/components/WaitingNotice";
import { useEligibleNames } from "@/hooks/useEligibleNames";
import { useKeptFocus } from "@/hooks/useKeptFocus";
import { workWords } from "@/lib/workWords";
import { useAlbumLookup, useStoredResolution } from "@/hooks/useAlbumResolution";
import { useAlbumsSnapshot } from "@/hooks/useAlbumsSnapshot";
import { useResizableWidth } from "@/hooks/useResizableWidth";
import {
  getAlbum,
  getScanStatus,
  listDelegatedWork,
  removeAlbumFromLibrary,
  type DelegatedWorkItem,
} from "@/lib/api";
import { getScanActivity, isScanActive, noteScanStatus, useScanActivity } from "@/lib/scanActivity";
import { startScan } from "@/lib/scanSession";
import type { Album, AlbumResolution, Job, JobConflictDetail, JobType } from "@/lib/types";

export interface AlbumPanelProps {
  /** The album to show. */
  album: Album;
  /** The finding a link named: its row is shown and focused. */
  focusFindingId?: number | null;
  /** Opened to decide something (from Review, or by a link naming it): what
   *  there is to decide comes before the tracks and takes focus. */
  decisionFirst?: boolean;
  /** The research request a link named. */
  focusRequestId?: string | null;
  /** Close the panel (the owner decides where that leads). */
  onClose: () => void;
  /** Where closing leads, when not to the list beside it ("Back to Track
   *  gaps"): shown as the panel's return action. */
  returnLabel?: string;
  /** Closes the panel after its album was removed (`onClose` without it). */
  onRemoved?: () => void;
  /** Compare the editions of an album. The owner has the dialog: this panel
   *  goes when its album is renamed or removed, and the comparison stays. */
  onCompare?: (albumId: string) => void;
  /** When the library was last scanned and saved; shown for a Missing album. */
  lastScanned?: string | null;
  /** Called when an apply rewrote the album, so the owner can update its list. */
  /** Width of the row the panel is docked in, when known. */
  availableWidth?: number | null;
  /** Px the list beside the panel keeps however wide the panel is dragged. */
  listMinWidth?: number;
  /** The panel's `<aside>`, for the owner's F6 handling. */
  ref?: Ref<HTMLElement>;
}

export const ALBUM_PANEL_ID = "album-panel";

/**
 * Album panel: a non-modal, resizable `<aside>` docked on the right of a
 * list. The list beside it stays interactive; showing another album swaps
 * the content. Knows nothing about routing — the owner passes the album and
 * what closing means — so it can sit beside any album list.
 *
 * Esc closes it only while focus is inside it, and only when nothing inside
 * (a menu, a tag picker, a dialog opened from it) has already used the key.
 * Dialogs opened from the panel are ordinary Radix modals over the window.
 *
 * When the row is too narrow for both the list's minimum and the panel's,
 * the panel covers the whole row (the owner positions the row `relative`
 * and keeps the list mounted, inert, underneath) and has no resize handle.
 */
export default function AlbumPanel({
  album,
  focusFindingId = null,
  decisionFirst = false,
  focusRequestId = null,
  onClose,
  returnLabel,
  lastScanned = null,
  onRemoved,
  onCompare,
  availableWidth = null,
  listMinWidth = 320,
  ref,
}: AlbumPanelProps) {
  const headingId = useId();
  const headingRef = useRef<HTMLHeadingElement>(null);

  // Drag-to-resize. Width persisted across sessions via localStorage.
  const { width, min, max, resizing, handleProps } = useResizableWidth({
    storageKey: "mm.sheet.width",
    defaultWidth: 480,
    minWidth: PANEL_MIN_WIDTH,
    maxWidth: 1200,
    available: availableWidth,
    reserve: listMinWidth,
  });

  // Opened from the keyboard: move focus to the heading.
  useEffect(() => {
    if (takePanelFocusRequest(album.id)) headingRef.current?.focus();
  }, [album.id]);
  useEffect(
    () =>
      subscribePanelFocus((id) => {
        if (id === album.id && takePanelFocusRequest(id)) headingRef.current?.focus();
      }),
    [album.id],
  );

  const fillsRow = panelFillsRow(availableWidth, listMinWidth);

  // Covering the row inerts the list. Focus left on a tile there (a mouse
  // open, or the window narrowed while the grid had focus) would be stranded
  // where no key reaches the panel, so bring it to the heading.
  useEffect(() => {
    if (!fillsRow) return;
    const heading = headingRef.current;
    const active = document.activeElement;
    if (!heading || heading.closest("aside")?.contains(active)) return;
    if (active?.closest('[role="dialog"], [role="alertdialog"]')) return;
    heading.focus({ preventScroll: true });
  }, [fillsRow, album.id]);

  const onKeyDown = (e: React.KeyboardEvent<HTMLElement>) => {
    if (e.key !== "Escape" || e.defaultPrevented) return;
    // React bubbles events out of portals; a dialog opened from the panel
    // is not inside it in the DOM.
    if (!e.currentTarget.contains(e.target as Node)) return;
    e.preventDefault();
    onClose();
  };

  return (
    <aside
      ref={ref}
      id={ALBUM_PANEL_ID}
      aria-labelledby={headingId}
      data-fills-row={fillsRow ? "" : undefined}
      className={`album-panel min-h-0 flex flex-col bg-panel ${
        fillsRow ? "absolute inset-0 z-10" : "relative shrink-0 border-l border-line"
      }`}
      style={fillsRow ? undefined : { width: `${width}px` }}
      onKeyDown={onKeyDown}
    >
      {/* Resize handle on the left edge — anchored absolutely so it sits on
          top of the border without affecting flex layout. Wider hit area
          than the visual hairline so it's easy to grab. */}
      {!fillsRow && <div
        className={`absolute top-0 left-0 bottom-0 w-1.5 -translate-x-1/2 cursor-col-resize z-10 group outline-none ${
          resizing ? "" : "transition-colors"
        }`}
        {...handleProps}
        role="separator"
        tabIndex={0}
        aria-orientation="vertical"
        aria-label="Resize album panel"
        aria-controls={ALBUM_PANEL_ID}
        aria-valuenow={Math.round(width)}
        aria-valuemin={min}
        aria-valuemax={Math.round(max)}
        title="Drag to resize; double-click to reset"
      >
        {/* Hairline that highlights on hover / focus / during drag */}
        <div
          className={`absolute top-0 bottom-0 left-1/2 -translate-x-1/2 w-px ${
            resizing
              ? "bg-accent w-0.5"
              : "bg-transparent group-hover:bg-accent/60 group-focus-visible:bg-accent group-focus-visible:w-0.5"
          }`}
        />
      </div>}
      <SheetBody
        album={album}
        focusFindingId={focusFindingId}
        decisionFirst={decisionFirst}
        focusRequestId={focusRequestId}
        lastScanned={lastScanned}
        onRemoved={onRemoved}
        onCompare={onCompare}
        onClose={onClose}
        returnLabel={returnLabel}
        headingId={headingId}
        headingRef={headingRef}
      />
    </aside>
  );
}

function SheetBody({
  album,
  focusFindingId,
  decisionFirst,
  focusRequestId,
  lastScanned,
  onRemoved,
  onCompare,
  onClose,
  returnLabel,
  headingId,
  headingRef,
}: {
  album: Album;
  focusFindingId: number | null;
  decisionFirst: boolean;
  focusRequestId: string | null;
  lastScanned: string | null;
  onRemoved?: () => void;
  onCompare?: (albumId: string) => void;
  onClose: () => void;
  returnLabel?: string;
  headingId: string;
  headingRef: Ref<HTMLHeadingElement>;
}) {
  const tracks = useTracks(album.id);
  const decideId = useId();
  const decideRef = useRef<HTMLHeadingElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  // Lives in the app-level apply registry: switching albums or closing the
  // panel mid-write is safe (the server finishes the apply regardless), and
  // the progress is back when this album is opened again.
  const enqueue = useEnqueueJob();
  const cancelGroup = useCancelResearchGroup();
  const { data: allJobs = [] } = useJobs();
  const { data: work } = useDelegatedWork();

  // The active job for THIS album (queued, running, or finished and not
  // yet applied or discarded). Sourced from the live jobs cache (kept fresh
  // by the App-level useJobsStream SSE subscriber), so close/reopen of the
  // panel preserves state and the panel updates the moment the worker
  // finishes.
  const activeJob = useActiveJobForAlbum(album.id);

  // Past cover-art lookups for this album that didn't yield a cover —
  // surfaced in the HintDialog when the user is about to request cover
  // research again, so they don't repeat past dead ends.
  const priorCoverAttempts = usePriorCoverAttempts(album.id);

  // Requests a Fix all run made for this album have no job card; the
  // delegated work list carries them. Unresolved ones (waiting, held,
  // running or awaiting review) count as a request like a card does.
  const batched = (Array.isArray(work) ? work : []).filter((i) => i.albumId === album.id && !!i.batchId);
  const batchedItems = batched.filter((i) => UNRESOLVED.has(i.state));
  // Opened to decide, the ones that wait for an answer are shown in full, as
  // a card's are, instead of pointing back to Review.
  const batchedDecisions = decisionFirst
    ? [
        ...new Set(
          batched.filter((i) => i.state === "awaiting_review" || i.state === "failed").map((i) => i.groupId ?? i.workId),
        ),
      ]
    : [];
  const batchedWaiting = batchedItems.filter((i) => !batchedDecisions.includes(i.groupId ?? i.workId));

  // Opening an album reads what is held and looks nothing up; the lookup is
  // the collector's to ask for (LookupSection).
  const stored = useStoredResolution(album.id);
  const lookup = useAlbumLookup(album);
  const resolution = lookup.answer ?? stored.data ?? undefined;

  // Hint dialog state. `pendingType` is the request type the user is about
  // to make once they submit a hint.
  const [pendingType, setPendingType] = useState<JobType | null>(null);
  // "Remove from library" confirmation (Missing albums only).
  const [confirmRemove, setConfirmRemove] = useState(false);
  // "Research this album…": the preview of what an assistant would be asked.
  const [researching, setResearching] = useState(false);
  // The user discarded the resolver's corrections; they come back when the
  // album is opened again.
  const [resolverDismissed, setResolverDismissed] = useState(false);
  // A job card the user discarded here (an old job's history record has
  // no review actions left, so Discard only hides it in this panel).
  const [jobDismissed, setJobDismissed] = useState<string | null>(null);

  // Reset per-album local state when switching albums.
  useEffect(() => {
    setPendingType(null);
    setConfirmRemove(false);
    setResearching(false);
    setResolverDismissed(false);
    setJobDismissed(null);
  }, [album.id]);

  // Missing (`missing_since` set): the scan did not find the album's folder.
  // The backend refuses every write to it (apply, cover, My Tags, analysis:
  // 409) and reads tracks from disk, so the panel keeps only what is stored
  // (hero, album info) plus "Remove from library".
  const isMissing = !!album.missing_since;
  // A Missing album's findings are not shown, so none is looked for.
  const { findings: albumFindings, isLoading: findingsLoading } = useAlbumFindings(
    album.id,
    isMissing ? null : focusFindingId,
  );
  const currentSave = useCurrentSave(album.id).data?.save;
  const unfinished = currentSave?.state === "unfinished" ? currentSave : null;

  const displayAlbum: Album = album;

  const reviewableJob =
    activeJob && !activeJob.result?.delegated && activeJob.id !== jobDismissed ? activeJob : null;

  // The proposed corrections, from a finished job or else from the
  // resolver; one diff, one set of ticks, one apply. A job's result for a
  // Missing album could not be applied (apply answers 409), so it is not
  // shown here; Review still lists it.
  const corrections = useCorrections({
    album: displayAlbum,
    activeJob: reviewableJob,
    resolution,
    tracks: tracks.data?.tracks ?? (tracks.isError ? [] : undefined),
    resolverDismissed,
    suppressed: isMissing,
  });
  const reviewing = corrections.source !== null;

  // A lookup answer appears below the tracks: bring it into view when it
  // arrives, not when an album showing one is opened.
  const lookupRef = useRef<HTMLDivElement>(null);
  const arriving = useRef({ albumId: album.id, running: lookup.isRunning });
  useEffect(() => {
    const before = arriving.current;
    arriving.current = { albumId: album.id, running: lookup.isRunning };
    if (before.albumId !== album.id) return;
    if (before.running && !lookup.isRunning) lookupRef.current?.scrollIntoView?.({ block: "nearest" });
  }, [album.id, lookup.isRunning]);
  const reviewedJob = corrections.job;
  const isQueued = !isMissing && (activeJob?.status === "queued" || activeJob?.status === "running");

  // Most recent failed job for this album. Surfaced in the banner so the
  // user can inspect the error inline; a research card's own items carry
  // their Retry (ResearchGroup), an old job's history record has none.
  const recentFailedJob =
    !activeJob && !isMissing
      ? allJobs
          .filter((j) => j.album_id === album.id && j.status === "failed")
          .sort((a, b) => (a.created_at < b.created_at ? 1 : -1))[0]
      : null;

  // Cancel on a card cancels the research behind it (every waiting, held
  // or running request of the card), never deletes it: deleting is only for
  // finished history. The `work` events refresh the caches (rule 5).
  const onCancelResearch = async (groupId: string) => {
    if (!window.confirm("Cancel this research request? Results already waiting for review are kept.")) return;
    try {
      const res = await cancelGroup.mutateAsync(groupId);
      toast(res.cancelled === 1 ? "Research request cancelled" : `${res.cancelled} research requests cancelled`, {
        duration: 2500,
      });
    } catch (err) {
      const e = err as Error & { status?: number };
      if (e.status === 409) {
        toast.warning(e.message || "Nothing is waiting or in progress to cancel.");
      } else {
        toast.error(e.message || "Couldn't cancel the research request");
      }
    }
  };

  // ---- Request research ----

  // Any present album that has no unresolved
  // request (a card or a batched item) can get one, whatever the assistant
  // situation: a request made with no assistant added waits for one.
  const hasUnresolvedRequest = !!activeJob || batchedItems.length > 0;
  const researchEntry = !isMissing;
  const onRequestResearch = (which: JobType) => {
    if (hasUnresolvedRequest) return;
    setPendingType(which);
  };

  const onHintSubmit = async (hint: string, attachCover: boolean) => {
    const which = pendingType;
    setPendingType(null);
    if (!which) return;
    await queueJob(which, hint, attachCover);
  };

  const queueJob = async (which: JobType, hint: string, attachCover: boolean) => {
    try {
      await enqueue.mutateAsync({
        albumId: album.id, jobType: which, hint, attachCover,
      });
      const label =
        which === "metadata" ? "Metadata"
        : which === "cover" ? "Cover art"
        : "Metadata + cover";
      toast(`${label} research requested`, { duration: 3000 });
    } catch (err) {
      // 409 = album already has an unresolved request.
      const e = err as Error & { status?: number };
      const detail = (err as { detail?: JobConflictDetail }).detail;
      if (e.status === 409 || (typeof detail === "object" && detail?.error === "active_job_exists")) {
        toast.warning("Research is already requested for this album", { duration: 4000 });
      } else {
        toast.error("Could not request research", {
          description: (err as Error).message || undefined,
          duration: 4000,
        });
      }
    }
  };

  // ---- The cover ----

  // "Use MusicBrainz cover" holds that image and shows the change in the
  // album's changes dialog. Offered when the resolver has one and no request
  // is unresolved.
  const offerMusicBrainzCover = !isMissing && !hasUnresolvedRequest && resolverOffersCover(resolution);
  const onUseMusicBrainzCover = () => {
    const url = resolution?.cover_url?.value;
    if (!url) return;
    void stageEditionCover(album.id, { url }).then(
      (art) => openAlbumChanges(album.id, { kind: "supplied_cover", art }),
      (e: Error) => toast.error(e.message || "That cover could not be fetched"),
    );
  };

  // ---- Discard the corrections shown ----

  const onDiscard = () => {
    if (reviewedJob) {
      setJobDismissed(reviewedJob.id);
    } else {
      setResolverDismissed(true);
    }
  };

  // "Remove from library" (`DELETE /api/albums/{id}`): the only path that
  // drops the album's row, with its fingerprints, My Tags and MusicBrainz
  // blocklist. Confirmed in RemoveAlbumDialog; on success the panel closes.
  // The operation refuses while a scan runs and while
  // research is unresolved. This window asks first, to say so early; a
  // refusal that comes back all the same is shown in the dialog.
  const qc = useQueryClient();
  const [removing, setRemoving] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  useEffect(() => {
    if (!confirmRemove) setRefusal(null);
  }, [confirmRemove]);

  // The folder came back while the dialog was open: there is no removal to
  // confirm any more, now or if the album goes missing again.
  if (confirmRemove && !isMissing && !removing) setConfirmRemove(false);

  const reasonNotToRemove = async (): Promise<string | null> => {
    // Read, not remembered: an assistant may have started a scan.
    const scan = await getScanStatus();
    noteScanStatus(scan);
    if (scan.status === "running" || scan.status === "cancelling" || isScanActive(getScanActivity().phase)) {
      return "A scan is running. Wait for it to finish, then remove the album.";
    }
    // The panel may still show the album as it was before a scan found it.
    if (!(await getAlbum(album.id)).missing_since) {
      return "This album's folder is back, so the album was not removed.";
    }
    const items = await qc.fetchQuery({
      queryKey: DELEGATED_WORK_QUERY_KEY,
      queryFn: listDelegatedWork,
      staleTime: 0,
    });
    const unresolved =
      (Array.isArray(items) && items.some((i) => i.albumId === album.id && UNRESOLVED.has(i.state))) ||
      activeJob?.status === "queued" ||
      activeJob?.status === "running";
    return unresolved
      ? "This album has research that is not finished. Cancel it or resolve it in Review, then remove the album."
      : null;
  };

  const onRemoveFromLibrary = async () => {
    if (removing) return;
    setRemoving(true);
    setRefusal(null);
    try {
      const reason = await reasonNotToRemove();
      if (reason) {
        setRefusal(reason);
        return;
      }
      await removeAlbumFromLibrary(album.id);
      toast.success("Removed from library", { duration: 3000 });
      // The album_id is gone from the snapshot now; useLibraryEvents-
      // Stream's AlbumDeleted handler already invalidates ['albums-
      // snapshot'], so closing lands on the refreshed list with this
      // album absent.
      setConfirmRemove(false);
      (onRemoved ?? onClose)();
    } catch (err) {
      setRefusal(`The album was not removed: ${(err as Error).message || "no reason given"}`);
    } finally {
      setRemoving(false);
    }
  };

  // What there is to decide: the research requests and the findings. Shown
  // above the tracks when the album was opened to decide, else in place.
  const research = (
    <>
        {unfinished && (
          <div className="mx-4 my-3 rounded-md border border-warn/40 bg-warn-soft p-3 text-sm flex flex-wrap items-center gap-2">
            <span className="flex-1 min-w-0">A save of this album did not finish.</span>
            <button
              type="button"
              className="h-7 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
              onClick={() => openAlbumChanges(album.id, { kind: "show_save", saveId: unfinished.save_id })}
            >
              See the save
            </button>
          </div>
        )}
        {/* In-flight request banner — shown while a request for THIS album
            is waiting or in progress. Cancel cancels the research behind
            the card (POST /api/ai/jobs/{id}/cancel), never deletes it. */}
        {activeJob?.result?.delegated && <ResearchGroup job={activeJob} missing={isMissing} onCompare={onCompare} />}
        {batchedDecisions.map((id) => (
          <ResearchGroup
            key={id}
            groupId={id}
            albumId={album.id}
            title={displayAlbum.title}
            missing={isMissing}
            onCompare={onCompare}
          />
        ))}
        {/* Waiting requests with no banner of their own say so once, here. */}
        {!(!activeJob && batchedWaiting.length > 0) && (
          <WaitingNotice
            count={(Array.isArray(work) ? work : []).filter((i) => i.albumId === album.id && i.waitingForAgent).length}
            className="mx-4 my-3 text-sm"
            said={!!activeJob?.result?.delegated}
          />
        )}
        {!activeJob && batchedWaiting.length > 0 && !isMissing && (
          <BatchedRequestBanner
            items={batchedWaiting}
            onCancel={onCancelResearch}
            cancelling={cancelGroup.isPending}
            onCompare={onCompare}
          />
        )}
        {isQueued && activeJob && !activeJob.result?.delegated && (
          <div className="mx-4 my-3 rounded-md border border-accent/40 bg-accent-soft p-3 text-sm flex items-center gap-2.5">
            {/* Nothing turns while it is only queued. */}
            {activeJob.status === "running" && <Loader2 className="w-4 h-4 spin text-accent shrink-0" />}
            <div className="flex-1 min-w-0">
              <div className="font-medium text-fg">
                {activeJob.status === "queued" ? "Queued" : "Running"}
              </div>
              <div className="text-xs text-fg-3 mt-0.5">
                {jobTypeBlurb(activeJob.job_type)} · you can close this panel and we'll let you know
              </div>
            </div>
            <button
              type="button"
              onClick={() => void onCancelResearch(activeJob.id)}
              disabled={cancelGroup.isPending}
              title="Cancel this research request"
              className="h-7 px-2.5 border border-line bg-panel rounded text-xs text-fg-2 hover:bg-bg-3 hover:text-fg transition disabled:opacity-60 shrink-0"
            >
              {cancelGroup.isPending ? "Cancelling…" : "Cancel"}
            </button>
          </div>
        )}

        {/* Failed-request banner — surfaces the most recent failure for
            this album inline, instead of navigating to Review and finding
            the row. */}
        {recentFailedJob?.result?.delegated && <ResearchGroup job={recentFailedJob} missing={isMissing} onCompare={onCompare} />}
        {recentFailedJob && !recentFailedJob.result?.delegated && (
          <div className="mx-4 my-3 rounded-md border border-err/40 bg-err-soft p-3 text-sm flex items-start gap-2.5">
            <AlertTriangle className="w-4 h-4 text-err shrink-0 mt-0.5" />
            <div className="flex-1 min-w-0">
              <div className="font-medium text-fg">Last attempt failed</div>
              {recentFailedJob.error && (
                <div
                  className="text-xs text-fg-3 mt-0.5 truncate"
                  title={recentFailedJob.error}
                >
                  {recentFailedJob.error}
                </div>
              )}
            </div>
            <div className="flex items-center gap-1.5 shrink-0">
              <Link
                to={`/review?job=${encodeURIComponent(recentFailedJob.id)}`}
                className="h-7 px-2.5 border border-line bg-panel rounded text-xs text-fg-2 hover:bg-bg-3 hover:text-fg transition inline-flex items-center"
              >
                View in Review
              </Link>
            </div>
          </div>
        )}
    </>
  );
  const findings = (
    <>
        {/* Findings. Hidden on Missing albums: their open findings persist
            (findings stay real across the Present → Missing transition),
            but every Fix path would fail at the FS layer. Findings will
            reappear when the album returns. */}
        {!isMissing && (
          <FindingsSection
            album={displayAlbum}
            focusFindingId={focusFindingId}
            genreRowShown={corrections.rows.some((r) => r.key === "album:genre")}
          />
        )}
    </>
  );
  const toDecide =
    decisionFirst &&
    !isMissing &&
    (!!activeJob ||
      batchedDecisions.length > 0 ||
      batchedItems.length > 0 ||
      !!recentFailedJob ||
      albumFindings.length > 0);

  // Opened to decide: focus goes to the named request, else to the heading
  // (a named finding's row takes it itself), once per album and link. A
  // Missing album's one thing to decide is its notice.
  const focusedFor = useRef<string | null>(null);
  useEffect(() => {
    if (!decisionFirst) return;
    const link = `${album.id}:${focusRequestId ?? focusFindingId ?? ""}`;
    if (focusedFor.current === link) return;
    const card = focusRequestId
      ? bodyRef.current?.querySelector<HTMLElement>(`[data-job-id="${CSS.escape(focusRequestId)}"]`)
      : null;
    // The named finding may still be on its way, or not be this album's.
    if (focusFindingId !== null && findingsLoading) return;
    const findingShown = albumFindings.some((f) => f.id === focusFindingId);
    const target = isMissing
      ? bodyRef.current?.querySelector<HTMLElement>("[data-missing-notice]")
      : (card ?? (findingShown ? null : decideRef.current));
    if (!target) return;
    focusedFor.current = link;
    target.scrollIntoView?.({ block: "nearest" });
    target.focus({ preventScroll: true });
  });

  const footerHasContent = isMissing || reviewing || researchEntry;

  return (
    <>
      {/* Panel head */}
      <div className="flex items-center justify-between gap-2 px-4 h-11 border-b border-line shrink-0">
        <div className="flex items-center gap-1.5 mono text-xs text-fg-3 min-w-0">
          {returnLabel ? (
            // Opened from another page: say where closing leads.
            <button
              type="button"
              onClick={onClose}
              data-panel-return=""
              className="inline-flex items-center gap-1 h-7 px-1.5 -ml-1.5 rounded text-accent hover:bg-bg-3 shrink-0 max-w-[60%] focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
              title={`${returnLabel} (Esc)`}
            >
              <ArrowLeft className="w-3.5 h-3.5 shrink-0" />
              <span className="truncate">{returnLabel}</span>
            </button>
          ) : (
            <span aria-hidden="true">Library</span>
          )}
          <span className="text-fg-4" aria-hidden="true">▸</span>
          <h2
            id={headingId}
            ref={headingRef}
            tabIndex={-1}
            data-panel-heading=""
            className="text-fg-2 truncate font-normal rounded-sm outline-none focus-visible:ring-2 focus-visible:ring-accent"
            title={displayAlbum.title ?? displayAlbum.dir_name}
          >
            {displayAlbum.title || displayAlbum.dir_name}
          </h2>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="w-8 h-8 shrink-0 grid place-items-center text-fg-3 hover:text-fg hover:bg-bg-3 rounded transition"
          aria-label="Close album panel"
          title={returnLabel ? `Close: ${returnLabel.replace(/^Back/, "back")} (Esc)` : "Close (Esc)"}
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      {/* Panel body — scrolls */}
      <div ref={bodyRef} className="flex-1 overflow-y-auto">
        <AlbumHero
          album={displayAlbum}
          resolution={resolution}
          onUseMusicBrainzCover={offerMusicBrainzCover ? onUseMusicBrainzCover : undefined}
          onRequestCoverResearch={researchEntry && !hasUnresolvedRequest ? () => onRequestResearch("cover") : undefined}
        />

        {/* Missing: one message. What it says rests on the scan: a folder
            back at the same path is the same album id, so its row (and
            everything attached) is Present again; a folder at a new path
            hashes to a new id and is scanned in as a separate album. */}
        {isMissing && displayAlbum.missing_since && (
          <MissingNotice
            key={album.id}
            albumId={album.id}
            since={displayAlbum.missing_since}
            path={displayAlbum.path}
            lastScanned={lastScanned}
          />
        )}

        {toDecide && (
          <div role="region" aria-labelledby={decideId}>
            <h3
              id={decideId}
              ref={decideRef}
              tabIndex={-1}
              className="mx-4 mt-3 mb-1 text-sm font-medium rounded outline-none focus-visible:ring-2 focus-visible:ring-accent"
            >
              To decide
            </h3>
            {research}
            {findings}
          </div>
        )}

        {/* Tracks are read from the files, so a Missing album has none
            to show; the hero keeps the stored track count. */}
        {!isMissing && (
        <Section
          id="tracks"
          title="Tracks"
          defaultOpen
          meta={
            tracks.data
              ? <span>{tracks.data.tracks.length} tracks</span>
              : null
          }
        >
          {tracks.data ? (
            <TrackList
              album={displayAlbum}
              tracks={tracks.data.tracks}
              resolution={resolution}
            />
          ) : (
            <div className="px-4 py-3 text-xs text-fg-4">Loading tracks…</div>
          )}
        </Section>
        )}

        <Section id="album-info" title="Album info">
          <PropTable album={displayAlbum} />
        </Section>

        {!toDecide && research}

        {!isMissing && (
          <div className="mx-4 my-3 text-sm">
            <button
              type="button"
              onClick={() => setResearching(true)}
              className="h-7 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 inline-flex items-center gap-1.5 focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
            >
              <Sparkles className="w-3 h-3 shrink-0" aria-hidden />
              Research this album…
            </button>
            <p className="mt-1 text-xs text-fg-4">Shows what an assistant would be asked. Changes nothing.</p>
          </div>
        )}

        {/* The explicit lookup, its answer, and the proposed corrections. */}
        <div ref={lookupRef}>
          {isMissing && onCompare && (
            <MissingEditions key={album.id} albumId={album.id} onCompare={() => onCompare(album.id)} />
          )}
          {!isMissing && (
            <LookupSection
              key={album.id}
              onCompare={onCompare && (() => onCompare(album.id))}
              lookup={lookup}
              onLookup={() => {
                setResolverDismissed(false);
              }}
            />
          )}
        </div>

        {/* The proposed corrections. They are picked and approved in the
            changes dialog; a finished result is decided in Review. */}
        {reviewing && (
          <CorrectionsDiff
            album={displayAlbum}
            title={
              corrections.source === "job"
                ? "Suggested corrections"
                : "MusicBrainz corrections"
            }
            meta={correctionsMeta(corrections.source, reviewedJob, resolution)}
            rows={corrections.rows}
            coverPreview={corrections.coverPreview}
            onRetryCoverPreview={corrections.retryCoverPreview}
            emptyMessage={reviewedJob ? jobEmptyMessage(reviewedJob) : undefined}
            notes={reviewedJob ? jobNotes(reviewedJob) : null}
          />
        )}

        {!toDecide && findings}

        {/* My Tags — user's own taxonomy ("Cocktail Hour", "Christmas",
            "Instrumental"…) for shuffling and playlist construction.
            Distinct from FLAC GENRE; stored per-track in the cache + a
            hidden sidecar JSON in the album dir.

            Hidden on Missing albums: tag mutations write the
            sidecar JSON into the album dir, which doesn't exist. */}
        {!isMissing && (
          <MyTagsSection albumId={album.id} tracks={tracks.data?.tracks ?? []} />
        )}

        {/* Audio analysis — hidden on Missing albums (analysis
            reads the FLAC files, which aren't accessible). */}
        {!isMissing && (
          <Section
            id="audio-analysis"
            title="Audio analysis"
            meta={
              tracks.data
                ? <AnalysisMeta tracks={tracks.data.tracks} />
                : null
            }
          >
            {tracks.data ? (
              <AudioAnalysis albumId={album.id} tracks={tracks.data.tracks} />
            ) : (
              <div className="px-4 py-3 text-xs text-fg-4">Loading…</div>
            )}
          </Section>
        )}
      </div>

      <ResearchAllDialog
        request={
          researching ? { scope: { kind: "album", album_id: album.id }, title: "Research this album" } : null
        }
        onClose={() => setResearching(false)}
        onCompare={
          onCompare &&
          ((id) => {
            setResearching(false);
            onCompare(id);
          })
        }
      />

      {/* Hint dialog — the door to a single request made here. */}
      <HintDialog
        open={pendingType !== null}
        purpose="research"
        pending={enqueue.isPending}
        mode={pendingType ?? "metadata"}
        albumTitle={displayAlbum.title || displayAlbum.dir_name}
        priorCoverAttempts={
          pendingType === "cover" || pendingType === "metadata+cover"
            ? priorCoverAttempts
            : []
        }
        onSubmit={onHintSubmit}
        onCancel={() => setPendingType(null)}
      />

      {/* Panel footer: the panel's one primary action. Shown only when it
          has something to offer. */}
      {footerHasContent && (
      <div className="flex items-center gap-2 h-12 px-3 border-t border-line bg-panel-2 shrink-0">
        {isMissing ? (
          <>
            <div className="flex-1" />
            <button
              type="button"
              onClick={() => setConfirmRemove(true)}
              disabled={removing}
              className="h-8 px-3 rounded border border-err/40 bg-err-soft text-err text-sm font-medium hover:bg-err/15 transition disabled:opacity-60 inline-flex items-center gap-1.5 whitespace-nowrap shrink-0"
            >
              <Trash2 className="w-3.5 h-3.5" /> Remove from library…
            </button>
          </>
        ) : (
          <>
            {researchEntry && (
              <button
                type="button"
                onClick={() => onRequestResearch("metadata")}
                disabled={hasUnresolvedRequest}
                className="h-8 px-3 border border-line rounded text-sm text-fg-2 hover:bg-bg-3 transition disabled:opacity-60 inline-flex items-center gap-1.5 whitespace-nowrap shrink-0"
                title={hasUnresolvedRequest ? "Research is already requested for this album" : undefined}
              >
                <Sparkles className="w-3.5 h-3.5 shrink-0" />
                <span>Request research…</span>
              </button>
            )}
            <div className="flex-1" />
            <MoreMenu disabled={hasUnresolvedRequest} />
            {reviewing && (
              <>
                <button
                  type="button"
                  onClick={onDiscard}
                  className="h-8 px-3 border border-line rounded text-sm text-fg-2 hover:bg-bg-3 transition inline-flex items-center whitespace-nowrap shrink-0"
                  title={
                    reviewedJob
                      ? "Hide this proposal until the album is opened again"
                      : "Hide these corrections until the album is opened again"
                  }
                >
                  Discard
                </button>
                {corrections.source === "resolver" ? (
                  <button
                    type="button"
                    onClick={() => openAlbumChanges(album.id, { kind: "stored_match" })}
                    className="h-8 px-3 rounded bg-accent text-accent-fg font-medium text-sm hover:opacity-90 transition inline-flex items-center gap-1.5 whitespace-nowrap shrink-0"
                  >
                    <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
                    Preview changes…
                  </button>
                ) : (
                  reviewedJob && (
                    <Link
                      to={reviewUrl({ kind: "proposed", job: reviewedJob.id })}
                      className="h-8 px-3 rounded bg-accent text-accent-fg font-medium text-sm hover:opacity-90 transition inline-flex items-center gap-1.5 whitespace-nowrap shrink-0"
                    >
                      Decide in Review
                    </Link>
                  )
                )}
              </>
            )}
          </>
        )}
      </div>
      )}

      <RemoveAlbumDialog
        open={confirmRemove}
        albumTitle={displayAlbum.title || displayAlbum.dir_name}
        removing={removing}
        refusal={refusal}
        onConfirm={() => void onRemoveFromLibrary()}
        onCancel={() => setConfirmRemove(false)}
      />
    </>
  );
}

function correctionsMeta(
  source: "resolver" | "job" | null,
  job: Job | null,
  resolution: AlbumResolution | undefined,
): string | undefined {
  if (source === "resolver" && resolution?.anchor) {
    const strategy = resolution.anchor_strategy !== "none" ? ` (${resolution.anchor_strategy})` : "";
    return `source: ${resolution.anchor.source}${strategy}`;
  }
  if (source === "job" && job) {
    const confidence = job.result?.metadata?.confidence ?? job.result?.cover?.confidence;
    return confidence ? `confidence: ${confidence}` : undefined;
  }
  return undefined;
}

/** What a finished job that proposes nothing says, by what it looked for. */
function jobEmptyMessage(job: Job): string {
  const looked = { metadata: !!job.result?.metadata, cover: !!job.result?.cover };
  if (looked.metadata && looked.cover) return "No corrections to apply, and no cover was found.";
  if (looked.cover) return "No cover was found for this album.";
  return "No corrections to apply.";
}

function jobNotes(job: Job): string | null {
  const notes = [job.result?.metadata?.notes, job.result?.cover?.notes]
    .map((n) => n?.trim())
    .filter((n): n is string => !!n);
  return notes.length > 0 ? [...new Set(notes)].join(" ") : null;
}

function MissingNotice({
  albumId,
  since,
  path,
  lastScanned,
}: {
  albumId: string;
  since: string;
  path: string;
  lastScanned: string | null;
}) {
  const titleId = useId();
  const checkId = useId();
  const record = useScanActivity();
  // When Check again was asked for, and why it was refused if it was.
  const [asked, setAsked] = useState<{ at: number; refused: string | null } | null>(null);
  const running = isScanActive(record.phase);
  // A saved scan's answer for this album is in the list read after it ended;
  // until then the album still reads as missing, found or not.
  const snapshot = useAlbumsSnapshot();
  const stillMissing =
    record.endedAt !== null &&
    snapshot.dataUpdatedAt >= record.endedAt &&
    !!snapshot.data?.find((a) => a.id === albumId)?.missing_since;

  const check = async () => {
    const at = Date.now();
    setAsked({ at, refused: null });
    // A running scan is joined: the outcome is that scan's.
    if (running) return;
    const result = await startScan("check-again");
    if (result.outcome === "refused") setAsked({ at, refused: result.reason });
  };

  const lastChecked = lastScanned ? new Date(lastScanned).toLocaleString() : "not known";
  // Only the outcome of a check asked for here; ScanStatus announces scans.
  let outcome = "";
  if (asked?.refused) {
    outcome = `The check did not finish: ${asked.refused.replace(/\.$/, "")}. Nothing was changed.`;
  } else if (asked && !running && record.endedAt !== null && record.endedAt >= asked.at) {
    outcome =
      record.phase === "done"
        ? stillMissing
          ? `Still not found. Last checked ${lastChecked}.`
          : ""
        : `The check did not finish: ${(record.message ?? "the scan stopped").replace(/\.$/, "")}. Nothing was changed.`;
  }

  return (
    <div
      role="group"
      aria-labelledby={titleId}
      data-missing-notice
      tabIndex={-1}
      className="mx-4 my-3 rounded-md outline-none focus-visible:ring-2 focus-visible:ring-accent border border-warn/40 bg-warn-soft p-3 text-sm flex items-start gap-2.5"
    >
      <CloudOff className="w-4 h-4 text-warn shrink-0 mt-0.5" aria-hidden="true" />
      <div className="flex-1 min-w-0">
        <div id={titleId} className="font-medium text-fg">Folder not found</div>
        <p className="text-xs text-fg-3 mt-1 leading-relaxed">
          The library scan on {formatMissingDate(since)} did not find this album at{" "}
          <code className="mono text-fg-2 break-all">{path}</code>. Musaic still has
          what it recorded before then, shown below.
        </p>
        <p className="text-xs text-fg-3 mt-1.5 leading-relaxed">
          If the folder is back at that path, the next scan brings the album back
          with its MusicBrainz match, fingerprints and My Tags. A folder moved or
          renamed inside the library is added as a separate album, and this one
          stays here until you remove it.
        </p>
        <p className="text-xs text-fg-4 mt-1.5">
          {lastScanned ? `Last checked ${lastChecked}` : "Last checked: not known"}
        </p>
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => void check()}
            aria-describedby={checkId}
            aria-disabled={running}
            className="h-7 px-2.5 border border-line bg-panel rounded text-xs text-fg-2 hover:bg-bg-3 hover:text-fg transition aria-disabled:opacity-60"
          >
            Check again
          </button>
          {running && (
            <span className="text-xs text-fg-3 inline-flex items-center gap-1.5">
              <Loader2 className="w-3 h-3 spin" aria-hidden="true" />
              {record.total > 0 ? `Scanning: ${record.scanned} of ${record.total} folders` : "Scanning…"}
            </span>
          )}
        </div>
        <p id={checkId} className="text-xs text-fg-4 mt-1">
          Scans your music folder again to look for this album.
        </p>
        <p role="status" aria-label="Check result" className="text-xs text-fg-2 mt-1.5 empty:hidden">
          {outcome}
        </p>
      </div>
    </div>
  );
}

/** The delegated work states a request is unresolved in. */
const UNRESOLVED = new Set<DelegatedWorkItem["state"]>(["queued", "claimed", "running", "awaiting_review"]);
/** Of those, the ones Cancel acts on (awaiting review is decided in Review). */
const CANCELLABLE = new Set<DelegatedWorkItem["state"]>(["queued", "claimed", "running"]);

/**
 * The album's requests from a batch (no job card of their own): what state
 * they are in, the instructions while they wait for a prompt, Cancel while any
 * is waiting, held or running, and the way to Review for one awaiting review.
 */
function BatchedRequestBanner({
  items,
  onCancel,
  cancelling,
  onCompare,
}: {
  items: DelegatedWorkItem[];
  onCancel: (groupId: string) => Promise<void>;
  cancelling: boolean;
  onCompare?: (albumId: string) => void;
}) {
  const cancellable = items.find((i) => CANCELLABLE.has(i.state) && i.groupId);
  const awaiting = items.some((i) => i.state === "awaiting_review");
  const held = items.find((i) => i.state === "claimed" || i.state === "running");
  const waiting = items.find((i) => i.waitingForAgent);
  // What is said of the album: an answer first, then work held, then waiting.
  const leading = items.find((i) => i.state === "awaiting_review") ?? held ?? waiting ?? items[0]!;
  const names = useEligibleNames(!!waiting);
  const said = workWords(leading, names);
  const focus = useKeptFocus<HTMLDivElement>();
  // A question has no line in the work list: read with the answer it came in.
  const asks = leading.state === "awaiting_review" && leading.outcome === "needs_input" && !!leading.groupId;
  const answers = useQuery({
    queryKey: ["research", leading.groupId],
    queryFn: () => researchItems(leading.groupId!),
    enabled: asks,
    staleTime: Infinity,
  });
  const question = asks
    ? (Array.isArray(answers.data) ? answers.data : []).find((i) => i.id === leading.workId)?.result?.recommendation
        .question
    : null;
  const origin = leading.batchOrigin === "research_all" ? "Research all" : "Fix all";
  return (
    <div
      {...focus}
      tabIndex={-1}
      data-batched-request
      className="mx-4 my-3 rounded-md border border-accent/40 bg-accent-soft p-3 text-sm flex flex-wrap items-center gap-2.5 focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
    >
      {!awaiting && held && <Loader2 className="w-4 h-4 spin text-accent shrink-0" />}
      <div className="flex-1 min-w-[12rem]">
        <div className="font-medium text-fg break-words">{said.words}</div>
        {!awaiting && said.detail.length > 0 && (
          <div className="text-xs text-fg-3 mt-0.5">{said.detail.join(" · ")}</div>
        )}
        {question && <p className="mt-0.5 break-words">{question}</p>}
        <div className="text-xs text-fg-3 mt-0.5">Research requested by {origin}</div>
      </div>
      {cancellable?.groupId && (
        <button
          type="button"
          onClick={() => void onCancel(cancellable.groupId!)}
          disabled={cancelling}
          title="Cancel this research request"
          className="h-7 px-2.5 border border-line bg-panel rounded text-xs text-fg-2 hover:bg-bg-3 hover:text-fg transition disabled:opacity-60 shrink-0"
        >
          {cancelling ? "Cancelling…" : "Cancel"}
        </button>
      )}
      {awaiting && leading.outcome === "no_match" && onCompare && (
        <button
          type="button"
          onClick={() => onCompare(leading.albumId)}
          className="h-7 px-2.5 border border-line bg-panel rounded text-xs text-fg-2 hover:bg-bg-3 hover:text-fg transition shrink-0"
        >
          Compare editions by hand
        </button>
      )}
      {awaiting && (
        <Link
          to={reviewUrl({ kind: "proposed", album: leading.albumId })}
          className="h-7 px-2.5 border border-line bg-panel rounded text-xs text-fg-2 hover:bg-bg-3 hover:text-fg transition inline-flex items-center shrink-0"
        >
          {leading.outcome === "proposal"
            ? "Review the suggestion"
            : leading.outcome === "needs_input"
              ? "See the question in Review"
              : "View in Review"}
        </Link>
      )}
      {waiting && !awaiting && (
        <div className="w-full">
          <CopyInstructions />
        </div>
      )}
    </div>
  );
}

function jobTypeBlurb(t: JobType): string {
  switch (t) {
    case "metadata":       return "Identifying album & proposing metadata corrections";
    case "cover":          return "Looking up cover art on Cover Art Archive";
    case "metadata+cover": return "Identifying album, proposing corrections, and looking up cover art";
  }
}

function AnalysisMeta({ tracks }: { tracks: { bpm: number | null; replaygain_track_gain: string | null }[] }) {
  if (tracks.length === 0) return null;
  const bpm = tracks.filter((t) => t.bpm !== null).length;
  const rg = tracks.filter((t) => t.replaygain_track_gain).length;
  const total = tracks.length;
  return (
    <span className="flex items-center gap-1.5">
      <Pill done={bpm === total && total > 0}>BPM {bpm === total && total > 0 ? "✓" : "—"}</Pill>
      <Pill done={rg === total && total > 0}>RG {rg === total && total > 0 ? "✓" : "—"}</Pill>
    </span>
  );
}

function Pill({ children, done }: { children: React.ReactNode; done: boolean }) {
  return (
    <span className={`mono text-[10px] px-1.5 py-0.5 rounded-sm border ${done ? "bg-ok-soft text-ok border-ok/30" : "bg-bg-3 text-fg-4 border-line"}`}>
      {children}
    </span>
  );
}

function formatMissingDate(iso: string): string {
  try {
    const d = new Date(iso);
    return d.toLocaleDateString();
  } catch {
    return iso;
  }
}
