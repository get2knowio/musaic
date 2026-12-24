/**
 * The sentences for every code the editions routes send. Each table is a
 * `Record` over the code's type, so a new code without words does not compile.
 */
import type {
  ChangeCertainty,
  ChangeEffectKind,
  ChangeGroup,
  ChangeKindCode,
  ChangeMark,
  ChangeReasonCode,
  ChangeRowKind,
  ChangeSource,
  EditionReading,
  EditionReasonCode,
  EditionUnknown,
  PlanChange,
} from "@/lib/types";

export const READING: Record<EditionReading, string> = {
  complete: "Your files match this edition.",
  incomplete_copy: "This looks like an incomplete copy of this edition.",
  different_edition: "This looks like a different edition from yours.",
  cannot_tell: "It can't be told whether this is your edition.",
};

const files = (n: number) => (n === 1 ? "1 file" : `${n} files`);
const tracks = (n: number) => (n === 1 ? "1 track" : `${n} tracks`);
const are = (n: number) => (n === 1 ? "is" : "are");

const REASON: Record<EditionReasonCode, (n: number) => string> = {
  no_files: () => "No files could be read in the album's folder.",
  album_missing: () => "The album's folder is not there.",
  files_unpaired: (n) => `${files(n)} ${are(n)} not on this edition.`,
  numbers_ambiguous: (n) => `${files(n)} can't be placed: the track numbers are missing or repeated.`,
  durations_differ: (n) => `${tracks(n)} differ${n === 1 ? "s" : ""} in length by more than a few seconds.`,
  all_longer: () => "Every file is longer than the edition's track, as another mastering or speed would be.",
  all_shorter: () => "Every file is shorter than the edition's track, as another mastering or speed would be.",
  titles_differ: (n) => `${n === 1 ? "1 title differs" : `${n} titles differ`}.`,
  tracklist_incomplete: () => "The catalog's track list for this edition is incomplete.",
  another_edition_matches: () => "Your files match another edition completely.",
  missing_from_middle: (n) =>
    `${tracks(n)} ${are(n)} missing from the middle, as lost files would be.`,
  missing_from_end: (n) =>
    `${tracks(n)} ${are(n)} missing from the end, as a bonus or a second pressing would be.`,
  only_count: () => "Only the number of tracks could be compared.",
};

export function reasonText(r: { code: EditionReasonCode; count: number | null }): string {
  return REASON[r.code](r.count ?? 0);
}

export const UNKNOWN_ATTRIBUTE: Record<EditionUnknown, string> = {
  date: "release date",
  durations: "track lengths",
  titles: "track titles",
  artwork: "artwork",
  country: "country",
  format: "format",
};

export const GROUP: Record<ChangeGroup, string> = {
  verified: "Suggested changes",
  conflict: "Conflicts for you to settle",
  excluded: "Left out",
};

export const MARK: Record<ChangeMark, string> = {
  overwrite: "Overwrites a value",
  rename: "Renames a file",
  replacement: "Replaces artwork",
};

export const SOURCE: Record<ChangeSource, string> = {
  edition: "the chosen edition",
  stored_match: "the saved catalog match",
  files: "your files",
  collector: "what you supplied",
};

export const CERTAINTY: Record<ChangeCertainty, string> = {
  verified: "verified",
  likely: "likely",
  unknown: "not certain",
};

const KIND: Record<ChangeKindCode, string> = {
  match: "the catalog match",
  tags: "tags",
  cover: "artwork",
  files: "file names",
};

const sentence = (s: string) => (s.endsWith(".") ? s : `${s}.`);

const CHANGE_REASON: Record<ChangeReasonCode, (r: { with: string | null; detail: string | null }) => string> = {
  rename_collision: (r) => sentence(`Another file already has the new name: ${r.with ?? "unknown"}`),
  value_disagrees: () => "Your value and the edition's disagree; neither is chosen for you.",
  sources_disagree: () => "Two sources disagree; neither is chosen for you.",
  art_unavailable: (r) =>
    sentence(
      `The artwork is not available: ${r.detail === "not_asked" || !r.detail ? "it has not been looked up" : r.detail}`,
    ),
  not_requested: (r) =>
    sentence(`It needs a kind of change that was not asked for: ${KIND[r.with as ChangeKindCode] ?? r.with}`),
  folder_rename_separate: () => "Renaming is a separate step: this preview does not include it.",
  extra_file_untouched: () => 
    "This file is not on the edition. Its own title and number stay and it is never removed; changes to the whole album are written to it too.",
  no_artwork: () => "This edition has no artwork.",
  research_proposal_waiting: () =>
    "A suggestion from an assistant is waiting for this album. It is decided on its own.",
  album_missing: () => "The album's folder is not there, so no file change is offered.",
};

export function changeReasonText(r: NonNullable<PlanChange["reason"]>): string {
  return CHANGE_REASON[r.code](r);
}

export const INSEPARABLE: Record<string, string> = {
  number_names_the_file: "One choice: the file's name is built from its track number.",
};

export const EFFECT: Record<ChangeEffectKind, (before: string, after: string | null) => string> = {
  tags: (f) => `Writes tags in ${f}`,
  rename: (f, to) => `Renames ${f} to ${to ?? ""}`,
  embed_art: (f) => `Embeds the artwork in ${f}`,
  write_sidecar: (f) => `Writes the cover file ${f}`,
  remove_sidecar: (f) => `Removes the cover file ${f}`,
  tags_sidecar: (f) => `Updates the file name in ${f} (My Tags)`,
};

const FIELD: Record<string, string> = {
  title: "title",
  album_artist: "album artist",
  album_artist_sort: "album artist sort name",
  year: "year",
  artist: "artist",
  tracknumber: "track number",
  folder: "folder",
};

export const fieldName = (field: string) => FIELD[field] ?? field;

/** A change in a few words: "title tag of 01.flac", "artwork". */
export function changeName(c: { kind: ChangeRowKind; field: string | null; file: string | null }): string {
  switch (c.kind) {
    case "match":
      return "catalog match";
    case "cover":
      return "artwork";
    case "file":
      return c.field === "folder" ? "folder name" : c.file ? `file ${c.file}` : "files";
    case "tag": {
      if (!c.field) return "assistant's suggestion";
      const name = fieldName(c.field);
      if (c.file) return `${name} tag of ${c.file}`;
      return c.field === "title" ? "album title tag" : `${name} tag`;
    }
  }
}
