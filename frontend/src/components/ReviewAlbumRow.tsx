/**
 * One album of Review: what is open on it, in words that add up, and the one
 * next thing to do. Opened, every finding and request is listed with the
 * controls it has elsewhere; a request's details are read only then.
 */
import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import { ChevronDown, ChevronRight } from "lucide-react";

import FindingFixButton from "@/components/FindingFixButton";
import { FindingRow } from "@/components/FindingRow";
import { ResearchGroup } from "@/components/ResearchGroup";
import { listFindings } from "@/lib/api";
import { fixActionCopy } from "@/lib/findingActions";
import { albumFromReviewUrl } from "@/lib/reviewLinks";
import { waitingWords } from "@/lib/workWords";
import { itemKey, ROW_BOX, summaryText, URGENCY_LABEL, type RowContext, type RowPlace } from "@/lib/reviewRows";
import type { AlbumDecision, FindingItem, NextKind, RowItem } from "@/lib/reviewSnapshot";
import type { Album } from "@/lib/types";

const BUTTON =
  "h-7 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 transition inline-flex items-center gap-1.5 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
// The ring is drawn inside: the title's line clips what spills over it.
const TITLE =
  "font-medium rounded hover:text-accent hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent";

const REQUEST_ACTION: Partial<Record<NextKind, string>> = {
  failed_request: "See what failed",
  question: "Answer question",
  suggestion: "Review suggestion",
};

/** The edition is in doubt: the next thing to do is about which album this is,
 *  or what its tags should say, or an assistant asks about it. */
const offersComparison = ({ next, items }: AlbumDecision) =>
  next.kind === "question" ||
  (next.kind === "finding" &&
    items.some(
      (i) =>
        i.type === "finding" &&
        String(i.id) === next.ref &&
        (i.checkId === "unidentified-album" || i.checkId === "tags-out-of-sync"),
    ));

/** The requests of a row that are not yet answered, in words. Never "in
 * progress" unless an assistant holds one. */
function researchNote(row: AlbumDecision, ctx: RowContext): string {
  const open = row.items.flatMap((i) => {
    if (i.type !== "request") return [];
    const now = ctx.work?.get(i.id);
    const state = now?.state ?? i.state;
    return state === "failed" || state === "awaiting_review" ? [] : [{ state, waiting: !!now?.waitingForAgent }];
  });
  if (open.some((r) => r.state === "claimed" || r.state === "running")) return "Research in progress";
  return open.some((r) => r.waiting) ? waitingWords(ctx.eligible ?? null) : "Research queued";
}

export function ReviewAlbumRow({
  row,
  items,
  album,
  expanded,
  highlightItem,
  current,
  onToggle,
  onOpenAt,
  onCompare,
  selected,
  onSelect,
  onResearch,
  ctx,
  position,
  total,
  onSkip,
}: RowPlace & {
  row: AlbumDecision;
  /** The row's items, the ones the filter matches first. */
  items: readonly RowItem[];
  album: Album | null;
  expanded: boolean;
  highlightItem: string | null;
  current: boolean;
  onToggle: () => void;
  /** Open the row at one of its items. */
  onOpenAt: (itemKey: string) => void;
  /** Compare the album's editions; the page owns the dialog. */
  onCompare: () => void;
  selected: boolean;
  onSelect: () => void;
  /** Ask an assistant about this album alone; the page owns the dialog. */
  onResearch: () => void;
  ctx: RowContext;
}) {
  const itemsId = `review-row-${row.albumId}`;
  const name = row.artist ? `${row.title} — ${row.artist}` : row.title;
  const first = items.find((i) => i.type === "finding");
  const named = row.next.kind === "finding" ? { finding: row.next.ref } : {};
  const notes = [
    row.inProgress > 0 ? researchNote(row, ctx) : null,
    row.missing ? "Folder is missing" : null,
  ].filter(Boolean);

  const nextAction = () => {
    const open = (label: string, to = albumFromReviewUrl(row.albumId, named)) => (
      <Link to={to} className={BUTTON}>
        {label}
      </Link>
    );
    if (row.next.kind === "open_album") return open("Open the album");
    const words = REQUEST_ACTION[row.next.kind];
    if (words) {
      const target = items.find((i) => i.type === "request" && i.id === row.next.ref) ?? first;
      return (
        <button type="button" className={BUTTON} onClick={() => target && onOpenAt(itemKey(target))}>
          {words}
        </button>
      );
    }
    const finding = ctx.findings.get(Number(row.next.ref));
    if (!finding) {
      return (
        <button type="button" className={BUTTON} onClick={() => onOpenAt(`finding:${row.next.ref}`)}>
          Show findings
        </button>
      );
    }
    const fixKind = ctx.checks.get(finding.check_id)?.meta.fix_kind ?? "none";
    if (fixKind === "none" && finding.check_id !== "multi-disc-layout") return open("Open the album");
    return (
      <FindingFixButton
        finding={finding}
        fixKind={fixKind}
        siblings={ctx.siblings.get(finding.check_id)}
        viewAlbumId={ctx.viewAlbumId}
        askResearch={false}
      />
    );
  };

  return (
    <li
      data-review-row={row.albumId}
      data-current={current ? "true" : undefined}
      // An opened row has its own height: not one to measure the others by.
      data-pinned={expanded || undefined}
      aria-posinset={position}
      aria-setsize={total}
      className={"border-b border-line " + (current ? "bg-accent-soft" : "")}
    >
      <div className={ROW_BOX}>
        <div className="@lg:flex-1 min-w-0 text-sm">
          <div className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={selected}
              onChange={onSelect}
              aria-label={`Select ${name}`}
              className="shrink-0 accent-accent focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
            />
            <div className="min-w-0 truncate">
              <Link to={albumFromReviewUrl(row.albumId, named)} data-row-title title={name} className={TITLE}>
                {name}
              </Link>
            </div>
          </div>
          <div data-row-summary className="text-xs text-fg-3 truncate">
            {summaryText(row.items, ctx.checkLabel)}
          </div>
          {/* Reserved when empty, so every closed row has one height. */}
          <div data-row-note className="text-xs text-fg-4 h-4 truncate">
            {notes.join(" · ")}
          </div>
        </div>
        <div className="flex items-center gap-1.5 shrink-0 @lg:ml-auto">
          <div data-next>{nextAction()}</div>
          <button
            type="button"
            className={BUTTON}
            aria-expanded={expanded}
            aria-controls={itemsId}
            aria-label={`${expanded ? "Less" : "More"}: ${name}`}
            onClick={onToggle}
          >
            {expanded ? <ChevronDown className="w-3 h-3" aria-hidden /> : <ChevronRight className="w-3 h-3" aria-hidden />}
            {expanded ? "Less" : "More"}
          </button>
          <button type="button" className={BUTTON} onClick={onSkip} aria-label={`Skip for now: ${name}`}>
            <span>
              Skip<span className="hidden @2xl:inline"> for now</span>
            </span>
          </button>
        </div>
      </div>
      {expanded && (offersComparison(row) || !row.missing) && (
        // In the opened row only: closed rows keep one height and one action.
        <div className="border-t border-line px-3 py-2 bg-panel flex flex-wrap gap-1.5">
          {offersComparison(row) && (
            <button type="button" className={BUTTON} onClick={onCompare}>
              Compare editions
            </button>
          )}
          {!row.missing && (
            <button type="button" className={BUTTON} onClick={onResearch}>
              Research this album
            </button>
          )}
        </div>
      )}
      {expanded && (
        <ExpandedItems id={itemsId} row={row} items={items} album={album} highlightItem={highlightItem} onCompare={onCompare} ctx={ctx} />
      )}
    </li>
  );
}

