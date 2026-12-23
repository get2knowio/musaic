import { useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Disc3, FolderX, RotateCcw, TriangleAlert } from "lucide-react";
import { useLocation, useNavigate, useParams, useSearchParams } from "react-router-dom";

import FilterBar from "@/components/FilterBar";
import ScanStatus, { useScanStatus } from "@/components/ScanStatus";
import TileGrid from "@/components/TileGrid";
import AlbumList from "@/components/AlbumList";
import AlbumPanel from "@/components/DetailSheet";
import {
  findAlbumTile,
  focusAlbumListOrMain,
  focusAlbumTileOrMain,
  focusMain,
} from "@/components/DetailSheet/panelFocus";
import { panelFillsRow } from "@/components/DetailSheet/layout";
import { albumOpenedFrom, isRememberedLibraryUrl } from "@/hooks/useRememberedLibraryUrl";
import { useChecks } from "@/hooks/useChecks";
import { reviewViewName } from "@/lib/reviewLinks";
import {
  allAlbumsUrl,
  clearFilterUrl,
  clearSearchUrl,
  collectionName,
  withoutFinding,
} from "@/lib/libraryLinks";
import LibraryPathForm from "@/components/LibraryPathForm";
import { hasNativeFolderPicker, libraryPathHelp } from "@/lib/desktop";
import { useLibraryConfig } from "@/hooks/useLibraryConfig";
import { useElementWidth } from "@/hooks/useElementWidth";
import { usePageTitle } from "@/hooks/usePageTitle";
import { toast } from "sonner";
import { useScanStream } from "@/hooks/useScanStream";
import { scanReturnedFolder } from "@/lib/scanSession";
import { useDelegatedWork } from "@/hooks/useDelegatedWork";
import { useJobs, useActiveJobAlbumMap } from "@/hooks/useJobs";
import {
  applyFilter,
  buildNeedsAttentionSet,
  isValidFilterKey,
  type FilterKey,
} from "@/lib/filters";
import { parseSort, sortAlbums } from "@/lib/albumSort";
import type { Album } from "@/lib/types";

/** The grid keeps at least this much width beside the album panel. */
const GRID_MIN_WIDTH = 320;

/**
 * Library page — initial scan + tile grid, and the album panel docked beside
 * the grid when the URL is /library/:albumId.
 *
 * Reads the current search query from the URL (`?q=…`) so the Titlebar's
 * search input can drive filtering without a shared context. Filtering is
 * client-side over the current album list.
 */
