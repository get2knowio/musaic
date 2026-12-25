/**
 * What the scans found (spec 018): the summary, the kept records and one
 * record's new albums. The events in useLibraryEventsStream refresh them, so
 * none is stale by age.
 */
import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";

import { ApiError, getScanRecordAlbums, getScanRecords, getScanSummary } from "@/lib/api";
import type { ScanAlbums } from "@/lib/reviewScope";

export const SCAN_SUMMARY_KEY = ["scan-summary"] as const;
export const SCAN_RECORDS_KEY = ["scan-records"] as const;
export const SCAN_ALBUMS_KEY = ["scan-record-albums"] as const;

export function useScanSummary() {
  return useQuery({
    queryKey: SCAN_SUMMARY_KEY,
    queryFn: ({ signal }) => getScanSummary(signal),
    staleTime: Infinity,
    // Checks can finish with no event to say so (the fingerprint pass ending
    // on a file it rejects), so a count that is not final is asked for again.
    // Not for a first scan, which shows no count of its own.
    refetchInterval: (q) => {
      const { scan, checks } = q.state.data ?? {};
      return checks?.state === "running" && !scan?.firstScan ? 3000 : false;
    },
  });
}

export function useScanRecords(enabled = true) {
  return useQuery({
    enabled,
    queryKey: SCAN_RECORDS_KEY,
    queryFn: ({ signal }) => getScanRecords(signal),
    staleTime: Infinity,
  });
}

const NO_IDS: readonly string[] = [];

/** The read behind `useScanAlbums`, for its state and a retry. */
export function useScanAlbumsRead(id: string | null) {
  return useQuery({
    queryKey: [...SCAN_ALBUMS_KEY, id],
    queryFn: ({ signal }) => getScanRecordAlbums(id!, "new", signal),
    enabled: id !== null,
    staleTime: Infinity,
    retry: (failures, e) => !(e instanceof ApiError && e.status === 410) && failures < 2,
  });
}

/** The new albums of the scan `id`; undefined when no scan is named. */
export function useScanAlbums(id: string | null): ScanAlbums | undefined {
  const { data, error } = useScanAlbumsRead(id);
  return useMemo(() => {
    if (id === null) return undefined;
    // An error wins over what was read before: a gone scan lists nothing.
    if (error) {
      const gone = error instanceof ApiError && error.status === 410;
      if (gone || !data) return { state: gone ? "gone" : "unavailable", ids: NO_IDS };
    }
    return data ? { state: "ok", ids: data.albumIds } : { state: "loading", ids: NO_IDS };
  }, [id, data, error]);
}