function ExpandedItems({
  id,
  row,
  items,
  album,
  highlightItem,
  onCompare,
  ctx,
}: {
  id: string;
  row: AlbumDecision;
  items: readonly RowItem[];
  album: Album | null;
  highlightItem: string | null;
  onCompare: () => void;
  ctx: RowContext;
}) {
  // The list of all findings stops at a limit: what it does not hold is read
  // for this album alone, under the key a check run refreshes.
  const absent = items.some((i) => i.type === "finding" && !ctx.findings.has(i.id));
  const own = useQuery({
    queryKey: ["findings", "album", row.albumId],
    queryFn: () => listFindings({ albumId: row.albumId }),
    enabled: absent,
    staleTime: Infinity,
  });
  const findingOf = (i: FindingItem) => ctx.findings.get(i.id) ?? own.data?.findings.find((f) => f.id === i.id);
  // A group's requests render once, where its first one is.
  const seen = new Set<string>();
  return (
    <ul id={id} aria-label={`Open on ${row.title}`} className="border-t border-line divide-y divide-line bg-panel">
      {items.map((i) => {
        const key = itemKey(i);
        if (seen.has(key)) return null;
        seen.add(key);
        const highlighted = key === highlightItem || (i.type === "request" && `job:${i.id}` === highlightItem);
        if (i.type === "request") {
          return (
            <li key={key} data-review-item={key} className="px-3 py-2">
              <ResearchGroup
                job={ctx.jobs.get(i.groupId)}
                groupId={i.groupId}
                albumId={row.albumId}
                title={row.title}
                missing={row.missing}
                highlight={highlighted}
                embedded
                onCompare={onCompare}
              />
            </li>
          );
        }
        const finding = findingOf(i);
        return (
          // Focusable for a link that arrives before the finding is read.
          <li
            key={key}
            data-review-item={key}
            tabIndex={-1}
            className={
              "focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent " +
              (highlighted ? "bg-accent-soft" : "")
            }
          >
            {finding ? (
              <FindingRow
                checkId={finding.check_id}
                finding={finding}
                fixKind={ctx.checks.get(finding.check_id)?.meta.fix_kind ?? "none"}
                album={album}
                siblings={ctx.siblings.get(finding.check_id) ?? []}
                viewAlbumId={ctx.viewAlbumId}
                urgencyLabel={URGENCY_LABEL[finding.severity]}
                checkLabel={ctx.checkLabel(finding.check_id)}
              />
            ) : (
              <p className="px-3 py-2 text-sm text-fg-3">
                {i.summary} · {fixActionCopy(i.checkId).label}: {own.isLoading ? "loading…" : "details unavailable"}
              </p>
            )}
          </li>
        );
      })}
    </ul>
  );
}
