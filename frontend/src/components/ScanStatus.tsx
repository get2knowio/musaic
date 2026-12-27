/**
 * The library scan's status above the list. What is shown follows the
 * numbers (folders read, findings, albums); what is announced does not: a
 * separate polite region says each status of a scan once. It never moves
 * focus or navigates by itself (lib/scanStatus.ts).
 */
import { useEffect, useRef, useState } from "react";
import { CheckCircle2, Loader2, RotateCcw, TriangleAlert, X } from "lucide-react";
import { Link } from "react-router-dom";
import { toast } from "sonner";

import { useQueryClient } from "@tanstack/react-query";

import CoverListDialog from "@/components/CoverListDialog";

import { useChecks } from "@/hooks/useChecks";
import { useCheckSweepStatus } from "@/hooks/useCheckSweepStatus";
import { useResearchBatches } from "@/hooks/useResearchBatches";
import { readReviewFromNow, useReviewSnapshot } from "@/hooks/useReviewSnapshot";
import { checkScanStatus } from "@/hooks/useScanFollower";
import { useScanAlbums, useScanSummary } from "@/hooks/useScanRecords";
import { retryScanChecks } from "@/lib/api";
import { matchingAlbums, scanLimit } from "@/lib/reviewScope";
import { claimFirstScan, clearFirstScan } from "@/lib/firstScan";
import { nothingLeft } from "@/lib/reviewEmpty";
import { cancelRunningScan, useScanActivity } from "@/lib/scanActivity";
import { startScan } from "@/lib/scanSession";
import { shownStatus, type ScanFound, type ShownScanStatus } from "@/lib/scanStatus";
import { reviewUrl } from "@/lib/reviewLinks";
import type { ScanCheckState } from "@/lib/types";

const DISMISSED_KEY = "mm.library.dismissedScan";

function readDismissed(): number | null {
  try {
    const v = sessionStorage.getItem(DISMISSED_KEY);
    return v === null ? null : Number(v);
  } catch {
    return null;
  }
}

// Kept across launches: the summary is the same after a restart.
const DISMISSED_SCANS_KEY = "mm.library.dismissedScans";

function readDismissedScans(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(DISMISSED_SCANS_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

function useDismissedScans() {
  const [ids, setIds] = useState(readDismissedScans);
  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === DISMISSED_SCANS_KEY) setIds(readDismissedScans());
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);
  const add = (more: readonly string[]) => {
    const next = [...ids.filter((i) => !more.includes(i)), ...more].slice(-40);
    setIds(next);
    try {
      localStorage.setItem(DISMISSED_SCANS_KEY, JSON.stringify(next));
    } catch {
      // Dismissed for this mount only.
    }
  };
  return [ids, add] as const;
}

export interface ShownScan extends ShownScanStatus {
  dismiss: () => void;
  /** The record, its albums or their items in Review are still being read. */
  pending: boolean;
}

/**
 * Whether the held Review holds what the checks of this scan found. The summary
 * says that they ended before Review has been read again (that rests between
 * reads), and a count called final must not change after. What is found settled
 * on opening the page is taken as it is.
 */
function useReviewCaughtUp(scanId: string | null, state: ScanCheckState | undefined): boolean {
  const qc = useQueryClient();
  const now = scanId && state ? `${scanId}:${state}` : null;
  const [seen, setSeen] = useState<string | null>(null);
  if (now !== null && now !== seen && (seen === null || state === "running")) setSeen(now);
  const caughtUp = now === null || seen === null || state === "running" || now === seen;
  useEffect(() => {
    if (caughtUp) return;
    let live = true;
    void readReviewFromNow(qc).then(() => {
      if (live) setSeen(now);
    });
    return () => {
      live = false;
    };
  }, [qc, now, caughtUp]);
  return caughtUp;
}

