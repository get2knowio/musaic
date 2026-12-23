import { CloudOff, Music } from "lucide-react";
import { memo, useCallback } from "react";
import { Link } from "react-router-dom";

import { coverUrl } from "@/lib/api";
import { displayArtist } from "@/lib/albumFields";
import { listLayout, type ListLayout } from "@/lib/albumListLayout";
import type { Album, Job } from "@/lib/types";
import { useElementWidth } from "@/hooks/useElementWidth";
import { useFailedCovers } from "@/hooks/useFailedCovers";
import JobStatusBadge from "./JobStatusBadge";
import { requestPanelFocus } from "./DetailSheet/panelFocus";
import VirtualAlbums, { type PlaceProps } from "./VirtualAlbums";

interface AlbumListProps {
  albums: Album[];
  /** Show this many skeleton rows after the real ones (during a fresh scan). */
  skeletonCount?: number;
  /** Map of album_id → active research request, used to render a status pill in the row. */
  activeJobs?: Map<string, Job>;
  /** The page's address parts each row's link carries on. */
  search?: string;
  state?: unknown;
  openId?: string | null;
  /** Absent where the list stands alone: nothing is remembered. */
  place?: PlaceProps;
}

/** As tall as the tallest badge a line can hold, so that every row of a
 *  layout is the same height whatever it carries, at any text size. */
const STRUT =
  "invisible w-0 -ml-2 overflow-hidden mono text-[10px] font-semibold uppercase py-0.5 border before:content-['x']";

/** The grid columns for a layout; header, rows and skeletons share it. */
function template(l: ListLayout): string {
  return [
    "40px",
    l.stacked ? "minmax(0, 1fr)" : "minmax(0, 2fr) minmax(0, 1.4fr)",
    l.year ? "56px" : "",
    l.tracks ? "56px" : "",
    l.length ? "72px" : "",
  ]
    .filter(Boolean)
    .join(" ");
}

/**
 * Dense list view of the library. Same data as TileGrid, columnar layout.
 * Click a row → shows the album in the panel beside the list (URL preserves
 * current ?filter= / ?q= so the user returns to the same filtered view on
 * close). Same push/replace and keyboard-focus behaviour as Tile.
 */
export default function AlbumList({
  albums,
  skeletonCount = 0,
  activeJobs,
  search = "",
  state,
  openId = null,
  place,
}: AlbumListProps) {
  const [ref, width] = useElementWidth<HTMLDivElement>();
  const layout = listLayout(width);
  const layoutKey = layoutName(layout);
  const [failed, onCoverError] = useFailedCovers();
  const renderAlbum = useCallback(
    (album: Album) => (
      <Row
        album={album}
        activeJob={activeJobs?.get(album.id) ?? null}
        coverFailed={failed.has(coverUrl(album))}
        onCoverError={onCoverError}
        layoutKey={layoutKey}
        search={search}
        state={state}
        isOpen={openId === album.id}
        replace={!!openId}
      />
    ),
    [activeJobs, failed, onCoverError, layoutKey, search, state, openId],
  );
  return (
    <div ref={ref} className="px-4 py-4" data-list-layout={layoutKey}>
      <div className="rounded-md border border-line bg-panel-2 overflow-hidden">
        <ListHeader layout={layout} />
        <VirtualAlbums
          view="rows"
          albums={albums}
          placeholders={skeletonCount}
          fixedColumns={1}
          openId={openId}
          place={place}
          itemClassName={rowBorder}
          renderAlbum={renderAlbum}
          renderPlaceholder={() => <SkeletonRow layout={layout} />}
        />
      </div>
    </div>
  );
}

/** The line between rows. The last has one too, unseen: all are one height. */
function rowBorder(index: number, total: number): string {
  return index === total - 1 ? "border-b border-transparent" : "border-b border-line";
}

