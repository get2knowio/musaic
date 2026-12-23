/**
 * Health-check hooks. Mirror the jobs hook layer:
 *
 *   - `useChecks` / `useCheck` — registry + per-check detail
 *   - `useFindings` / `useFindingsForAlbum` / `useFindingsForCheck` — open findings
 *   - mutations for ignore / unignore / fix
 *
 * The `["checks"]` query is hydrated initially via REST, then kept fresh by
 * `useChecksStream` (App-level SSE subscriber). Findings live under
 * `["findings"]` and are kept fresh through the same SSE stream.
 */
import { useMemo } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";

import {
  deleteDuplicateFile,
  fixFinding,
  getCheck,
  getDuplicateFindingCanonical,
  isTemporaryCanonicalFailure,
  ignoreFinding,
  listChecks,
  listFindings,
  unignoreFinding,
} from "@/lib/api";
import { errorDetailText } from "@/lib/errors";
import { FINDINGS_LIST_LIMIT } from "@/lib/sourceState";
import type {
  CheckDetail,
  CheckSummary,
  Finding,
} from "@/lib/types";

export const CHECKS_QUERY_KEY = ["checks"] as const;
export const FINDINGS_QUERY_KEY = ["findings"] as const;
export const CHECK_DETAIL_KEY = (id: string) => ["check", id] as const;

// ---- Reads ----

export function useChecks() {
  return useQuery<CheckSummary[]>({
    queryKey: CHECKS_QUERY_KEY,
    queryFn: async () => (await listChecks()).checks,
    staleTime: Infinity,  // SSE keeps it fresh
  });
}

export function useCheck(checkId: string | null | undefined) {
  return useQuery<CheckDetail>({
    queryKey: CHECK_DETAIL_KEY(checkId ?? ""),
    queryFn: () => getCheck(checkId!),
    enabled: !!checkId,
    // The check detail isn't kept fresh by SSE today (we only push the
    // summary list). 5s staleTime keeps the page reactive without spamming
    // the server.
    staleTime: 5_000,
  });
}

export function useFindings() {
  return useQuery<Finding[]>({
    queryKey: FINDINGS_QUERY_KEY,
    queryFn: async () => (await listFindings()).findings,
    staleTime: Infinity,  // SSE keeps it fresh
  });
}

/**
 * Open findings the user has ignored (`include_ignored`; the plain list
 * leaves them out). Fetched only while `enabled` (the "Show ignored"
 * toggle), and refreshed with the rest of ["findings"] by useChecksStream.
 */
export function useIgnoredFindings(enabled: boolean) {
  return useQuery<Finding[]>({
    queryKey: [...FINDINGS_QUERY_KEY, "ignored"],
    queryFn: async () =>
      (await listFindings({ includeIgnored: true })).findings.filter((f) => !!f.ignored_at),
    enabled,
    staleTime: Infinity,  // SSE keeps it fresh (the stream invalidates ["findings"])
  });
}

/** Open findings for a single album. Used by the detail-sheet section. */
export function useFindingsForAlbum(albumId: string | null | undefined): Finding[] {
  const { data: findings = [] } = useFindings();
  return useMemo(
    () => (albumId ? findings.filter((f) => f.album_id === albumId) : []),
    [albumId, findings],
  );
}

/**
 * An album's findings for its panel. The list of all findings leaves ignored
 * ones out and stops at a limit, so what it cannot answer is read for this
 * album alone, ignored findings included: `named` (a link's finding) when it
 * is not listed, and everything when the list was cut off. The ignored ones
 * are given only when `named` is one of them.
 */
export function useAlbumFindings(
  albumId: string,
  named: number | null,
): { findings: Finding[]; isLoading: boolean } {
  const everywhere = useFindings();
  const listed = useFindingsForAlbum(albumId);
  const cut = (everywhere.data?.length ?? 0) >= FINDINGS_LIST_LIMIT;
  const elsewhere = everywhere.isFetched && (cut || (named !== null && !listed.some((f) => f.id === named)));
  const own = useQuery({
    queryKey: [...FINDINGS_QUERY_KEY, "album", albumId, "ignored"],
    queryFn: async () => (await listFindings({ albumId, includeIgnored: true })).findings,
    enabled: elsewhere,
    staleTime: Infinity,  // SSE keeps it fresh (the streams invalidate ["findings"])
  });
  const findings = useMemo(() => {
    if (!elsewhere || !own.data) return listed;
    const ignoredNamed = own.data.some((f) => f.id === named && !!f.ignored_at);
    return ignoredNamed ? own.data : own.data.filter((f) => !f.ignored_at);
  }, [elsewhere, own.data, listed, named]);
  return { findings, isLoading: everywhere.isLoading || (elsewhere && own.isLoading) };
}

