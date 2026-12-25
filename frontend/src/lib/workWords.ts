/**
 * The words for a research request's state (spec 017), the one place they are
 * written: Review, the album, Activity and the dialog's result read them. Only
 * what the app knows is said, a holder only of a held request, and a queued
 * request is never "in progress".
 */
import type { DelegatedWorkItem, ResearchBatchState } from "./api";
import { ago } from "./agentCopy";

export type WorkFacts = Partial<
  Pick<
    DelegatedWorkItem,
    | "waitingForAgent"
    | "holder"
    | "attempts"
    | "maxAttempts"
    | "claimedAt"
    | "lastHeartbeatAt"
    | "leaseExpiresAt"
    | "outcome"
    | "endReason"
    | "lastError"
  >
> & { state: string };

export interface WorkWords {
  /** The state, in words that tell it from every other. */
  words: string;
  /** What else is known of it. */
  detail: string[];
  /** What the collector can do next, or null when nothing is theirs to do. */
  next: string | null;
}

/** The short name of a state, for a pill or a badge. */
export const STATE_NAME: Record<ResearchBatchState, string> = {
  queued: "Queued",
  claimed: "Claimed",
  running: "Running",
  awaiting_review: "Ready to review",
  applied: "Applied",
  discarded: "Discarded",
  failed: "Failed",
  cancelled: "Cancelled",
};

/** What a queued request nobody is listening for says. `names` are the
 * assistants that may take it; null while they are not read. */
export function waitingWords(names: readonly string[] | null): string {
  if (names && names.length === 0) return "Waiting: no assistant may take this work";
  const who = names?.length === 1 ? names[0] : "an assistant";
  return `Waiting for you to ask ${who} to start`;
}

/** Why it is queued again. */
const AGAIN: Partial<Record<string, string>> = {
  lease_expired: "The earlier claim ran out.",
  released: "The assistant gave it back.",
  revoked: "The assistant that held it was removed.",
  failed: "The last attempt failed.",
};

const FAILED: Partial<Record<string, string>> = {
  lease_expired: "The claim ran out and no attempts are left.",
  released: "The assistant gave it back and no attempts are left.",
  revoked: "The assistant was removed and no attempts are left.",
  failed: "The assistant could not do it.",
  apply_failed: "Applying the changes did not finish.",
};

/** The reasons whose `lastError` is what the assistant wrote. */
const ITS_OWN_WORDS = ["released", "failed"];

function itsWords(item: WorkFacts): string[] {
  return item.lastError && item.endReason && ITS_OWN_WORDS.includes(item.endReason)
    ? [`The assistant said: ${item.lastError}`]
    : [];
}

function progress(item: WorkFacts): string[] {
  const out = [item.holder ? `Held by ${item.holder}` : "Held"];
  if (item.attempts && item.maxAttempts) out.push(`attempt ${item.attempts} of ${item.maxAttempts}`);
  if (item.claimedAt) out.push(`claimed ${ago(item.claimedAt)}`);
  if (item.lastHeartbeatAt) out.push(`last renewed ${ago(item.lastHeartbeatAt)}`);
  if (item.leaseExpiresAt) out.push(`runs out at ${new Date(item.leaseExpiresAt).toLocaleTimeString()}`);
  return out;
}

function returned(outcome: WorkFacts["outcome"]): WorkWords {
  switch (outcome) {
    case "proposal":
      return { words: "Suggestion ready to review", detail: [], next: "Review the suggestion" };
    case "no_match":
      return { words: "No match was found", detail: [], next: "Compare editions by hand" };
    case "needs_input":
      return { words: "The assistant has a question", detail: [], next: "See the question" };
    default:
      return { words: STATE_NAME.awaiting_review, detail: [], next: "Review it" };
  }
}

export function workWords(item: WorkFacts, names: readonly string[] | null): WorkWords {
  switch (item.state) {
    case "queued": {
      const detail: string[] = [];
      const why = item.endReason ? AGAIN[item.endReason] : undefined;
      if (why) detail.push(why);
      if (item.attempts && item.maxAttempts) {
        detail.push(`Next is attempt ${item.attempts + 1} of ${item.maxAttempts}.`);
      }
      detail.push(...itsWords(item));
      if (item.waitingForAgent) {
        const none = names !== null && names.length === 0;
        return {
          words: waitingWords(names),
          detail,
          next: none ? "Connect an assistant" : "Copy the instructions and give them to your assistant",
        };
      }
      // Without the work list's answer, only that it is queued is known.
      if (item.waitingForAgent === false) detail.push("An assistant is listening and has not taken it yet.");
      return { words: STATE_NAME.queued, detail, next: null };
    }
    case "claimed":
    case "running":
      return { words: STATE_NAME[item.state], detail: progress(item), next: null };
    case "awaiting_review":
      return returned(item.outcome);
    case "failed": {
      const why = item.endReason ? FAILED[item.endReason] : undefined;
      return {
        words: STATE_NAME.failed,
        detail: [...(why ? [why] : []), ...itsWords(item)],
        next: "Send it to an assistant again",
      };
    }
    case "cancelled":
      return item.endReason === "stale_context"
        ? { words: "The album changed after this was asked", detail: [], next: "Ask again" }
        : { words: STATE_NAME.cancelled, detail: [], next: "Send it to an assistant again" };
    default:
      return { words: STATE_NAME[item.state as ResearchBatchState] ?? item.state, detail: [], next: null };
  }
}

/** Ended because its album changed: the same request cannot be sent again, the
 *  album has to be asked about anew ("Ask again" on the album). */
export const albumChanged = (i: { state: string; endReason: DelegatedWorkItem["endReason"] }): boolean =>
  i.state === "cancelled" && i.endReason === "stale_context";