/** The layout a `layoutName` stands for. */
function layoutOf(name: string): ListLayout {
  return {
    stacked: name.startsWith("stacked"),
    year: name.includes("+year"),
    tracks: name.includes("+tracks"),
    length: name.includes("+length"),
  };
}

function layoutName(l: ListLayout): string {
  const cols = [l.year && "year", l.tracks && "tracks", l.length && "length"].filter(Boolean);
  return `${l.stacked ? "stacked" : "columns"}${cols.length ? `+${cols.join("+")}` : ""}`;
}

function ListHeader({ layout }: { layout: ListLayout }) {
  return (
    <div
      className="grid gap-3 px-3 py-2 border-b border-line text-fg-4 mono text-xs uppercase tracking-[0.06em]"
      style={{ gridTemplateColumns: template(layout) }}
    >
      <span />
      {layout.stacked ? (
        <span>Album · Artist</span>
      ) : (
        <>
          <span>Album</span>
          <span>Artist</span>
        </>
      )}
      {layout.year && <span className="text-right">Year</span>}
      {layout.tracks && <span className="text-right">Tracks</span>}
      {layout.length && <span className="text-right">Length</span>}
    </div>
  );
}

interface RowProps {
  album: Album;
  activeJob: Job | null;
  coverFailed: boolean;
  onCoverError: (address: string) => void;
  /** The layout by name, so that an unchanged one does not redraw the row. */
  layoutKey: string;
  search: string;
  state: unknown;
  isOpen: boolean;
  /** An album is open: opening another replaces the history entry. */
  replace: boolean;
}

/** The link of one row. What it holds (`RowContent`) is redrawn only when the
 *  album, its badge or the layout changes, not at each keystroke of a search. */
function Row({ album, activeJob, coverFailed, onCoverError, layoutKey, search, state, isOpen, replace }: RowProps) {
  const isMissing = !!album.missing_since;
  return (
    <Link
      to={`/library/${encodeURIComponent(album.id)}${search}`}
      replace={replace}
      state={state}
      onClick={(e) => {
        // detail 0: activated from the keyboard, not a pointer.
        if (e.detail === 0) requestPanelFocus(album.id);
      }}
      data-album-id={album.id}
      aria-current={isOpen ? "true" : undefined}
      className={`grid gap-3 px-3 py-1.5 items-center text-sm transition cursor-pointer focus:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent ${
        isOpen ? "bg-accent-soft ring-2 ring-inset ring-accent" : "hover:bg-bg-3"
      }`}
      style={{ gridTemplateColumns: template(layoutOf(layoutKey)) }}
      title={isMissing ? `Folder missing since ${formatMissingDate(album.missing_since!)} — ${album.path}` : album.path}
    >
      <RowContent
        album={album}
        activeJob={activeJob}
        coverFailed={coverFailed}
        onCoverError={onCoverError}
        layoutKey={layoutKey}
      />
    </Link>
  );
}