/** Open findings for a single check. Used by the Health detail page. */
export function useFindingsForCheck(checkId: string | null | undefined): Finding[] {
  const { data: findings = [] } = useFindings();
  return useMemo(
    () => (checkId ? findings.filter((f) => f.check_id === checkId) : []),
    [checkId, findings],
  );
}

// ---- Mutations ----

export function useIgnoreFinding() {
  return useMutation({
    mutationFn: (args: { checkId: string; findingId: number; reason?: string }) =>
      ignoreFinding(args.checkId, args.findingId, args.reason),
    // useChecksStream handles the refetch — ignore_finding wakes
    // notify_changed() via the runner.
  });
}

export function useUnignoreFinding() {
  return useMutation({
    mutationFn: (args: { checkId: string; findingId: number }) =>
      unignoreFinding(args.checkId, args.findingId),
    // useChecksStream handles the refetch — unignore_finding wakes
    // notify_changed() via the runner.
  });
}

export function useFixFinding() {
  // Findings and checks refresh on the library-events stream (every fix
  // path's mutation publishes an event); a research request the fix makes
  // publishes AgentStateChanged(work) and wakes /api/ai/jobs/stream, which
  // refresh the jobs cache (rule 5).
  return useMutation({
    mutationFn: (args: { checkId: string; findingId: number; hint?: string }) =>
      fixFinding(args.checkId, args.findingId, args.hint ?? ""),
  });
}

/** What MusicBrainz says the duplicate cluster's recording_mbid actually
 *  is. Lazy-fetched (one HTTP call to MB per MBID, cached server-side
 *  forever since recordings are immutable). Used by the resolve dialog
 *  to disambiguate which mistagged file is which. The query is gated on
 *  `enabled` so opening the dialog triggers the fetch but list rendering
 *  doesn't. */
export function useDuplicateFindingCanonical(
  findingId: number | null | undefined,
  enabled: boolean,
) {
  return useQuery({
    queryKey: ["duplicate-canonical", findingId],
    queryFn: () => getDuplicateFindingCanonical(findingId as number),
    enabled: enabled && findingId != null,
    // MB recordings don't change; keep an answer fresh for a long time so
    // repeat opens of the same dialog don't refetch. A lookup that failed
    // for a temporary reason (offline, rate limited) is stale at once, so
    // reopening the dialog asks again.
    staleTime: (query) =>
      isTemporaryCanonicalFailure(query.state.data) ? 0 : 24 * 60 * 60 * 1000,
    gcTime: 7 * 24 * 60 * 60 * 1000, // keep in cache for a week
  });
}


/** Delete one of the duplicate files for a duplicate-tracks finding. The
 *  finding stays open until the cluster shrinks to <= 1 file; subsequent
 *  deletes hit the same hook. */
export function useDeleteDuplicateFile() {
  return useMutation({
    mutationFn: (args: { findingId: number; filename: string }) =>
      deleteDuplicateFile(args.findingId, args.filename),
    // delete-duplicate-file publishes AlbumTagsChanged (or AlbumDeleted
    // when the rescan finds the album dir empty); the library-events
    // SSE channel handles the cache refresh.
  });
}

// ---- Bulk quick-fix (MB only) -----------------------------------------

/**
 * One progress event from the quick-fix-all SSE stream. Mirrors the
 * backend's per-finding "progress" event payload.
 */
export interface QuickFixProgress {
  finding_id: number;
  /** The last two only on a run with research on: the album became a
   *  research request in the run's batch, or already had one. */
  outcome: "fixed" | "skipped" | "error" | "not-applicable" | "sent-for-research" | "already-requested";
  message: string;
}

