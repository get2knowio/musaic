/**
 * What the app says about a reviewed batch (spec 016): its scopes, what was
 * left out, what became of each album, and what is announced while it runs.
 */
import { counted } from "@/lib/researchWords";
import type {
  AlbumBatch,
  BatchLeftReason,
  BatchOutcome,
  BatchScope,
  BatchState,
  BatchTotals,
  PrepareBatch,
} from "@/lib/types";

export interface BatchOption {
  key: PrepareBatch["scope"];
  /** As the menu and the scope list name it, with its number. */
  name: string;
  request: PrepareBatch;
}

export const totalsText = (t: BatchTotals) =>
  `${counted(t.changes, "change")} on ${counted(t.albums, "album")}, ` +
  `${counted(t.music_files, "music file")}, ${counted(t.cover_files, "cover file")}`;

export function scopeWords(scope: BatchScope): string {
  switch (scope.kind) {
    case "all":
      return "All matching albums";
    case "category":
      return `Category “${scope.label}”`;
    case "page":
      return "Albums on screen";
    case "selection":
      return "Selected albums";
  }
}

export const LEFT_OUT_WORDS: Record<BatchLeftReason, string> = {
  nothing_eligible: "nothing to approve here",
  missing: "the folder is missing",
  unfinished_save: "an earlier save has not finished",
  proposal_waiting: "a suggestion is waiting for your decision",
  conversion_unfinished: "a disc conversion has not finished",
  shared_folder: "its folder is shared with another album",
  skipped_for_now: "you skipped it for now",
};

export const OUTCOME_WORDS: Record<BatchOutcome, string> = {
  saved: "Saved",
  partly_saved: "Partly saved",
  failed: "Not saved",
  skipped: "Skipped",
  not_reached: "Not reached",
  unfinished: "Unfinished",
};

export const BATCH_STATE_WORDS: Record<BatchState, string> = {
  running: "Saving",
  finished: "Finished",
  finished_with_problems: "Finished with problems",
  stopped: "Stopped",
  interrupted: "Interrupted",
};

/** In the order counts are read out. */
export const OUTCOMES: readonly BatchOutcome[] = [
  "saved",
  "partly_saved",
  "failed",
  "unfinished",
  "skipped",
  "not_reached",
];

export const countsText = (counts: Partial<Record<BatchOutcome, number>>) =>
  OUTCOMES.flatMap((o) => (counts[o] ? [`${counts[o]} ${OUTCOME_WORDS[o].toLowerCase()}`] : [])).join(", ");

const REASONS: Record<string, string> = {
  changed: "changed since the preview",
  missing: "the folder is missing",
  busy: "something else was writing it",
  unfinished_save: "an earlier save has not finished",
  shared_folder: "its folder is shared with another album",
  not_started: "it could not be saved",
  file_changed: "a file changed",
  not_writable: "a file cannot be written",
  name_taken: "another file has that name",
  cover_fetch_failed: "the cover could not be fetched",
  cover_not_public: "the cover's address is not public",
  cover_too_large: "the cover is too large",
  offline: "Musaic is offline",
  file_gone: "a file is gone",
  interrupted: "the save was interrupted",
  io: "a file could not be written or read",
};

export const reasonWords = (reason: string) => REASONS[reason] ?? reason;

/** The scopes on offer, "all matching" first: it is what one press prepares. */
export function batchOptions({
  withheld,
  filter,
  onScreen,
  selected,
  skipped,
  scan = null,
}: {
  /** Why "all matching" cannot be named, or null. */
  withheld: string | null;
  /** The category in force, where the view has one. */
  filter: { filter: string; name: string; albums: number } | null;
  onScreen: readonly string[];
  selected: readonly string[];
  /** Albums set aside for now. */
  skipped: readonly string[];
  /** The view is limited to this scan's new albums. */
  scan?: { id: string; name: string } | null;
}): BatchOption[] {
  const options: BatchOption[] = [];
  if (withheld === null && !scan) options.push({ key: "all", name: "All matching albums", request: { scope: "all" } });
  if (filter && filter.albums > 0) {
    options.push({
      key: "category",
      name: `This category: ${filter.name} (${counted(filter.albums, "album")})`,
      request: { scope: "category", filter: filter.filter, ...(skipped.length ? { skipped: [...skipped] } : {}) },
    });
  }
  if (onScreen.length > 0) {
    options.push({
      key: "page",
      name: `The ${counted(onScreen.length, "album")} on screen`,
      request: { scope: "page", album_ids: [...onScreen] },
    });
  }
  if (selected.length > 0) {
    options.push({
      key: "selection",
      name: `Selected albums (${selected.length})`,
      request: { scope: "selection", album_ids: [...selected] },
    });
  }
  if (!scan) return options;
  const of = `, ${scan.name.charAt(0).toLowerCase()}${scan.name.slice(1)}`;
  return options.map((o) => ({ ...o, name: o.name + of, request: { ...o.request, scan: scan.id } }));
}

/** What has been announced of the batch being followed. */
export interface Heard {
  batchId: string;
  done: number;
  at: number;
  ended: boolean;
}

/** At most this often between the start and the end: one message per album
 *  would never end on a large batch. */
export const ANNOUNCE_EVERY_MS = 10_000;

/** The counts to show: while it runs, the album in hand has a save with no end
 *  yet, which is not an unfinished one. */
export function shownCounts(run: AlbumBatch): AlbumBatch["counts"] {
  if (run.state !== "running") return run.counts;
  const { unfinished: _inHand, ...ended } = run.counts;
  return ended;
}

/** Albums reached: not those a stop left. */
export function doneOf(run: AlbumBatch): number {
  const counts = shownCounts(run);
  return OUTCOMES.reduce((n, o) => n + (o === "not_reached" ? 0 : (counts[o] ?? 0)), 0);
}

/** What to say now of `run`, and what has then been said. */
export function nextAnnouncement(
  heard: Heard | null,
  run: AlbumBatch,
  now: number,
): { heard: Heard | null; say: string | null } {
  const same = heard?.batchId === run.batch_id ? heard : null;
  const done = doneOf(run);
  if (run.state === "running") {
    if (!same) {
      return {
        heard: { batchId: run.batch_id, done, at: now, ended: false },
        say: `Saving the batch: ${counted(run.member_count, "album")}.`,
      };
    }
    if (done === same.done || now - same.at < ANNOUNCE_EVERY_MS) return { heard: same, say: null };
    return { heard: { ...same, done, at: now }, say: `${done} of ${run.member_count} albums done.` };
  }
  // The end of a batch that was followed, once.
  if (!same || same.ended) return { heard: same ?? heard, say: null };
  const counts = countsText(run.counts);
  return {
    heard: { ...same, ended: true },
    say: `Batch ${BATCH_STATE_WORDS[run.state].toLowerCase()}${counts ? `: ${counts}` : ""}.`,
  };
}
