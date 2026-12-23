/**
 * useScanStream: the Library page's album list and the scan it shows.
 *
 *   1. Fetch the persistent snapshot from /api/albums (instant, no scan).
 *   2. While a scan is known to run (lib/scanActivity.ts), read
 *      /api/scan/follow and merge its events into the list (cached entries
 *      echo, fresh ones come through, done ends it), passing each event to
 *      the scan record as the stream's owner.
 *
 * Mounting starts nothing; scans are started by lib/scanSession.ts.
 *
 * A scan ends in exactly one of `done` (saved), `cancelled` (the user
 * stopped it) or `aborted` (the backend refused to save), or `error`. Only
 * `done` saved anything; otherwise the list is reloaded from the snapshot
 * (albums the stream showed but the database never stored drop out). What
 * happened is said once, by components/ScanStatus.tsx. A dropped connection
 * is `lost`: the server is asked, nothing is started.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";

import { listAlbums } from "@/lib/api";
import { openScanStream } from "@/lib/sse";
import {
  attachScanOwner,
  cancelRunningScan,
  getScanActivity,
  isScanActive,
  noteScanEvent,
  noteScanNotRunning,
  useScanActivity,
} from "@/lib/scanActivity";
import { checkScanStatus, noteContactKept, noteContactLost } from "@/hooks/useScanFollower";
import { noteStreamLive, noteStreamLost } from "@/lib/streamHealth";
import { useAlbumsSnapshot } from "@/hooks/useAlbumsSnapshot";
import { folderLastChosenAt } from "@/hooks/useLibraryConfig";
import type { Album } from "@/lib/types";

export interface ScanState {
  status:
    | "idle"
    | "loading-cache"
    | "scanning"
    | "cancelling"
    | "done"
    | "cancelled"
    | "aborted"
    | "error"
    | "lost";
  /** The scan stream is open: a scan runs (or is about to), so Cancel
   *  has something to stop. */
  canCancel: boolean;
  total: number;
  scanned: number;
  freshCount: number;
  markedMissingCount: number;
  message: string | null;       // last status / error
  scannedAt: string | null;     // ISO timestamp from "done"
}

export interface UseScanStreamResult {
  albums: Album[];
  scan: ScanState;
  libraryDir: string | null;
  /** Ask the running scan to stop (`POST /api/scan/cancel`). */
  cancel: () => Promise<void>;
  /** The list holds what the server listed for this folder; false while it
   *  loads and after it could not be loaded (an empty list then says nothing
   *  about the folder). */
  loaded: boolean;
  /** Counts the times the list was replaced by a newer ["albums-snapshot"]
   *  fetch (see the sync effect); Library drops its apply overrides then. */
  snapshotSyncs: number;
}

/** A scan is in progress (Rescan is disabled). */
export function isScanBusy(status: ScanState["status"]): boolean {
  return status === "scanning" || status === "loading-cache" || status === "cancelling";
}

/**
 * Sort key for the "by Artist" library order. Compilations always cluster
 * under "Various Artists" regardless of what their album_artist tag says.
 * Empty/unknown sinks to the bottom under "~unknown".
 *
 * Prefers the Vorbis sort variant (`album_artist_sort`) over the display
 * tag, so "The Beatles" sorts under "B" via "Beatles, The" and Ray
 * Conniff variants ("Ray Conniff & His Orchestra", etc.) all cluster
 * together under "Conniff, Ray" — same convention Plex / Roon / Foobar
 * use. Falls back through display fields when no sort tag is set.
 */
function sortArtistKey(a: Album): string {
  if (a.is_compilation) return "various artists";
  const v = (
    a.album_artist_sort
    || a.artist_sort
    || a.album_artist
    || a.artist
    || ""
  ).trim().toLowerCase();
  return v || "~unknown";
}

