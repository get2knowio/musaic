/**
 * What an empty Review says (spec 011, User Story 4), decided in one place
 * so the page and the scan sentence cannot disagree. "All clear" is claimed
 * only when nothing is left, nothing is running and nothing is missing.
 */
import type { ReviewSnapshot } from "@/lib/reviewSnapshot";

export interface Running {
  scanning: boolean;
  /** The background check sweep; null when its state is not known. */
  sweep: "idle" | "running" | "waiting" | null;
  /** Null when the checks could not be read. */
  checkRunning: boolean | null;
}

export interface ReviewStateInput {
  snapshot: ReviewSnapshot | undefined;
  /** From `useReviewSnapshot`: includes `review` when the read failed. */
  incomplete: readonly string[];
  running: Running;
  /** A filter narrows the list. */
  filtered: boolean;
  /** Album and group rows shown. */
  shown: number;
  /** Matching rows the user skipped for now. */
  skipped: number;
}

export type ReviewState =
  | "loading"
  | "rows"
  | "filtered"
  | "skipped"
  | "requests"
  | "working"
  | "incomplete"
  | "clear";

function working(snapshot: ReviewSnapshot | undefined, running: Running): boolean {
  return (
    running.scanning ||
    running.sweep === "running" ||
    running.sweep === "waiting" ||
    running.checkRunning === true ||
    !!snapshot?.working
  );
}

export function reviewState(input: ReviewStateInput): ReviewState {
  const { snapshot, incomplete, running } = input;
  if (!snapshot && incomplete.length === 0) return "loading";
  if (input.shown > 0) return "rows";
  if (input.skipped > 0) return "skipped";
  // With nothing read, what the filter matches is not known.
  if (input.filtered && snapshot) return "filtered";
  if (snapshot && snapshot.counts.albums === 0 && snapshot.counts.requests > 0) return "requests";
  if (working(snapshot, running)) return "working";
  const unknown = running.sweep === null || running.checkRunning === null;
  if (!snapshot || incomplete.length > 0 || snapshot.checksFailed.length > 0 || unknown) {
    return "incomplete";
  }
  // Offline, a check has albums it has not looked at.
  if (snapshot.needsNetwork.length > 0) return "incomplete";
  return "clear";
}

/** True only for a verified nothing: the scan sentence's "nothing found". */
export function nothingLeft(
  snapshot: ReviewSnapshot | undefined,
  incomplete: readonly string[],
  running: Running,
): boolean {
  if (!snapshot || snapshot.counts.albums > 0) return false;
  return reviewState({ snapshot, incomplete, running, filtered: false, shown: 0, skipped: 0 }) === "clear";
}

/** Why "all matching" cannot be offered now (spec 016, N10), or null. Queued
 *  research does not withhold it, unlike the all-clear. */
export function allWithheld({
  snapshot,
  incomplete,
  running,
}: Pick<ReviewStateInput, "snapshot" | "incomplete" | "running">): string | null {
  if (running.scanning) return "a scan is running";
  if (running.checkRunning === true) return "a check is running";
  if (running.sweep === "running" || running.sweep === "waiting") return "checks are still running";
  if (running.sweep === null || running.checkRunning === null) return "what the checks are doing is not known";
  if (!snapshot) return "Review has not been read";
  if (incomplete.length > 0 || snapshot.incomplete.length > 0) return "part of Review could not be read";
  if (snapshot.checksFailed.length > 0) return "a check has not completed";
  if (snapshot.needsNetwork.length > 0) return "Musaic is offline and a check has not looked at every album";
  return null;
}
