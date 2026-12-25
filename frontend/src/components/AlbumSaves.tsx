/**
 * The saves of approved changes: their section of Activity, and the sentence
 * said when one ends with neither it nor its dialog open.
 */
import { useId, useState } from "react";
import { useNavigate, useLocation } from "react-router-dom";

import { useAlbumSave, useAlbumSaves, useDismissSave } from "@/hooks/useAlbumSaves";
import { useActivityPanel } from "@/lib/activityPanel";
import { openAlbumChanges, useAlbumChanges } from "@/lib/albumChanges";
import { changeResults, isOpen, isResolved, SAVE_STATE_WORDS } from "@/lib/albumSave";
import { errorText } from "@/lib/errors";
import { withoutFinding } from "@/lib/libraryLinks";
import { fmtRelative } from "@/lib/relativeTime";
import type { AlbumSave, SaveState } from "@/lib/types";

const BUTTON =
  "h-7 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 transition inline-flex items-center " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent disabled:opacity-60";

const TONE: Record<SaveState, string> = {
  running: "text-accent border-accent/40 bg-accent-soft",
  confirmed: "text-ok border-ok/40 bg-ok/10",
  partly_saved: "text-warn border-warn/40 bg-warn-soft",
  failed: "text-err border-err/40 bg-err/10",
  unfinished: "text-warn border-warn/40 bg-warn-soft",
};

/** One sentence when a save's state differs from the one last seen. While
 *  `quiet`, changes are seen and dropped, so they are not said later. */
function useChangedSave(saves: readonly AlbumSave[] | undefined, quiet = false): string {
  const [seen, setSeen] = useState<{ saves?: readonly AlbumSave[]; said: string }>({ said: "" });
  // Adjusted while rendering, as the list arrives.
  if (saves && saves !== seen.saves) {
    const before = seen.saves && new Map(seen.saves.map((s) => [s.save_id, s.state]));
    const changed = before ? saves.filter((s) => before.get(s.save_id) !== s.state) : [];
    setSeen({
      saves,
      said: changed.length
        ? changed.map((s) => `${s.album.title}: ${SAVE_STATE_WORDS[s.state]}.`).join(" ")
        : seen.said,
    });
  }
  if (quiet && seen.said) setSeen({ saves: seen.saves, said: "" });
  return quiet ? "" : seen.said;
}

export function AlbumSavesSection({ onNavigate }: { onNavigate: () => void }) {
  const id = useId();
  const { data, isError } = useAlbumSaves();
  const saves = data?.saves ?? [];
  const said = useChangedSave(data?.saves);
  return (
    <>
      <p role="status" aria-label="Album save status" className="sr-only">
        {said}
      </p>
      {isError && !data && <p className="text-xs text-warn">The album saves could not be read.</p>}
      {saves.length > 0 && (
        <section
          aria-labelledby={id}
          data-activity="saves"
          className="rounded-md border border-line bg-panel-2 px-3 py-2.5"
        >
          <h3 id={id} className="text-sm font-medium">
            Album saves
          </h3>
          <ul className="mt-2 rounded border border-line bg-panel divide-y divide-line">
            {saves.map((s) => (
              <SaveEntry key={s.save_id} save={s} onNavigate={onNavigate} />
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

/** Go to an album and show one of its saves. */
export function useOpenSave(onNavigate: () => void) {
  const navigate = useNavigate();
  const location = useLocation();
  return (albumId: string, saveId: string) => {
    onNavigate();
    const onLibrary = location.pathname.startsWith("/library");
    navigate(`/library/${encodeURIComponent(albumId)}${onLibrary ? withoutFinding(location.search) : ""}`);
    // After the page left has closed its own dialog.
    setTimeout(() => openAlbumChanges(albumId, { kind: "show_save", saveId }), 0);
  };
}

/** What became of each change of one save, read when shown. */
export function SaveChanges({ id, saveId }: { id?: string; saveId: string }) {
  const whole = useAlbumSave(saveId);
  return (
    <>
      <ul id={id}>
        {changeResults(whole.data?.save.steps ?? []).map((line) => (
          <li key={line.key} className="break-words">
            <span className="text-fg-2">{line.name}</span>
            <span className="text-fg-3">: {line.result}</span>
          </li>
        ))}
      </ul>
      {whole.isError && <p className="text-warn">The changes could not be read.</p>}
    </>
  );
}

function SaveEntry({ save, onNavigate }: { save: AlbumSave; onNavigate: () => void }) {
  const changesId = useId();
  const openSave = useOpenSave(onNavigate);
  const dismiss = useDismissSave();
  const [asked, setAsked] = useState<boolean | null>(null);
  // What waits for the collector is shown open.
  const expanded = asked ?? !isResolved(save);
  const title = save.album.title;
  const open = () => openSave(save.album_id, save.save_id);
  return (
    <li className="px-2 py-1.5 text-xs space-y-1">
      <div className="flex items-center gap-2 min-w-0">
        <span className={`inline-flex items-center h-5 px-1.5 rounded border whitespace-nowrap ${TONE[save.state]}`}>
          {SAVE_STATE_WORDS[save.state]}
        </span>
        <span className="flex-1 min-w-0 truncate text-fg">{title}</span>
        <time className="text-fg-4 shrink-0" dateTime={save.approved_at}>
          {fmtRelative(save.approved_at)}
        </time>
      </div>
      {save.other_library && <p className="text-fg-3">Belongs to another library.</p>}
      {expanded && <SaveChanges id={changesId} saveId={save.save_id} />}
      {dismiss.isError && <p className="text-err">{errorText(dismiss.error, "Could not dismiss it.")}</p>}
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          className={BUTTON}
          aria-expanded={expanded}
          aria-controls={expanded ? changesId : undefined}
          onClick={() => setAsked(!expanded)}
        >
          {expanded ? "Hide changes" : "Show changes"}
        </button>
        <button type="button" className={BUTTON} aria-label={`Open the save of ${title}`} onClick={open}>
          Open
        </button>
        {!isOpen(save) && !isResolved(save) && (
          <button
            type="button"
            className={BUTTON}
            disabled={dismiss.isPending}
            aria-label={`Dismiss the save of ${title}`}
            onClick={() => dismiss.mutate(save.save_id)}
          >
            Dismiss
          </button>
        )}
      </div>
    </li>
  );
}

/** For a save that ends while nothing that shows it is open: those say their
 *  own. */
export function AlbumSaveAnnouncer() {
  const panel = useActivityPanel();
  const dialog = useAlbumChanges();
  const { data } = useAlbumSaves();
  const said = useChangedSave(data?.saves, panel.open || !!dialog);
  return (
    <p role="status" aria-label="Save progress" aria-live="polite" className="sr-only">
      {said}
    </p>
  );
}
