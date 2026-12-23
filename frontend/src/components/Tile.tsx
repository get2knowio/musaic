import { CloudOff, Music } from "lucide-react";
import { memo } from "react";
import { Link } from "react-router-dom";
import { requestPanelFocus } from "@/components/DetailSheet/panelFocus";
import { coverUrl } from "@/lib/api";
import { displayArtist as displayArtistField } from "@/lib/albumFields";
import type { Album, Job } from "@/lib/types";
import JobStatusBadge from "./JobStatusBadge";

interface TileProps {
  album: Album;
  /** Active research request for this album (queued | running | completed-not-acted-on), if any. */
  activeJob?: Job | null;
  /** This album's cover failed to load at its present address. */
  coverFailed: boolean;
  onCoverError: (address: string) => void;
  /** The page's address parts the link carries on. */
  search: string;
  state: unknown;
  isOpen: boolean;
  /** An album is open: opening another replaces the history entry. */
  replace: boolean;
}

/**
 * One album tile. Clicking it routes to /library/:id, which shows the album
 * in the panel beside the grid. With a panel already open the click replaces
 * the history entry, so browsing albums does not fill the back stack.
 * Opening from the keyboard (Enter) moves focus into the panel.
 *
 * Missing albums (album.missing_since is set) render greyed-out with
 * a "Missing" pill in the top-right corner. The tile stays clickable
 * so the user can open the DetailSheet to see what we knew, when we
 * last saw it, and either wait for it to come back or remove it from
 * the library explicitly.
 *
 * What the link holds (`TileContent`) is redrawn only when the album or its
 * badge changes, not at each keystroke of a search.
 */
export default function Tile({
  album,
  activeJob,
  coverFailed,
  onCoverError,
  search,
  state,
  isOpen,
  replace,
}: TileProps) {
  const isMissing = !!album.missing_since;

  return (
    <Link
      // Preserve current ?filter= and ?q= so opening an album doesn't drop
      // the user out of their filtered view when they come back from the sheet.
      to={`/library/${encodeURIComponent(album.id)}${search}`}
      replace={replace}
      state={state}
      onClick={(e) => {
        // detail 0: activated from the keyboard, not a pointer.
        if (e.detail === 0) requestPanelFocus(album.id);
      }}
      data-album-id={album.id}
      aria-current={isOpen ? "true" : undefined}
      className={`group relative flex min-w-0 flex-col overflow-hidden rounded-md border bg-panel transition cursor-pointer scroll-m-2 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent ${
        isMissing
          ? "border-warn/30 hover:border-warn/60"
          : "border-line hover:border-accent hover:-translate-y-0.5 hover:shadow-card"
      } ${isOpen ? "ring-2 ring-accent ring-offset-2 ring-offset-bg" : ""}`}
      title={
        isMissing
          ? `Missing since ${formatMissingDate(album.missing_since!)} — ${album.path}`
          : album.path
      }
    >
      <TileContent album={album} activeJob={activeJob} coverFailed={coverFailed} onCoverError={onCoverError} />
    </Link>
  );
}

const TileContent = memo(function TileContent({
  album,
  activeJob,
  coverFailed,
  onCoverError,
}: Pick<TileProps, "album" | "activeJob" | "coverFailed" | "onCoverError">) {
  const artist = displayArtist(album);
  const subParts = [
    album.year,
    album.track_count ? `${album.track_count} tr` : "",
  ].filter(Boolean);
  const isMissing = !!album.missing_since;

  return (
    <>
      <div className={`relative aspect-square bg-bg-2 ${isMissing ? "grayscale opacity-50" : ""}`}>
        <CoverImage album={album} failed={coverFailed} onError={onCoverError} />
        {/* Research overlay: tells the user at a glance which albums already
            have a job queued/running/awaiting-review, so they don't double-
            queue while they're triaging the library. Hidden on Missing
            albums — they can't have active jobs against them. */}
        {activeJob && !isMissing && (
          <span className="absolute top-2 right-2">
            <JobStatusBadge job={activeJob} variant="tile" />
          </span>
        )}
        {!album.has_embedded_cover && !album.cover_file && !isMissing && (
          <span
            className="absolute top-2 left-2 mono text-[9.5px] font-semibold uppercase tracking-wider px-1.5 py-0.5 rounded-sm bg-warn-soft text-warn border border-warn/30 shadow"
            title="No cover art"
          >
            no art
          </span>
        )}
      </div>
      {isMissing && (
        // Pill outside the grayscale wrapper so its color stays vivid.
        // Top-right, slightly inset; warn-color palette to signal
        // "not great, needs attention" without screaming red.
        <span
          className="absolute top-2 right-2 inline-flex items-center gap-1 mono text-[10px] font-semibold uppercase tracking-wider px-1.5 py-0.5 rounded-sm bg-warn-soft text-warn border border-warn/40 shadow"
          title={`Album dir not seen on disk since ${formatMissingDate(album.missing_since!)}`}
        >
          <CloudOff className="w-3 h-3" aria-hidden />
          Folder missing
          <span className="sr-only">, not seen on disk since {formatMissingDate(album.missing_since!)}</span>
        </span>
      )}
      <div data-caption className={`p-2.5 min-h-[64px] ${isMissing ? "opacity-60" : ""}`}>
        <div className="text-md font-medium truncate" title={album.title ?? album.dir_name}>
          {album.title || album.dir_name}
        </div>
        <div className="text-sm text-fg-3 truncate" title={artist}>
          {artist}
        </div>
        {/* Kept when empty: every tile is the same height. */}
        <div className="mono text-xs text-fg-4 mt-0.5 tabular-nums empty:before:content-['\00a0']">
          {subParts.join(" · ")}
        </div>
      </div>
    </>
  );
});

function CoverImage({
  album,
  failed,
  onError,
}: {
  album: Album;
  failed: boolean;
  onError: (address: string) => void;
}) {
  const hasCover = album.has_embedded_cover || album.cover_file !== null;
  if (!hasCover || failed) {
    return (
      <div className="w-full h-full grid place-items-center text-fg-4">
        <Music className="w-8 h-8" />
      </div>
    );
  }
  return (
    <img
      key={coverUrl(album)}
      src={coverUrl(album)}
      alt=""
      loading="lazy"
      className="w-full h-full object-cover"
      onError={() => onError(coverUrl(album))}
    />
  );
}

function formatMissingDate(iso: string): string {
  try {
    const d = new Date(iso);
    return d.toLocaleDateString();
  } catch {
    return iso;
  }
}

function displayArtist(album: Album): string {
  if (album.is_compilation) return "Various Artists";
  return displayArtistField(album, "Unknown artist");
}
