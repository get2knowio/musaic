/**
 * What "Research all" would ask (spec 015), read while its dialog is open.
 *
 * The key is outside `useLibraryEventsStream`'s invalidation map on purpose:
 * what is shown is what a confirmation sends at most, so no event may replace
 * it under the reader. The server checks again when it is confirmed.
 */
import { useQuery } from "@tanstack/react-query";

import { previewScope } from "@/lib/api";
import type { ResearchScope } from "@/lib/types";

export function useResearchPreview(
  scope: ResearchScope,
  offset: number,
  round: number,
  enabled: boolean,
  compareWith: string | null = null,
  /** Albums taken out, to be answered with their rows as they are now. */
  rowsOf: readonly string[] = [],
) {
  return useQuery({
    queryKey: ["research-preview", scope, offset, round, compareWith, rowsOf],
    queryFn: async ({ signal }) => {
      const preview = await previewScope(scope, offset, signal, compareWith, rowsOf);
      // Nothing can be shown, so nothing sent, from an answer of another shape.
      if (!Array.isArray(preview?.rows) || !Array.isArray(preview.assistants)) {
        throw new Error("The preview could not be read.");
      }
      return preview;
    },
    enabled,
    // Never stale by age either (above); closing the dialog drops it.
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
    // The page before stays while the next is read.
    placeholderData: (previous) => previous,
  });
}
