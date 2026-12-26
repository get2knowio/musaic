/**
 * Research after scans (spec 019): the collector's choice and the three things
 * that can be done with it. Events refresh the status (useLibraryEventsStream);
 * nothing here invalidates.
 */
import { useMutation, useQuery } from "@tanstack/react-query";

import {
  cancelWaitingAfterScan,
  disableResearchAfterScan,
  enableResearchAfterScan,
  getResearchAfterScan,
} from "@/lib/api";

export const RESEARCH_AFTER_SCAN_KEY = ["research-after-scan"] as const;

export function useResearchAfterScan() {
  return useQuery({
    queryKey: RESEARCH_AFTER_SCAN_KEY,
    queryFn: ({ signal }) => getResearchAfterScan(signal),
    staleTime: Infinity,
  });
}

export function useEnableResearchAfterScan() {
  return useMutation({ mutationFn: enableResearchAfterScan });
}

export function useDisableResearchAfterScan() {
  return useMutation({ mutationFn: disableResearchAfterScan });
}

export function useCancelWaitingAfterScan() {
  return useMutation({ mutationFn: cancelWaitingAfterScan });
}
