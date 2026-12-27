/** Words for the cover rule (spec 021): the server sends codes. */
import { albumsText } from "@/lib/automationWords";
import { counted } from "@/lib/researchWords";
import type { CoverRestored, CoverRuleStatus, CoverRun, CoverRunAlbum, ScanCovers } from "@/lib/types";

export const ELIGIBILITY_WORDS: Record<string, string> = {
  present: "The album is present, not Missing.",
  chosen_release: "Its release has been chosen or confirmed.",
  checks_finished: "Its checks have finished and could all look at it.",
  tracks_rebuildable: "Every track can be read and can be rebuilt exactly as it is.",
  tracks_writable: "Every track can be written.",
  no_art: "No track carries a picture of any kind.",
  no_cover_file: "The folder has no cover, folder or front image.",
  not_held: "No save, conversion or batch of it is unfinished.",
  recovery_capacity: "There is room to keep what the files were.",
  library_capacity: "There is room for the new files where the library is.",
};

export const EVIDENCE_WORDS: Record<string, string> = {
  front_image_of_exact_release: "The front image of exactly that release, never of another edition.",
  converted_to_jpeg: "Read as a picture and converted to JPEG; if that fails, nothing is written.",
  verified_by_digest: "The image kept is checked against what the list showed.",
};

export const EFFECT_WORDS: Record<string, string> = {
  embeds_front_picture_in_every_track: "Embeds the image as the front cover in every track of the album.",
  writes_cover_jpg_in_album_folder: "Writes it as cover.jpg in the album's folder.",
};

export const RECOVERY_WORDS: Record<string, string> = {
  stored_before_first_write: "What each track was is stored and checked before the album's first file is written.",
  kept_in_config_folder: "It is kept in Musaic's own folder, not in the library.",
  bounded_by_free_space: "An album is left alone if there is not enough free space for it.",
  size_shown_and_discarded_only_when_confirmed: "Its size is shown, and it is removed only when you confirm.",
  restores_only_unchanged_files: "An album can be restored, file by file, only where nothing has changed it since.",
  restores_bytes_not_times_or_links: "A restore gives back the files' contents, not their dates or hard links.",
};

export const TIMING_WORDS: Record<string, string> = {
  after_scan: "After each scan you start, a list of its new albums is prepared.",
  prepare_now: "You can ask for a list of the library, a scan or chosen albums.",
  writes_only_after_approval: "Files are written only after you approve a list.",
};

export const NEVER_WORDS: Record<string, string> = {
  writes_before_approval: "Writes no file before you approve a list.",
  replaces_or_removes_art: "Never replaces or removes art.",
  changes_other_tags: "Changes no other tag.",
  renames_or_moves: "Renames or moves nothing.",
  merges_or_removes_albums: "Merges or removes no album.",
  confirms_release: "Confirms no release.",
  contacts_assistant: "Contacts no assistant.",
  approves_anything: "Approves nothing for you.",
};

export const LIMIT_WORDS: Record<string, string> = {
  not_every_change_can_be_restored: "Not every change can be restored.",
  a_file_edited_since_is_left_as_it_is: "A file edited since is left as it is.",
  folder_write_is_checked_at_the_approved_turn:
    "Whether a folder accepts a new file is found out only when its turn comes.",
  an_edit_during_a_write_is_found_afterwards:
    "An edit made by another program at the very moment of a write can be overwritten.",
};

export const STOP_WORDS: Record<string, string> = {
  pause: "You pause the rule.",
  turn_off: "You turn the rule off.",
  stop_run: "You stop a run.",
  mode_manual: "The cleanup mode is changed to Manual.",
  library_change: "The library folder changes.",
  database_restore: "The database is restored.",
  rule_change: "The rule itself changes in a new version.",
};

