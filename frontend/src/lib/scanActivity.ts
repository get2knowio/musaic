/**
 * The library scan as the Activity panel sees it, whatever page is open.
 *
 * The UI watches a scan only on `GET /api/scan/follow`, which never starts
 * one (scans are started by lib/scanSession.ts). While the Library page is
 * mounted its `useScanStream` reads that stream (it also builds the album
 * list from it) and passes each event here (`noteScanEvent`), as the
 * stream's *owner*. Without an owner, `useScanFollower` (mounted once in
 * App) follows it to keep this record current: a rescan started from Review
 * or Settings, or a scan still running after the user left Library. The
 * follower opens it only for a scan known to be running
 * (`requestScanFollow`, or `GET /api/scan/status`), not to look.
 *
 * `lost` is the honest state for a stream that broke mid-scan: the scan may
 * still be running, or may have ended; nothing here pretends to know. Only
 * the server's answer (`noteScanStatus`) and then `follow` leave it.
 */
import { useSyncExternalStore } from "react";

import { cancelScan } from "@/lib/api";
import type { ScanEvent } from "@/lib/types";

export type ScanPhase =
  | "idle"
  | "starting"
  | "running"
  | "cancelling"
  | "done"
  | "cancelled"
  | "aborted"
  | "error"
  | "lost";

export interface ScanActivity {
  phase: ScanPhase;
  scanned: number;
  /** 0 until the scan has counted the folders it will read. */
  total: number;
  fresh: number;
  markedMissing: number;
  /** Items the saved scan left out: their names cannot be stored. */
  skipped: number;
  /** The record the saved scan wrote; null while none has ended. */
  scanId: string | null;
  /** The scan's own words for how it ended (or why it stopped). */
  message: string | null;
  startedAt: number | null;
  endedAt: number | null;
  /** When a batch of check runs last reported its findings written. */
  checksReportedAt: number | null;
  /** When the last event arrived; progress older than this is what it is. */
  updatedAt: number | null;
}

export const IDLE_SCAN: ScanActivity = {
  phase: "idle",
  scanned: 0,
  total: 0,
  fresh: 0,
  markedMissing: 0,
  skipped: 0,
  scanId: null,
  message: null,
  startedAt: null,
  endedAt: null,
  checksReportedAt: null,
  updatedAt: null,
};

/** A scan is in progress (or about to be). */
export function isScanActive(phase: ScanPhase): boolean {
  return phase === "starting" || phase === "running" || phase === "cancelling";
}

/** One stream event applied to the record. Pure. */
export function reduceScan(prev: ScanActivity, ev: ScanEvent, now: number): ScanActivity {
  const at = { updatedAt: now };
  switch (ev.type) {
    case "start":
      return {
        ...prev,
        ...at,
        // A cancel accepted during discovery precedes `start`.
        phase: prev.phase === "cancelling" ? "cancelling" : "running",
        total: ev.total,
        scanned: 0,
        fresh: 0,
        markedMissing: 0,
        skipped: 0,
        scanId: null,
        message: null,
        startedAt: isScanActive(prev.phase) && prev.startedAt ? prev.startedAt : now,
        endedAt: null,
      };
    case "album":
      return {
        ...prev,
        ...at,
        phase: isScanActive(prev.phase) ? prev.phase : "running",
        scanned: prev.scanned + 1,
        fresh: ev.album._status === "fresh" ? prev.fresh + 1 : prev.fresh,
      };
    case "progress":
      return { ...prev, ...at, scanned: ev.scanned, total: ev.total };
    case "marked_missing":
      return { ...prev, ...at, markedMissing: prev.markedMissing + 1 };
    case "adopted":
      return { ...prev, ...at };
    case "cancelling":
      return { ...prev, ...at, phase: "cancelling", scanned: ev.scanned, total: ev.total };
    case "cancelled":
      return { ...prev, ...at, phase: "cancelled", message: ev.detail, endedAt: now };
    case "aborted":
      return { ...prev, ...at, phase: "aborted", message: ev.detail, endedAt: now };
    case "done": {
      // The record's counts when the event carries them; the events seen
      // count albums read again, and miss what was read before attaching.
      const found =
        ev.new_count !== undefined
          ? [
              ev.new_count ? `${ev.new_count} new` : null,
              ev.changed_count ? `${ev.changed_count} changed` : null,
              ev.marked_missing_count ? `${ev.marked_missing_count} missing` : null,
            ]
          : [
              prev.fresh ? `${prev.fresh} new or updated` : null,
              ev.marked_missing_count ? `${ev.marked_missing_count} missing` : null,
            ];
      const changed = found.filter(Boolean).join(", ") || "Library up to date";
      return {
        ...prev,
        ...at,
        phase: "done",
        total: Math.max(prev.total, ev.count),
        scanned: Math.max(prev.scanned, ev.count),
        markedMissing: ev.marked_missing_count,
        skipped: ev.skipped_non_utf8_count ?? 0,
        scanId: ev.scan_id ?? null,
        message: changed,
        endedAt: now,
      };
    }
    case "error":
      return ev.lost
        ? // Progress stays as last seen; when it ended (if it did) is unknown.
          { ...prev, phase: "lost", message: "Lost the connection to the scan." }
        : { ...prev, ...at, phase: "error", message: ev.detail, endedAt: now };
  }
}