export default function LibraryPage() {
  usePageTitle("Library");
  const config = useLibraryConfig();
  const enabled = config.data?.exists === true;
  const { albums: scannedAlbums, scan, libraryDir, loaded, snapshotSyncs } = useScanStream({
    enabled,
    folder: config.data?.library_dir,
  });
  const scanShown = useScanStatus({
    // Not a count while the list is unread, also when reading it failed.
    albumCount: loaded ? scannedAlbums.length : null,
    scannedAt: scan.scannedAt,
    folder: config.data?.library_dir ?? "",
  });

  // Local overrides from apply flow — when the sheet emits an updated album,
  // we splice it into the scanned list so the tile reflects the change without
  // a full re-render. Keyed by album id.
  const [overrides, setOverrides] = useState<Map<string, Album>>(() => new Map());

  const albums = useMemo(() => {
    if (overrides.size === 0) return scannedAlbums;
    return scannedAlbums.map((a) => overrides.get(a.id) ?? a);
  }, [scannedAlbums, overrides]);

  // A newer server snapshot replaced the list: it already holds whatever
  // an override carried, and an override kept longer would mask later
  // changes (apply, then a cover upload).
  useEffect(() => {
    if (snapshotSyncs > 0) setOverrides((prev) => (prev.size === 0 ? prev : new Map()));
  }, [snapshotSyncs]);

  const onAlbumUpdated = useCallback((updated: Album) => {
    setOverrides((prev) => {
      const next = new Map(prev);
      next.set(updated.id, updated);
      return next;
    });
  }, []);

  const [params] = useSearchParams();
  const query = (params.get("q") ?? "").trim().toLowerCase();
  const filterKey: FilterKey | null = isValidFilterKey(params.get("filter"))
    ? (params.get("filter") as FilterKey)
    : null;
  const view: "tiles" | "list" = params.get("view") === "list" ? "list" : "tiles";
  // A link to one finding opens the album's panel at it.
  const findingId = Number(params.get("finding")) || null;

  // Albums needing attention (for the "Jobs to review" filter) — derived from
  // the live jobs cache.
  const { data: jobs = [] } = useJobs();
  // Requests of a Fix all batch have no job card: they come from the
  // delegated work list (kept fresh by the `work` event family).
  const { data: work } = useDelegatedWork();
  const needsAttention = useMemo(
    () => buildNeedsAttentionSet(jobs, Array.isArray(work) ? work : []),
    [jobs, work],
  );
  // album_id → active research request (queued|running|completed-not-acted-on). Drives
  // the per-tile / per-row status overlay so the user can see at a glance
  // which albums already have a job queued and avoid double-queuing.
  const activeJobsMap = useActiveJobAlbumMap();

  // Apply filter chip first, then text search, then sort. Sort runs
  // last so it operates on the smallest list.
  const sortKey = parseSort(params.get("sort"));
  const inCollection = useMemo(
    () => applyFilter(albums, filterKey, needsAttention),
    [albums, filterKey, needsAttention],
  );
  const filtered = useMemo(
    () => sortAlbums(filterAlbums(inCollection, query), sortKey),
    [inCollection, query, sortKey],
  );

  // Skeletons during a fresh scan: how many slots we expect that haven't arrived.
  const skeletonCount =
    scan.status === "scanning" && scan.total > 0
      ? Math.max(0, scan.total - albums.length)
      : 0;

  // ---- Album panel ------------------------------------------------------

  const { albumId } = useParams<{ albumId: string }>();
  const navigate = useNavigate();
  const location = useLocation();
  const openAlbum = albumId ? albums.find((a) => a.id === albumId) : undefined;
  // Effects key on the id, not the object: the album list is rebuilt on
  // every scan / snapshot update.
  const openId = openAlbum?.id;
  const panelRef = useRef<HTMLElement>(null);
  const gridRef = useRef<HTMLDivElement>(null);
  const [rowRef, rowWidth] = useElementWidth<HTMLDivElement>();
  // Too narrow for grid and panel side by side: the panel covers the row
  // and the grid stays mounted (scroll position, state) but inert.
  const panelCoversGrid = !!openId && panelFillsRow(rowWidth, GRID_MIN_WIDTH);

  // Close: back to the page the album was opened from (a Review list,
  // Settings, …), which says so ("Back to Track gaps"), else to the library
  // with the same filters (a direct album link). Focus goes to the album's
  // tile, or to <main> when leaving the page or the tile is filtered out.
  const openedFrom = albumId ? albumOpenedFrom(location.key) : null;
  const isDetour = useCallback(
    () => !!albumId && albumOpenedFrom(location.key) !== null,
    [albumId, location.key],
  );
  const { data: checks = [] } = useChecks();
  const returnLabel = openedFrom
    ? `Back to ${originName(openedFrom, (id) => checks.find((c) => c.meta.id === id)?.meta.label ?? id)}`
    : undefined;
  const closePanel = useCallback(() => {
    if (!albumId) return;
    if (albumOpenedFrom(location.key)) {
      focusMain();
      navigate(-1);
    } else {
      // The grid may be inert under a full-width panel; inert elements
      // cannot take focus, so lift it now rather than after the re-render.
      gridRef.current?.removeAttribute("inert");
      focusAlbumTileOrMain(albumId);
      navigate(`/library${withoutFinding(location.search)}`);
    }
  }, [albumId, location.key, location.search, navigate]);

  // The removed album's tile stays until the list is read again, so focus
  // goes to the list, not the tile. After a tick: until the confirmation
  // dialog is gone it takes focus back.
  const focusListNext = useRef(false);
  const closeRemoved = useCallback(() => {
    if (albumOpenedFrom(location.key)) {
      focusMain();
      navigate(-1);
    } else {
      focusListNext.current = true;
      navigate(`/library${withoutFinding(location.search)}`);
    }
  }, [location.key, location.search, navigate]);
  useEffect(() => {
    if (albumId || !focusListNext.current) return;
    focusListNext.current = false;
    gridRef.current?.removeAttribute("inert");
    setTimeout(focusAlbumListOrMain, 0);
  }, [albumId]);

  // The panel went away some other way (browser Back) while it held focus:
  // the focus fell to <body>; put it on the album's tile instead.
  const lastOpenId = useRef<string | undefined>(undefined);
  useEffect(() => {
    const previous = lastOpenId.current;
    lastOpenId.current = openId;
    if (previous && !openId && (!document.activeElement || document.activeElement === document.body)) {
      focusAlbumTileOrMain(previous);
    }
  }, [openId]);

  // Keep the open album's tile in view: on deep-link opens, when the grid
  // reflows narrower as the panel appears, and when the grid comes back from
  // under a full-width panel. Not while covered: the grid keeps its scroll.
  // Nor on the way back to the Library with an album open: the list's own
  // position is restored then, which may be away from that album.
  const openTileListed = !!openId && filtered.some((a) => a.id === openId);
  const [returnedTo] = useState(() =>
    albumId && isRememberedLibraryUrl(location.pathname + location.search) ? albumId : null,
  );
  const keepScrollFor = useRef(returnedTo);
  useEffect(() => {
    if (!openId || !openTileListed || panelCoversGrid) return;
    const raf = requestAnimationFrame(() => {
      const keep = keepScrollFor.current === openId;
      keepScrollFor.current = null;
      if (keep) return;
      findAlbumTile(openId, gridRef.current ?? document)?.scrollIntoView?.({ block: "nearest" });
    });
    return () => cancelAnimationFrame(raf);
  }, [openId, openTileListed, panelCoversGrid]);

  // F6 moves focus between the grid and the panel (nothing to move to while
  // the panel covers the grid).
  useEffect(() => {
    if (!openId || panelCoversGrid) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "F6") return;
      const panel = panelRef.current;
      const grid = gridRef.current;
      if (!panel || !grid) return;
      const active = document.activeElement;
      // A modal dialog owns focus while it is open.
      if (active?.closest('[role="dialog"], [role="alertdialog"]')) return;
      e.preventDefault();
      if (active && panel.contains(active)) {
        const target =
          findAlbumTile(openId, grid) ??
          grid.querySelector<HTMLElement>("[data-album-id]") ??
          grid;
        target.focus();
      } else {
        panel.querySelector<HTMLElement>("[data-panel-heading]")?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [openId, panelCoversGrid]);

  // A folder was saved here: focus goes to the list it brings.
  const [focusList, setFocusList] = useState(false);
  const onFolderSaved = useCallback(() => setFocusList(true), []);
  useEffect(() => {
    if (!focusList || !gridRef.current) return;
    gridRef.current.focus();
    setFocusList(false);
  }, [focusList, config.data]);

  // "Check again" on an unreachable folder.
  const checkFolderAgain = async () => {
    const { data } = await config.refetch();
    if (!data) return;
    const r = await scanReturnedFolder(data);
    if (r?.outcome === "refused") toast.error("Couldn't start the scan", { description: r.reason });
  };

  // ---- Empty / loading shells -------------------------------------------

  if (config.isLoading) {
    return (
      <>
        <FilterBar totalCount={0} libraryDir={null} scannedAt={null} />
        <div className="flex-1 grid place-items-center text-fg-3 text-sm">
          Loading…
        </div>
      </>
    );
  }

  // Three different answers, three different offers: the settings could
  // not be read (retry; nothing is known about the library), no folder is
  // set (setup), or the folder set is not there (recovery: reconnect the
  // drive and try again, or choose another folder). A failed refresh with
  // a last-known answer keeps using that answer.
  if (!config.data) {
    return (
      <LibraryConfigUnavailable
        detail={config.error instanceof Error ? config.error.message : null}
        retrying={config.isFetching}
        onRetry={() => void config.refetch()}
      />
    );
  }

  if (!config.data.library_dir) {
    return <NoLibraryConfigured onSaved={onFolderSaved} />;
  }

  if (!config.data.exists) {
    return (
      <LibraryFolderUnreachable
        dir={config.data.library_dir}
        retrying={config.isFetching}
        onRetry={() => void checkFolderAgain()}
        onSaved={onFolderSaved}
      />
    );
  }

  // ---- Main view --------------------------------------------------------

  return (
    <>
      <FilterBar
        totalCount={albums.length}
        collectionCount={inCollection.length}
        shownCount={query ? filtered.length : undefined}
        libraryDir={libraryDir}
        scannedAt={scan.scannedAt}
        activeFilterLabel={filterKey ? collectionName(filterKey) : undefined}
      />
      {/* Above the list, outside what an album panel makes inert. */}
      <ScanStatus shown={scanShown} onRefused={() => void config.refetch()} />
      <div ref={rowRef} className="relative flex-1 min-h-0 flex">
        <ScrollPersistedArea
          ref={gridRef}
          inert={panelCoversGrid}
          storageKey={`mm.library.scroll.${view}`}
          complete={loaded && !scan.canCancel}
          isDetour={isDetour}
        >
          {scanShown.kind === "verified-empty" ? (
            <EmptyLibrary dir={libraryDir ?? config.data.library_dir} onSaved={onFolderSaved} />
          ) : filtered.length === 0 && (query || filterKey) ? (
            <EmptyFilter
              query={query}
              filterKey={filterKey}
              here={location.pathname + location.search}
            />
          ) : view === "list" ? (
            <AlbumList
              albums={filtered}
              skeletonCount={query || filterKey ? 0 : skeletonCount}
              activeJobs={activeJobsMap}
            />
          ) : (
            <TileGrid
              albums={filtered}
              skeletonCount={query || filterKey ? 0 : skeletonCount}
              activeJobs={activeJobsMap}
            />
          )}
        </ScrollPersistedArea>
        {openAlbum && (
          <AlbumPanel
            ref={panelRef}
            album={openAlbum}
            focusFindingId={findingId}
            onClose={closePanel}
            onRemoved={closeRemoved}
            returnLabel={returnLabel}
            onAlbumUpdated={onAlbumUpdated}
            lastScanned={scan.scannedAt}
            availableWidth={rowWidth}
            listMinWidth={GRID_MIN_WIDTH}
          />
        )}
      </div>
    </>
  );
}

// ---------- empty / placeholder views ----------

/**
 * The path entry sits here instead of a link to Settings. In the desktop
 * window the native picker is the one primary action (choosing saves and
 * starts the scan; there is no Save step), with a typed path a link away;
 * in a browser the text field is the way in. A saved, existing directory
 * flips the config query and this page renders the grid; the form starts
 * the scan (lib/scanSession.ts).
 */
function NoLibraryConfigured({ onSaved }: { onSaved: () => void }) {
  const native = hasNativeFolderPicker();
  return (
    <LibraryShell icon={<Disc3 className="w-9 h-9" />} title="Where's your music?">
      <p className="text-md text-fg-3 leading-relaxed">
        Each album is a folder of FLAC files, anywhere inside the folder you choose.
      </p>
      <p className="text-sm text-fg-3 mt-2 leading-relaxed">
        Scanning only reads your files. It never changes, moves or deletes them.
      </p>
      <div className="flex flex-wrap items-center justify-center gap-2 mt-5">
        <LibraryPathForm
          initial=""
          inputClassName="w-80 max-w-full"
          pickerLabel="Choose music folder…"
          manual={native ? "on-request" : "shown"}
          onSaved={onSaved}
        />
      </div>
      {!native && <p className="text-xs text-fg-4 mt-2">{libraryPathHelp()}</p>}
    </LibraryShell>
  );
}

/** A folder is configured but is not there now: most often a drive that
 *  is not connected. Nothing in the library is touched; once the folder is
 *  back, Check again shows it and scans it if nothing has been scanned. Reconnecting is the lead; choosing another
 *  folder is a separate, secondary action (Change folder…). */
function LibraryFolderUnreachable({
  dir,
  retrying,
  onRetry,
  onSaved,
}: {
  dir: string;
  retrying: boolean;
  onRetry: () => void;
  onSaved: () => void;
}) {
  return (
    <LibraryShell icon={<FolderX className="w-9 h-9" />} title="Can't reach your music folder">
      <p className="text-md text-fg-3 leading-relaxed">
        Last used folder:{" "}
        <code className="mono text-fg-2 break-all">{dir}</code>
      </p>
      <p className="text-sm text-fg-3 mt-2 leading-relaxed">
        If it is on an external or network drive, connect the drive and check again. Your albums, tags and
        findings are kept while the folder is away.
      </p>
      <div className="mt-5">
        <RetryButton retrying={retrying} onRetry={onRetry} label="Check again" />
      </div>
      <p className="text-sm text-fg-3 mt-6 mb-2">The library has moved for good?</p>
      <div className="flex flex-wrap items-center justify-center gap-2">
        <LibraryPathForm
          initial={dir}
          inputClassName="w-80 max-w-full"
          onSaved={onSaved}
          pickerLabel="Change folder…"
          pickerEmphasis="secondary"
          manual="on-request"
          manualLabel={hasNativeFolderPicker() ? "Enter a path manually" : "Change folder…"}
        />
      </div>
    </LibraryShell>
  );
}

/** The library settings could not be read: nothing is known about the
 *  library, so neither setup nor recovery is offered. */
function LibraryConfigUnavailable({
  detail,
  retrying,
  onRetry,
}: {
  detail: string | null;
  retrying: boolean;
  onRetry: () => void;
}) {
  return (
    <LibraryShell icon={<TriangleAlert className="w-9 h-9" />} title="Couldn't load the library settings">
      <p className="text-md text-fg-3 leading-relaxed">
        Musaic couldn't read which folder holds your library. Nothing has been changed.
      </p>
      {detail && <p className="text-xs text-fg-4 mt-2 mono break-all">{detail}</p>}
      <div className="mt-5">
        <RetryButton retrying={retrying} onRetry={onRetry} label="Retry" />
      </div>
    </LibraryShell>
  );
}

function RetryButton({ retrying, onRetry, label }: { retrying: boolean; onRetry: () => void; label: string }) {
  return (
    <button
      type="button"
      onClick={onRetry}
      disabled={retrying}
      className="h-8 px-3 rounded bg-accent text-accent-fg text-sm font-medium hover:opacity-90 transition disabled:opacity-60 inline-flex items-center gap-1.5"
    >
      <RotateCcw className="w-3.5 h-3.5" />
      {retrying ? "Checking…" : label}
    </button>
  );
}

function LibraryShell({
  icon,
  title,
  children,
}: {
  icon: React.ReactNode;
  title: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex-1 grid place-items-center px-8 py-16 overflow-auto">
      <div className="max-w-lg text-center">
        <div className="w-20 h-20 rounded-full bg-bg-2 mx-auto mb-5 grid place-items-center text-fg-3">
          {icon}
        </div>
        <h2 className="text-xl font-semibold mb-2">{title}</h2>
        {children}
      </div>
    </div>
  );
}

/** The folder is there and the scan finished, but found no album: offer
 *  another folder right here (the picker in the desktop window, the path
 *  field in a browser). */
function EmptyLibrary({ dir, onSaved }: { dir: string | null; onSaved: () => void }) {
  const native = hasNativeFolderPicker();
  return (
    <div className="grid place-items-center h-full text-center px-8 py-16">
      <div className="max-w-md">
        <h3 className="text-lg font-semibold mb-2">No FLAC albums in this folder</h3>
        <p className="text-sm text-fg-3 leading-relaxed">
          {dir ? (
            <>
              Musaic read <code className="mono text-fg-2 break-all">{dir}</code> and found no
              folders with FLAC files.
            </>
          ) : (
            "Musaic found no folders with FLAC files in the library folder."
          )}{" "}
          Each album should be a folder of .flac files somewhere inside it.
        </p>
        <div className="flex flex-wrap items-center justify-center gap-2 mt-5">
          <LibraryPathForm
            initial={dir ?? ""}
            inputClassName="w-80 max-w-full"
            onSaved={onSaved}
            pickerLabel="Choose another folder…"
            manual="on-request"
            manualLabel={native ? "Enter a path manually" : "Choose another folder…"}
          />
        </div>
      </div>
    </div>
  );
}

/**
 * Nothing in this collection, or nothing matching the search: name what
 * narrowed the list and offer the way out of each (Clear search, Clear
 * filter), plus Show all albums, the full reset. Sort and view are kept.
 */
function EmptyFilter({ query, filterKey, here }: { query: string; filterKey: FilterKey | null; here: string }) {
  const navigate = useNavigate();
  const name = filterKey ? collectionName(filterKey) : null;
  const title =
    query && name
      ? `Nothing in ${name} matches "${query}"`
      : name
        ? `No albums in ${name}`
        : `No albums match "${query}"`;
  // The open album (if any) stays open while only the search or the filter
  // changes; Show all albums closes it too.
  const go = (url: string) => navigate(url, { replace: true });
  return (
    <div className="grid place-items-center h-full text-center px-8 py-12">
      <div className="max-w-md">
        <h3 className="text-md font-medium mb-1.5">{title}</h3>
        <div className="flex flex-wrap items-center justify-center gap-2 mt-4">
          {query && (
            <button type="button" className={EMPTY_ACTION} onClick={() => go(keepAlbum(here, clearSearchUrl(here)))}>
              Clear search
            </button>
          )}
          {query && filterKey && (
            <button type="button" className={EMPTY_ACTION} onClick={() => go(keepAlbum(here, clearFilterUrl(here)))}>
              Clear filter
            </button>
          )}
          <button type="button" className={EMPTY_ACTION} onClick={() => go(allAlbumsUrl(here))}>
            Show all albums
          </button>
        </div>
      </div>
    </div>
  );
}

const EMPTY_ACTION =
  "h-8 px-3 border border-line rounded text-sm text-fg-2 hover:bg-bg-3 transition focus:outline-none focus-visible:ring-2 focus-visible:ring-accent";

/** `next` (a /library URL) on the album route `here` is on, if any. */
function keepAlbum(here: string, next: string): string {
  const path = here.split("?")[0];
  return path === "/library" ? next : next.replace(/^\/library/, path);
}

/** The name of the page an album was opened from, for "Back to …". */
function originName(from: string, checkLabel: (id: string) => string): string {
  const q = from.indexOf("?");
  const pathname = q >= 0 ? from.slice(0, q) : from;
  const search = q >= 0 ? from.slice(q) : "";
  if (pathname.startsWith("/review")) return reviewViewName(search, checkLabel) ?? "Review";
  if (pathname.startsWith("/settings")) return "Settings";
  return "previous page";
}

// ---------- scroll persistence ----------

/**
 * Wraps a scrollable region and saves/restores its scrollTop in
 * sessionStorage, so leaving the Library and coming back (or a reload) finds
 * the same place. The position is restored once, when the content first has
 * the height for it; until then the clamped offset of a short list is not
 * stored over it. A complete list that no longer has the height (albums gone,
 * a larger window) goes as far down as it can. An album opened from another
 * page scrolls the list to itself; that is not where the collector left it.
 */
function ScrollPersistedArea({
  storageKey,
  complete,
  isDetour,
  children,
  ref: outerRef,
  inert = false,
}: {
  storageKey: string;
  /** The list is loaded and no scan is adding to it. */
  complete: boolean;
  /** Whether the page shows an album opened from elsewhere. Asked at each
   *  scroll: the visit is noted only after this has rendered. */
  isDetour: () => boolean;
  children: React.ReactNode;
  ref?: React.Ref<HTMLDivElement>;
  /** Covered by a full-width album panel: out of the tab order and the
   *  accessibility tree, but still laid out so its scroll position holds. */
  inert?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useImperativeHandle(outerRef, () => ref.current as HTMLDivElement);
  const pending = useRef<number | null>(null);

  useLayoutEffect(() => {
    // 0 is a position too: the element is shared by both views, so the other
    // view's offset has to be undone.
    const saved = parseInt(sessionStorage.getItem(storageKey) ?? "", 10);
    pending.current = Number.isNaN(saved) ? null : saved;
  }, [storageKey]);

  // After every render: the content may have just arrived.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || pending.current === null) return;
    if (el.scrollHeight - el.clientHeight >= pending.current) {
      el.scrollTop = pending.current;
      pending.current = null;
    }
  });

  // A complete list still too short stays so: go to its end (the browser
  // clamps). Two frames on, since rows get their final height only once their
  // width is measured (useElementWidth), after the first.
  useEffect(() => {
    if (!complete) return;
    let raf = requestAnimationFrame(() => {
      raf = requestAnimationFrame(() => {
        const el = ref.current;
        if (!el || pending.current === null || el.scrollHeight <= el.clientHeight) return;
        el.scrollTop = pending.current;
        pending.current = null;
      });
    });
    return () => cancelAnimationFrame(raf);
  }, [complete, storageKey]);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const onScroll = () => {
      // A scroll of a list that can be scrolled is the collector's.
      if (pending.current !== null && el.scrollHeight <= el.clientHeight) return;
      pending.current = null;
      if (isDetour()) return;
      sessionStorage.setItem(storageKey, String(el.scrollTop));
    };
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }, [storageKey, isDetour]);

  return (
    // tabIndex -1: F6 and a closing panel can land here when no tile does.
    <div
      ref={ref}
      tabIndex={-1}
      role="region"
      aria-label="Albums"
      data-library-list
      inert={inert}
      className="flex-1 min-w-0 overflow-y-auto outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent"
    >
      {children}
    </div>
  );
}

// ---------- filtering ----------

function filterAlbums(albums: Album[], query: string): Album[] {
  if (!query) return albums;
  return albums.filter((a) => {
    const haystack = [
      a.title,
      a.artist,
      a.album_artist,
      a.dir_artist,
      a.dir_album,
      a.year,
      a.genre,
      a.dir_name,
      a.is_compilation ? "various artists compilation" : "",
    ]
      .filter(Boolean)
      .join(" ")
      .toLowerCase();
    return haystack.includes(query);
  });
}
