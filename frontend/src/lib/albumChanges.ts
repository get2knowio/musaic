/**
 * Which album's changes are being reviewed, and where their values come from.
 * The page that is open draws the dialog (`components/AlbumChangesDialog`);
 * any control may ask for it here, and writes nothing by doing so.
 */
import type { StagedCover } from "@/lib/types";
import { useSyncExternalStore } from "react";

export type ChangesSource =
  /** The held editions; one chosen, when named. */
  | { kind: "edition"; releaseId?: string }
  /** The outstanding changes of an earlier save. */
  | { kind: "save"; saveId: string }
  | { kind: "stored_match" }
  | { kind: "file_names" }
  | { kind: "supplied_cover"; art: StagedCover }
  /** What became of an earlier save. */
  | { kind: "show_save"; saveId: string };

export interface ChangesRequest {
  albumId: string;
  source?: ChangesSource;
}

let state: ChangesRequest | null = null;
const listeners = new Set<() => void>();

function set(next: ChangesRequest | null) {
  state = next;
  for (const l of listeners) l();
}

export function openAlbumChanges(albumId: string, source?: ChangesSource): void {
  set(source ? { albumId, source } : { albumId });
}

export function closeAlbumChanges(): void {
  if (state) set(null);
}

export function getAlbumChanges(): ChangesRequest | null {
  return state;
}

export const resetAlbumChanges = () => set(null);

export function useAlbumChanges(): ChangesRequest | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    getAlbumChanges,
  );
}
