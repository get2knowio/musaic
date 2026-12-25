/** What Review's album and group rows share. */
import type { DelegatedWorkItem } from "./api";
import type { RowItem, Severity } from "@/lib/reviewSnapshot";
import type { CheckSummary, Finding, Job } from "@/lib/types";

export const URGENCY_LABEL: Record<Severity, string> = { error: "Error", warn: "Warning", info: "Suggestion" };

/** The `data-review-item` of an item: a request's is its group's, which its
 *  requests share. */
export const itemKey = (i: RowItem) => (i.type === "finding" ? `finding:${i.id}` : `job:${i.groupId}`);

/** Every closed row is this tall, narrow and wide, so that the list can be
 *  drawn a window at a time. Its container is the list. */
export const ROW_BOX =
  "flex flex-col @lg:flex-row @lg:items-center gap-x-3 gap-y-1.5 px-3 py-2 h-[6.75rem] @lg:h-[4.5rem] overflow-hidden";

export const groupRowId = (findingId: number) => `group:${findingId}`;

/** "2 × Tags out of sync · No cover art · suggestion ready". */
export function summaryText(items: readonly RowItem[], checkLabel: (id: string) => string): string {
  const counts = new Map<string, number>();
  const add = (label: string) => counts.set(label, (counts.get(label) ?? 0) + 1);
  for (const i of items) {
    if (i.type === "finding") add(checkLabel(i.checkId));
    else if (i.state === "failed") add("research failed");
    else if (i.state === "awaiting_review") add(i.asksQuestion ? "question for you" : "suggestion ready");
  }
  return [...counts].map(([label, n]) => (n > 1 ? `${n} × ${label}` : label)).join(" · ");
}

/** A row's place in the whole list, drawn or not. */
export interface RowPlace {
  position: number;
  total: number;
  onSkip: () => void;
}

export interface RowContext {
  checks: ReadonlyMap<string, CheckSummary>;
  checkLabel: (id: string) => string;
  /** The findings list, for the controls only (never for rows or counts). */
  findings: ReadonlyMap<number, Finding>;
  /** Findings of each check in the order shown, for the dialogs that chain. */
  siblings: ReadonlyMap<string, Finding[]>;
  jobs: ReadonlyMap<string, Job>;
  viewAlbumId: string | null;
  /** Delegated work by id, and who may take it, for what a row says of it. */
  work?: ReadonlyMap<string, DelegatedWorkItem>;
  eligible?: readonly string[] | null;
}
