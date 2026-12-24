/**
 * The files on disk and each held edition, one row each: a table with row and
 * column headers that stacks into a list when the dialog is narrow. A gap in
 * what was observed reads "Unknown", in words.
 */
import EditionArt from "./EditionArt";
import { BUTTON, editionLabel } from "./style";
import { coverUrl } from "@/lib/api";
import { reasonText, READING, UNKNOWN_ATTRIBUTE } from "@/lib/editionWords";
import type { Album, Edition, HeldEditions } from "@/lib/types";

const UNKNOWN = "Unknown";

const clock = (ms: number | null) => {
  if (ms === null) return UNKNOWN;
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};

const count = (n: number) => `${n} ${n === 1 ? "track" : "tracks"}`;

// Stacked when narrow: the headers are still there for a screen reader, and
// each cell says which column it is.
const CELL =
  "block @2xl:table-cell align-top py-1 @2xl:py-2 px-3 min-w-0 break-words before:content-[attr(data-label)] before:block before:text-xs before:text-fg-4 @2xl:before:hidden";
const ROW = "block @2xl:table-row border-b border-line py-2 @2xl:py-0";

function Artwork({ albumId, edition }: { albumId: string; edition: Edition }) {
  if (edition.art.state === "held") {
    return <EditionArt albumId={albumId} reference={edition.release_id} alt={`Artwork of the edition ${editionLabel(edition)}`} />;
  }
  if (edition.art.state === "none") return <span>No artwork</span>;
  return (
    <span>
      {UNKNOWN}
      {edition.art.reason ? ` (${edition.art.reason})` : ""}
    </span>
  );
}

