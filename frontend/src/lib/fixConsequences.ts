/**
 * What fixing each health check's findings does to files, and whether it can
 * send an album to an assistant: the words every confirmation is built from
 * (specs/008-scoped-cleanup-actions/contracts/consequence-statements.md).
 *
 * The behaviour described is `musaic-services/src/check_fixes.rs`; change the
 * sentence with the code. A check with no row here gets no bulk action and no
 * fix shortcut, and `fixConsequences.test.ts` fails for a check the backend
 * declares without one.
 */

export type FileEffect =
  | "tags"
  | "sort-tags"
  | "track-numbers"
  | "renames"
  | "embedded-cover"
  | "cover-sidecar"
  /** The My Tags file in the album's folder; no check writes it. */
  | "folder-sidecar"
  | "none";

export interface Consequence {
  check: string;
  /** Every kind of change a fix of this check can make. */
  fileEffects: readonly FileEffect[];
  /** Whether what cannot be settled can be sent to an assistant. */
  canDelegate: boolean;
  /** The check's own dialog previews the change and applies it. */
  ownPreview: boolean;
  /** What fixing one album's finding does. */
  single: string;
  /** What fixing the whole check does. */
  bulk: string;
}

const row = (
  check: string,
  fileEffects: readonly FileEffect[],
  single: string,
  bulk: string,
  { canDelegate = false, ownPreview = false }: { canDelegate?: boolean; ownPreview?: boolean } = {},
): Consequence => ({ check, fileEffects, canDelegate, ownPreview, single, bulk });

export const CONSEQUENCES: Readonly<Record<string, Consequence>> = Object.fromEntries(
  [
    row(
      "tags-out-of-sync",
      ["tags", "sort-tags"],
      "Album, sort and track tags are written to the album's files where the catalog settles them.",
      "Album, sort and track tags are written to each album's files where the catalog settles them.",
      { canDelegate: true },
    ),
    row(
      "track-gaps",
      ["track-numbers", "renames"],
      "Track numbers are written to the album's files, and file names that include the number are renamed to follow. The catalog match can be saved.",
      "Track numbers are written to each album's files, and file names that include the number are renamed to follow. The catalog match can be saved.",
      { canDelegate: true },
    ),
    row(
      "no-cover-art",
      ["embedded-cover", "cover-sidecar"],
      "A cover that is found is embedded in every track and written as the album's cover file. The catalog match can be saved.",
      "A cover that is found is embedded in every track and written as that album's cover file. The catalog match can be saved.",
      { canDelegate: true },
    ),
    row(
      "unidentified-album",
      ["none"],
      "No file is changed. The catalog match is saved when one is found.",
      "No file is changed. The catalog match is saved for each album where one is found.",
      { canDelegate: true },
    ),
    row(
      "inconsistent-artist-sort",
      ["sort-tags"],
      "The chosen sort name is written to every album listed.",
      "A sort name is written only for artists whose albums already use exactly one sort name; the others are left for you to choose.",
    ),
    row(
      "filename-mismatch",
      ["renames"],
      "Its own preview shows every new file and folder name before anything is renamed.",
      "Each finding has its own preview of every new file and folder name before anything is renamed.",
      { ownPreview: true },
    ),
    row(
      "duplicate-tracks",
      ["renames"],
      "Its own preview shows which copies move to the trash before anything moves.",
      "Each finding has its own preview of which copies move to the trash before anything moves.",
      { ownPreview: true },
    ),
    row(
      "multi-disc-layout",
      ["renames", "tags"],
      "Its own preview shows every file move and tag change before anything is converted.",
      "Each finding has its own preview of every file move and tag change before anything is converted.",
      { ownPreview: true },
    ),
  ].map((c) => [c.check, c]),
);

export function consequenceFor(checkId: string): Consequence | null {
  return Object.hasOwn(CONSEQUENCES, checkId) ? CONSEQUENCES[checkId]! : null;
}
