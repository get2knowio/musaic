/**
 * The deterministic resolver's answer for one album, in two halves (spec
 * 009): what is already held, read when the album is opened, and the lookup,
 * which searches MusicBrainz (and may fingerprint), stores the match, and so
 * runs only when the collector asks for it.
 */
import { useCallback, useEffect } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { getAlbumResolution, getStoredResolution } from "@/lib/api";
import type { Album, AlbumResolution } from "@/lib/types";

export const ALBUM_RESOLUTION_KEY = (id: string) => ["album-resolution", id] as const;
export const ALBUM_LOOKUP_KEY = (id: string) => ["album-lookup", id] as const;

export function useStoredResolution(albumId: string) {
  return useQuery<AlbumResolution | null>({
    queryKey: ALBUM_RESOLUTION_KEY(albumId),
    queryFn: () => getStoredResolution(albumId),
    // useLibraryEventsStream invalidates this key on every event that can
    // change what the resolver holds.
    staleTime: Infinity,
    retry: false,
  });
}

/** What the album record said when the lookup was asked for; `mbid` becomes
 *  the lookup's own match once the album has it. */
interface Seen {
  dir_mtime: number;
  path: string;
  missing: boolean;
  mbid: string | null;
}

interface LookupRecord {
  answer: AlbumResolution;
  forced: boolean;
  seen: Seen;
}

const seenOf = (album: Album): Seen => ({
  dir_mtime: album.dir_mtime,
  path: album.path,
  missing: !!album.missing_since,
  mbid: album.mb_release_group_mbid ?? null,
});

/** A tag write, a cover change, a rename or a cleared match ends it; the
 *  lookup's own match does not. */
function stillCurrent({ seen, answer }: LookupRecord, album: Album): boolean {
  const now = seenOf(album);
  return (
    now.dir_mtime === seen.dir_mtime &&
    now.path === seen.path &&
    now.missing === seen.missing &&
    (now.mbid === seen.mbid || (now.mbid !== null && now.mbid === answer.anchor?.value))
  );
}

export function useAlbumLookup(album: Album) {
  const qc = useQueryClient();
  // Not under ["album-resolution", id], and so not in the event stream's
  // invalidation map: the lookup's own AlbumMbAnchorSet would discard its
  // answer, and no event may start a lookup. `gcTime: Infinity` keeps the
  // answer for the session, past the panel closing.
  const query = useQuery<LookupRecord>({
    queryKey: ALBUM_LOOKUP_KEY(album.id),
    enabled: false,
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
  });

  const lookup = useCallback(
    ({ force = false }: { force?: boolean } = {}) => {
      const queryKey = ALBUM_LOOKUP_KEY(album.id);
      // One request per activation; a second one while it runs sends none.
      if (qc.getQueryState(queryKey)?.fetchStatus === "fetching") return;
      const seen = seenOf(album);
      void qc
        .fetchQuery<LookupRecord>({
          queryKey,
          queryFn: async () => ({
            answer: await getAlbumResolution(album.id, { force }),
            forced: force,
            seen,
          }),
          staleTime: 0,
          gcTime: Infinity,
          retry: false,
        })
        // Read back from the query's error state.
        .catch(() => {});
    },
    [qc, album],
  );

  // The album has the match this lookup found: from here on, an album without
  // it is one whose match was rejected, not one still as it was before.
  const held = query.data;
  const saved = album.mb_release_group_mbid ?? null;
  useEffect(() => {
    if (!held || saved === null || saved !== held.answer.anchor?.value || held.seen.mbid === saved) return;
    qc.setQueryData<LookupRecord>(ALBUM_LOOKUP_KEY(album.id), { ...held, seen: { ...held.seen, mbid: saved } });
  }, [qc, album.id, held, saved]);

  const record = query.data && stillCurrent(query.data, album) ? query.data : null;
  const isRunning = query.fetchStatus === "fetching";
  return {
    lookup,
    answer: record?.answer ?? null,
    forced: record?.forced ?? false,
    isRunning,
    error: !isRunning && query.isError ? (query.error as Error) : null,
  };
}
