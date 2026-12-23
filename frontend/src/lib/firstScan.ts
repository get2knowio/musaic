/**
 * The first scan of a newly chosen library folder is called that in the
 * Library's scan status ("First scan complete"). Saving a folder marks it;
 * Dismiss, or choosing to review, ends it. Kept in sessionStorage so a visit
 * to another page in between does not lose it; without storage it is just
 * a scan.
 */
const KEY = "mm.library.firstScan";

export function markFirstScan(): void {
  try {
    // When it was marked: only a scan that ends after this is reported.
    sessionStorage.setItem(KEY, String(Date.now()));
  } catch {
    // No report; the library works the same.
  }
}

export function clearFirstScan(): void {
  try {
    sessionStorage.removeItem(KEY);
  } catch {
    // Nothing to clear.
  }
}

/**
 * Whether the scan that ended at `endedAt` is the first of the newly chosen
 * folder: the first one asked about that ended after the folder was saved.
 */
export function claimFirstScan(endedAt: number | null): boolean {
  if (endedAt === null) return false;
  try {
    const v = sessionStorage.getItem(KEY);
    if (v === null) return false;
    const [markedAt, claimed] = v.split(":").map(Number);
    if (claimed !== undefined) return claimed === endedAt;
    if (endedAt < markedAt) return false;
    sessionStorage.setItem(KEY, `${markedAt}:${endedAt}`);
    return true;
  } catch {
    return false;
  }
}
