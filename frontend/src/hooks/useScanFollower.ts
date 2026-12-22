/**
 * useScanFollower — keeps the Activity panel's scan record current while
 * the Library page is not reading the scan stream (lib/scanActivity.ts).
 *
 * Mounted once in App. It reads `GET /api/scan/status` once at startup (a
 * scan may already be running), then follows `/api/scan/follow` only for a
 * scan known to be running: one started while the Library is not open, or
 * one still running when the user left it. The follow endpoint never starts
 * a scan: one that ended just before the follower arrived is replayed to its
 * end, and with none since startup it answers `idle`. Nothing is polled.
 */
import { useEffect } from "react";

import { getScanStatus } from "@/lib/api";
import {
  clearScanFollow,
  getScanActivity,
  isScanActive,
  noteScanEvent,
  noteScanNotRunning,
  noteScanStatus,
  scanFollowWanted,
  scanHasOwner,
  subscribeScanActivity,
} from "@/lib/scanActivity";
import { openScanStream, type SseHandle } from "@/lib/sse";
import { noteStreamLive, noteStreamLost } from "@/lib/streamHealth";

/** Ask the server once where the scan is (startup, or after losing it). */
export async function checkScanStatus(): Promise<void> {
  try {
    noteScanStatus(await getScanStatus());
  } catch {
    // Unknown stays unknown: the record keeps what it had.
  }
}

/**
 * Losses in quick succession, so a stream that keeps breaking is not reopened
 * forever. Counted by time, not reset by an event: every follow first replays
 * the scan from its start, so events arrive even on a stream about to break.
 */
let losses = 0;
let lastLossAt = 0;
const LOSS_WINDOW_MS = 30_000;

/**
 * A scan stream dropped: ask the server what became of the scan. After a
 * second loss in quick succession nothing more is asked unprompted.
 */
export function noteContactLost(): void {
  const now = Date.now();
  losses = now - lastLossAt < LOSS_WINDOW_MS ? losses + 1 : 1;
  lastLossAt = now;
  if (losses <= 2) void checkScanStatus();
}

/** The scan was read to its end. */
export function noteContactKept(): void {
  losses = 0;
}

export function useScanFollower(): void {
  useEffect(() => {
    let handle: SseHandle | null = null;
    let disposed = false;

    const stop = () => {
      handle?.close();
      handle = null;
    };

    const sync = () => {
      if (disposed) return;
      // Library reads the stream itself while it is open.
      if (scanHasOwner()) {
        stop();
        return;
      }
      // The record was dropped (another folder was chosen): the scan being
      // read is not the one to show.
      if (handle && !scanFollowWanted() && !isScanActive(getScanActivity().phase)) stop();
      if (handle || !scanFollowWanted()) return;
      handle = openScanStream(
        "/api/scan/follow",
        (ev) => {
          noteStreamLive("scan");
          const lost = ev.type === "error" && ev.lost;
          if (lost) noteStreamLost("scan");
          noteScanEvent(ev);
          if (!isScanActive(getScanActivity().phase)) {
            if (!lost) noteContactKept();
            clearScanFollow();
            stop();
          }
          if (lost) noteContactLost();
        },
        () => {
          noteStreamLive("scan");
          handle = null;
          noteScanNotRunning();
        },
      );
    };

    const unsubscribe = subscribeScanActivity(sync);
    noteContactKept();
    void checkScanStatus();
    sync();
    return () => {
      disposed = true;
      unsubscribe();
      stop();
    };
  }, []);
}
