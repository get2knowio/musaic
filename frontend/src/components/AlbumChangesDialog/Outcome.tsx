/**
 * What became of one save. It goes on when this is closed, and is read again
 * on each `AlbumSaveChanged`.
 */
import { useEffect, useId, useRef } from "react";
import { useQueryClient } from "@tanstack/react-query";

import { BUTTON } from "./style";
import RewriteWarnings from "@/components/DetailSheet/RewriteWarnings";
import { ALBUM_SAVES_KEY, useDismissSave, useReconcileSave } from "@/hooks/useAlbumSaves";
import { changeResults, isResolved, SAVE_STATE_WORDS } from "@/lib/albumSave";
import { errorText } from "@/lib/errors";
import type { AlbumSave } from "@/lib/types";

export default function Outcome({
  save,
  onBack,
  onOutstanding,
}: {
  save: AlbumSave;
  onBack: () => void;
  onOutstanding: () => void;
}) {
  const id = useId();
  const qc = useQueryClient();
  const reconcile = useReconcileSave();
  const dismiss = useDismissSave();
  const keep = (r: { save: AlbumSave }) => qc.setQueryData([...ALBUM_SAVES_KEY, "one", r.save.save_id], r);

  // Opening an unfinished save accounts for it from the files.
  const unfinished = save.state === "unfinished" && !save.other_library;
  const asked = useRef(false);
  const check = () => reconcile.mutate(save.save_id, { onSuccess: keep });
  useEffect(() => {
    if (!unfinished || asked.current) return;
    asked.current = true;
    check();
  });

  const ended = save.state !== "running" && save.state !== "unfinished";
  const failure = reconcile.error ?? dismiss.error;
  return (
    <section aria-labelledby={id} className="space-y-2 text-sm">
      <h3 id={id} className="font-semibold">
        {SAVE_STATE_WORDS[save.state]}
      </h3>
      {save.state === "running" && <p>You can close this. The save goes on, and Activity shows what became of it.</p>}
      {save.other_library && (
        <p>This save belongs to another library. Nothing is checked or written until that library is chosen.</p>
      )}
      <ul className="border border-line rounded-md bg-panel-2">
        {changeResults(save.steps ?? []).map((line) => (
          <li key={line.key} className="px-3 py-1.5 border-b border-line last:border-b-0">
            <span className="block font-medium break-words">{line.name}</span>
            <span className="block text-fg-2">{line.result}</span>
          </li>
        ))}
      </ul>
      <RewriteWarnings warnings={save.warnings ?? []} />
      {failure && <p className="text-err">{errorText(failure, "That did not work.")}</p>}
      <div className="flex flex-wrap items-center gap-2">
        {unfinished && (
          <button type="button" className={BUTTON} aria-disabled={reconcile.isPending} onClick={check}>
            Check the files
          </button>
        )}
        {(save.state === "partly_saved" || save.state === "failed") && !save.other_library && (
          <button type="button" className={BUTTON} onClick={onOutstanding}>
            Preview what is outstanding
          </button>
        )}
        {ended && !isResolved(save) && (
          <button type="button" className={BUTTON} onClick={() => dismiss.mutate(save.save_id, { onSuccess: keep })}>
            Dismiss
          </button>
        )}
        {save.state !== "running" && (
          <button type="button" className={BUTTON} onClick={onBack}>
            Back to the comparison
          </button>
        )}
      </div>
    </section>
  );
}
