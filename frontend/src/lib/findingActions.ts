/**
 * What each finding's action button says (#329).
 *
 * One table so the inbox row and the album inspector use the same words, and
 * so a label can be checked against what the action does. The four checks
 * with their own dialog open a review first, so their label names the thing
 * reviewed and ends in an ellipsis. No cover art, tags out of sync and track
 * gaps open the album's changes dialog, where only Approve writes.
 * Unidentified album runs `POST .../fix` (`musaic-services/src/check_fixes.rs`)
 * after a hint dialog: the resolver runs first, and what it cannot settle
 * becomes a research request for the user's assistant.
 */

export interface FixActionCopy {
  label: string;
  /** Tooltip: the consequence, in one or two sentences. */
  title: string;
}

/** Checks whose button opens a dialog that previews the change. */
const DIALOG_ACTIONS: Record<string, FixActionCopy> = {
  "filename-mismatch": {
    label: "Review filenames…",
    title: "Review the old and new file names, then rename the files",
  },
  "duplicate-tracks": {
    label: "Compare duplicate copies…",
    title: "Compare the copies and choose which ones to move to the trash",
  },
  "inconsistent-artist-sort": {
    label: "Choose artist sort name…",
    title: "Choose one sort name and write it to every album of this artist",
  },
  "multi-disc-layout": {
    label: "Preview disc layout…",
    title: "See what putting this set in one folder does, then convert it",
  },
};

const RESEARCH_TAIL =
  "Anything it can't settle is sent to your assistant for research. Add a hint to help.";

/** The four research-capable checks. Each label and tooltip says what
 *  happens; nothing is written before the review. */
const FIX_ACTIONS: Record<string, FixActionCopy> = {
  "no-cover-art": {
    label: "Find cover art…",
    title: "Shows the covers that can be chosen; nothing is written until you approve. An assistant can be asked instead.",
  },
  "unidentified-album": {
    label: "Identify album…",
    title: `Saves the MusicBrainz match; no file is changed. ${RESEARCH_TAIL}`,
  },
  "tags-out-of-sync": {
    label: "Fill missing tags…",
    title: "Shows what the stored match would change; nothing is written until you approve. An assistant can be asked instead.",
  },
  "track-gaps": {
    label: "Fix track numbers…",
    title: "Shows the track numbers and file names that would change; nothing is written until you approve. An assistant can be asked instead.",
  },
};

/** The generic wording for a check this table does not know. */
const GENERIC: FixActionCopy = {
  label: "Fix",
  title: "Queue a fix for this finding",
};

/** Whether the check's button opens a dialog of its own. */
export function hasDialogAction(checkId: string): boolean {
  return checkId in DIALOG_ACTIONS;
}

/** The button words for a finding's check. */
export function fixActionCopy(checkId: string): FixActionCopy {
  return DIALOG_ACTIONS[checkId] ?? FIX_ACTIONS[checkId] ?? GENERIC;
}
