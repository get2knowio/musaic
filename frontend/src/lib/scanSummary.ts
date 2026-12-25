/** Words for what a scan found (spec 018), shared by the scan status,
 *  Activity and Review. */
import type { ScanCounts } from "@/lib/types";

/** A scan's time, as it is named everywhere. */
export function scanTime(committedAt: string): string {
  const d = new Date(committedAt);
  return Number.isNaN(d.getTime())
    ? committedAt
    : d.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

/** "New in the scan of <time>". */
export const newInScan = (committedAt: string) => `New in the scan of ${scanTime(committedAt)}`;

/**
 * "3 new albums · 1 changed · 2 folders returned", a kind with none left out;
 * `afterNew` goes behind the new albums. Null when the scan listed nothing.
 */
export function countsText(counts: ScanCounts, afterNew: string | null = null): string | null {
  const folders = (n: number) => `${n} ${n === 1 ? "folder" : "folders"}`;
  const parts = [
    counts.new > 0 ? `${counts.new} new ${counts.new === 1 ? "album" : "albums"}` : null,
    counts.new > 0 ? afterNew : null,
    counts.changed > 0 ? `${counts.changed} changed` : null,
    counts.returned > 0 ? `${folders(counts.returned)} returned` : null,
    counts.missing > 0 ? `${folders(counts.missing)} missing` : null,
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(" · ") : null;
}