export function useScanStatus(input: {
  albumCount: number | null;
  scannedAt: string | null;
  folder: string;
}): ShownScan {
  const record = useScanActivity();
  const sweep = useCheckSweepStatus();
  const review = useReviewSnapshot();
  const { data: checks } = useChecks();
  // "Nothing to review" needs a snapshot read after the checks that followed
  // this scan reported; one from before it proves nothing.
  const checked =
    record.endedAt !== null &&
    record.checksReportedAt !== null &&
    record.checksReportedAt >= record.endedAt &&
    review.updatedAt >= record.checksReportedAt;
  const clear = nothingLeft(review.snapshot, review.incomplete, {
    scanning: false,
    sweep: sweep.data?.status ?? null,
    checkRunning: checks ? checks.some((c) => c.last_run?.status === "running") : null,
  });
  const [dismissed, setDismissed] = useState(readDismissed);
  const [dismissedScans, dismissScans] = useDismissedScans();

  const summary = useScanSummary();
  const { scan, checks: scanChecks, latest } = summary.data ?? {};
  // Until the record of the scan that just ended is read, what is held is
  // about an earlier one.
  const behind = record.phase === "done" && record.scanId !== null && latest?.id !== record.scanId;
  const batches = useResearchBatches().data;
  const research = summary.data?.research;
  const researchWaiting = (Array.isArray(batches) ? batches : []).find((b) => b.batchId === research?.batchId)
    ?.counts.queued;
  const scanNew = useScanAlbums(scan && scan.counts.new > 0 && !scan.firstScan ? scan.id : null);
  const only = scan ? scanLimit(scan.id, scanNew) : null;
  const needReview = !scan
    ? null
    : scan.counts.new === 0
      ? 0
      : scanNew?.state === "ok" && review.snapshot && only
        ? matchingAlbums(review.snapshot.albums, review.snapshot.groups, { kind: "all" }, only).length
        : null;
  const caughtUp = useReviewCaughtUp(
    scan && !scan.firstScan && scan.counts.new > 0 ? scan.id : null,
    scanChecks?.state,
  );
  const found: ScanFound | null =
    scan && scanChecks && latest && !behind
      ? {
          scan,
          latestId: latest.id,
          state: caughtUp ? scanChecks.state : "running",
          unfinished: scanChecks.incomplete.map(
            (i) => checks?.find((c) => c.meta.id === i.check)?.meta.label ?? i.check,
          ),
          needReview,
          research,
          researchWaiting,
          automation: summary.data?.automation,
          covers: summary.data?.coverRule,
        }
      : null;
  const shown = shownStatus({
    ...input,
    record,
    sweep: sweep.data?.status,
    review: {
      albums: review.snapshot?.counts.albums ?? 0,
      requests: review.snapshot?.counts.requests ?? 0,
      atLeast: review.incomplete.length > 0,
      allClear: clear && checked && !checks?.some((c) => c.last_run?.status === "failed"),
    },
    firstScan: record.phase === "done" && claimFirstScan(record.endedAt),
    dismissed,
    found,
    dismissedScans,
  });
  return {
    ...shown,
    pending: (behind && !summary.isError && (latest ? true : summary.isFetching)) || scanNew?.state === "loading" || !caughtUp,
    dismiss: () => {
      clearFirstScan();
      if (shown.dismissIds) dismissScans(shown.dismissIds);
      setDismissed(record.endedAt);
      try {
        sessionStorage.setItem(DISMISSED_KEY, String(record.endedAt));
      } catch {
        // Dismissed for this mount only.
      }
    },
  };
}

const BUTTON =
  "h-8 px-3 rounded bg-accent text-accent-fg text-sm font-medium hover:opacity-90 transition whitespace-nowrap inline-flex items-center gap-1.5 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent";
const QUIET =
  "h-8 px-3 border border-line rounded text-sm text-fg-2 hover:bg-bg-3 transition whitespace-nowrap inline-flex items-center gap-1.5 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent";

/**
 * What the live region holds: each status of a scan once. The shown text
 * changes with every finding fixed or album removed, and a later check sweep
 * brings "checking" back; none of that is news about the scan.
 */
function useAnnouncement({ kind, headline, detail, announceKey, pending }: ShownScan): {
  headline: string;
  detail: string;
} {
  const [text, setText] = useState({ headline: "", detail: "" });
  const said = useRef<Set<string> | null>(null);
  const last = useRef(kind);
  useEffect(() => {
    if (pending) return;
    // A status already there when the page is opened is read, not announced.
    const opening = said.current === null;
    if (said.current === null || (kind === "scanning" && last.current !== "scanning")) said.current = new Set();
    last.current = kind;
    const seen = said.current;
    const once = (key: string, words: string | null) => {
      if (!words || seen.has(key)) return null;
      seen.add(key);
      return opening ? null : words;
    };
    // Checking and complete share their headline; only the detail is new.
    const saved = kind === "checking" || kind === "complete";
    const newHeadline = once(saved ? "saved" : kind === "scanning" ? headline : kind, headline);
    const newDetail = once(`${kind} detail`, detail);
    if (announceKey && kind !== "none" && kind !== "scanning") {
      // Read from the record: once per scan and check state, whole.
      const words = once(announceKey, headline);
      if (words !== null) setText({ headline: words, detail: detail ?? "" });
      return;
    }
    if (kind === "none") setText({ headline: "", detail: "" });
    else if (newHeadline !== null) setText({ headline: newHeadline, detail: newDetail ?? "" });
    else if (newDetail !== null) setText((t) => ({ ...t, detail: newDetail }));
  }, [kind, headline, detail, announceKey, pending]);
  return text;
}

