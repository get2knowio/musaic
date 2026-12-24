/**
 * The saves of approved changes (spec 014). `AlbumSaveChanged` refreshes them
 * (useLibraryEventsStream), so none is stale by age and no mutation handler
 * invalidates.
 */
import { useMutation, useQuery } from "@tanstack/react-query";

import {
  dismissAlbumSave,
  getAlbumSave,
  getCurrentSave,
  listAlbumSaves,
  reconcileAlbumSave,
} from "@/lib/api";
import type { AlbumSave } from "@/lib/types";

export const ALBUM_SAVES_KEY = ["album-saves"] as const;

export function useAlbumSaves() {
  return useQuery({
    queryKey: [...ALBUM_SAVES_KEY, "list"],
    queryFn: ({ signal }) => listAlbumSaves(signal),
    staleTime: Infinity,
  });
}

/** One save with its changes. `known` is shown until it has been read. */
export function useAlbumSave(saveId: string | null, known?: AlbumSave) {
  return useQuery({
    queryKey: [...ALBUM_SAVES_KEY, "one", saveId],
    queryFn: ({ signal }) => getAlbumSave(saveId!, signal),
    enabled: saveId !== null,
    staleTime: Infinity,
    placeholderData: known?.save_id === saveId && known ? { save: known } : undefined,
    // It may have ended while nothing was looking.
    refetchOnMount: "always",
    retry: false,
  });
}

/** The album's running or unfinished save. */
export function useCurrentSave(albumId: string) {
  return useQuery({
    queryKey: [...ALBUM_SAVES_KEY, "current", albumId],
    queryFn: ({ signal }) => getCurrentSave(albumId, signal),
    staleTime: Infinity,
    retry: false,
  });
}

export function useReconcileSave() {
  return useMutation({ mutationFn: reconcileAlbumSave });
}

export function useDismissSave() {
  return useMutation({ mutationFn: dismissAlbumSave });
}
