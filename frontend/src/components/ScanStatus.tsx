/**
 * The library scan's status above the list: one polite region, always
 * present so a change of status is announced once; its progress numbers are
 * not. It never moves focus or navigates by itself (lib/scanStatus.ts).
 */
import { useState } from "react";
import { CheckCircle2, Loader2, RotateCcw, TriangleAlert, X } from "lucide-react";
import { Link } from "react-router-dom";
import { toast } from "sonner";

import { useFindings } from "@/hooks/useChecks";
import { useCheckSweepStatus } from "@/hooks/useCheckSweepStatus";
import { useReview } from "@/hooks/useReview";
import { checkScanStatus } from "@/hooks/useScanFollower";
import { claimFirstScan, clearFirstScan } from "@/lib/firstScan";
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
  const review = useReview();
  const findings = useFindings();
  // "Nothing to review" needs findings read after the checks that followed
  // this scan reported; the ones cached from before it prove nothing.
  const checked =
    record.endedAt !== null &&
    record.checksReportedAt !== null &&
    record.checksReportedAt >= record.endedAt &&
    findings.dataUpdatedAt >= record.checksReportedAt;
  const [dismissed, setDismissed] = useState(readDismissed);
  const shown = shownStatus({
    ...input,
    record,
    sweep: sweep.data?.status,
    review: { count: review.count, lowerBound: review.countIsLowerBound, allClear: review.allClear && checked },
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
    <div
      role="status"
      aria-label="Scan status"
      data-scan-status={kind}
      className={
        hidden
          ? "sr-only"
          : // Capped so enlarged text in a small window leaves the list in view.
            "flex flex-wrap items-start gap-x-3 gap-y-2 px-4 py-2.5 border-b border-line bg-panel-2 shrink-0 max-h-[40vh] [@media(max-height:300px)]:max-h-[20vh] overflow-y-auto"
      }
    >
      {kind === "verified-empty" ? (
        shown.headline
      ) : hidden ? null : (
        <>
          {icon}
          <p className="flex-1 min-w-[min(12rem,100%)] text-sm text-fg-2 leading-relaxed">
            <span className="font-medium text-fg">{shown.headline}</span>
            {shown.progress && (
              <>
                {" "}
                <span aria-live="off">{shown.progress}</span>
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
        </>
      )}
    </div>
  );
}
