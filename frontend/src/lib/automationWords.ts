/**
 * The words for the automation rule (spec 020): its states, what it decided
 * and why, and what activating it covers. A run that waits says what for; it
 * is never said to be done.
 */
import { counted } from "@/lib/researchWords";
import type {
  AutomationCounts,
  AutomationLapse,
  AutomationRun,
  AutomationRunAlbum,
  AutomationRunState,
  AutomationWaiting,
  ScanAutomation,
} from "@/lib/types";

export const albumsText = (n: number) => counted(n, "album");

export const LAPSED_WORDS: Record<AutomationLapse, string> = {
  restored: "the database was restored",
  library_changed: "the library folder changed",
  mode_changed: "the cleanup mode was changed",
  rule_changed: "the rule changed",
};

const WAITING_WORDS: Record<AutomationWaiting, string> = {
  paused: "the rule is paused",
  unreadable: "the recorded activation cannot be read",
  no_library: "the library folder is not available",
  scan: "a scan is running",
  restore: "a restore is running",
  checks: "the checks on the new albums are still running",
  offline: "Musaic is offline",
};

export const waitingText = (w: AutomationWaiting): string => WAITING_WORDS[w];

export const STATE_WORDS: Record<AutomationRunState, string> = {
  owed: "Waiting",
  evaluating: "Looking",
  awaiting_approval: "Waiting for your approval",
  running: "Running",
  done: "Done",
  skipped: "Skipped",
  cancelled: "Cancelled",
  interrupted: "Interrupted by a restart",
};

export const SKIPPED_WORDS: Record<NonNullable<AutomationRun["reason"]>, string> = {
  lapsed: "the rule was no longer activated",
  scan_gone: "the library or database has changed since",
  no_albums: "there were no new albums",
  paused: "the rule was paused when the scan finished",
};

export function runKindText(run: Pick<AutomationRun, "kind" | "scope">): string {
  if (run.kind === "scan") return "After a scan";
  if (run.scope === "library") return "Run now, the whole library";
  if (run.scope?.startsWith("scan:")) return "Run now, the new albums of a scan";
  return "Run now, selected albums";
}

/** The run's state, with why it waits or was skipped. */
export function runStateText(run: AutomationRun): string {
  if (run.waiting) return `Waiting: ${WAITING_WORDS[run.waiting]}`;
  if (run.state === "skipped" && run.reason) return `Skipped: ${SKIPPED_WORDS[run.reason]}`;
  return STATE_WORDS[run.state];
}

export function notConfirmedOf(c: AutomationCounts): number {
  return c.notUnique + c.incomplete + c.noFit + c.excluded + c.gone + c.couldNotEvaluate + c.changed;
}

export function totalOf(c: AutomationCounts): number {
  return c.confirmed + c.wouldConfirm + notConfirmedOf(c) + c.pending;
}

/** Whether a run is over: what it has not done, it will not do. */
export const isOver = (s: AutomationRunState): boolean =>
  s === "done" || s === "skipped" || s === "cancelled" || s === "interrupted";

export function countsSentence({ counts: c, state }: Pick<AutomationRun, "counts" | "state">): string {
  const over = isOver(state);
  const total = totalOf(c);
  if (total === 0) return "No albums.";
  const parts = [`${c.confirmed} confirmed`, `${notConfirmedOf(c)} not confirmed`];
  if (c.wouldConfirm > 0 && !over) parts.unshift(`${c.wouldConfirm} to confirm`);
  if (c.wouldConfirm > 0 && over) parts.push(`${c.wouldConfirm} fitted but left as they were`);
  if (c.pending > 0) parts.push(`${c.pending} ${over ? "not looked at" : "still to look at"}`);
  return `${albumsText(total)}: ${parts.join(", ")}.`;
}

const REASON_WORDS: Record<string, string> = {
  collector_choice: "you chose its match",
  earlier_confirmation: "the rule confirmed it before",
  rejected: "you rejected a match for it",
  prior_decision: "you decided about a suggestion for it, or ignored a finding",
  open_request: "research for it is still open",
  awaiting_approval: "a suggestion for it waits for your approval",
  missing: "its folder is missing",
  held: "an unfinished save or conversion holds it",
  folder_unreadable: "its folder could not be read",
  offline: "the catalog could not be reached",
  lookup_failed: "the catalog lookup kept failing",
  no_files: "it has no FLAC files",
  tags_missing: "a file has no album or artist tag",
  tags_disagree: "its files name different albums or artists",
  unreadable_file: "a file could not be read",
  disc_of_a_set: "its files are one part of a set of several discs",
  list_cut_short: "not every release could be listed",
  release_unclear: "a release could not be compared, a track title or duration being unknown",
  another_release: "another release fits now",
  inputs_changed: "its files or match changed since it was looked at",
  database_changed: "the database changed",
};

const OUTCOME_WORDS: Record<string, string> = {
  confirmed: "Confirmed",
  would_confirm: "Would be confirmed",
  not_unique: "Not confirmed: two or more releases fit equally",
  incomplete: "Not confirmed: the evidence is incomplete",
  no_fit: "Not confirmed: no release fits",
  excluded: "Not evaluated",
  gone: "No longer in the library",
  could_not_evaluate: "Could not be evaluated",
  changed: "Not confirmed",
};

