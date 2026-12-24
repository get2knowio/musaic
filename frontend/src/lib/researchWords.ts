/**
 * The words of "Research all" (spec 015). The records are keyed by every kind
 * and reason, so one added without its words does not compile.
 */
import type { ResearchExclusionReason, ResearchQuestionKind } from "@/lib/types";

/** What a request asks of an assistant, after a number. */
export const KIND_COUNT_WORDS: Record<ResearchQuestionKind, string> = {
  identification: "to identify an album",
  metadata: "to correct metadata",
  artwork: "to find a cover",
};

export const KIND_WORDS: Record<ResearchQuestionKind, string> = {
  identification: "Identify album",
  metadata: "Correct metadata",
  artwork: "Find cover",
};

export const REASON_WORDS: Record<ResearchExclusionReason, string> = {
  missing: "the folder is missing",
  held: "an unfinished save or disc conversion holds the album",
  rejected_release: "you rejected the release that was found",
  attempt_failed: "the lookup failed; it can be tried again",
  no_attempt: "not looked up yet, or changed since it was",
  ignored: "you ignored the finding",
  awaiting_approval: "a suggestion is already waiting for your approval",
  settled: "already answered for the album as it is",
  waiting_for_identification: "other questions wait until the album is identified",
  duplicates: "only duplicate tracks, which you decide yourself",
  layout_only: "only file or folder layout, which you decide yourself",
};

/** Why a confirmation did not queue a request, beyond the reasons above. */
const RUN_REASONS: Record<string, string> = {
  assistants_changed: "the assistants that may take work changed",
  library_changed: "the library changed",
};

export const reasonWords = (reason: string): string =>
  (REASON_WORDS as Record<string, string>)[reason] ?? RUN_REASONS[reason] ?? reason;

const SHARED_WORDS: Record<string, string> = {
  album_title: "album title",
  artist: "artist",
  track_titles: "track titles",
  file_names: "file names",
  hint: "your hint",
};

export function sharedList(fields: readonly string[]): string {
  const words = fields.map((f) => SHARED_WORDS[f] ?? f);
  return words.length < 2 ? words.join("") : `${words.slice(0, -1).join(", ")} and ${words.at(-1)}`;
}

export const counted = (n: number, one: string) => `${n} ${n === 1 ? one : `${one}s`}`;
