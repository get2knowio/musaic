/**
 * The preview of the automation rule and the one control that activates it
 * (spec 020, FR-003, FR-004). Opening it looks nothing up and activates
 * nothing. It is read anew on every opening and by no event.
 */
import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";

import { useActivateAutomation, useAutomationPreview } from "@/hooks/useAutomation";
import { useReturnFocus } from "@/hooks/useReturnFocus";
import { ApiError } from "@/lib/api";
import {
  EFFECT_WORDS,
  LOOKUP_WORDS,
  NEVER_WORDS,
  STOP_WORDS,
  TIMING_WORDS,
  albumsText,
  excludedLines,
} from "@/lib/automationWords";
import { errorText } from "@/lib/errors";

const BUTTON =
  "h-auto min-h-8 py-1 px-3 border border-line rounded text-sm hover:bg-bg-3 transition " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const PRIMARY =
  "h-auto min-h-8 py-1 px-3 rounded bg-accent text-accent-fg text-sm font-medium hover:opacity-90 disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";

export default function AutomationRuleDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const focus = useReturnFocus();
  return (
    <Dialog.Root open={open} onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-[60] bg-black/50" />
        <Dialog.Content
          className="fixed left-1/2 top-1/2 z-[60] -translate-x-1/2 -translate-y-1/2 w-[min(560px,95vw)] max-h-[92vh] bg-panel border border-line rounded-md shadow-sheet outline-none flex flex-col text-sm"
          onPointerDownOutside={(e) => e.preventDefault()}
          {...focus}
        >
          <Body onClose={onClose} />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

const reasonOf = (err: unknown) =>
  err instanceof ApiError ? ((err.body as { reason?: unknown } | null)?.reason ?? null) : null;

function List({ title, lines }: { title: string; lines: string[] }) {
  return (
    <div>
      <p className="font-medium">{title}</p>
      <ul aria-label={title} className="list-disc pl-5 text-fg-2">
        {lines.map((line) => (
          <li key={line} className="break-words">
            {line}
          </li>
        ))}
      </ul>
    </div>
  );
}

function Body({ onClose }: { onClose: () => void }) {
  const query = useAutomationPreview(true);
  const preview = query.data;
  const activate = useActivateAutomation();
  const [changed, setChanged] = useState(false);

  const confirm = () => {
    if (!preview) return;
    setChanged(false);
    activate.mutate(preview.digest, {
      onSuccess: onClose,
      onError: (err) => {
        // What was read no longer holds: read it anew and ask again.
        if (reasonOf(err) === "preview_changed") {
          setChanged(true);
          void query.refetch();
        }
      },
    });
  };
  const words = (keys: string[], of: Record<string, string>) => keys.map((k) => of[k] ?? k);
  const excluded = preview ? excludedLines(preview.excluded) : [];

  return (
    <>
      <Dialog.Title className="px-4 pt-3 pb-2 font-semibold text-md border-b border-line">
        Activate intelligent automation for this library?
      </Dialog.Title>
      {/* Focusable, so that the keyboard can scroll it where it does not fit. */}
      <div
        tabIndex={0}
        role="group"
        aria-label="What the rule does"
        className="flex-1 min-h-0 overflow-y-auto px-4 py-3 space-y-3 focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent"
      >
        <Dialog.Description>
          {preview ? `${preview.rule.name}. ` : ""}When exactly one release fits an album, Musaic records that
          release as its confirmed match, by itself.
        </Dialog.Description>
        {query.isError && (
          <p role="alert" className="text-err">
            The preview could not be read: {errorText(query.error, "Try again.")}
          </p>
        )}
        {!preview && !query.isError && <p className="text-fg-3">Counting the albums…</p>}
        {preview && (
          <>
            <div>
              <p className="font-medium">Which albums</p>
              <p className="text-fg-2">
                An album qualifies only when exactly one release fits: the album artist and title agree with the
                files' own tags, the release has as many tracks as there are files on each disc, every file is
                paired with a track in the same order with an agreeing title, and every duration is known and
                close. Anything else is left for Review, unchanged.
              </p>
              <p className="text-fg-2">
                {albumsText(preview.eligible)} in this library could be evaluated.
                {excluded.length === 0 ? " None is excluded." : " Excluded:"}
              </p>
              {excluded.length > 0 && (
                <ul aria-label="Excluded albums" className="list-disc pl-5 text-fg-2">
                  {excluded.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
              )}
            </div>
            <List title="When it runs" lines={words(preview.timing, TIMING_WORDS)} />
            <List title="What it changes" lines={words(preview.effects, EFFECT_WORDS)} />
            <List title="What it never does" lines={words(preview.never, NEVER_WORDS)} />
            <List title="What it looks up" lines={words(preview.lookups, LOOKUP_WORDS)} />
            <List title="What stops it" lines={words(preview.stops, STOP_WORDS)} />
            <p className="text-fg-2">
              Activating changes no album now. Albums already in the library are only evaluated if you ask for
              Run now.
            </p>
          </>
        )}
        {changed && (
          <p role="alert" className="text-warn">
            What would be activated has changed. Read it again, then activate.
          </p>
        )}
        {activate.isError && !changed && (
          <p role="alert" className="text-err">
            It was not activated: {errorText(activate.error, "Try again.")}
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
          disabled={!preview || activate.isPending || query.isFetching}
          onClick={confirm}
        >
          Activate for this library
        </button>
      </div>
    </>
  );
}