export default function ScanStatus({
  shown,
  onRefused,
}: {
  shown: ShownScan;
  /** A "Scan again" the server refused, with its reason. */
  onRefused: (reason: string) => void;
}) {
  const { kind, action } = shown;
  // The empty folder is the page's own empty state; here it is only said.
  const hidden = kind === "none" || kind === "verified-empty";
  const announcement = useAnnouncement(shown);

  const [retrying, setRetrying] = useState(false);
  // Kept while the dialog is open: the status may move on under it.
  const [listed, setListed] = useState<string | null>(null);
  const retry = async (scanId: string) => {
    setRetrying(true);
    try {
      await retryScanChecks(scanId);
    } catch (err) {
      toast.error("Couldn't retry the checks", { description: (err as Error).message });
    } finally {
      setRetrying(false);
    }
  };

  const scanAgain = async () => {
    const r = await startScan("scan-again");
    if (r.outcome !== "refused") return;
    toast.error("Couldn't start the scan", { description: r.reason });
    onRefused(r.reason);
  };

  const cancel = async () => {
    try {
      if ((await cancelRunningScan()) === "too_late") {
        toast("The scan is already saving its result", { description: "It will finish in a moment." });
      }
    } catch (err) {
      toast.error((err as Error).message || "Couldn't cancel the scan");
    }
  };

  const icon =
    kind === "scanning" || kind === "checking" ? (
      <Loader2 className="w-4 h-4 text-accent shrink-0 mt-0.5 animate-spin" aria-hidden />
    ) : kind === "complete" ? (
      <CheckCircle2 className="w-4 h-4 text-ok shrink-0 mt-0.5" aria-hidden />
    ) : (
      <TriangleAlert className="w-4 h-4 text-warn shrink-0 mt-0.5" aria-hidden />
    );

  return (
    <>
      {/* Not atomic: a new detail is said without repeating the headline. */}
      <div role="status" aria-label="Scan announcements" aria-atomic="false" className="sr-only">
        <span>{announcement.headline}</span> <span>{announcement.detail}</span>
      </div>
      {!hidden && (
        <div
          role="group"
          aria-label="Scan status"
          data-scan-status={kind}
          className={
            // Capped so enlarged text in a small window leaves the list in view.
            "flex flex-wrap items-start gap-x-3 gap-y-2 px-4 py-2.5 border-b border-line bg-panel-2 shrink-0 max-h-[40vh] [@media(max-height:300px)]:max-h-[20vh] overflow-y-auto"
          }
        >
          {icon}
          <p className="flex-1 min-w-[min(12rem,100%)] text-sm text-fg-2 leading-relaxed">
            <span className="font-medium text-fg">{shown.headline}</span>
            {shown.progress && (
              <>
                {" "}
                <span>{shown.progress}</span>
              </>
            )}
            {shown.detail && <> {shown.detail}</>}
          </p>
          <div className="flex flex-wrap items-center gap-1.5 ml-auto">
            {action === "cancel" && (
              <button type="button" className={QUIET} onClick={() => void cancel()}>
                Cancel
              </button>
            )}
            {shown.reviewNew && (
              <Link to={reviewUrl({ scan: shown.reviewNew.id })} onClick={clearFirstScan} className={BUTTON}>
                Review {shown.reviewNew.count} new {shown.reviewNew.count === 1 ? "album" : "albums"}
              </Link>
            )}
            {action === "review" && (
              <Link to="/review" onClick={clearFirstScan} className={shown.reviewNew ? QUIET : BUTTON}>
                {shown.reviewNew ? "Review everything" : "Review findings"}
              </Link>
            )}
            {shown.coverList && (
              <button type="button" className={QUIET} onClick={() => setListed(shown.coverList!)}>
                Review the covers list…
              </button>
            )}
            {shown.retry && (
              <button type="button" className={QUIET} disabled={retrying} onClick={() => void retry(shown.retry!)}>
                Retry
              </button>
            )}
            {action === "scan-again" && (
              <button type="button" className={BUTTON} onClick={() => void scanAgain()}>
                <RotateCcw className="w-3.5 h-3.5" aria-hidden />
                Scan again
              </button>
            )}
            {action === "check-again" && (
              <button type="button" className={BUTTON} onClick={() => void checkScanStatus()}>
                <RotateCcw className="w-3.5 h-3.5" aria-hidden />
                Check again
              </button>
            )}
            {shown.dismissible && (
              <button
                type="button"
                aria-label="Dismiss"
                title="Dismiss"
                onClick={shown.dismiss}
                className="h-8 w-8 grid place-items-center rounded text-fg-3 hover:bg-bg-3 transition"
              >
                <X className="w-4 h-4" aria-hidden />
              </button>
            )}
          </div>
        </div>
      )}
      <CoverListDialog open={listed !== null} runId={listed} onClose={() => setListed(null)} />
    </>
  );
}
