/**
 * The approved batches (spec 016). `AlbumBatchChanged` refreshes them
 * (useLibraryEventsStream), so none is stale by age and no mutation handler
 * invalidates.
 */
import { useEffect, useRef, useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";

import { dismissAlbumBatch, getAlbumBatch, listAlbumBatches, stopAlbumBatch } from "@/lib/api";
import { nextAnnouncement, type Heard } from "@/lib/albumBatch";
import type { AlbumBatch } from "@/lib/types";

export const ALBUM_BATCHES_KEY = ["album-batches"] as const;

export function useAlbumBatches() {
  return useQuery({
    queryKey: [...ALBUM_BATCHES_KEY, "list"],
    queryFn: ({ signal }) => listAlbumBatches(signal),
    staleTime: Infinity,
  });
}

/** One batch with what became of each album. */
export function useAlbumBatch(batchId: string | null) {
  return useQuery({
    queryKey: [...ALBUM_BATCHES_KEY, "one", batchId],
    queryFn: ({ signal }) => getAlbumBatch(batchId!, signal),
    enabled: batchId !== null,
    staleTime: Infinity,
    // It may have moved on while nothing was looking.
    refetchOnMount: "always",
    retry: false,
  });
}

export function useStopBatch() {
  return useMutation({ mutationFn: stopAlbumBatch });
}

export function useDismissBatch() {
  return useMutation({ mutationFn: dismissAlbumBatch });
}

/**
 * What to announce of a batch as it runs: the start, the end, and at a
 * readable rate between. While `quiet`, what happens is followed and not said.
 */
export function useBatchAnnouncement(run: AlbumBatch | undefined, quiet = false): string {
  const heard = useRef<Heard | null>(null);
  const [said, setSaid] = useState("");
  useEffect(() => {
    if (!run) return;
    const next = nextAnnouncement(heard.current, run, Date.now());
    heard.current = next.heard;
    // The clock is part of what is said, so it cannot be derived in a render.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    if (quiet) setSaid("");
    else if (next.say) setSaid(next.say);
  }, [run, quiet]);
  return said;
}