const RowContent = memo(function RowContent({
  album,
  activeJob,
  coverFailed,
  onCoverError,
  layoutKey,
}: Pick<RowProps, "album" | "activeJob" | "coverFailed" | "onCoverError" | "layoutKey">) {
  const layout = layoutOf(layoutKey);
  const artist = album.is_compilation
    ? "Various Artists"
    : displayArtist(album, "Unknown artist");
  const hasCover = album.has_embedded_cover || album.cover_file !== null;
  const isMissing = !!album.missing_since;
  const title = album.title || album.dir_name;

  const badges = (
    <>
      {isMissing && <MissingBadge since={album.missing_since!} />}
      {activeJob && !isMissing && <JobStatusBadge job={activeJob} variant="row" />}
      {!hasCover && !isMissing && (
        <span className="mono text-[10px] font-semibold uppercase tracking-wider px-1.5 py-0.5 rounded-sm bg-warn-soft text-warn border border-warn/30 shrink-0" title="No cover art">
          no art
        </span>
      )}
    </>
  );

  return (
    <>
      <div
        className={`w-8 h-8 rounded bg-bg-2 overflow-hidden grid place-items-center text-fg-4 ${
          isMissing ? "grayscale opacity-50" : ""
        }`}
      >
        {hasCover && !coverFailed ? (
          <img
            key={coverUrl(album)}
            src={coverUrl(album)}
            alt=""
            loading="lazy"
            className="w-full h-full object-cover"
            onError={() => onCoverError(coverUrl(album))}
          />
        ) : (
          <Music className="w-3.5 h-3.5" />
        )}
      </div>
      {layout.stacked ? (
        <div className="min-w-0">
          <div className="flex items-center gap-2 min-w-0">
            <span className="font-medium truncate" data-album-title title={title}>{title}</span>
          </div>
          <div className="flex items-center gap-2 min-w-0">
            <span className="truncate text-fg-3 text-xs" data-album-artist title={artist}>{artist}</span>
            {badges}
            <span aria-hidden data-row-strut className={STRUT} />
          </div>
        </div>
      ) : (
        <>
          <div className="min-w-0 flex items-center gap-2">
            <span className="font-medium truncate" data-album-title title={title}>{title}</span>
            {badges}
            <span aria-hidden data-row-strut className={STRUT} />
          </div>
          <span className="truncate text-fg-2" data-album-artist title={artist}>{artist}</span>
        </>
      )}
      {layout.year && <span className="mono tabular-nums text-fg-3 text-right">{album.year || "—"}</span>}
      {layout.tracks && <span className="mono tabular-nums text-fg-3 text-right">{album.track_count || "—"}</span>}
      {layout.length && (
        <span className="mono tabular-nums text-fg-3 text-right">
          {album.total_seconds ? formatDuration(album.total_seconds) : "—"}
        </span>
      )}
    </>
  );
});

/** The folder is not on disk: said in words (not colour or a tooltip alone). */
function MissingBadge({ since }: { since: string }) {
  return (
    <span
      data-missing-folder
      className="inline-flex items-center gap-1 mono text-[10px] font-semibold uppercase tracking-wider px-1.5 py-0.5 rounded-sm bg-warn-soft text-warn border border-warn/40 shrink-0"
    >
      <CloudOff className="w-3 h-3" aria-hidden />
      Folder missing
      <span className="sr-only">, not seen on disk since {formatMissingDate(since)}</span>
    </span>
  );
}

function SkeletonRow({ layout }: { layout: ListLayout }) {
  const pulse = "bg-bg-2 rounded animate-[skel-pulse_1.5s_ease-in-out_infinite]";
  // The same lines as a row, so the same height.
  const line = (bar: string) => (
    <div className="flex items-center gap-2 min-w-0">
      <span className={`${bar} ${pulse}`} />
      <span aria-hidden data-row-strut className={STRUT} />
    </div>
  );
  return (
    <div
      className="grid gap-3 px-3 py-1.5 items-center text-sm"
      style={{ gridTemplateColumns: template(layout) }}
    >
      <div className={`w-8 h-8 ${pulse}`} />
      {layout.stacked ? (
        <div className="min-w-0">
          <div className="flex min-w-0">
            <span className={`h-3.5 w-2/3 ${pulse}`} />
            <span className="invisible">&nbsp;</span>
          </div>
          {line("h-3 w-1/3")}
        </div>
      ) : (
        <>
          {line("h-3.5 flex-1")}
          <div className={`h-3 ${pulse}`} />
        </>
      )}
      {layout.year && <div />}
      {layout.tracks && <div />}
      {layout.length && <div />}
    </div>
  );
}

function formatMissingDate(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleDateString();
}

function formatDuration(seconds: number): string {
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = Math.floor(seconds % 60);
  if (h > 0) return `${h}:${m.toString().padStart(2, "0")}:${s.toString().padStart(2, "0")}`;
  return `${m}:${s.toString().padStart(2, "0")}`;
}
