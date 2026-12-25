/**
 * The one confirmation of research after scans (spec 019), opened from
 * Settings and from the "Research all" preview. It says what will happen
 * without a button press, what an assistant is given and who may take the
 * work; only "Turn on" records the choice, and it sends nothing by itself.
 */
import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";

import { useEnableResearchAfterScan, useResearchAfterScan } from "@/hooks/useResearchAfterScan";
import { ApiError } from "@/lib/api";
import { errorText } from "@/lib/errors";
import { sharedList } from "@/lib/researchWords";

/** What a request gives an assistant; no hint is sent after a scan. */
const SHARED = ["album_title", "artist", "track_titles", "file_names"];

const BUTTON =
  "h-8 px-3 border border-line rounded text-sm hover:bg-bg-3 transition " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const PRIMARY =
  "h-8 px-3 rounded bg-accent text-accent-fg text-sm font-medium hover:opacity-90 disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";

export default function ResearchAfterScanDialog({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  return (
    <Dialog.Root open={open} onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-[60] bg-black/50" />
        <Dialog.Content
          className="fixed left-1/2 top-1/2 z-[60] -translate-x-1/2 -translate-y-1/2 w-[min(520px,95vw)] max-h-[92vh] bg-panel border border-line rounded-md shadow-sheet outline-none flex flex-col text-sm"
          onPointerDownOutside={(e) => e.preventDefault()}
        >
          <Body onClose={onClose} />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Body({ onClose }: { onClose: () => void }) {
  const query = useResearchAfterScan();
  const status = query.data;
  const enable = useEnableResearchAfterScan();
  const [changed, setChanged] = useState(false);

  const confirm = () => {
    if (!status) return;
    setChanged(false);
    enable.mutate(status.assistantsFingerprint, {
      onSuccess: onClose,
      onError: (err) => {
        // What was shown no longer holds: read it anew and ask again. Any other
        // refusal (a restore running, no library folder) says so itself.
        const reason = err instanceof ApiError ? (err.body as { reason?: unknown } | null)?.reason : null;
        if (reason === "assistants_changed" || reason === "no_assistant") {
          setChanged(true);
          void query.refetch();
        }
      },
    });
  };
  const refused = enable.isError && !changed;

  return (
    <>
      <Dialog.Title className="px-4 pt-3 pb-2 font-semibold text-md border-b border-line">
        Send new albums to research after each scan?
      </Dialog.Title>
      {/* Focusable, so that the keyboard can scroll it where it does not fit. */}
      <div
        tabIndex={0}
        role="group"
        aria-label="What turning it on does"
        className="flex-1 min-h-0 overflow-y-auto px-4 py-3 space-y-2 focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent"
      >
        <Dialog.Description>
          After each scan you start, Musaic looks the new albums up in MusicBrainz and AcoustID without you
          pressing a button.
        </Dialog.Description>
        <p className="text-fg-2">
          The lookups send artist and album names to MusicBrainz, audio fingerprints to AcoustID when you have
          set an AcoustID key, and ask the Cover Art Archive whether there is a cover.
        </p>
        <p className="text-fg-2">
          What the lookups cannot settle is queued for an assistant. An assistant that takes a request is given
          the {sharedList(SHARED)}. No folder location is shared.
        </p>
        <div>
          <p className="font-medium">Who may take the work now</p>
          <ul aria-label="Assistants" className="text-fg-2">
            {status?.assistants.map((a) => (
              <li key={a.id} className="break-words">
                {a.name}
              </li>
            ))}
          </ul>
          <p className="text-fg-2">Any of them may take any of it, and may consult outside services while it works.</p>
        </div>
        <p className="text-fg-2">
          Requests wait until an assistant picks them up; one that does not listen has to be asked. Nothing is
          changed until you approve it.
        </p>
        <p className="text-fg-2">
          Turn it off at any time in Settings → Cleanup. It pauses by itself if the assistants, the library
          folder or the database change.
        </p>
        {status?.neverScanned && (
          <p className="text-warn">
            This library has not been scanned yet, so the first scan finds every album new and may send all of
            them.
          </p>
        )}
        {changed && (
          <p role="alert" className="text-warn">
            The assistants that may take the work changed. Check the list above, then confirm again.
          </p>
        )}
        {refused && (
          <p role="alert" className="text-err">
            It was not turned on: {errorText(enable.error, "Try again.")}
          </p>
        )}
      </div>
      <div className="flex flex-wrap justify-end gap-2 px-4 py-2 border-t border-line">
        <button type="button" className={BUTTON} onClick={onClose}>
          Cancel
        </button>
        <button
          type="button"
          className={PRIMARY}
          disabled={!status?.canEnable || enable.isPending || query.isFetching}
          onClick={confirm}
        >
          Turn on
        </button>
      </div>
    </>
  );
}
