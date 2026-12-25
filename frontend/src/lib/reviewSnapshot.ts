/**
 * The wire shape of `GET /api/review` (spec 011): what needs the collector,
 * one row per album, taken from one state of the data. Review, the navigation
 * and the scan sentence all read it (hooks/useReviewSnapshot), so their
 * numbers are the same numbers.
 */

export type Severity = "error" | "warn" | "info";

export interface FindingItem {
  type: "finding";
  id: number;
  checkId: string;
  severity: Severity;
  summary: string;
}

export interface RequestItem {
  type: "request";
  /** The work id. */
  id: string;
  /** What the research routes answer to. */
  groupId: string;
  kind: string;
  state: "queued" | "claimed" | "running" | "awaiting_review" | "failed";
  asksQuestion: boolean;
}

export type RowItem = FindingItem | RequestItem;

export type NextKind = "failed_request" | "question" | "suggestion" | "finding" | "open_album";

export interface AlbumDecision {
  albumId: string;
  title: string;
  artist: string;
  missing: boolean;
  /** Urgency of the first item, lower first. */
  rank: number;
  next: { kind: NextKind; ref: string };
  items: RowItem[];
  /** Requests queued, claimed or running. */
  inProgress: number;
}

export interface GroupDecision {
  findingId: number;
  checkId: string;
  severity: Severity;
  summary: string;
  rank: number;
  members: { albumId: string; label: string }[];
  anchorAlbumId: string | null;
}

export interface PermissionRequestRow {
  id: string;
  title: string;
  albumId: string | null;
  expiresAt: string;
}

export interface ReviewCounts {
  /** Rows: album rows and group rows. */
  albums: number;
  /** Permission requests. */
  requests: number;
  /** Findings (not albums) per check. */
  byCheck: Record<string, number>;
  suggestions: number;
  failures: number;
  waiting: number;
}

export interface ReviewSnapshot {
  revision: number;
  albums: AlbumDecision[];
  groups: GroupDecision[];
  requests: PermissionRequestRow[];
  counts: ReviewCounts;
  /** `findings`, `requests`, `approvals`, `runs`: what could not be read. */
  incomplete: string[];
  /** Checks whose last finished run did not complete on this library. */
  checksFailed: string[];
  /** Offline: checks that ask MusicBrainz, and how many albums each has not
   *  looked at. In none of the counts. */
  needsNetwork: { checkId: string; albums: number }[];
  /** Research is queued or running. */
  working: boolean;
}
