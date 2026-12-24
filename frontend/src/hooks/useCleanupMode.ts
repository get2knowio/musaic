/**
 * The collector's cleanup mode (spec 014). It is part of the settings, so
 * `SettingsChanged` refreshes it (useLibraryEventsStream); nothing here
 * invalidates.
 */
import { useMutation } from "@tanstack/react-query";

import { useSettings } from "@/hooks/useJobs";
import { putCleanupMode } from "@/lib/api";
import type { CleanupMode } from "@/lib/types";

/** `assisted` until the settings say otherwise: the server refuses what Manual
 *  forbids, whatever is drawn. */
export function useCleanupMode(): CleanupMode {
  return useSettings().data?.cleanup_mode === "manual" ? "manual" : "assisted";
}

export function useSetCleanupMode() {
  return useMutation({ mutationFn: (mode: CleanupMode) => putCleanupMode(mode) });
}
