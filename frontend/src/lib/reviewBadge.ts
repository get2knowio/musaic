/**
 * The navigation's Review badge, or null for no badge: while nothing has
 * answered yet, and at a verified zero. The number is the snapshot's albums;
 * with none, the permission requests waiting. A part that could not be read
 * makes it a lower bound ("5+", or "?" when nothing is known).
 *
 * `title` starts with the number: the entry reads the rest of it after the
 * visible text, so it is named "Review 5 albums".
 */
import type { ReviewRead } from "@/hooks/useReviewSnapshot";

const plural = (n: number, atLeast: boolean, one: string) =>
  `${n}${atLeast ? "+" : ""} ${n === 1 && !atLeast ? one : `${one}s`}`;

export function reviewBadge(r: ReviewRead): { text: string; title: string; uncertain: boolean } | null {
  if (r.state === "loading") return null;
  const albums = r.snapshot?.counts.albums ?? 0;
  const requests = r.snapshot?.counts.requests ?? 0;
  const atLeast = r.incomplete.length > 0;
  if (albums + requests === 0) {
    return atLeast ? { text: "?", title: "? Some review data could not be loaded", uncertain: true } : null;
  }
  const n = albums > 0 ? albums : requests;
  const title = [
    albums > 0 ? plural(albums, atLeast, "album") : null,
    requests > 0 ? plural(requests, atLeast, "request") : null,
  ]
    .filter(Boolean)
    .join(", ");
  const note = r.state === "stale" ? " (last known; refreshing failed)" : "";
  return { text: atLeast ? `${n}+` : String(n), title: title + note, uncertain: atLeast };
}
