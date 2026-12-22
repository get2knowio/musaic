/**
 * Compact chip showing whether the album is matched in MusicBrainz. It reads
 * what is already known — the album record's saved match, and the held or
 * looked-up resolution — and asks for nothing: with neither, it says nothing.
 *
 * Green means the resolver can propose MusicBrainz corrections in the panel;
 * blue means an anchor without every track aligned.
 *
 * Hover shows a plain-language explanation of the chip's state plus
 * the resolver trace (`notes` array) so a curious user can see
 * exactly how Musaic got here without opening any other UI surface.
 */
import { CheckCircle2, ShieldQuestion } from "lucide-react";

import type { Album, AlbumResolution } from "@/lib/types";

interface Props {
  album: Album;
  resolution?: AlbumResolution;
}

export default function ResolutionBadge({ album, resolution }: Props) {
  if (!resolution?.anchor && album.mb_release_group_mbid) {
    return (
      <Chip tone="green" title="Matched to a MusicBrainz release group, saved for this album.">
        <CheckCircle2 className="w-3 h-3" />
        <span>Identified</span>
      </Chip>
    );
  }
  // Nothing held, or a lookup that could not reach the catalog: no claim.
  if (!resolution || (!resolution.anchor && resolution.incomplete)) return null;

  const trace = resolution.notes.join("\n") || "No trace available";

  if (resolution.anchor === null) {
    return (
      <Chip
        tone="amber"
        title={withTrace(
          "No confident MusicBrainz release-group match was found from the directory name or per-track fingerprints.",
          trace,
        )}
      >
        <ShieldQuestion className="w-3 h-3" />
        <span>Not identified</span>
      </Chip>
    );
  }

  const { anchor_strategy, unresolved_track_count } = resolution;
  const matched = resolution.tracks.length - unresolved_track_count;
  const total = resolution.tracks.length;

  const strategyDetail =
    anchor_strategy === "fingerprint-vote"
      ? `Matched via per-track AcoustID fingerprints (${matched} of ${total} tracks aligned to the canonical tracklist).`
      : anchor_strategy === "dir-search"
      ? "Matched from this album's directory name and total runtime."
      : anchor_strategy === "cache"
      ? "Matched from the local cache (anchor was discovered on a prior run)."
      : anchor_strategy === "ai"
      ? "Matched by an earlier lookup; the anchor is cached for free reuse."
      : "Matched to a MusicBrainz release group.";

  // Confident anchor + every track resolved → green. Anchor present but
  // some tracks didn't align → blue (an album anchor, but corrections
  // need every track aligned).
  const tone = unresolved_track_count === 0 ? "green" : "blue";

  return (
    <Chip
      tone={tone}
      title={withTrace(
        `${strategyDetail}${unresolved_track_count === 0 ? " Corrections can be generated for free from MusicBrainz." : ""}`,
        trace,
      )}
    >
      <CheckCircle2 className="w-3 h-3" />
      <span>Identified</span>
    </Chip>
  );
}

function withTrace(explanation: string, trace: string): string {
  return `${explanation}\n\n— Trace —\n${trace}`;
}

function Chip({
  tone,
  title,
  children,
}: {
  tone: "green" | "blue" | "amber";
  title: string;
  children: React.ReactNode;
}) {
  const palette = {
    green:   "bg-emerald-500/10 text-emerald-400 border-emerald-500/30",
    blue:    "bg-accent/10 text-accent border-accent/30",
    amber:   "bg-amber-500/10 text-amber-400 border-amber-500/30",
  }[tone];

  return (
    <span
      title={title}
      className={`mono text-[11px] inline-flex items-center gap-1 px-2 py-0.5 rounded-full whitespace-nowrap border ${palette}`}
    >
      {children}
    </span>
  );
}
