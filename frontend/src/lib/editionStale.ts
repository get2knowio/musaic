/**
 * What the library's events mean for an open comparison of editions (N27).
 * `useLibraryEventsStream` holds the only EventSource and passes events here,
 * as it passes renames to `reviewPass`; no event refetches what is shown.
 */

export type EditionSignal =
  /** What is shown was derived from something that changed. */
  | { kind: "stale" }
  /** The event names no album: ask again, and see whether anything differs. */
  | { kind: "check" }
  | { kind: "renamed"; albumId: string };

export interface EditionEvent {
  name:
    | "AlbumTagsChanged"
    | "AlbumCoverChanged"
    | "AlbumMbAnchorSet"
    | "AlbumMarkedMissing"
    | "AlbumDeleted"
    | "AlbumRenamed"
    | "LibraryScanCompleted"
    | "BulkBatchCompleted"
    | "SettingsChanged"
    /** The stream opened again: events may have been lost. */
    | "open";
  albumId?: string;
  newId?: string;
}

type Listener = (signal: EditionSignal) => void;
const listeners = new Map<Listener, string>();

export function subscribeEditionStale(albumId: string, listener: Listener): () => void {
  listeners.set(listener, albumId);
  return () => {
    listeners.delete(listener);
  };
}

export function noteEditionEvent({ name, albumId, newId }: EditionEvent): void {
  for (const [listener, watched] of [...listeners]) {
    if (name === "LibraryScanCompleted" || name === "BulkBatchCompleted" || name === "SettingsChanged" || name === "open") {
      listener({ kind: "check" });
    } else if (albumId === watched) {
      listener(name === "AlbumRenamed" ? { kind: "renamed", albumId: newId || watched } : { kind: "stale" });
    }
  }
}
