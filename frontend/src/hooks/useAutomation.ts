/**
 * The automation rule (spec 020): where it stands, its runs and what can be
 * done with them. Events refresh the status and the runs
 * (useLibraryEventsStream); nothing here invalidates.
 *
 * The preview of the rule and the list of a Run now are about to be agreed to,
 * so their keys are outside the event map: no event moves what is being read.
 */
import { useMutation, useQuery } from "@tanstack/react-query";

import {
  activateAutomation,
  approveRunNow,
  cancelRunNow,
  deactivateAutomation,
  getAutomationPreview,
  getAutomationRun,
  getAutomationRuns,
  getAutomationStatus,
  pauseAutomation,
  prepareRunNow,
  resumeAutomation,
} from "@/lib/api";

export const AUTOMATION_KEY = ["automation"] as const;
export const AUTOMATION_RUNS_KEY = ["automation-runs"] as const;
export const AUTOMATION_PREVIEW_KEY = ["automation-preview"] as const;
export const RUN_NOW_LIST_KEY = ["automation-run-now"] as const;

export function useAutomationStatus(enabled = true) {
  return useQuery({
    enabled,
    queryKey: AUTOMATION_KEY,
    queryFn: ({ signal }) => getAutomationStatus(signal),
    staleTime: Infinity,
  });
}

export function useAutomationRuns() {
  return useQuery({
    queryKey: AUTOMATION_RUNS_KEY,
    queryFn: ({ signal }) => getAutomationRuns(signal),
    staleTime: Infinity,
  });
}

/** One run's albums, under the runs' key so that the same events refresh it. */
export function useAutomationRun(id: string | null) {
  return useQuery({
    queryKey: [...AUTOMATION_RUNS_KEY, id],
    queryFn: ({ signal }) => getAutomationRun(id!, signal),
    enabled: id !== null,
    staleTime: Infinity,
  });
}

/** Read anew each time it is opened (nothing keeps it), and by nothing else. */
export function useAutomationPreview(enabled: boolean) {
  return useQuery({
    queryKey: AUTOMATION_PREVIEW_KEY,
    queryFn: ({ signal }) => getAutomationPreview(signal),
    enabled,
    staleTime: Infinity,
    gcTime: 0,
  });
}

/** The list as it stands in `phase`, read once. */
export function useRunNowList(id: string | null, phase: "waiting" | "done" | null) {
  return useQuery({
    queryKey: [...RUN_NOW_LIST_KEY, id, phase],
    queryFn: ({ signal }) => getAutomationRun(id!, signal),
    enabled: id !== null && phase !== null,
    staleTime: Infinity,
    gcTime: 0,
  });
}

export const useActivateAutomation = () => useMutation({ mutationFn: activateAutomation });
export const usePauseAutomation = () => useMutation({ mutationFn: pauseAutomation });
export const useResumeAutomation = () => useMutation({ mutationFn: resumeAutomation });
export const useDeactivateAutomation = () => useMutation({ mutationFn: deactivateAutomation });
export const usePrepareRunNow = () => useMutation({ mutationFn: prepareRunNow });
export const useApproveRunNow = () =>
  useMutation({ mutationFn: (v: { id: string; digest: string }) => approveRunNow(v.id, v.digest) });
export const useCancelRunNow = () => useMutation({ mutationFn: cancelRunNow });
