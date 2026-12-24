/**
 * The albums a Review filter lists. Kept between renders: the page renders far
 * more often than the list changes, and the list can name thousands of albums.
 */
import { useMemo } from "react";

import { matchingAlbums } from "@/lib/reviewScope";
import type { ReviewSnapshot } from "@/lib/reviewSnapshot";
import type { ResearchFilter } from "@/lib/types";

const NONE: string[] = [];

/** `filter` is null where no album is offered; a new object of the same values
 *  is the same filter. */
export function useMatchingAlbums(snapshot: ReviewSnapshot | undefined, filter: ResearchFilter | null): string[] {
  const { kind, check, album } = filter ?? {};
  return useMemo(
    () => (snapshot && kind ? matchingAlbums(snapshot.albums, snapshot.groups, { kind, check, album }) : NONE),
    [snapshot, kind, check, album],
  );
}
