/** What would be asked, about which albums, and what is left out and why. */
import { countsWithout } from "./counts";
import { RESEARCH_PAGE } from "@/lib/api";
import { ACTION_EFFECTS } from "@/lib/actionEffects";
import { counted, KIND_COUNT_WORDS, KIND_WORDS, REASON_WORDS } from "@/lib/researchWords";
import type { ResearchAllPreview, ResearchAllRow, ResearchQuestionKind } from "@/lib/types";

const PAGE_BUTTON =
  "h-7 px-2.5 border border-line rounded text-xs hover:bg-bg-3 disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const KINDS: ResearchQuestionKind[] = ["identification", "metadata", "artwork"];

export default function Preview({
  preview,
  removed,
  onToggle,
  offset,
  onPage,
  busy,
}: {
  preview: ResearchAllPreview;
  removed: ReadonlyMap<string, ResearchAllRow>;
  onToggle: (row: ResearchAllRow) => void;
  offset: number;
  onPage: (offset: number) => void;
  busy: boolean;
}) {
  const counts = countsWithout(preview, removed);
  const nothing = preview.questions.identification + preview.questions.metadata + preview.questions.artwork <= preview.already_requested;
  const paged = offset > 0 || preview.albums > preview.rows.length;
  return (
    <>
      <p className="text-fg-2">{ACTION_EFFECTS["research-all"].statement}</p>

      {nothing && <p className="font-medium">There is nothing to ask.</p>}
      {preview.albums > 0 && (
        <div>
          <p className="font-medium tabular-nums">{counts.text}</p>
          <ul aria-label="Requests by kind" className="text-fg-2">
            {KINDS.filter((k) => counts.kinds[k] > 0).map((k) => (
              <li key={k}>
                {counts.kinds[k]} {KIND_COUNT_WORDS[k]}
              </li>
            ))}
          </ul>
          {counts.already > 0 && (
            <p className="text-fg-3">
              {counts.already} {counts.already === 1 ? "is" : "are"} already requested and{" "}
              {counts.already === 1 ? "is" : "are"} not asked again.
            </p>
          )}
          {removed.size > 0 && <p className="text-fg-3">{counted(removed.size, "album")} taken out.</p>}
        </div>
      )}

      {preview.rows.length > 0 && (
        <div>
          <ul aria-label="Albums to ask about" className="rounded border border-line divide-y divide-line bg-panel-2">
            {preview.rows.map((row) => {
              const name = row.artist ? `${row.title} — ${row.artist}` : row.title;
              return (
                <li key={row.album_id}>
                  <label className="flex items-start gap-2 px-2 py-1.5">
                    <input
                      type="checkbox"
                      className="mt-1 shrink-0 accent-accent focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
                      checked={!removed.has(row.album_id)}
                      onChange={() => onToggle(row)}
                      aria-label={`Ask about ${name}`}
                    />
                    <span className="min-w-0 break-words">
                      {name}
                      <span className="block text-xs text-fg-3">
                        {row.questions
                          .map(
                            (q) =>
                              KIND_WORDS[q.kind] +
                              (q.edition ? " (which edition)" : "") +
                              (q.already_requested ? " (already requested)" : ""),
                          )
                          .join(" · ")}
                      </span>
                    </span>
                  </label>
                </li>
              );
            })}
          </ul>
          {paged && (
            <div className="mt-2 flex flex-wrap items-center gap-2 text-xs text-fg-3">
              <span className="tabular-nums">
                Albums {offset + 1}–{offset + preview.rows.length} of {preview.albums}
              </span>
              <button
                type="button"
                className={PAGE_BUTTON}
                disabled={busy || offset === 0}
                onClick={() => onPage(Math.max(0, offset - RESEARCH_PAGE))}
              >
                Previous albums
              </button>
              <button
                type="button"
                className={PAGE_BUTTON}
                disabled={busy || offset + preview.rows.length >= preview.albums}
                onClick={() => onPage(offset + preview.rows.length)}
              >
                Next albums
              </button>
            </div>
          )}
        </div>
      )}

      {preview.exclusions.length > 0 && (
        <div>
          <h3 className="font-medium">Left out</h3>
          <ul aria-label="Left out" className="text-fg-2 space-y-1">
            {preview.exclusions.map((group) => {
              const more = group.albums - group.sample.length;
              return (
                <li key={group.reason}>
                  {counted(group.albums, "album")}: {REASON_WORDS[group.reason]}
                  <span className="block text-xs text-fg-3 break-words">
                    {group.sample.map((s) => s.title).join(", ")}
                    {more > 0 && ` and ${more} more`}
                  </span>
                </li>
              );
            })}
          </ul>
          {preview.exclusions.some((g) => g.reason === "no_attempt" || g.reason === "attempt_failed") && (
            <p className="mt-1 text-xs text-fg-3">
              To have an album looked up, open it and look it up there, or use “Identify all” on the Unidentified album
              check in Review, which also saves the matches it finds.
            </p>
          )}
        </div>
      )}
    </>
  );
}
