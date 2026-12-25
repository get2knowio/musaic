/** What a preview compared with an earlier one says changed (spec 017). */
import { counted } from "@/lib/researchWords";
import type { ResearchAllRow, ResearchChanges } from "@/lib/types";

const named = (count: number, names: string[]) =>
  names.join(", ") + (count > names.length ? ` and ${count - names.length} more` : "");

export function changesText(c: ResearchChanges, ticked: boolean): string {
  if (!c.comparable) {
    const lost = ticked ? " The albums you took out are listed again." : "";
    return `The earlier preview is no longer held, so what changed cannot be said.${lost} Check the list below.`;
  }
  const parts: string[] = [];
  const say = (side: { count: number; names: string[] }, what: string) => {
    if (side.count === 0) return;
    const verb = side.count === 1 ? "is" : "are";
    parts.push(`${counted(side.count, "album")} ${verb} ${what} (${named(side.count, side.names)}).`);
  };
  say(c.no_longer_listed, "no longer listed");
  say(c.newly_listed, "newly listed");
  return `Since the earlier preview: ${parts.length > 0 ? parts.join(" ") : "the same albums are listed."}`;
}

/** The albums taken out, under their present ids and without those that left. */
export function followTicks(
  removed: ReadonlyMap<string, ResearchAllRow>,
  c: ResearchChanges,
): Map<string, ResearchAllRow> {
  const renamed = new Map(c.renamed.map((r) => [r.from, r.to]));
  const gone = new Set(c.no_longer_listed.ids);
  const next = new Map<string, ResearchAllRow>();
  for (const [id, row] of removed) {
    const now = renamed.get(id) ?? id;
    if (!gone.has(now) && !gone.has(id)) next.set(now, { ...row, album_id: now });
  }
  return next;
}
