/**
 * The one status the Library shows above its list (spec 009,
 * contracts/scan-status.md). Pure: the first row that matches wins.
 */
import { scanResearchSentence } from "@/lib/afterScanWords";
import { scanAutomationSentence } from "@/lib/automationWords";
import { scanCoversSentence } from "@/lib/coverWords";
import type { ScanActivity } from "@/lib/scanActivity";
import { countsText, scanTime } from "@/lib/scanSummary";
import type { ScanAutomation, ScanCheckState, ScanCovers, ScanRecordInfo, ScanResearch } from "@/lib/types";

export type ScanStatusKind =
  | "none"
  | "scanning"
  | "checking"
  | "complete"
  | "verified-empty"
  | "partial"
  | "cancelled"
  | "failed"
  | "lost-contact";

export type ScanStatusAction = "cancel" | "review" | "scan-again" | "check-again" | "choose-folder";

export interface ShownScanStatus {
  kind: ScanStatusKind;
  headline: string;
  detail: string | null;
  /** Numbers that change while the status does not; never announced. */
  progress: string | null;
  action: ScanStatusAction | null;
  dismissible: boolean;
  /** The limited view to offer: a scan and how many of its new albums need review. */
  reviewNew?: { id: string; count: number } | null;
  /** The scan whose incomplete checks can be run again. */
  retry?: string | null;
  /** The covers list of the scan that waits to be approved (spec 021). */
  coverList?: string | null;
  /** The scans that Dismiss dismisses: every one the status names. */
  dismissIds?: string[];
  /** What is announced once; the counts may move under it. */
  announceKey?: string;
}

/** The record the status reads from (spec 018). */
export interface ScanFound {
  scan: ScanRecordInfo;
  /** The newest scan, which may have found nothing. */
  latestId: string;
  state: ScanCheckState;
  /** The names of the checks that did not finish. */
  unfinished: string[];
  /** New albums Review lists; null while not known. */
  needReview: number | null;
  /** What became of the research after it (spec 019). */
  research?: ScanResearch | null;
  /** How many of its requests still wait for an assistant. */
  researchWaiting?: number;
  /** The automation rule's run of the scan (spec 020). */
  automation?: ScanAutomation | null;
  /** The cover rule's list of the scan (spec 021). */
  covers?: ScanCovers | null;
}

export interface ScanStatusInput {
  record: ScanActivity;
  /** Saved albums; null while the list is not loaded. */
  albumCount: number | null;
  /** When the stored snapshot was scanned. */
  scannedAt: string | null;
  sweep: string | undefined;
  /** Albums and permission requests waiting (the Review snapshot);
   *  `atLeast` when part of it could not be read. */
  review: { albums: number; requests: number; atLeast: boolean; allClear: boolean };
  /** The first scan of a newly chosen folder. */
  firstScan: boolean;
  /** The `endedAt` of the scan whose status was dismissed. */
  dismissed: number | null;
  folder: string;
  found?: ScanFound | null;
  /** Scans whose summary was dismissed. */
  dismissedScans?: readonly string[];
}

const NONE: ShownScanStatus = {
  kind: "none",
  headline: "",
  detail: null,
  progress: null,
  action: null,
  dismissible: false,
};

const albums = (n: number) => `${n} ${n === 1 ? "album" : "albums"}`;
/** What waits in Review, in words; null when nothing does. */
function waiting({ albums: a, requests: r, atLeast }: ScanStatusInput["review"]): string | null {
  const atLeastText = (n: string) => (atLeast ? `At least ${n}` : n);
  const lines: string[] = [];
  if (a > 0) lines.push(`${atLeastText(albums(a))} ${a === 1 ? "needs" : "need"} a look.`);
  if (r > 0) {
    const n = `${r} ${r === 1 ? "request" : "requests"}`;
    lines.push(`${a > 0 ? n : atLeastText(n)} ${r === 1 ? "waits" : "wait"} for you.`);
  }
  return lines.length > 0 ? lines.join(" ") : null;
}

const sentence = (s: string) => s.replace(/\.?\s*$/, ".");

/** "1 needs review", worded as the checks allow. */
function needText({ needReview: n, state }: ScanFound): string | null {
  if (n === null) return null;
  const words = n === 0 ? "none needs review" : `${n} ${n === 1 ? "needs" : "need"} review`;
  if (state === "running") return `${words} so far`;
  if (state === "incomplete") return n === 0 ? `${words} of those checked` : `at least ${words}`;
  return words;
}

/**
 * The status read from a scan's record; null where the record has nothing to
 * say, and the caller's words stand.
 */
