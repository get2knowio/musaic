/**
 * Cover addresses that failed to load, so a row drawn again after scrolling
 * shows the placeholder. By address, not by album: a replaced cover has a new
 * address and is tried again. Only failures are held, never a cover.
 */
import { useCallback, useState } from "react";

export function useFailedCovers(): [ReadonlySet<string>, (address: string) => void] {
  const [failed, setFailed] = useState<ReadonlySet<string>>(() => new Set());
  const note = useCallback((address: string) => {
    setFailed((before) => (before.has(address) ? before : new Set(before).add(address)));
  }, []);
  return [failed, note];
}
