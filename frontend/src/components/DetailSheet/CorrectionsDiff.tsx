/**
 * The proposed corrections the album panel shows: a row per field (current →
 * proposed), per-track rows, and a finished result's cover. Nothing is picked
 * or written here: the stored match's are picked and approved in the album's
 * changes dialog, and a finished result is decided in Review.
 */
import { Loader2, Music, RotateCcw } from "lucide-react";

import { coverUrl } from "@/lib/api";
import type { CorrectionRow } from "@/lib/suggestions";
import type { Album } from "@/lib/types";
import type { CoverPreviewState } from "./corrections";

export const CORRECTIONS_ID = "album-corrections";

const ALBUM_FIELD_LABELS: Record<string, string> = {
  title: "title",
  album_artist: "album artist",
  artist: "artist",
  year: "year",
  genre: "genre",
  album_artist_sort: "album-artist sort",
};

const TRACK_FIELD_LABELS: Record<string, string> = {
  title: "title",
  artist: "artist",
  tracknumber: "#",
};

interface Props {
  album: Album;
  title: string;
  /** Right of the title: the source, or a job's confidence. */
  meta?: React.ReactNode;
  rows: CorrectionRow[];
  coverPreview: CoverPreviewState | null;
  onRetryCoverPreview: () => void;
  /** Shown instead of rows when the source proposed nothing. */
  emptyMessage?: string;
  /** A job's notes. */
  notes?: string | null;
}

export default function CorrectionsDiff({
  album,
  title,
  meta,
  rows,
  coverPreview,
  onRetryCoverPreview,
  emptyMessage,
  notes,
}: Props) {
  const albumRows = rows.filter((r) => r.kind === "album");
  const trackRows = rows.filter((r) => r.kind === "track");
  const coverRow = rows.find((r) => r.kind === "cover");
  const headingId = `${CORRECTIONS_ID}-heading`;

  return (
    <section
      id={CORRECTIONS_ID}
      aria-labelledby={headingId}
      className="border-b border-line bg-bg-2"
    >
      <div className="flex items-center gap-2 px-4 h-9">
        <h3
          id={headingId}
          className="mono text-[11px] uppercase tracking-[0.08em] text-fg-2 font-normal"
        >
          {title}
        </h3>
        {rows.length > 0 && (
          <span className="mono text-xs text-fg-4 tabular-nums">
            {rows.length} proposed
          </span>
        )}
        {meta && <span className="ml-auto mono text-xs text-fg-4 truncate">{meta}</span>}
      </div>

      <div className="px-4 pb-3 space-y-3 text-sm">
        {rows.length === 0 && emptyMessage && (
          <p className="text-fg-3 text-sm">{emptyMessage}</p>
        )}

        {albumRows.length > 0 && (
          <div className="space-y-1.5">
            {albumRows.map((r) => (
              <DiffRow
                key={r.key}
                label={ALBUM_FIELD_LABELS[r.field] ?? r.field}
                current={r.current}
                proposed={r.proposed}
              />
            ))}
          </div>
        )}

        {trackRows.length > 0 && (
          <div className="space-y-1 pt-2 border-t border-line">
            <div className="mono text-[10.5px] uppercase tracking-[0.06em] text-fg-4 mb-1.5">
              Per-track ({trackRows.length})
            </div>
            {trackRows.map((r) => {
              const rename =
                r.field === "tracknumber" ? predictRenameTarget(r.filename, r.proposed) : null;
              return (
                <DiffRow
                  key={r.key}
                  label={`${r.filename} · ${TRACK_FIELD_LABELS[r.field] ?? r.field}`}
                  current={r.current}
                  proposed={r.proposed}
                  note={rename && rename !== r.filename ? `renames the file to ${rename}` : undefined}
                  compact
                />
              );
            })}
          </div>
        )}

        {coverRow && <CoverRow album={album} preview={coverPreview} onRetry={onRetryCoverPreview} />}

        {notes && (
          <p className="text-xs text-fg-3 leading-relaxed">
            <span className="text-fg-2">Notes:</span> {notes}
          </p>
        )}
      </div>
    </section>
  );
}

function CoverRow({
  album,
  preview,
  onRetry,
}: {
  album: Album;
  preview: CoverPreviewState | null;
  onRetry: () => void;
}) {
  const hasCover = album.has_embedded_cover || !!album.cover_file;
  const status = preview?.status ?? "loading";
  return (
    <div className="pt-2 border-t border-line" data-testid="cover-row">
      <div className="grid items-center gap-2" style={{ gridTemplateColumns: "auto auto auto 1fr" }}>
        <span className="mono text-[10.5px] uppercase tracking-[0.06em] text-fg-4">cover</span>
        <span className="w-12 h-12 rounded bg-bg-3 overflow-hidden grid place-items-center text-fg-4">
          {hasCover ? (
            <img src={coverUrl(album)} alt="current cover" className="w-full h-full object-cover" />
          ) : (
            <Music className="w-4 h-4" aria-label="no cover" />
          )}
        </span>
        <span className="text-fg-4">→</span>
        <span className="flex items-center gap-2 min-w-0">
          {status === "ok" && preview?.status === "ok" ? (
            <img src={preview.dataUrl} alt="proposed cover" className="w-12 h-12 rounded object-cover bg-bg-3 shrink-0" />
          ) : (
            <span className="w-12 h-12 rounded bg-bg-3 grid place-items-center text-fg-4 shrink-0">
              {status === "loading" ? <Loader2 className="w-4 h-4 spin" /> : <Music className="w-4 h-4" />}
            </span>
          )}
          <span className="text-xs text-fg-3 min-w-0">{coverStatusText(status)}</span>
        </span>
      </div>
      {status === "unavailable" && (
        <button
          type="button"
          onClick={onRetry}
          className="mt-1.5 h-7 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 hover:text-fg transition inline-flex items-center gap-1"
        >
          <RotateCcw className="w-3 h-3" /> Retry preview
        </button>
      )}
    </div>
  );
}