export interface QuickFixSummary {
  total: number;
  /** Findings that are gone after the run (the backend reruns the check
   *  over the albums it fixed). */
  fixed: number;
  skipped: number;
  errors: number;
  not_applicable: number;
  /** Fixes that wrote what they could but left their finding open. */
  still_open: number;
  /** Only with research on: albums sent to the assistant as new requests,
   *  albums that already had one, and the batch the new ones belong to
   *  (null when none was made). */
  sent_for_research?: number;
  already_requested?: number;
  batch_id?: string | null;
}

/**
 * Stream the bulk quick-fix-all run. Returns an EventSource handle plus
 * cleanup, with callbacks fired as events arrive. The caller drives the UI
 * — we don't push into TanStack here because the cache invalidation is
 * better done after the stream ends (otherwise we'd refetch on every
 * single fixed finding).
 *
 * Returns a cancel function the caller can call to abort the stream
 * (useful for "Cancel" button mid-run).
 */
export function streamQuickFixAll(
  checkId: string,
  callbacks: {
    onStart?: (total: number) => void;
    onProgress?: (p: QuickFixProgress) => void;
    onDone?: (summary: QuickFixSummary) => void;
    onError?: (detail: string) => void;
    /** The response ended (with or without a `done`); not after an abort. */
    onClosed?: () => void;
    /** Refused, with nothing run, because the check's open findings are no
     *  longer the number confirmed; `open` is what there is now. Reported
     *  here instead of `onError`. */
    onCountChanged?: (open: number) => void;
  },
  opts: {
    /** The number of findings the user confirmed; the server starts nothing
     *  if the check's open findings are no longer that many. */
    confirmed: number;
    /** Send what the resolver can't settle to the assistant, as one batch. */
    research?: boolean;
  },
): () => void {
  // Browser EventSource only supports GET. We need a POST. fetch() with
  // streaming body parsing handles SSE manually but reliably.
  const ctrl = new AbortController();
  (async () => {
    try {
      const query = new URLSearchParams({ confirmed: String(opts.confirmed) });
      if (opts.research) query.set("research", "1");
      const resp = await fetch(`/api/checks/${encodeURIComponent(checkId)}/quick-fix-all?${query}`, {
        method: "POST",
        signal: ctrl.signal,
        headers: { "Accept": "text/event-stream" },
      });
      if (!resp.ok || !resp.body) {
        // Show the server's reason (e.g. the 409 while a restore runs),
        // not just the status.
        let reason: string | null = null;
        try {
          const body = (await resp.json()) as { detail?: unknown; open?: unknown };
          if (resp.status === 409 && typeof body?.open === "number" && callbacks.onCountChanged) {
            callbacks.onCountChanged(body.open);
            return;
          }
          reason = errorDetailText(body?.detail);
        } catch {
          reason = null;
        }
        callbacks.onError?.(reason ?? `HTTP ${resp.status}`);
        return;
      }
      const reader = resp.body.getReader();
      const decoder = new TextDecoder();
      let buf = "";
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buf += decoder.decode(value, { stream: true });
        // SSE blocks are separated by \n\n.
        let idx;
        while ((idx = buf.indexOf("\n\n")) !== -1) {
          const block = buf.slice(0, idx);
          buf = buf.slice(idx + 2);
          parseBlock(block, callbacks);
        }
      }
      callbacks.onClosed?.();
    } catch (e) {
      if ((e as Error).name === "AbortError") return;
      callbacks.onError?.((e as Error).message);
    }
  })();
  return () => ctrl.abort();
}

function parseBlock(block: string, callbacks: {
  onStart?: (total: number) => void;
  onProgress?: (p: QuickFixProgress) => void;
  onDone?: (summary: QuickFixSummary) => void;
  onError?: (detail: string) => void;
}): void {
  let event = "message";
  const dataLines: string[] = [];
  for (const line of block.split("\n")) {
    if (line.startsWith("event: ")) event = line.slice(7).trim();
    else if (line.startsWith("data: ")) dataLines.push(line.slice(6));
    // Ignore other lines (id:, retry:, comments).
  }
  if (!dataLines.length) return;
  let payload: any;
  try {
    payload = JSON.parse(dataLines.join("\n"));
  } catch {
    return;
  }
  if (event === "start") callbacks.onStart?.(payload.total);
  else if (event === "progress") callbacks.onProgress?.(payload);
  else if (event === "done") callbacks.onDone?.(payload);
  else if (event === "error") callbacks.onError?.(payload.detail || "stream error");
}
