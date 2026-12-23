/**
 * The Rescan command (titlebar, menu bar): a full rescan through
 * lib/scanSession.ts, whichever page is open. The page that is open reads
 * the scan's events (lib/scanActivity.ts), so nothing is wired to it here.
 */
import { rescanAll } from "@/lib/scanSession";

/** Rejects with the server's reason when the rescan is refused. */
export async function triggerRescan(): Promise<void> {
  const r = await rescanAll();
  if (r.outcome === "refused") throw new Error(r.reason);
}