export const REASON_WORDS: Record<string, string> = {
  not_confirmed: "No release has been chosen or confirmed for it.",
  no_release_id: "Its chosen match names no release.",
  missing: "The album is Missing.",
  held: "A save, a conversion or a batch of this album is not finished.",
  checks_unfinished: "Its checks have not finished, or could not look at it.",
  unreadable: "A file or the folder could not be read.",
  layout_unsupported: "A track is laid out in a way that cannot be rebuilt exactly.",
  same_file: "A track is a link, or is the same file as another one.",
  embedded_art: "A track already carries a picture.",
  cover_file_present: "The folder already has a cover, folder or front image.",
  not_writable: "A track or the folder cannot be written.",
  image_unavailable: "The release has no front image in the Cover Art Archive.",
  image_invalid: "The image could not be read as a picture or converted to JPEG.",
  image_changed: "The kept image is no longer the one that was shown.",
  offline: "The app is offline and no verified image is kept.",
  insufficient_recovery_capacity: "There is not enough space to keep the recovery information.",
  insufficient_library_capacity: "There is not enough space where the library is.",
  space_unknown: "The free space could not be read.",
  content_changed: "A file changed after the list was shown.",
  release_changed: "Its release changed after the list was shown.",
  consent_ended: "The rule was turned off or lapsed before its turn.",
  paused: "The rule was paused before its turn.",
  stopped: "The run was stopped before its turn.",
  interrupted: "The app stopped before its turn.",
  not_approved: "It was not among the albums approved.",
  io: "Reading or writing failed.",
};

export const OUTCOME_WORDS: Record<string, string> = {
  eligible: "Ready",
  left_out: "Left out",
  written: "Cover written",
  partly_done: "Partly done",
  restored: "Restored",
  partly_restored: "Partly restored",
  gone: "No longer in the library",
  writing: "Being written",
  restoring: "Being restored",
  kept: "Kept as it is",
};

export const FILE_STATE_WORDS: Record<string, string> = {
  pending: "not written",
  recovery_kept: "not written",
  staged: "not finished",
  written: "written",
  different: "changed by something else",
  restoring: "being restored",
  restored: "as it was",
  left_edited: "left, edited since",
  left_missing: "left, not found",
  left_copies: "left, renamed and there more than once",
  left_renamed: "left, renamed since",
};

export const RESTORE_WORDS: Record<string, string> = {
  restored: "restored",
  left_edited: "edited since",
  left_missing: "not found",
  left_copies: "renamed, and there more than once",
  left_renamed: "renamed since",
  recovery_damaged: "its recovery information is damaged",
  untouched: "not touched",
};

const LAPSED: Record<string, string> = {
  restored: "the database was restored",
  library_changed: "the library folder changed",
  mode_changed: "the cleanup mode was changed to Manual",
  rule_changed: "the rule changed",
};

const word = (of: Record<string, string>, code: string) => of[code] ?? code;

export const reasonText = (code: string) => word(REASON_WORDS, code);

/** Where the rule stands, in one sentence. */
export function coverStatusLine(s: CoverRuleStatus, since: string | null = null): string {
  switch (s.state) {
    case "off":
      return "Off. No list is prepared and no image is asked for.";
    case "active":
      return `On${since ? ` since ${since}` : ""}. A list is prepared after each scan you start; nothing is written until you approve it.`;
    case "paused":
      return "Paused. No list is prepared and no run goes on until you resume.";
    case "lapsed":
      return `Stopped: ${word(LAPSED, s.reason ?? "")}. Look at the preview and turn it on again.`;
    case "unavailable":
      return "Unavailable in Manual mode, which never changes several albums at once.";
    case "unreadable":
      return "The recorded choice could not be read, so the rule is inactive. Turning it on records it anew.";
  }
}

export function coverRunKindText(run: CoverRun): string {
  if (run.kind === "scan") return "After a scan";
  if (run.scope === "library") return "Asked for, the whole library";
  if (run.scope?.startsWith("scan:")) return "Asked for, a scan's new albums";
  return "Asked for, chosen albums";
}

/** `paused`: the rule is paused now, which holds a running run. */
export function coverRunStateText(run: CoverRun, paused: boolean): string {
  switch (run.state) {
    case "owed":
      return "To be prepared";
    case "evaluating":
      return "Preparing the list";
    case "awaiting_approval":
      return "Waiting for your approval";
    case "running":
      return paused ? "Paused" : "Writing";
    case "done":
      return run.reason === "stopped" ? "Stopped" : run.reason ? "Ended early" : "Done";
    case "skipped":
      return "Not prepared";
    case "cancelled":
      return "Discarded";
    case "interrupted":
      return "Interrupted";
  }
}