export function useScanStream(opts: {
  enabled: boolean;
  /** The configured folder: a change of it loads that folder's list. */
  folder?: string | null;
}): UseScanStreamResult {
  const { enabled, folder = null } = opts;
  // Coming back to the Library: draw the list already read, at once, rather
  // than an empty one while it is read again.
  const qc = useQueryClient();
  const [seed] = useState(() => {
    const held = qc.getQueryState<Album[]>(["albums-snapshot"]);
    return enabled && held?.data?.length && held.dataUpdatedAt > folderLastChosenAt()
      ? { folder, albums: held.data, at: held.dataUpdatedAt }
      : null;
  });
  const [albumsById, setAlbumsById] = useState<Map<string, Album>>(
    () => new Map(seed?.albums.map((a) => [a.id, a])),
  );
  const [libraryDir, setLibraryDir] = useState<string | null>(seed ? folder : null);
  const [scannedAt, setScannedAt] = useState<string | null>(null);
  // The snapshot's own state; `loaded` counts the loads that succeeded.
  const [load, setLoad] = useState<{ state: "idle" | "loading" | "ready" | "error"; error: string | null }>({
    state: "idle",
    error: null,
  });
  const record = useScanActivity();
  const active = isScanActive(record.phase);
  // When each row in the list was last put there by the cached load or the
  // scan stream, so a snapshot can tell which rows it is newer than.
  const rowStamps = useRef<Map<string, number>>(new Map(seed?.albums.map((a) => [a.id, seed.at])));
  // The `endedAt` of the last scan end the list already reflects.
  const shownEnd = useRef<number | null>(null);

  // Sorted view derived once per render.
  // Sort key MUST mirror the artist string the tile/row renders. Otherwise
  // compilations sort by whatever happens to be in their album_artist tag
  // (often the series name like "Time Life Music" or a blank) and end up
  // sprinkled through the alphabet while displaying "Various Artists".
  // We make compilations cluster at "V" together, matching what the user sees.
  const albums = useMemo(() => {
    const out = Array.from(albumsById.values());
    out.sort((a, b) => {
      const aa = sortArtistKey(a);
      const ba = sortArtistKey(b);
      if (aa !== ba) return aa < ba ? -1 : 1;
      const ay = a.year || "";
      const by_ = b.year || "";
      if (ay !== by_) return ay < by_ ? -1 : 1;
      const at = (a.title || "").toLowerCase();
      const bt = (b.title || "").toLowerCase();
      return at < bt ? -1 : at > bt ? 1 : 0;
    });
    return out;
  }, [albumsById]);

  const replaceRows = useCallback((albums: Album[]) => {
    const map = new Map<string, Album>();
    const now = Date.now();
    rowStamps.current = new Map();
    for (const a of albums) {
      map.set(a.id, a);
      rowStamps.current.set(a.id, now);
    }
    setAlbumsById(map);
  }, []);

  // The cached snapshot first, so the list populates at once.
  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;
    setLoad({ state: "loading", error: null });
    if (!seed || seed.folder !== folder) {
      replaceRows([]);
      setScannedAt(null);
    }
    (async () => {
      try {
        const cached = await listAlbums();
        if (cancelled) return;
        replaceRows(cached.albums);
        setLibraryDir(cached.library_dir);
        setScannedAt(cached.scanned_at || null);
        shownEnd.current = getScanActivity().endedAt;
        setLoad({ state: "ready", error: null });
        if (getScanActivity().phase === "lost") void checkScanStatus();
      } catch (err) {
        if (cancelled) return;
        const e = err as Error & { status?: number };
        if (e.status === 409) {
          // No library configured yet: the caller shows the empty state.
          setLibraryDir(null);
          setLoad({ state: "idle", error: null });
          return;
        }
        setLoad({ state: "error", error: e.message });
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [enabled, folder, replaceRows, seed]);

  // A scan ended: show what the database holds.
  const reloadFromCache = useCallback(async () => {
    try {
      const cached = await listAlbums();
      replaceRows(cached.albums);
      setScannedAt(cached.scanned_at || null);
    } catch {
      /* keep the streamed list; the next snapshot sync replaces it */
    }
  }, [replaceRows]);

  // Read the running scan, as its owner.
  const ready = load.state === "ready";
  useEffect(() => {
    if (!enabled || !ready || !active) return;
    let closed = false;
    const detach = attachScanOwner();
    const handle = openScanStream(
      "/api/scan/follow",
      (ev) => {
        if (closed) return;
        const lost = ev.type === "error" && ev.lost === true;
        noteStreamLive("scan");
        if (lost) noteStreamLost("scan");
        noteScanEvent(ev);
        if (ev.type === "done" || ev.type === "cancelled" || ev.type === "aborted" || ev.type === "error") {
          if (!lost) noteContactKept();
          shownEnd.current = getScanActivity().endedAt;
          detach();
        }
        switch (ev.type) {
          case "album":
            rowStamps.current.set(ev.album.id, Date.now());
            setAlbumsById((prev) => {
              const next = new Map(prev);
              next.set(ev.album.id, ev.album);
              return next;
            });
            break;

          case "adopted":
            // The album is listed under its new id already (its `album`
            // event); without this the old id's tile would show twice until
            // the next snapshot sync.
            rowStamps.current.delete(ev.old_id);
            setAlbumsById((prev) => {
              if (!prev.has(ev.old_id)) return prev;
              const next = new Map(prev);
              next.delete(ev.old_id);
              return next;
            });
            break;

          // Nothing was saved; the status region says which and why.
          case "cancelled":
          case "aborted":
            void reloadFromCache();
            break;

          case "done":
            setScannedAt(ev.scanned_at);
            break;

          // A scan that failed saved nothing either; a lost connection says
          // nothing about it, so the list stays until the server answers.
          case "error":
            if (lost) noteContactLost();
            else void reloadFromCache();
            break;
        }
      },
      () => {
        detach();
        noteScanNotRunning();
      },
    );
    return () => {
      closed = true;
      handle.close();
      detach();
    };
  }, [enabled, ready, active, reloadFromCache]);

  // An end this hook did not read (another reader had the stream, or the
  // server's answer after a loss): take what was saved.
  useEffect(() => {
    if (!ready || active || record.endedAt === null || record.endedAt === shownEnd.current) return;
    shownEnd.current = record.endedAt;
    void reloadFromCache();
  }, [ready, active, record.endedAt, reloadFromCache]);

  const seeded = !!seed && seed.folder === folder;
  const status: ScanState["status"] =
    load.state === "idle"
      ? "idle"
      : load.state === "loading" && !seeded
        ? "loading-cache"
        : load.state === "error"
          ? "error"
          : record.phase === "starting" || record.phase === "running"
            ? "scanning"
            : record.phase === "idle"
              ? "done" // settled: the list is what was saved
              : record.phase;

  const scan: ScanState = {
    status,
    canCancel: active,
    total: record.total,
    scanned: record.scanned,
    freshCount: record.fresh,
    markedMissingCount: record.markedMissing,
    message: load.error ?? record.message,
    scannedAt,
  };

  const cancel = useCallback(async () => {
    try {
      if ((await cancelRunningScan()) === "too_late") {
        toast("The scan is already saving its result", {
          description: "It will finish in a moment.",
        });
      }
    } catch (err) {
      toast.error((err as Error).message || "Couldn't cancel the scan");
    }
  }, []);

  // Follow the bus while no scan runs (public issue: an uploaded cover
  // did not appear until Library was reopened). useLibraryEventsStream
  // invalidates ["albums-snapshot"] on every album change; this list is
  // local state, so without this it kept the old rows. Only a snapshot
  // fetched AFTER this list last settled is taken: an older cached one
  // (from before the scan that just finished) must not replace newer rows.
  //
  // Settled is about the list, not the outcome: the record keeps a failed or
  // lost scan for the session, and the list must go on following the bus.
  const snapshot = useAlbumsSnapshot();
  const loaded = ready || (seeded && load.state !== "idle");
  const settled = loaded && load.state !== "error" && !active;
  const settledAt = useRef(0);
  const [snapshotSyncs, setSnapshotSyncs] = useState(0);
  useEffect(() => {
    if (settled) settledAt.current = Date.now();
  }, [settled, scan.status, scan.scannedAt]);
  useEffect(() => {
    if (!enabled || !settled) return;
    if (!snapshot.data || snapshot.isFetching) return;
    if (snapshot.dataUpdatedAt <= settledAt.current) return;
    settledAt.current = snapshot.dataUpdatedAt;
    const map = new Map<string, Album>();
    for (const a of snapshot.data) map.set(a.id, a);
    setAlbumsById(map);
    setSnapshotSyncs((n) => n + 1);
  }, [enabled, settled, scan.status, snapshot.data, snapshot.dataUpdatedAt, snapshot.isFetching]);

  // While a scan runs the list is not replaced: it holds rows the scan read
  // that the database does not have yet. But an album changed meanwhile (a
  // cover uploaded, tags applied) is saved to the database at once, so a row
  // whose snapshot was fetched after the list last got that row is taken
  // from the snapshot. Rows only the stream knows stay; none are added.
  const mergedAt = useRef(0);
  useEffect(() => {
    if (!enabled || !isScanBusy(scan.status)) return;
    if (!snapshot.data || snapshot.isFetching) return;
    if (snapshot.dataUpdatedAt <= mergedAt.current) return;
    mergedAt.current = snapshot.dataUpdatedAt;
    const at = snapshot.dataUpdatedAt;
    const newer = snapshot.data.filter((a) => at > (rowStamps.current.get(a.id) ?? Infinity));
    if (newer.length === 0) return;
    setAlbumsById((prev) => {
      const next = new Map(prev);
      for (const a of newer) {
        if (next.has(a.id)) next.set(a.id, a);
        rowStamps.current.set(a.id, at);
      }
      return next;
    });
  }, [enabled, scan.status, snapshot.data, snapshot.dataUpdatedAt, snapshot.isFetching]);

  return { albums, scan, libraryDir, cancel, loaded, snapshotSyncs };
}