// ---- the store ----

let scan: ScanActivity = IDLE_SCAN;
let owners = 0;
let followWanted = false;
const listeners = new Set<() => void>();

function emit() {
  for (const l of listeners) l();
}

export function subscribeScanActivity(l: () => void): () => void {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

export function getScanActivity(): ScanActivity {
  return scan;
}

export function useScanActivity(): ScanActivity {
  return useSyncExternalStore(subscribeScanActivity, getScanActivity, getScanActivity);
}

/** A stream event of the current scan, from whichever reader has it. */
export function noteScanEvent(ev: ScanEvent): void {
  scan = reduceScan(scan, ev, Date.now());
  if (!isScanActive(scan.phase)) followWanted = false;
  emit();
}

/** `ChecksRerunFinished` arrived: findings read from now on are current. */
export function noteChecksFinished(): void {
  scan = { ...scan, checksReportedAt: Date.now() };
  emit();
}

/**
 * The follower found no scan to follow (none has run since the server
 * started): a record that expected one goes back to idle.
 */
export function noteScanNotRunning(): void {
  followWanted = false;
  if (!isScanActive(scan.phase)) return;
  scan = IDLE_SCAN;
  emit();
}

/**
 * The folder changed: a scan of the old one says nothing now. Also one the
 * record still has running: the server refuses the change while a scan runs,
 * so that one has ended and its last events are only still on their way.
 */
export function forgetScan(): void {
  if (scan.phase === "idle") return;
  followWanted = false;
  scan = IDLE_SCAN;
  emit();
}

/** A scan was just asked for (its stream is about to open). */
export function noteScanStarting(): void {
  scan = { ...IDLE_SCAN, phase: "starting", startedAt: Date.now(), updatedAt: Date.now() };
  emit();
}

/** Replace the record from `GET /api/scan/status` (one read, not a poll). */
export function noteScanStatus(status: { status: string; scanned?: number; total?: number; error?: string | null }): void {
  const wasLost = scan.phase === "lost";
  // The server has run no scan since it started: there is nothing lost.
  if (status.status === "idle" && wasLost) {
    followWanted = false;
    scan = IDLE_SCAN;
    emit();
    return;
  }
  const phase: ScanPhase | null =
    status.status === "running"
      ? "running"
      : status.status === "cancelling"
        ? "cancelling"
        : status.status === "done" || status.status === "cancelled" || status.status === "aborted" || status.status === "error"
          ? status.status
          : null;
  if (!phase) return;
  // A finished scan the panel never saw is not news; only a running one,
  // or the end of one it lost track of, is recorded.
  if (!isScanActive(phase) && !wasLost && !isScanActive(scan.phase)) return;
  scan = {
    ...scan,
    phase,
    scanned: status.scanned ?? scan.scanned,
    total: status.total ?? scan.total,
    message: phase === "error" ? (status.error ?? null) : null,
    startedAt: scan.startedAt ?? Date.now(),
    endedAt: isScanActive(phase) ? null : Date.now(),
    updatedAt: Date.now(),
  };
  // A running scan is followed; an end that was missed is replayed once, so
  // its reason and counts come from its own terminal event.
  if (isScanActive(phase) || wasLost) followWanted = true;
  emit();
}

/** The Library page reads the scan stream itself; returns the detach. */
export function attachScanOwner(): () => void {
  owners++;
  emit();
  let done = false;
  return () => {
    if (done) return;
    done = true;
    owners--;
    // Left mid-scan: the follower takes over.
    if (owners === 0 && isScanActive(scan.phase)) followWanted = true;
    emit();
  };
}

export function scanHasOwner(): boolean {
  return owners > 0;
}

/** A scan is running (started from outside Library): follow it. */
export function requestScanFollow(): void {
  followWanted = true;
  emit();
}

/** The follower should be reading the stream now. */
export function scanFollowWanted(): boolean {
  return followWanted && owners === 0;
}

export function clearScanFollow(): void {
  followWanted = false;
}

/**
 * Ask the running scan to stop (`POST /api/scan/cancel`). The stream says
 * `cancelling`, then `cancelled`; this only says so sooner.
 */
export async function cancelRunningScan(): Promise<"requested" | "too_late" | "not_running"> {
  const r = await cancelScan();
  if (r.outcome === "requested" || r.outcome === "already_requested") {
    if (isScanActive(scan.phase)) {
      scan = { ...scan, phase: "cancelling", updatedAt: Date.now() };
      emit();
    }
    return "requested";
  }
  return r.outcome;
}

/** Test hook. */
export function resetScanActivity(): void {
  scan = IDLE_SCAN;
  owners = 0;
  followWanted = false;
  emit();
}