function Tracks({ held, edition }: { held: HeldEditions; edition: Edition }) {
  const files = new Map(held.files.map((f) => [f.file, f]));
  const paired = new Map(edition.comparison.paired.map((p) => [`${p.disc}-${p.number}`, p]));
  const many = new Set(edition.tracks.map((t) => t.disc)).size > 1;
  return (
    <details className="mt-1">
      <summary className="cursor-pointer text-xs text-accent rounded focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent">
        Titles and lengths
      </summary>
      <div className="overflow-x-auto" tabIndex={0} role="group" aria-label="Track by track, scrollable">
        <table className="w-full text-xs mt-1" aria-label={`Track by track: ${editionLabel(edition)}`}>
          <thead>
            <tr className="text-left text-fg-4">
              <th scope="col" className="pr-2 font-normal">#</th>
              <th scope="col" className="pr-2 font-normal">On the edition</th>
              <th scope="col" className="pr-2 font-normal">Length</th>
              <th scope="col" className="pr-2 font-normal">Your file</th>
              <th scope="col" className="font-normal">Length</th>
            </tr>
          </thead>
          <tbody>
            {edition.tracks.map((t) => {
              const p = paired.get(`${t.disc}-${t.number}`);
              const file = p ? files.get(p.file) : undefined;
              return (
                <tr key={`${t.disc}-${t.position}`} className="align-top">
                  <th scope="row" className="pr-2 text-left font-normal">
                    {many ? `${t.disc}.${t.number}` : t.number}
                  </th>
                  <td className="pr-2 break-words">{t.title ?? UNKNOWN}</td>
                  <td className="pr-2">{clock(t.duration_ms)}</td>
                  <td className="pr-2 break-all">
                    {p ? (p.title_differs ? `${file?.title ?? p.file} (title differs)` : (file?.title ?? p.file)) : "Not on disk"}
                  </td>
                  <td>{p ? clock(file?.duration_s != null ? file.duration_s * 1000 : null) : ""}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </details>
  );
}

function Findings({ held, edition }: { held: HeldEditions; edition: Edition }) {
  const c = edition.comparison;
  const unknown = c.unknown.map((u) => UNKNOWN_ATTRIBUTE[u]);
  const many = c.disc_counts.length > 1;
  return (
    <>
      <p className="font-medium">{READING[c.reading]}</p>
      <ul className="text-xs text-fg-3">
        {c.reasons.map((r) => (
          <li key={r.code}>{reasonText(r)}</li>
        ))}
        {c.missing_on_disk.length > 0 && (
          <li>
            Not on disk:{" "}
            {c.missing_on_disk
              .map((m) => `${many ? `${m.disc}.` : ""}${m.number}. ${m.title ?? "untitled"}`)
              .join(", ")}
          </li>
        )}
        {c.extra_on_disk.length > 0 && <li>Not on this edition: {c.extra_on_disk.join(", ")}</li>}
        {many &&
          c.disc_counts.map((d) => (
            <li key={d.disc}>
              Disc {d.disc}: {count(d.edition)} on the edition, {d.files} on disk
            </li>
          ))}
        {unknown.length > 0 && <li>Unknown: {unknown.join(", ")}</li>}
      </ul>
      <Tracks held={held} edition={edition} />
    </>
  );
}

export default function Comparison({
  held,
  album,
  onChoose,
}: {
  held: HeldEditions;
  album: Album | null;
  /** Absent when no changes are on offer. */
  onChoose: ((releaseId: string) => void) | null;
}) {
  const seconds = held.files.reduce((n, f) => n + (f.duration_s ?? 0), 0);
  const columns = ["Edition", "Released", "Pressing", "Tracks", "Artwork", "Compared with your files"];
  return (
    <div className="@container">
      <table role="table" className="block @2xl:table w-full text-sm table-fixed" aria-label="Editions beside your files">
        <thead className="sr-only @2xl:not-sr-only">
          <tr role="row" className="text-left text-xs text-fg-4">
            {columns.map((c) => (
              <th key={c} scope="col" role="columnheader" className="px-3 py-1 font-normal">
                {c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="block @2xl:table-row-group">
          <tr role="row" className={`${ROW} bg-bg-2`}>
            <th scope="row" role="rowheader" className={`${CELL} text-left`}>
              Your files
              {album?.title && <span className="block font-normal text-xs text-fg-3">{album.title}</span>}
            </th>
            <td role="cell" data-label="Released" className={CELL}>
              {album?.year ?? UNKNOWN}
            </td>
            <td role="cell" data-label="Pressing" className={CELL}>
              {UNKNOWN}
            </td>
            <td role="cell" data-label="Tracks" className={CELL}>
              {held.presence === "missing" ? UNKNOWN : count(held.files.length)}
              {seconds > 0 && <span className="block text-xs text-fg-3">{clock(seconds * 1000)}</span>}
            </td>
            <td role="cell" data-label="Artwork" className={CELL}>
              {album && (album.has_embedded_cover || album.cover_file !== null) && held.presence === "present" ? (
                <img src={coverUrl(album)} alt="Your artwork" className="w-20 h-20 object-contain rounded border border-line" />
              ) : (
                <span>{held.presence === "missing" ? UNKNOWN : "No artwork file"}</span>
              )}
            </td>
            <td role="cell" className="hidden @2xl:table-cell" />
          </tr>
          {held.editions.map((e) => (
            <tr role="row" key={e.release_id} className={ROW}>
              <th scope="row" role="rowheader" className={`${CELL} text-left`}>
                {editionLabel(e)}
                <span className="block font-normal text-xs text-fg-3">
                  {[e.artist, e.title].filter(Boolean).join(" — ")}
                </span>
                {e.matches_hint && <span className="block font-normal text-xs text-accent">Matches your hint</span>}
                {onChoose && (
                  <button
                    type="button"
                    className={`${BUTTON} mt-1 font-normal`}
                    aria-label={`See the changes for ${editionLabel(e)}`}
                    onClick={() => onChoose(e.release_id)}
                  >
                    See the changes
                  </button>
                )}
              </th>
              <td role="cell" data-label="Released" className={CELL}>
                {e.date ?? UNKNOWN}
              </td>
              <td role="cell" data-label="Pressing" className={CELL}>
                <span className="block">{[e.country ?? "Country unknown", e.format ?? "Format unknown"].join(", ")}</span>
                <span className="block text-xs text-fg-3">
                  {[...e.labels, ...e.catalog_numbers, e.barcode].filter(Boolean).join(" · ")}
                </span>
              </td>
              <td role="cell" data-label="Tracks" className={CELL}>
                {count(e.tracks.length)}
              </td>
              <td role="cell" data-label="Artwork" className={CELL}>
                <Artwork albumId={held.album_id} edition={e} />
              </td>
              <td role="cell" data-label="Compared with your files" className={CELL}>
                <Findings held={held} edition={e} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
