/**
 * What an apply does with a suggested value, and when a proposed value is a
 * change. The backend skips a null, empty or whitespace-only suggestion: a
 * suggestion never removes or blanks a tag, whatever its source
 * (MusicBrainz, a check fix, a model). Removing a tag takes an explicit
 * `clear` / `track_clear` request. Review screens use these helpers so they
 * never show such a value as a change.
 *
 * The album panel shows every proposed correction — from the resolver or
 * from a job's result — as rows built here, so both sources follow one
 * comparison rule (`isChange`).
 */

import type { Album, Track } from "./types";

/** Whether `v` would be written (non-empty after trimming). */
export function writesValue(v: string | null | undefined): v is string {
  return typeof v === "string" && v.trim() !== "";
}

/**
 * Whether writing `proposed` over `current` is a correction worth listing.
 *
 * - A proposal that would not be written (empty or whitespace-only) is no
 *   change.
 * - Otherwise the two are compared ignoring leading, trailing and repeated
 *   whitespace, and nothing else: a case-only difference ("the beatles" →
 *   "The Beatles") is a change, which the apply writes (musaic-tags writes
 *   any value that differs from the tag). The album title is compared with
 *   the files' ALBUM tags, not the stored title (see `correctionRows`).
 */
export function isChange(
  current: string | null | undefined,
  proposed: string | null | undefined,
): boolean {
  if (!writesValue(proposed)) return false;
  return normalizeTagValue(proposed) !== normalizeTagValue(current ?? "");
}

/** Whitespace runs collapsed, trimmed; case kept. */
export function normalizeTagValue(s: string): string {
  return s.split(/\s+/).filter(Boolean).join(" ");
}

/**
 * The value a proposed album title is compared with. The album's stored
 * title prefers the folder name over the ALBUM tag (`musaic-scan`), while
 * the apply writes the tag; so when the track listing carries the files'
 * ALBUM tags, the title row compares with those: the first tag the
 * proposal would change, else the first tag. Without tags (no file has
 * one) it is the stored title.
 */
function currentAlbumTitle(album: Album, tracks: readonly Track[], proposed: string | null | undefined): string {
  const tags = tracks.map((t) => t.album ?? "").filter((v) => v.trim() !== "");
  if (tags.length === 0) return album.title ?? "";
  return tags.find((v) => isChange(v, proposed)) ?? tags[0];
}

/** Album-level fields a correction can set (keys of the apply's `suggestions`). */
export const CORRECTION_ALBUM_FIELDS = [
  "title",
  "album_artist",
  "artist",
  "year",
  "genre",
  "album_artist_sort",
] as const;
export type CorrectionAlbumField = (typeof CORRECTION_ALBUM_FIELDS)[number];

/** Per-track fields a correction can set, in display order. */
export const CORRECTION_TRACK_FIELDS = ["tracknumber", "title", "artist"] as const;
export type CorrectionTrackField = (typeof CORRECTION_TRACK_FIELDS)[number];

/** What a source proposes, before it is compared with the album. */
export interface Proposal {
  album: Partial<Record<CorrectionAlbumField, string | null>>;
  tracks: { filename: string; fields: Partial<Record<CorrectionTrackField, string | null>> }[];
  /** A remote cover a job proposes, and the same-origin route that
   *  previews it (the desktop CSP blocks remote images). */
  cover: { url: string; previewSrc: string } | null;
}

export type CorrectionRow =
  | {
      kind: "album";
      key: string;
      field: CorrectionAlbumField;
      current: string;
      proposed: string;
    }
  | {
      kind: "track";
      key: string;
      filename: string;
      field: CorrectionTrackField;
      current: string;
      proposed: string;
    }
  | {
      kind: "cover";
      key: typeof COVER_ROW_KEY;
      url: string;
      previewSrc: string;
    };

export const COVER_ROW_KEY = "cover";

/**
 * The rows a proposal shows for this album: one per field whose proposed
 * value `isChange` from the current one, then the cover. A track the
 * listing does not have (renamed or gone since the proposal was made) has
 * no rows: there is no file to write.
 */
export function correctionRows(
  proposal: Proposal,
  album: Album,
  tracks: readonly Track[],
): CorrectionRow[] {
  const rows: CorrectionRow[] = [];
  for (const field of CORRECTION_ALBUM_FIELDS) {
    const proposed = proposal.album[field];
    const current = field === "title" ? currentAlbumTitle(album, tracks, proposed) : (album[field] ?? "");
    if (!isChange(current, proposed)) continue;
    rows.push({
      kind: "album",
      key: `album:${field}`,
      field,
      current: current.trim(),
      proposed: proposed!.trim(),
    });
  }
  const byName = new Map(tracks.map((t) => [t.filename, t]));
  for (const entry of proposal.tracks) {
    const track = byName.get(entry.filename);
    if (!track) continue;
    for (const field of CORRECTION_TRACK_FIELDS) {
      const proposed = entry.fields[field];
      const current = String(track[field] ?? "");
      if (!isChange(current, proposed)) continue;
      rows.push({
        kind: "track",
        key: `track:${entry.filename}:${field}`,
        filename: entry.filename,
        field,
        current: current.trim(),
        proposed: proposed!.trim(),
      });
    }
  }
  if (proposal.cover && writesValue(proposal.cover.url)) {
    rows.push({
      kind: "cover",
      key: COVER_ROW_KEY,
      url: proposal.cover.url.trim(),
      previewSrc: proposal.cover.previewSrc,
    });
  }
  return rows;
}
