import { Link } from "react-router-dom";
import { AlertCircle, Info, XCircle, Zap } from "lucide-react";
import { toast } from "sonner";

import { useUnignoreFinding } from "@/hooks/useChecks";
import FindingFixButton from "@/components/FindingFixButton";
import IgnoreFindingControl from "@/components/IgnoreFindingControl";
import { displayArtist } from "@/lib/albumFields";
import { fixActionCopy } from "@/lib/findingActions";
import { GENRE_HINT_POINTER, genreHintLead, suggestedGenre } from "@/lib/genreHint";
import type { Album, Finding } from "@/lib/types";

export function FindingRow({
  checkId,
  finding,
  fixKind,
  album,
  siblings,
  urgencyLabel,
  checkLabel,
  viewAlbumId,
}: {
  checkId: string;
  finding: Finding;
  fixKind: "none" | "ai-job" | "deterministic";
  /** Looked up from the album cache by the parent. Null = library-level
   *  finding OR the album row was deleted out from under it. */
  album: Album | null;
  /** All findings currently visible in the parent's list. Threaded
   *  through to FindingFixButton so cluster-resolve dialogs can
   *  chain through them after each apply. */
  siblings: Finding[];
  /** The album the page is narrowed to (see FindingFixButton). */
  viewAlbumId?: string | null;
  /** A short label for how pressing the finding is ("Warning"), where
   *  rows of several kinds are listed together. */
  urgencyLabel?: string;
  /** The check's name, where rows of several checks are listed together. */
  checkLabel?: string;
}) {
  const unignoreMutation = useUnignoreFinding();
  const fixCopy = fixActionCopy(finding.check_id);

  const onUnignore = () => {
    unignoreMutation.mutate(
      { checkId, findingId: finding.id },
      { onError: (e) => toast.error((e as Error).message || "Couldn't restore") },
    );
  };

  const genre = suggestedGenre(finding);

  const SevIcon = finding.severity === "error" ? XCircle : finding.severity === "info" ? Info : AlertCircle;
  const sevClass = finding.severity === "error" ? "text-err" : finding.severity === "info" ? "text-fg-3" : "text-warn";

  // Display name for the row's primary line.
  //
  // Most checks point at one specific album, so showing
  // "Title — Artist" is the natural headline. But some checks
  // describe a CLUSTER (e.g. inconsistent-artist-sort): the
  // album_id is just a deterministic representative pick for stable
  // upserting, and headlining one of the cluster's albums obscures
  // what the finding is actually about. Those checks include a
  // `headline` field in detail that we prefer over the album line.
  // Falls back to "unknown album · <id stub>" for stale findings
  // whose album disappeared since the last scan.
  const detailHeadline =
    finding.detail && typeof finding.detail.headline === "string"
      ? finding.detail.headline
      : null;
  const albumLine = detailHeadline
    ? detailHeadline
    : album
    ? formatAlbumLine(album)
    : finding.album_id
    ? `unknown album · ${finding.album_id.slice(0, 8)}`
    : "—";

  return (
    <div className={`px-3 py-2 flex flex-wrap items-start gap-x-3 gap-y-1.5 ${finding.ignored_at ? "opacity-55" : ""}`}>
      <SevIcon className={`w-4 h-4 shrink-0 mt-0.5 ${sevClass}`} />
      {/* In a narrow list the actions wrap below the text instead of
          squeezing the album name to nothing. */}
      <div className="flex-1 min-w-[min(100%,14rem)]">
        {/* The title is the way to the album, opened at this finding. */}
        <div className="text-sm min-w-0 break-words" title={album?.path || finding.album_id || undefined}>
          {finding.album_id ? (
            <Link
              to={`/library/${encodeURIComponent(finding.album_id)}?finding=${finding.id}`}
              data-finding-title
              className="font-medium rounded hover:text-accent hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
            >
              {albumLine}
            </Link>
          ) : (
            <span className="font-medium text-fg-3">{albumLine}</span>
          )}
        </div>
        <div className="mono text-[11px] text-fg-4 mt-0.5 flex items-center gap-2 flex-wrap">
          {urgencyLabel && (
            <span data-urgency className={`font-medium ${sevClass}`}>
              {urgencyLabel}
            </span>
          )}
          {checkLabel && (
            <>
              <span className="text-fg-2">{checkLabel}</span>
              <span>·</span>
            </>
          )}
          <span className="text-fg-3 normal-case tracking-normal">
            {finding.summary}
          </span>
          <span>·</span>
          <span>seen {fmtRelative(finding.last_seen_at)}</span>
          {finding.ignored_reason && (
            <>
              <span>·</span>
              <span className="italic truncate" title={finding.ignored_reason}>
                ignored: {finding.ignored_reason}
              </span>
            </>
          )}
        </div>
        {genre && finding.album_id && !album?.missing_since && (
          // The album's corrections list is in the panel the link above
          // opens. A Missing album's panel shows none, so no line for it.
          <div className="text-[11px] text-fg-3 mt-0.5">
            {genreHintLead(genre)}{" "}
            <Link
              to={`/library/${encodeURIComponent(finding.album_id)}`}
              className="text-accent hover:underline"
            >
              {GENRE_HINT_POINTER}
            </Link>
          </div>
        )}
      </div>
      <div className="flex items-center gap-1 shrink-0 ml-auto">
        {album?.missing_since && fixKind !== "none" && !finding.ignored_at ? (
          // A Missing album's folder is not on disk, so no fix can touch
          // its files; the album sheet hides findings for the same reason.
          <button
            type="button"
            disabled
            className="h-7 px-2 rounded border border-line text-xs text-fg-3 inline-flex items-center gap-1 cursor-not-allowed"
            title={`This album's folder is missing. "${fixCopy.label}" is available again once the album is back in the library.`}
          >
            <Zap className="w-3 h-3" />
            {fixCopy.label}
          </button>
        ) : (
          <FindingFixButton
            finding={finding}
            fixKind={fixKind}
            siblings={siblings}
            viewAlbumId={viewAlbumId}
          />
        )}
        {finding.ignored_at ? (
          <button
            onClick={onUnignore}
            disabled={unignoreMutation.isPending}
            className="h-7 px-2 rounded border border-line text-xs text-fg-2 hover:bg-bg-3 hover:text-fg transition disabled:opacity-60"
          >
            Restore
          </button>
        ) : (
          <IgnoreFindingControl checkId={checkId} findingId={finding.id} />
        )}
      </div>
    </div>
  );
}

function fmtRelative(iso: string | null): string {
  if (!iso) return "—";
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return iso;
  const diffSec = (Date.now() - t) / 1000;
  if (diffSec < 60) return "just now";
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
  return `${Math.floor(diffSec / 86400)}d ago`;
}

/** Display label for an album in a finding row. Mirrors the artist logic in
 *  Tile / AlbumList: "Various Artists" for compilations, otherwise
 *  album_artist || artist. Falls back to dir_name when both are blank. */
function formatAlbumLine(a: Album): string {
  const artist = a.is_compilation
    ? "Various Artists"
    : displayArtist(a);
  const title = (a.title || a.dir_name || "").trim();
  if (artist && title) return `${title} — ${artist}`;
  return title || a.dir_name || a.id;
}
