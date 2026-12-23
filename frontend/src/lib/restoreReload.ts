/**
 * After a database restore the whole app reloads itself.
 *
 * Why a reload and not a cache invalidation: the server swaps
 * `library.db` in place and publishes no library event, so nothing tells
 * the open page that every album, track, finding, job, setting and
 * vocabulary row may have changed. The App-level SSE connections do
 * survive, but state outside TanStack Query does not refresh by
 * invalidation: the Library grid's scan-stream state and the scan
 * session (lib/scanSession.ts), the remembered library URL
 * (it may name an album the restored database no longer has) and the
 * open dialogs. The restore also stops the fingerprint pool, which only a
 * scan starts again. A reload resets all of it and reconnects the streams.
 * The server still reports the scan it ran before the restore, which would
 * tell the reloaded page that nothing is left to scan, so the reload carries
 * a note that a scan is owed (`restoreAwaitsScan`, read by lib/scanSession.ts).
 *
 * The confirmation is carried across the reload in sessionStorage and
 * shown once by `takeRestoreNotice()`.
 */

const KEY = "musaic.restore.notice";
const SCAN_KEY = "musaic.restore.scan";

/** Reload the page; separate so tests can replace it. */
export function reloadPage(): void {
  window.location.reload();
}

/** Remember `message` for after the reload, then reload. */
export function reloadAfterRestore(message: string, reload: () => void = reloadPage): void {
  try {
    sessionStorage.setItem(KEY, message);
    sessionStorage.setItem(SCAN_KEY, "1");
  } catch {
    /* storage unavailable: the reload still brings the data up to date */
  }
  reload();
}

/** The message left by `reloadAfterRestore`, once; `null` otherwise. */
export function takeRestoreNotice(): string | null {
  try {
    const m = sessionStorage.getItem(KEY);
    if (m !== null) sessionStorage.removeItem(KEY);
    return m;
  } catch {
    return null;
  }
}

/** Whether the restored database has not been scanned yet. */
export function restoreAwaitsScan(): boolean {
  try {
    return sessionStorage.getItem(SCAN_KEY) !== null;
  } catch {
    return false;
  }
}

/** A scan runs on the restored database: none is owed any more. */
export function clearRestoreScan(): void {
  try {
    sessionStorage.removeItem(SCAN_KEY);
  } catch {
    /* nothing was stored */
  }
}
