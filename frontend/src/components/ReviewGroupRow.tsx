/**
 * A finding about several albums: one row of its own, counted once, naming
 * the albums, with today's controls.
 */
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router-dom";

import FindingFixButton, { UnavailableFix } from "@/components/FindingFixButton";
import IgnoreFindingControl from "@/components/IgnoreFindingControl";
import { listFindings } from "@/lib/api";
import { albumFromReviewUrl } from "@/lib/reviewLinks";
import { groupRowId, ROW_BOX, URGENCY_LABEL, type RowContext, type RowPlace } from "@/lib/reviewRows";
import type { GroupDecision } from "@/lib/reviewSnapshot";

// The ring is drawn inside: the line a link sits on clips what spills over it.
const LINK =
  "rounded hover:text-accent hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent";

const BUTTON =
  "h-7 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 transition focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent disabled:opacity-60";

export function ReviewGroupRow({
  group,
  missing,
  current,
  ctx,
  position,
  total,
  onSkip,
}: RowPlace & {
  group: GroupDecision;
  /** The folder of the album the finding is filed under is missing. */
  missing: boolean;
  current: boolean;
  ctx: RowContext;
}) {
  // The list of all findings stops at a limit: what it does not hold is read
  // for the album it is filed under, when asked (a shown row reads nothing).
  const [asked, setAsked] = useState(false);
  const anchor = group.anchorAlbumId;
  const listed = ctx.findings.get(group.findingId);
  const own = useQuery({
    queryKey: ["findings", "album", anchor],
    queryFn: () => listFindings({ albumId: anchor! }),
    enabled: asked && !listed && anchor !== null,
    staleTime: Infinity,
  });
  const finding = listed ?? own.data?.findings.find((f) => f.id === group.findingId);
  const actions = useRef<HTMLDivElement>(null);
  const arrived = asked && !!finding;
  // The button that asked is gone: focus goes to what it asked for.
  useEffect(() => {
    if (arrived && document.activeElement === document.body) {
      actions.current?.querySelector<HTMLElement>("button:not([disabled])")?.focus();
    }
  }, [arrived]);
  const fixKind = ctx.checks.get(group.checkId)?.meta.fix_kind ?? "none";
  const headline =
    typeof finding?.detail?.headline === "string" ? finding.detail.headline : ctx.checkLabel(group.checkId);
  return (
    <li
      data-review-row={groupRowId(group.findingId)}
      data-current={current ? "true" : undefined}
      aria-posinset={position}
      aria-setsize={total}
      className={"border-b border-line " + (current ? "bg-accent-soft" : "")}
    >
      <div data-review-item={`finding:${group.findingId}`} className={ROW_BOX}>
        <div className="@lg:flex-1 min-w-0 text-sm">
          <div className="truncate">
            {group.anchorAlbumId ? (
              <Link
                to={albumFromReviewUrl(group.anchorAlbumId, { finding: group.findingId })}
                data-row-title
                data-finding-title
                title={headline}
                className={`font-medium ${LINK}`}
              >
                {headline}
              </Link>
            ) : (
              <span data-row-title className="font-medium">
                {headline}
              </span>
            )}
          </div>
          <div className="text-xs text-fg-3 truncate" title={group.summary}>
            <span data-urgency>{URGENCY_LABEL[group.severity]}</span> · {ctx.checkLabel(group.checkId)} · {group.summary}
          </div>
          {/* One line that scrolls, so that every member can be reached. */}
          <ul aria-label="Albums" className="h-4 flex gap-x-3 text-xs overflow-x-auto overflow-y-hidden whitespace-nowrap">
            {group.members.map((m) => (
              <li key={m.albumId}>
                {/* The finding is filed under the anchor alone: another
                    member's panel does not have it to show. */}
                <Link
                  to={albumFromReviewUrl(m.albumId, m.albumId === anchor ? { finding: group.findingId } : {})}
                  className={LINK}
                >
                  {m.label}
                </Link>
              </li>
            ))}
          </ul>
        </div>
        <div ref={actions} className="flex items-center gap-1.5 shrink-0 @lg:ml-auto">
          {finding ? (
            <>
              <div data-next>
                {missing && fixKind !== "none" ? (
                  <UnavailableFix checkId={finding.check_id} />
                ) : (
                  <FindingFixButton
                    finding={finding}
                    fixKind={fixKind}
                    siblings={ctx.siblings.get(finding.check_id)}
                    viewAlbumId={ctx.viewAlbumId}
                  />
                )}
              </div>
              <IgnoreFindingControl checkId={finding.check_id} findingId={finding.id} />
            </>
          ) : (
            anchor !== null && (
              <button
                type="button"
                onClick={() => {
                  if (own.isFetching) return;
                  if (asked) void own.refetch();
                  else setAsked(true);
                }}
                aria-disabled={own.isFetching || undefined}
                aria-label={`Show actions: ${headline}`}
                className={BUTTON}
              >
                {own.isFetching ? "Loading…" : own.isFetched ? "Try again" : "Show actions"}
              </button>
            )
          )}
          <button
            type="button"
            onClick={onSkip}
            aria-label={`Skip for now: ${headline}`}
            className={BUTTON}
          >
            <span>
              Skip<span className="hidden @2xl:inline"> for now</span>
            </span>
          </button>
        </div>
      </div>
    </li>
  );
}