function coverStatusText(status: string): string {
  switch (status) {
    case "ok":
      return "Proposed cover";
    case "loading":
      return "Loading preview…";
    case "none":
      return "No cover to preview.";
    case "missing":
      return "The album's folder is missing; its cover cannot change.";
    default:
      return "Preview unavailable: the cover could not be fetched.";
  }
}

function DiffRow({
  label,
  current,
  proposed,
  note,
  compact = false,
}: {
  label: string;
  current: string;
  proposed: string;
  note?: string;
  compact?: boolean;
}) {
  const [curParts, newParts] = diffSegments(current, proposed);
  return (
    <div
      className={`grid items-baseline gap-2 ${compact ? "text-xs" : ""}`}
      style={{ gridTemplateColumns: "auto 1fr auto 1fr" }}
    >
      <span className={`mono text-[10.5px] uppercase tracking-[0.06em] text-fg-4 truncate`}>
        {label}
      </span>
      <span className={`text-fg-3 truncate line-through opacity-70`} title={diffTitle(current, proposed, "current")}>
        {current
          ? curParts.map((p, i) =>
              p.changed
                ? <span key={i} className="bg-amber-500/25 text-amber-200 no-underline rounded-sm px-0.5">{visualize(p.text)}</span>
                : <span key={i}>{p.text}</span>,
            )
          : <em className="not-italic text-fg-4">(empty)</em>}
      </span>
      <span className={`text-fg-4`}>→</span>
      <span className={`text-fg truncate font-medium`} title={diffTitle(current, proposed, "proposed")}>
        {newParts.map((p, i) =>
          p.changed
            ? <span key={i} className="bg-emerald-500/25 text-emerald-200 rounded-sm px-0.5">{visualize(p.text)}</span>
            : <span key={i}>{p.text}</span>,
        )}
        {note && <span className="block text-[11px] text-fg-4 font-normal truncate">{note}</span>}
      </span>
    </div>
  );
}

interface Seg { text: string; changed: boolean }

/** Split two strings into [equal prefix, differing middle, equal suffix].
 *  Enough for short tag values, and makes subtle differences (smart quotes,
 *  dashes, NBSP, case) stand out in the highlight. */
function diffSegments(a: string, b: string): [Seg[], Seg[]] {
  const aChars = [...a];
  const bChars = [...b];
  let pre = 0;
  while (pre < aChars.length && pre < bChars.length && aChars[pre] === bChars[pre]) pre++;
  let suf = 0;
  while (
    suf < aChars.length - pre &&
    suf < bChars.length - pre &&
    aChars[aChars.length - 1 - suf] === bChars[bChars.length - 1 - suf]
  ) suf++;
  const aMid = aChars.slice(pre, aChars.length - suf).join("");
  const bMid = bChars.slice(pre, bChars.length - suf).join("");
  const prefix = aChars.slice(0, pre).join("");
  const suffix = aChars.slice(aChars.length - suf).join("");
  const aSegs: Seg[] = [];
  const bSegs: Seg[] = [];
  if (prefix) { aSegs.push({ text: prefix, changed: false }); bSegs.push({ text: prefix, changed: false }); }
  if (aMid) aSegs.push({ text: aMid, changed: true });
  if (bMid) bSegs.push({ text: bMid, changed: true });
  if (suffix) { aSegs.push({ text: suffix, changed: false }); bSegs.push({ text: suffix, changed: false }); }
  return [aSegs, bSegs];
}

/** Make invisible characters visible inside the highlight. */
function visualize(s: string): string {
  return s
    .replace(/ /g, "␣") // NBSP
    .replace(/​/g, "·") // zero-width space
    .replace(/[‎‏﻿]/g, "·"); // bidi marks, BOM
}

/** Tooltip with the code points of the differing part. */
function diffTitle(current: string, proposed: string, side: "current" | "proposed"): string {
  const [aSegs, bSegs] = diffSegments(current, proposed);
  const segs = side === "current" ? aSegs : bSegs;
  const target = side === "current" ? current : proposed;
  const changed = segs.find((s) => s.changed);
  if (!changed) return target;
  const codes = [...changed.text]
    .map((c) => `U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}`)
    .join(" ");
  return `${target}\n\nDiffering: "${changed.text}"  [${codes}]`;
}

/** The filename a new track number gives (the apply's rename rule: the
 *  leading number is replaced, zero-padded to two digits). */
function predictRenameTarget(filename: string, newTrackNumber: string): string | null {
  const m = filename.match(/^(\d+(?:[-.]\d+)?)([\s\-_.]+)/);
  if (!m) return null;
  const n = parseInt(newTrackNumber, 10);
  if (isNaN(n)) return null;
  return n.toString().padStart(2, "0") + filename.slice(m[1].length);
}
