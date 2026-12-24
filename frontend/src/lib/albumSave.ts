/**
 * What the app says about a save of an album's approved changes (spec 014):
 * its state, and what became of each change.
 */
import { fieldName } from "@/lib/editionWords";
import type { AlbumSave, SaveState, SaveStep } from "@/lib/types";

export const SAVE_STATE_WORDS: Record<SaveState, string> = {
  running: "Saving",
  confirmed: "Saved",
  partly_saved: "Partly saved",
  failed: "Not saved",
  unfinished: "Unfinished",
};

const SAID: Record<SaveState, string> = {
  running: "Saving the approved changes.",
  confirmed: "Saved: every approved change was saved.",
  partly_saved: "Partly saved: some approved changes were not saved.",
  failed: "Not saved: none of the approved changes was saved.",
  unfinished: "This save did not finish.",
};

export const announcement = (save: AlbumSave) => SAID[save.state];

/** Whether nothing about it waits for the collector. */
export const isResolved = (save: AlbumSave) =>
  save.state === "confirmed" || (save.dismissed && save.state !== "running" && save.state !== "unfinished");

export const isOpen = (save: AlbumSave) => save.state === "running" || save.state === "unfinished";

const REASON: Record<string, string> = {
  file_changed: "the file changed",
  not_writable: "the file cannot be written",
  name_taken: "another file has that name",
  cover_fetch_failed: "the cover could not be fetched",
  cover_not_public: "the cover's address is not public",
  cover_too_large: "the cover is too large",
  offline: "Musaic is offline",
  file_gone: "the file is gone",
  interrupted: "the save was interrupted",
  io: "the file could not be written or read",
};

function resultText(s: SaveStep): string {
  const why = s.reason ? REASON[s.reason] ?? s.reason : null;
  switch (s.outcome) {
    case "confirmed":
      return "Saved";
    case "skipped":
      return `Skipped: ${why ?? "something it needs was not saved"}`;
    case "failed":
      return `Not saved: ${why ?? "it could not be written"}`;
    case "unverified":
      return `Unverified: ${why ?? "the result could not be established"}`;
    case null:
      return "Waiting";
  }
}

const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

function nameOf(steps: SaveStep[]): string {
  const [first] = steps;
  const { field, old, new: next } = first.summary;
  const where = steps.length === 1 && first.file ? first.file : `${steps.length} files`;
  switch (first.group) {
    case "catalog":
      return "Catalog match";
    case "names":
      return `Rename ${old} to ${next}`;
    case "beside":
      if (field !== "cover") return "My Tags file";
      return first.file === "cover.jpg" ? "cover.jpg" : `Remove ${first.file}`;
    case "tags":
      if (field === "cover") return `Artwork in ${where}`;
      return `${capital(field ? fieldName(field) : "tag")} in ${where}`;
  }
}

export interface ChangeResult {
  key: string;
  name: string;
  result: string;
}

/** One line per change and per kind of write, its files combined. */
export function changeResults(steps: readonly SaveStep[]): ChangeResult[] {
  const lines = new Map<string, SaveStep[]>();
  for (const s of steps) {
    const key = [s.change_ids[0], s.group, s.group === "beside" ? s.file : ""].join("|");
    lines.set(key, [...(lines.get(key) ?? []), s]);
  }
  return [...lines].map(([key, of]) => {
    const counts = new Map<string, number>();
    for (const s of of) counts.set(resultText(s), (counts.get(resultText(s)) ?? 0) + 1);
    const result =
      counts.size === 1
        ? resultText(of[0])
        : [...counts].map(([text, n]) => `${text} in ${n}.`).join(" ");
    return { key, name: nameOf(of), result };
  });
}

const CHANGED: Record<string, string> = {
  library: "the library was switched or restored",
  files: "a file changed",
  settings: "a naming setting changed",
  evidence: "the edition or match it was worked out from changed",
  selection: "the selected values changed",
};

/** "a file changed and a naming setting changed". */
export function staleText(changed: readonly string[]): string {
  const parts = changed.map((c) => CHANGED[c] ?? c);
  const last = parts.pop();
  if (last === undefined) return "something changed";
  return parts.length ? `${parts.join(", ")} and ${last}` : last;
}

export function newRequestKey(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

/** The save approved in this window for each album, so a dialog closed while
 *  it ran shows it again. */
const approved = new Map<string, string>();
export const rememberSave = (albumId: string, saveId: string) => void approved.set(albumId, saveId);
export const rememberedSave = (albumId: string) => approved.get(albumId) ?? null;
export const forgetSave = (albumId: string) => void approved.delete(albumId);
export const resetAlbumSaveMemory = () => approved.clear();
