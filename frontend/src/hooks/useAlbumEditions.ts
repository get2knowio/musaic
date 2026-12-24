/**
 * The held editions of one album, the lookup that fills them, and the preview
 * of what saving would change. Nothing here writes.
 *
 * Neither query is in `useLibraryEventsStream`'s invalidation map: an event
 * marks what is shown as out of date (lib/editionStale) and only "Refresh"
 * asks again, so rows never move under the reader.
 */
import { useIsMutating, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { getAlbumEditions, lookUpEditions, previewChanges, type PlanSource } from "@/lib/api";
import type { ChangePlan, HeldEditions } from "@/lib/types";

export const ALBUM_EDITIONS_KEY = (id: string) => ["album-editions", id] as const;
const LOOK_UP_KEY = (id: string) => ["edition-lookup", id] as const;

export function useHeldEditions(albumId: string, enabled = true) {
  return useQuery<HeldEditions>({
    queryKey: ALBUM_EDITIONS_KEY(albumId),
    queryFn: ({ signal }) => getAlbumEditions(albumId, signal),
    enabled,
    // Events never refetch it (above), so it is not stale by age either.
    // Opening the comparison reads once; closing it drops the answer.
    staleTime: Infinity,
    gcTime: 0,
    refetchOnMount: "always",
    // After a rename the old answer stays on screen until Refresh.
    placeholderData: (previous) => previous,
    retry: false,
  });
}

/** The one request that contacts the catalog. It goes on when the dialog is
 *  left, and a reopened dialog sees that it is running. */
export function useLookUpEditions(albumId: string) {
  const qc = useQueryClient();
  const running = useIsMutating({ mutationKey: LOOK_UP_KEY(albumId) }) > 0;
  const mutation = useMutation({
    mutationKey: LOOK_UP_KEY(albumId),
    mutationFn: (hint: string) => lookUpEditions(albumId, hint || undefined),
    onSuccess: (held) => {
      qc.setQueryData(ALBUM_EDITIONS_KEY(albumId), held);
    },
  });
  return {
    running,
    error: running ? null : (mutation.error as (Error & { status?: number }) | null),
    lookUp: (hint: string) => {
      if (qc.isMutating({ mutationKey: LOOK_UP_KEY(albumId) }) === 0) mutation.mutate(hint);
    },
  };
}

/** The preview of what saving from `source` would change. */
export function useChangePlan(
  albumId: string,
  source: PlanSource | null,
  selection: { unticked?: string[]; ticked?: string[] },
  art: string | null,
  enabled: boolean,
) {
  return useQuery<ChangePlan>({
    // All kinds are asked for: the fifth part is for a narrower request.
    queryKey: ["album-editions-preview", albumId, source, selection, null, art],
    queryFn: ({ signal }) => previewChanges(albumId, { source: source!, ...selection, staged_art: art }, signal),
    enabled: enabled && source !== null,
    // Derived from the files as they were; only a tick, another source or
    // "Refresh" asks again (above).
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
  });
}
