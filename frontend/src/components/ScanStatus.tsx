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

import { useChecks } from "@/hooks/useChecks";
import { useCheckSweepStatus } from "@/hooks/useCheckSweepStatus";
import { useReviewSnapshot } from "@/hooks/useReviewSnapshot";
import { checkScanStatus } from "@/hooks/useScanFollower";
import { claimFirstScan, clearFirstScan } from "@/lib/firstScan";
import { nothingLeft } from "@/lib/reviewEmpty";
import { cancelRunningScan, useScanActivity } from "@/lib/scanActivity";
import { startScan } from "@/lib/scanSession";
import { shownStatus, type ShownScanStatus } from "@/lib/scanStatus";

const DISMISSED_KEY = "mm.library.dismissedScan";

function readDismissed(): number | null {
  try {
    const v = sessionStorage.getItem(DISMISSED_KEY);
    return v === null ? null : Number(v);
  } catch {
    return null;
  }
}

export interface ShownScan extends ShownScanStatus {
  dismiss: () => void;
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
  });
  return {
    ...shown,
    dismiss: () => {
      clearFirstScan();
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
function useAnnouncement({ kind, headline, detail }: ShownScan): { headline: string; detail: string } {
  const [text, setText] = useState({ headline: "", detail: "" });
  const said = useRef<Set<string> | null>(null);
  const last = useRef(kind);
  useEffect(() => {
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
    if (kind === "none") setText({ headline: "", detail: "" });
    else if (newHeadline !== null) setText({ headline: newHeadline, detail: newDetail ?? "" });
    else if (newDetail !== null) setText((t) => ({ ...t, detail: newDetail }));
  }, [kind, headline, detail]);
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
            {action === "review" && (
              <Link to="/review" onClick={clearFirstScan} className={BUTTON}>
                Review findings
              </Link>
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
    </>
  );
}
