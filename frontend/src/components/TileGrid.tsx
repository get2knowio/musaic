import { useCallback } from "react";

import Tile from "./Tile";
import SkeletonTile from "./SkeletonTile";
import VirtualAlbums, { type PlaceProps } from "./VirtualAlbums";
import { useFailedCovers } from "@/hooks/useFailedCovers";
import { useTileColumns } from "@/hooks/useTileColumns";
import { coverUrl } from "@/lib/api";
import type { Album, Job } from "@/lib/types";

interface TileGridProps {
  albums: Album[];
  /** Show this many skeletons after the real tiles (during a fresh scan). */
  skeletonCount?: number;
  /** Map of album_id → active research request, used to overlay a status badge. */
  activeJobs?: Map<string, Job>;
  /** The page's address parts each tile's link carries on. */
  search?: string;
  state?: unknown;
  openId?: string | null;
  /** Absent where the list stands alone: nothing is remembered. */
  place?: PlaceProps;
}

/**
 * Tile grid with two layout modes:
 *   - **auto** (default): `auto-fill, minmax(--tile-min, 1fr)` — column
 *     count follows viewport width, sized off the `--tile-min` token.
 *   - **fixed**: `repeat(N, 1fr)` driven by `useTileColumns()`. The user
 *     picks a column count from the titlebar; tiles grow/shrink to fill.
 */
export default function TileGrid({
  albums,
  skeletonCount = 0,
  activeJobs,
  search = "",
  state,
  openId = null,
  place,
}: TileGridProps) {
  const columns = useTileColumns();
  const gridTemplateColumns =
    columns === null
      ? "repeat(auto-fill, minmax(var(--tile-min), 1fr))"
      : `repeat(${columns}, minmax(0, 1fr))`;
  const [failed, onCoverError] = useFailedCovers();
  const renderAlbum = useCallback(
    (album: Album) => (
      <Tile
        album={album}
        activeJob={activeJobs?.get(album.id) ?? null}
        coverFailed={failed.has(coverUrl(album))}
        onCoverError={onCoverError}
        search={search}
        state={state}
        isOpen={openId === album.id}
        replace={!!openId}
      />
    ),
    [activeJobs, failed, onCoverError, search, state, openId],
  );

  return (
    <div className="px-4 py-4">
      <VirtualAlbums
        view="tiles"
        albums={albums}
        placeholders={skeletonCount}
        fixedColumns={columns}
        openId={openId}
        place={place}
        className="grid gap-4"
        style={{ gridTemplateColumns }}
        itemClassName={() => "grid min-w-0"}
        renderAlbum={renderAlbum}
        renderPlaceholder={() => <SkeletonTile />}
      />
    </div>
  );
}