/** Why a run ended with no list, or early; null when there is nothing to add. */
export function coverRunEndText(run: CoverRun): string | null {
  if (run.state === "skipped") {
    const why: Record<string, string> = {
      lapsed: "the rule was no longer turned on",
      scan_gone: "its scan is no longer recorded",
      no_albums: "there was no album to look at",
      paused: "the rule was paused when the scan finished",
    };
    return `No list was prepared: ${word(why, run.reason ?? "")}.`;
  }
  if (run.state === "interrupted") {
    return "The app stopped while this was being worked on. It is not carried on; prepare a new list.";
  }
  if (run.state === "done" && run.reason) return `Ended early: ${reasonText(run.reason)}`;
  return null;
}

export function coverCountsSentence(run: CoverRun): string {
  const n = run.counts;
  const unwritten = run.state === "running" ? "still to write" : "ready";
  const parts = [
    n.written ? `${n.written} written` : null,
    // In a running run, `pending` is being written and `eligible` not yet started.
    run.state === "running" && n.pending ? `${n.pending} being written` : null,
    n.eligible ? `${n.eligible} ${unwritten}` : null,
    n.partlyDone ? `${n.partlyDone} partly done` : null,
    n.restored ? `${n.restored} restored` : null,
    n.partlyRestored ? `${n.partlyRestored} partly restored` : null,
    n.leftOut ? `${n.leftOut} left out` : null,
    n.gone ? `${n.gone} no longer in the library` : null,
    run.state !== "running" && n.pending ? `${n.pending} still to look at` : null,
  ].filter(Boolean);
  return parts.length ? `${parts.join(", ")}.` : "No albums.";
}

export function bytesText(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i += 1;
  }
  return `${v.toFixed(1)} ${units[i]}`;
}

export const recoveryText = (bytes: number, runs: number) =>
  `Recovery information: ${bytesText(bytes)} for ${counted(runs, "run")}.`;

/** Every track of an album and its `cover.jpg`. */
export const filesOf = (albums: CoverRunAlbum[]) => albums.reduce((n, a) => n + a.tracks + 1, 0);

export function restoredText(r: CoverRestored): string {
  if (r.damaged) {
    return "Nothing was restored: the recovery information is damaged.";
  }
  const all = r.sidecar ? [...r.files, { name: "cover.jpg", result: r.sidecar }] : r.files;
  const back = all.filter((f) => f.result === "restored").length;
  const left = all.filter((f) => f.result !== "restored");
  const done = `${counted(back, "file")} restored.`;
  if (left.length === 0) return done;
  return `${done} Left as they are: ${left.map((f) => `${f.name} (${word(RESTORE_WORDS, f.result)})`).join(", ")}.`;
}

/** What the scan's results say of its list; null without one. */
export function scanCoversSentence(c: ScanCovers | null | undefined): string | null {
  if (!c) return null;
  const out = c.leftOut ? ` and ${c.leftOut} ${c.leftOut === 1 ? "was" : "were"} left out` : "";
  switch (c.state) {
    case "owed":
    case "evaluating":
      return "Preparing a list of the new albums that could get a cover.";
    case "awaiting_approval":
      return `${c.eligible} new ${c.eligible === 1 ? "album is" : "albums are"} ready for a cover${out}. Nothing is written until you approve the list.`;
    case "running":
      return `Writing covers: ${c.written} written so far.`;
    case "done":
      if (c.written > 0) return `${counted(c.written, "cover")} written from the list of this scan.`;
      return c.leftOut
        ? `No new album was ready for a cover; ${c.leftOut} ${c.leftOut === 1 ? "was" : "were"} left out.`
        : "No new album was ready for a cover.";
    case "cancelled":
      return "The covers list of this scan was discarded.";
    case "skipped":
      return "No covers list was prepared for this scan.";
    case "interrupted":
      return `The covers run of this scan was interrupted: ${albumsText(c.written)} written.`;
  }
}