function fromRecord(input: ScanStatusInput, found: ScanFound): ShownScanStatus {
  const { record, review } = input;
  const { scan } = found;
  const dismissed = input.dismissedScans ?? [];
  const later = found.latestId !== scan.id;
  const waits = waiting(review);
  const toReview = review.albums + review.requests > 0 ? ("review" as const) : null;
  const empty = "Nothing new or changed in the last scan.";

  if (dismissed.includes(scan.id)) {
    // Only a scan that has just ended and found nothing is still news.
    if (!later || record.phase !== "done" || dismissed.includes(found.latestId)) return NONE;
    return {
      ...NONE,
      kind: "complete",
      headline: empty,
      detail: waits,
      action: toReview,
      dismissible: true,
      reviewNew: null,
      dismissIds: [found.latestId],
      announceKey: `scan:${found.latestId}`,
    };
  }

  const counts = scan.firstScan ? null : countsText(scan.counts, needText(found));
  // After a restart, a scan with nothing in it is no news.
  if (record.phase === "idle" && !scan.firstScan && !counts) return NONE;

  const running = !scan.firstScan && scan.counts.new > 0 && found.state === "running";
  const incomplete = !scan.firstScan && scan.counts.new > 0 && found.state === "incomplete";
  const added = scan.counts.new;
  const headline = scan.firstScan
    ? `First scan complete: ${albums(added)} added.`
    : later
      ? empty
      : (counts ?? "Nothing new or changed.");
  const detail = [
    later && counts ? `${scanTime(scan.committedAt)}: ${counts}.` : null,
    record.phase === "done" && record.skipped > 0
      ? `${record.skipped} ${record.skipped === 1 ? "item was" : "items were"} skipped: not valid text in the name (see the app's log).`
      : null,
    running ? "Checks are still running for the new albums, so the count is not final." : null,
    incomplete ? `Could not finish: ${found.unfinished.join(", ")}.` : null,
    scanAutomationSentence(found.automation),
    scanCoversSentence(found.covers),
    scanResearchSentence(found.research, found.researchWaiting),
    waits,
  ]
    .filter(Boolean)
    .join(" ");
  return {
    ...NONE,
    kind: record.phase === "done" && record.skipped > 0 ? "partial" : running ? "checking" : "complete",
    headline,
    detail: detail || null,
    action: toReview,
    dismissible: true,
    // The albums it opens: those with something to review.
    reviewNew: !scan.firstScan && found.needReview ? { id: scan.id, count: found.needReview } : null,
    retry: incomplete ? scan.id : null,
    coverList:
      found.covers?.state === "awaiting_approval" && found.covers.eligible > 0 ? found.covers.runId : null,
    dismissIds: later ? [scan.id, found.latestId] : [scan.id],
    announceKey: `scan:${found.latestId}:${found.state}`,
  };
}

export function shownStatus(input: ScanStatusInput): ShownScanStatus {
  const { record, albumCount, review } = input;
  const show = (kind: ScanStatusKind, rest: Partial<ShownScanStatus>): ShownScanStatus => ({
    ...NONE,
    kind,
    ...rest,
  });
  const kept =
    albumCount !== null && albumCount > 0
      ? `The library still shows its previous scan (${albums(albumCount)}).`
      : null;

  switch (record.phase) {
    case "lost":
      return show("lost-contact", {
        headline: "Lost contact with the scan.",
        detail: "It may still be running. Nothing is started to find out.",
        action: "check-again",
      });
    case "starting":
    case "running":
    case "cancelling":
      return show("scanning", {
        headline: record.phase === "cancelling" ? "Cancelling…" : "Scanning your music…",
        progress: record.total > 0 ? `${record.scanned} of ${record.total} folders read.` : null,
        detail: "You can browse what is already here.",
        action: "cancel",
      });
    case "cancelled":
      return show("cancelled", {
        headline: "Scan cancelled. Nothing was saved.",
        detail: kept,
        action: "scan-again",
      });
    case "error":
    case "aborted": {
      const stopped = record.phase === "aborted";
      return show("failed", {
        headline: stopped ? "Scan stopped without saving." : "The scan failed. Nothing was saved.",
        detail: [
          record.message ? sentence(record.message) : null,
          "No album was marked missing.",
          kept,
          stopped ? "Check that the drive is connected, then scan again." : null,
        ]
          .filter(Boolean)
          .join(" "),
        action: "scan-again",
      });
    }
    case "done":
    case "idle":
      break;
  }

  if (albumCount === null) return NONE;
  if (albumCount === 0) {
    // A folder never scanned is not known to be empty.
    if (record.phase !== "done" && !input.scannedAt) return NONE;
    return show("verified-empty", {
      headline: "No FLAC albums in this folder",
      detail: `Musaic read ${input.folder} and found no folders with FLAC files. Each album should be a folder of .flac files somewhere inside it.`,
      action: "choose-folder",
    });
  }
  if (input.found) return fromRecord(input, input.found);
  if (record.phase !== "done") return NONE;
  if (input.dismissed !== null && input.dismissed === record.endedAt) return NONE;

  const toReview = review.albums + review.requests > 0 ? ("review" as const) : null;
  const complete = `${input.firstScan ? "First scan" : "Scan"} complete: ${albums(albumCount)} in your library.`;
  if (record.skipped > 0) {
    const s = record.skipped;
    return show("partial", {
      headline: `Scan saved: ${albums(albumCount)}. ${s} ${s === 1 ? "item was" : "items were"} skipped.`,
      detail:
        "Their names cannot be stored (not valid text). They are listed in the app's log. Everything else was read.",
      action: toReview,
      dismissible: true,
    });
  }
  if (input.sweep === "running" || input.sweep === "waiting") {
    return show("checking", {
      headline: complete,
      detail: "Checks are running in the background; what they find is listed in Review.",
      action: toReview,
      dismissible: true,
    });
  }
  return show("complete", {
    headline: complete,
    detail:
      waiting(review) ?? (input.sweep === "idle" && review.allClear ? "Checks found nothing to review." : null),
    action: toReview,
    dismissible: true,
  });
}
