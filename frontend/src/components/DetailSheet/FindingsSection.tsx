import { useEffect, useRef, useState } from "react";
import { Link } from "react-router-dom";
import { AlertCircle, Info, XCircle } from "lucide-react";
import { toast } from "sonner";

import {
  useChecks,
  useFindingsForAlbum,
  useIgnoredFindings,
  useUnignoreFinding,
} from "@/hooks/useChecks";
import { GENRE_HINT_POINTER, genreHintLead, suggestedGenre } from "@/lib/genreHint";
import { findingUrl, reviewUrl } from "@/lib/reviewLinks";
import type { Album, CheckFixKind, Finding } from "@/lib/types";

import FindingFixButton from "../FindingFixButton";
import IgnoreFindingControl from "../IgnoreFindingControl";
import Section from "./Section";

interface Props {
  album: Album;
  /** Whether the corrections list above is showing a genre row right now.
   *  A finding's genre line is only shown with it, so it never points at a
   *  row that is not there (the proposal was discarded, or a finished job
   *  proposes no genre). */
  genreRowShown?: boolean;
  /** The finding a link named: the section opens and its row takes focus. */
  focusFindingId?: number | null;
}

/**
 * Album-centric view of open findings — the per-album mirror of the
 * Health page's per-check list. Renders nothing when the album has no
 * findings, so healthy albums don't carry a stub section. MusicBrainz
 * corrections are not repeated here: the panel shows them once, above
 * (CorrectionsDiff).
 */
export default function FindingsSection({ album, genreRowShown = false, focusFindingId = null }: Props) {
  const albumId = album.id;
  const listed = useFindingsForAlbum(albumId);
  // The findings list leaves ignored ones out, so a link that names one (from
  // Review's Ignored findings) needs their own list to show it.
  const elsewhere = focusFindingId !== null && !listed.some((f) => f.id === focusFindingId);
  const { data: ignoredEverywhere = [] } = useIgnoredFindings(elsewhere);
  const ignoredHere = elsewhere ? ignoredEverywhere.filter((f) => f.album_id === albumId) : [];
  // Includes ignored — we render them in a collapsed sub-bucket inside the
  // section so the user can see them but they don't dominate the count.
  const all = ignoredHere.some((f) => f.id === focusFindingId)
    ? [...listed.filter((f) => !f.ignored_at), ...ignoredHere]
    : listed;
  const open = all.filter((f) => !f.ignored_at);
  const ignored = all.filter((f) => f.ignored_at);

  // Hide the section entirely when there's nothing to show.
  if (open.length === 0 && ignored.length === 0) return null;

  return (
    <Section
      id={`findings-${albumId}`}
      title="Findings"
      defaultOpen={open.length > 0}
      forceOpen={all.some((f) => f.id === focusFindingId)}
      meta={
        <span className="inline-flex items-center gap-2">
          {open.length > 0 ? (
            <span className="text-warn font-semibold">{open.length} open</span>
          ) : (
            <span className="text-fg-4">{ignored.length} ignored</span>
          )}
          {open.length > 0 && ignored.length > 0 && (
            <span className="text-fg-4">· {ignored.length} ignored</span>
          )}
          {open.length > 0 && (
            <Link
              to={reviewUrl({ album: albumId })}
              onClick={(e) => e.stopPropagation()}
              className="inline-flex items-center gap-0.5 text-fg-3 hover:text-accent hover:underline"
              title="This album's open items in Review"
            >
              In Review ↗
            </Link>
          )}
        </span>
      }
    >
      <FindingsList findings={open} genreRowShown={genreRowShown} focusFindingId={focusFindingId} />
      {ignored.length > 0 && <IgnoredCollapsed findings={ignored} focusFindingId={focusFindingId} />}
    </Section>
  );
}

function FindingsList({
  findings,
  genreRowShown,
  focusFindingId,
}: {
  findings: Finding[];
  genreRowShown: boolean;
  focusFindingId: number | null;
}) {
  if (findings.length === 0) return null;
  return (
    <div className="divide-y divide-line">
      {findings.map((f) => (
        <FindingRow key={f.id} finding={f} genreRowShown={genreRowShown} focused={f.id === focusFindingId} />
      ))}
    </div>
  );
}

/**
 * Collapsed disclosure for ignored findings — out of the way by default,
 * one-click expand for the user who's auditing what they've dismissed.
 */
