/**
 * The album panel's proposed corrections and where they come from. They are
 * only shown: the stored match's are picked and approved in the album's
 * changes dialog, and a finished result is decided in Review.
 *
 * Two feeds produce a `Proposal` (lib/suggestions.ts):
 *
 * - `resolverProposal`: the resolver's MusicBrainz data for the album, with
 *   no job. No cover: that is chosen from the hero's Cover menu.
 * - `jobProposal`: a finished job's result. Its cover previews through
 *   `GET /api/ai/jobs/{id}/cover-preview`.
 */
import { useQuery } from "@tanstack/react-query";

import { fetchCoverPreview, jobCoverPreviewUrl, type CoverPreview } from "@/lib/coverPreview";
import { modelFreeCoverage } from "@/lib/aiGating";
import { correctionRows, type CorrectionRow, type Proposal } from "@/lib/suggestions";
import type { Album, AlbumResolution, Job, Track } from "@/lib/types";

/** The resolver's proposal, or null when the album has no MusicBrainz anchor. */
export function resolverProposal(
  resolution: AlbumResolution | null | undefined,
): Proposal | null {
  if (!resolution || resolution.anchor === null) return null;
  const v = (f: { value: string } | null) => f?.value ?? null;
  return {
    album: {
      title: v(resolution.canonical_title),
      album_artist: v(resolution.canonical_album_artist),
      year: v(resolution.canonical_year),
      genre: v(resolution.canonical_genre),
      album_artist_sort: v(resolution.canonical_album_artist_sort),
    },
    tracks: resolution.tracks.map((t) => ({
      filename: t.filename,
      fields: {
        tracknumber: v(t.canonical_tracknumber),
        title: v(t.canonical_title),
        artist: v(t.canonical_artist),
      },
    })),
    cover: null,
  };
}

/** A finished job's proposal, or null when the job has no result. */
export function jobProposal(job: Job): Proposal | null {
  const meta = job.result?.metadata;
  const cover = job.result?.cover;
  if (!meta && !cover) return null;
  return {
    album: { ...(meta?.suggestions ?? {}) },
    tracks: (meta?.tracks ?? []).map((t) => ({ filename: t.filename, fields: { ...t.suggestions } })),
    cover: cover?.cover_url ? { url: cover.cover_url, previewSrc: jobCoverPreviewUrl(job.id) } : null,
  };
}

/** Whether the resolver could propose the MusicBrainz cover for this album. */
export function resolverOffersCover(resolution: AlbumResolution | null | undefined): boolean {
  return !!resolution && resolution.anchor !== null && modelFreeCoverage(resolution).cover;
}

export type CoverPreviewState = CoverPreview | { status: "loading" };

export interface Corrections {
  /** Where the rows came from; null when nothing is under review. */
  source: "resolver" | "job" | null;
  /** The finished job under review (source "job"). */
  job: Job | null;
  rows: CorrectionRow[];
  /** The cover row's preview, when there is a cover row. */
  coverPreview: CoverPreviewState | null;
  retryCoverPreview: () => void;
}

export interface CorrectionsInput {
  album: Album;
  /** The album's active job (queued, running or finished-not-acted-on). */
  activeJob: Job | null;
  resolution: AlbumResolution | null | undefined;
  /** The album's tracks; undefined while they load (rows wait for them, so
   *  an apply never starts without its track rows). */
  tracks: Track[] | undefined;
  /** The user discarded the resolver's proposal for this album. */
  resolverDismissed: boolean;
  /** A Missing album: nothing is under review. */
  suppressed: boolean;
}

export function useCorrections({
  album,
  activeJob,
  resolution,
  tracks,
  resolverDismissed,
  suppressed,
}: CorrectionsInput): Corrections {
  const finishedJob = activeJob?.status === "completed" ? activeJob : null;
  const jobPending = activeJob?.status === "queued" || activeJob?.status === "running";

  let source: Corrections["source"] = null;
  let proposal: Proposal | null = null;
  if (!suppressed && tracks) {
    if (finishedJob) {
      source = "job";
      proposal = jobProposal(finishedJob);
    } else if (!jobPending && !resolverDismissed) {
      proposal = resolverProposal(resolution);
      if (proposal) source = "resolver";
    }
  }
  const rows = proposal && tracks ? correctionRows(proposal, album, tracks) : [];
  if (source === "resolver" && rows.length === 0) source = null;

  const coverRow = rows.find((r) => r.kind === "cover");
  const previewSrc = coverRow?.kind === "cover" ? coverRow.previewSrc : null;
  const preview = useQuery<CoverPreview>({
    queryKey: ["cover-preview", previewSrc],
    queryFn: ({ signal }) => fetchCoverPreview(previewSrc!, signal),
    enabled: !!previewSrc,
    // Not kept fresh by SSE: the server sends `no-store` and each fetch
    // goes out to the Cover Art Archive, so fetch once per row shown and
    // forget it when the row goes (Retry fetches again).
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
  });
  const coverPreview: CoverPreviewState | null = previewSrc
    ? (preview.data ?? { status: "loading" })
    : null;

  return {
    source,
    job: source === "job" ? finishedJob : null,
    rows,
    coverPreview,
    retryCoverPreview: () => void preview.refetch(),
  };
}