/** `state` is the run's: one that is over decides nothing more. */
export function outcomeText(outcome: string | null, reason: string | undefined, state: AutomationRunState): string {
  const over = isOver(state);
  if (outcome === null) return over ? "Not evaluated: the run ended first." : "Not evaluated yet.";
  if (outcome === "would_confirm" && over) return "Not confirmed: the run ended first.";
  const words = OUTCOME_WORDS[outcome] ?? outcome;
  if (!reason || reason === "gone") return `${words}.`;
  return `${words}: ${REASON_WORDS[reason] ?? reason}.`;
}

const AGREED_WORDS: Record<string, string> = {
  artist: "album artist",
  album_title: "album title",
  track_count: "track count per disc",
  track_titles: "track titles and order",
  durations: "durations",
};

export const releaseText = (r: NonNullable<AutomationRunAlbum["release"]>): string =>
  [r.title, r.date, r.country, r.labels.join(", ")].filter(Boolean).join(" · ");

/** What agreed and what was compared; null without evidence. */
export function evidenceText(a: AutomationRunAlbum): string | null {
  if (!a.agreed?.length) return null;
  const agreed = `Agreed: ${a.agreed.map((k) => AGREED_WORDS[k] ?? k).join(", ")}.`;
  if (!a.compared) return agreed;
  const { releases, tracks } = a.compared;
  return `${agreed} Compared ${counted(releases, "release")}, ${counted(tracks, "track")}.`;
}

export const TIMING_WORDS: Record<string, string> = {
  after_scan: "After each scan you start in this app that finishes from now on, for the albums it found new.",
  run_now: "When you ask for Run now, for the scope you name. It shows the list and waits for your approval.",
};

export const EFFECT_WORDS: Record<string, string> = {
  confirms_match_in_catalog:
    "Records the one release that fits as the album's confirmed match, in Musaic's catalog only.",
};

export const NEVER_WORDS: Record<string, string> = {
  writes_music_files: "Writes music files or tags",
  writes_artwork: "Changes artwork",
  renames_or_moves: "Renames, moves or deletes anything",
  replaces_a_choice: "Replaces or clears a match you or the rule confirmed, or one you rejected",
  uses_an_assistant: "Asks an assistant or accepts a suggestion",
};

export const LOOKUP_WORDS: Record<string, string> = {
  musicbrainz:
    "MusicBrainz is asked about each album, without a button press: it is sent the artist and album names. Nothing is sent to AcoustID.",
};

export const STOP_WORDS: Record<string, string> = {
  pause: "You pause it",
  mode_change: "You change the cleanup mode",
  library_change: "The library folder changes",
  restore: "The database is restored",
  rule_change: "The rule itself changes",
};

/** The albums the rule would not look at, a line for each reason that has any. */
export function excludedLines(e: {
  confirmed: number;
  rejected: number;
  priorDecision: number;
  openRequest: number;
  missing: number;
  held: number;
}): string[] {
  const has = (n: number) => (n === 1 ? "has" : "have");
  const is = (n: number) => (n === 1 ? "is" : "are");
  return (
    [
      [e.confirmed, `already ${has(e.confirmed)} a confirmed match`],
      [e.rejected, `${has(e.rejected)} a rejected match`],
      [e.priorDecision, `${has(e.priorDecision)} a suggestion you discarded or declined, or an ignored finding`],
      [e.openRequest, `${has(e.openRequest)} research or a suggestion still open`],
      [e.missing, `${is(e.missing)} missing`],
      [e.held, `${is(e.held)} held by an unfinished save or conversion`],
    ] as const
  )
    .filter(([n]) => n > 0)
    .map(([n, words]) => `${albumsText(n)} ${words}.`);
}

/** The one sentence of the scan status and of a recent scan; null without a run. */
export function scanAutomationSentence(a: ScanAutomation | null | undefined): string | null {
  if (!a) return null;
  const done = a.confirmed > 0 ? ` ${albumsText(a.confirmed)} confirmed before that.` : "";
  if (a.waiting) {
    const why = WAITING_WORDS[a.waiting];
    return a.confirmed + a.notConfirmed > 0
      ? `The automation rule has ${albumsText(a.confirmed)} confirmed so far and waits: ${why}.`
      : `The automation rule waits to look at the new albums: ${why}.`;
  }
  switch (a.state) {
    case "done":
      return a.confirmed + a.notConfirmed === 0
        ? "The automation rule had no album to look at."
        : `The automation rule confirmed ${albumsText(a.confirmed)} and left ${a.notConfirmed} unconfirmed.`;
    case "skipped":
      if (a.reason === "paused") {
        return "The automation rule did not look at the new albums: it was paused when the scan finished. Run now can cover them.";
      }
      return `The automation rule stopped: ${a.reason ? SKIPPED_WORDS[a.reason] : "it was skipped"}.${done}`;
    case "owed":
    case "running":
      return "The automation rule is looking at the new albums.";
    default:
      return null;
  }
}
