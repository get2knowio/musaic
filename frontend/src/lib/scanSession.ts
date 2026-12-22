/**
 * The only place a library scan is started (spec 009). Every start has a
 * reason; mounting a page, opening an album and a reconnect are none of them.
 * Watching a scan is `GET /api/scan/follow` (lib/scanActivity.ts).
 */
import { getScanStatus, rescanLibrary, startScan as postStartScan } from "@/lib/api";
import { clearRestoreScan, restoreAwaitsScan } from "@/lib/restoreReload";
import {
  getScanActivity,
  isScanActive,
  noteScanStarting,
  noteScanStatus,
  requestScanFollow,
} from "@/lib/scanActivity";
import type { AppConfig, ScanStatusResponse } from "@/lib/types";

export type StartReason = "folder-chosen" | "startup" | "scan-again" | "check-again" | "rescan";

/** `joined`: a scan already runs (or is being asked for), nothing was sent. */
export type StartResult =
  | { outcome: "started" }
  | { outcome: "joined" }
  | { outcome: "refused"; reason: string };

let startupDecided = false;
let inFlight: Promise<StartResult> | null = null;
let lastStart: { reason: StartReason; at: number } | null = null;

/** The last start this page load made; for wording only. */
export function getLastStart(): { reason: StartReason; at: number } | null {
  return lastStart;
}

/** One request at a time, and none while a scan is known to run. */
function begin(reason: StartReason, send: () => Promise<ScanStatusResponse | null>): Promise<StartResult> {
  if (inFlight) return inFlight;
  if (isScanActive(getScanActivity().phase)) return Promise.resolve({ outcome: "joined" });
  inFlight = (async (): Promise<StartResult> => {
    try {
      const state = await send();
      lastStart = { reason, at: Date.now() };
      clearRestoreScan();
      noteScanStarting();
      if (state) noteScanStatus(state);
      requestScanFollow();
      return { outcome: "started" };
    } catch (e) {
      return { outcome: "refused", reason: (e as Error).message };
    } finally {
      inFlight = null;
    }
  })();
  return inFlight;
}

/** Start an incremental scan (`POST /api/scan/start`). */
export function startScan(reason: Exclude<StartReason, "rescan">): Promise<StartResult> {
  return begin(reason, postStartScan);
}

/** The Rescan command: read every album again (`POST /api/scan/rescan`). */
export function rescanAll(): Promise<StartResult> {
  return begin("rescan", async () => {
    await rescanLibrary();
    return null;
  });
}

export type StartupDecision = "start" | "join" | "none";

/** `restored`: the database was restored after the scan the status tells of. */
export function decideStartupScan(
  config: Pick<AppConfig, "exists">,
  status: ScanStatusResponse,
  restored = false,
): StartupDecision {
  if (!config.exists) return "none";
  if (status.status === "running" || status.status === "cancelling") return "join";
  if (status.status === "idle" || restored) return "start";
  return "none";
}

/**
 * The app opening, decided once per page load: scan a folder the server has
 * not scanned yet (or not since a database restore), join a scan that runs.
 * A refusal is returned, not retried.
 */
export async function runStartupScan(config: AppConfig): Promise<StartResult | null> {
  if (startupDecided) return null;
  startupDecided = true;
  if (!config.exists) return null;
  let status: ScanStatusResponse;
  try {
    status = await getScanStatus();
  } catch {
    return null; // unknown: nothing is started on a guess
  }
  const decision = decideStartupScan(config, status, restoreAwaitsScan());
  if (decision === "join") {
    clearRestoreScan(); // no restore can happen while a scan runs
    noteScanStatus(status);
    requestScanFollow();
  }
  return decision === "start" ? startScan("startup") : null;
}

/**
 * "Check again" found an unreachable folder back: scan it if the server has
 * run no scan since it started, or none since a database restore.
 */
export async function scanReturnedFolder(config: AppConfig): Promise<StartResult | null> {
  if (!config.exists) return null;
  let status: ScanStatusResponse;
  try {
    status = await getScanStatus();
  } catch {
    return null;
  }
  return decideStartupScan(config, status, restoreAwaitsScan()) === "start" ? startScan("check-again") : null;
}

/** Test hook. */
export function resetScanSession(): void {
  startupDecided = false;
  inFlight = null;
  lastStart = null;
}
