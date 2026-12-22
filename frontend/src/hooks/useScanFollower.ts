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

/** Losses in a row, so a stream that breaks at once is not reopened forever. */
let losses = 0;

/**
 * A scan stream dropped: ask the server what became of the scan. After a
 * second loss in a row nothing more is asked unprompted.
 */
export function noteContactLost(): void {
  losses++;
  if (losses <= 2) void checkScanStatus();
}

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
      if (handle || !scanFollowWanted()) return;
      handle = openScanStream(
        "/api/scan/follow",
        (ev) => {
          noteStreamLive("scan");
          const lost = ev.type === "error" && ev.lost;
          if (lost) noteStreamLost("scan");
          else noteContactKept();
          noteScanEvent(ev);
          if (!isScanActive(getScanActivity().phase)) {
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
