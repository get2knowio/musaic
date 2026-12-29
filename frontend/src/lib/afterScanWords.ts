/**
 * The words for research after scans (spec 019): what Activity, the scan
 * status and the announcer say. A queued request waits for an assistant; it
 * is not said to be worked on.
 */
import { counted } from "@/lib/researchWords";
import type { AfterScanStatus, ScanResearch } from "@/lib/types";

export const PAUSED_WORDS: Record<NonNullable<AfterScanStatus["pausedReason"]>, string> = {
  assistants_changed: "the assistants changed",
  restored: "the database was restored",
  library_changed: "the library folder changed",
};

const WAITING_WORDS: Record<NonNullable<ScanResearch["waitingReason"]>, string> = {
  checks_running: "some checks have not finished",
  checks_incomplete: "some checks could not finish",
  looking_up: "looking the new albums up first",
  lookups_incomplete: "the lookups could not finish (offline, or a catalog service failed)",
};

const SKIPPED_WORDS: Record<NonNullable<ScanResearch["reason"]>, string> = {
  off: "research after scans was off",
  paused: "research after scans was paused",
  assistant_scan: "an assistant started this scan",
  scan_gone: "the library or database has changed since",
  consent_lapsed: "research after scans was turned off or paused",
};

/** `words[key]`, or nothing for a reason another version of the app wrote. */
function wordsFor<K extends string>(words: Record<K, string>, key: K | undefined): string | undefined {
  return key && Object.hasOwn(words, key) ? words[key] : undefined;
}

function leftOutText(left: ScanResearch["leftOut"]): string {
  if (!left) return "";
  const parts = (
    [
      [left.alreadyAsked, "already asked"],
      [left.awaitingApproval, "waiting for your approval"],
      [left.settled, "settled"],
      [left.missing, "missing, removed or merged"],
      [left.held, "held by an unfinished save or conversion"],
      [left.notAskable, "that cannot be asked about"],
    ] as const
  )
    .filter(([n]) => n > 0)
    .map(([n, words]) => `${n} ${words}`);
  return parts.length ? ` Left out: ${parts.join(", ")}.` : "";
}

/** What one scan's entry in Activity says; null for a scan with nothing to
 *  say (no new album). */
export function scanResearchText(r: ScanResearch | undefined | null): string | null {
  if (!r || r.state === "none") return null;
  const queued = r.queued ?? 0;
  switch (r.state) {
    case "owed": {
      const why = wordsFor(WAITING_WORDS, r.waitingReason);
      return `Not sent to research yet${why ? `: ${why}` : ""}.`;
    }
    case "done":
      return queued > 0
        ? `${queued} sent to research after this scan.${leftOutText(r.leftOut)}`
        : `Nothing sent to research.${leftOutText(r.leftOut) || " No new album needed it."}`;
    case "skipped": {
      const why = wordsFor(SKIPPED_WORDS, r.reason);
      if (queued > 0) return `${queued} sent to research after this scan${why ? `; then ${why}` : ""}.`;
      return `Nothing sent to research${why ? `: ${why}` : ""}.`;
    }
  }
}

/** The one sentence of the scan status; null when there is nothing to say of
 *  it (off, or a scan the collector did not start). `waiting` is how many of
 *  the requests are still queued. */
export function scanResearchSentence(r: ScanResearch | undefined | null, waiting = 0): string | null {
  if (!r) return null;
  const queued = r.queued ?? 0;
  if (queued > 0 && (r.state === "done" || r.state === "skipped")) {
    return waiting > 0
      ? `${counted(waiting, "research request")} ${waiting === 1 ? "is" : "are"} waiting for an assistant.`
      : `${counted(queued, "research request")} ${queued === 1 ? "was" : "were"} sent after this scan.`;
  }
  switch (r.state) {
    case "owed":
      return "The new albums are waiting to be sent to research.";
    case "done":
      return Object.values(r.leftOut ?? {}).some((n) => n > 0)
        ? "No new album was sent to research."
        : "No new album needed to be sent to research.";
    case "skipped":
      return r.reason === "paused" || r.reason === "consent_lapsed"
        ? "Research after scans was turned off or paused, so nothing was sent."
        : null;
    case "none":
      return null;
  }
}
