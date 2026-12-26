/**
 * The cover rule (spec 021): where it stands, its lists and runs and what can
 * be done with them. Events refresh the status and the runs
 * (useLibraryEventsStream); nothing here invalidates.
 *
 * The preview of the rule and a list about to be approved are about to be
 * agreed to, so their keys are outside the event map: no event moves what is
 * being read.
 */
import { useMutation, useQuery } from "@tanstack/react-query";

import {
  activateCoverRule,
  approveCoverList,
  cancelCoverList,
  deactivateCoverRule,
  discardCoverRecovery,
  getCoverRulePreview,
  getCoverRuleStatus,
  getCoverRun,
  getCoverRuns,
  keepCoverAlbum,
  pauseCoverRule,
  prepareCoverList,
  restoreCoverAlbum,
  resumeCoverRule,
  stopCoverRun,
} from "@/lib/api";

export const COVER_RULE_KEY = ["cover-rule"] as const;
export const COVER_RUNS_KEY = ["cover-runs"] as const;
export const COVER_PREVIEW_KEY = ["cover-rule-preview"] as const;
export const COVER_LIST_KEY = ["cover-list"] as const;

export function useCoverRuleStatus(enabled = true) {
  return useQuery({
    enabled,
    queryKey: COVER_RULE_KEY,
    queryFn: ({ signal }) => getCoverRuleStatus(signal),
    staleTime: Infinity,
  });
}

export function useCoverRuns() {
  return useQuery({
    queryKey: COVER_RUNS_KEY,
    queryFn: ({ signal }) => getCoverRuns(signal),
    staleTime: Infinity,
  });
}

/** One run's albums, under the runs' key so that the same events refresh it. */
export function useCoverRun(id: string | null) {
  return useQuery({
    queryKey: [...COVER_RUNS_KEY, id],
    queryFn: ({ signal }) => getCoverRun(id!, signal),
    enabled: id !== null,
    staleTime: Infinity,
  });
}

/** Read anew each time it is opened (nothing keeps it), and by nothing else. */
export function useCoverRulePreview(enabled: boolean) {
  return useQuery({
    queryKey: COVER_PREVIEW_KEY,
    queryFn: ({ signal }) => getCoverRulePreview(signal),
    enabled,
    staleTime: Infinity,
    gcTime: 0,
  });
}

/** The list as it stands in `phase`, read once. */
export function useCoverList(id: string | null, phase: "waiting" | "ended" | null) {
  return useQuery({
    queryKey: [...COVER_LIST_KEY, id, phase],
    queryFn: ({ signal }) => getCoverRun(id!, signal),
    enabled: id !== null && phase !== null,
    staleTime: Infinity,
    gcTime: 0,
  });
}

export const useActivateCoverRule = () => useMutation({ mutationFn: activateCoverRule });
export const usePauseCoverRule = () => useMutation({ mutationFn: pauseCoverRule });
export const useResumeCoverRule = () => useMutation({ mutationFn: resumeCoverRule });
export const useDeactivateCoverRule = () => useMutation({ mutationFn: deactivateCoverRule });
export const usePrepareCoverList = () => useMutation({ mutationFn: prepareCoverList });
export const useApproveCoverList = () =>
  useMutation({
    mutationFn: (v: { id: string; digest: string; albums?: string[] }) => approveCoverList(v.id, v.digest, v.albums),
  });
export const useCancelCoverList = () => useMutation({ mutationFn: cancelCoverList });
export const useStopCoverRun = () => useMutation({ mutationFn: stopCoverRun });
export const useDiscardCoverRecovery = () => useMutation({ mutationFn: discardCoverRecovery });
export const useKeepCoverAlbum = () =>
  useMutation({ mutationFn: (v: { id: string; album: string }) => keepCoverAlbum(v.id, v.album) });
export const useRestoreCoverAlbum = () =>
  useMutation({ mutationFn: (v: { id: string; album: string }) => restoreCoverAlbum(v.id, v.album) });