function IgnoredCollapsed({ findings, focusFindingId }: { findings: Finding[]; focusFindingId: number | null }) {
  const wanted = findings.some((f) => f.id === focusFindingId);
  const [expanded, setExpanded] = useState(wanted);
  const [wasWanted, setWasWanted] = useState(wanted);
  if (wanted !== wasWanted) {
    setWasWanted(wanted);
    if (wanted) setExpanded(true);
  }
  return (
    <div className="border-t border-line">
      <button
        type="button"
        onClick={() => setExpanded((v) => !v)}
        className="w-full px-4 py-1.5 text-left mono text-[11px] text-fg-4 hover:bg-bg-2 transition"
      >
        {expanded ? "▾" : "▸"} Ignored ({findings.length})
      </button>
      {expanded && (
        <div className="divide-y divide-line opacity-60">
          {findings.map((f) => (
            <FindingRow key={f.id} finding={f} focused={f.id === focusFindingId} />
          ))}
        </div>
      )}
    </div>
  );
}

function FindingRow({
  finding,
  genreRowShown = false,
  focused = false,
}: {
  finding: Finding;
  genreRowShown?: boolean;
  /** A link named this finding. */
  focused?: boolean;
}) {
  // Once per naming: a refresh of the lists keeps the row, so focus stays
  // wherever the user has since put it.
  const rowRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!focused) return;
    const frame = requestAnimationFrame(() => {
      rowRef.current?.scrollIntoView?.({ block: "nearest" });
      rowRef.current?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(frame);
  }, [focused]);

  // Look up fix_kind from the registered check so we know whether to render
  // the Fix button. Cheap — checks list is small and cached.
  const { data: checks = [] } = useChecks();
  const checkMeta = checks.find((c) => c.meta.id === finding.check_id)?.meta;
  const fixKind: CheckFixKind = checkMeta?.fix_kind ?? "none";
  const checkLabel = checkMeta?.label ?? finding.check_id;

  const unignoreMutation = useUnignoreFinding();

  const onUnignore = () => {
    unignoreMutation.mutate(
      { checkId: finding.check_id, findingId: finding.id },
      { onError: (e) => toast.error((e as Error).message || "Couldn't restore") },
    );
  };

  const genre = genreRowShown ? suggestedGenre(finding) : null;

  const SevIcon = finding.severity === "error" ? XCircle : finding.severity === "info" ? Info : AlertCircle;
  const sevClass = finding.severity === "error" ? "text-err" : finding.severity === "info" ? "text-fg-3" : "text-warn";

  return (
    <div
      ref={rowRef}
      tabIndex={-1}
      data-finding-id={finding.id}
      className={`px-4 py-2 flex items-start gap-3 text-sm focus:outline focus:outline-2 focus:-outline-offset-2 focus:outline-accent ${
        focused ? "bg-accent-soft" : ""
      }`}
    >
      <SevIcon className={`w-4 h-4 shrink-0 mt-0.5 ${sevClass}`} />
      <div className="flex-1 min-w-0">
        <div className="break-words">{finding.summary}</div>
        {genre && (
          <div className="text-[11px] text-fg-3 mt-0.5">
            {genreHintLead(genre)} {GENRE_HINT_POINTER}
          </div>
        )}
        <div className="mono text-[11px] text-fg-4 mt-0.5 truncate">
          <Link
            to={reviewUrl({ check: finding.check_id, album: finding.album_id })}
            className="hover:underline text-fg-3"
          >
            {checkLabel}
          </Link>
          <span> · </span>
          <span>seen {fmtRelative(finding.last_seen_at)}</span>
          {finding.ignored_reason && (
            <>
              <span> · </span>
              <span className="italic">ignored: {finding.ignored_reason}</span>
            </>
          )}
        </div>
        {!finding.ignored_at && (
          <Link
            to={findingUrl(finding)}
            aria-label={`Open in Review: ${finding.summary}`}
            className="text-[11px] text-accent hover:underline"
          >
            Open in Review
          </Link>
        )}
      </div>
      <div className="flex items-center gap-1 shrink-0">
        <FindingFixButton finding={finding} fixKind={fixKind} viewAlbumId={finding.album_id} />
        {finding.ignored_at ? (
          <button
            onClick={onUnignore}
            disabled={unignoreMutation.isPending}
            className="h-7 px-2 rounded border border-line text-xs text-fg-2 hover:bg-bg-3 hover:text-fg transition disabled:opacity-60"
          >
            Restore
          </button>
        ) : (
          <IgnoreFindingControl checkId={finding.check_id} findingId={finding.id} />
        )}
      </div>
    </div>
  );
}

function fmtRelative(iso: string | null): string {
  if (!iso) return "—";
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return iso;
  const diff = (Date.now() - t) / 1000;
  if (diff < 60) return "just now";
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  return `${Math.floor(diff / 86400)}d ago`;
}
