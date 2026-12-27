/**
 * The preview of the cover rule and the one control that turns it on (spec 021,
 * FR-002, FR-003). Opening it looks nothing up and turns nothing on. It is read
 * anew on every opening and by no event.
 */
import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";

import { useActivateCoverRule, useCoverRulePreview } from "@/hooks/useCoverRule";
import { useReturnFocus } from "@/hooks/useReturnFocus";
import { ApiError } from "@/lib/api";
import {
  EFFECT_WORDS,
  ELIGIBILITY_WORDS,
  EVIDENCE_WORDS,
  LIMIT_WORDS,
  NEVER_WORDS,
  RECOVERY_WORDS,
  STOP_WORDS,
  TIMING_WORDS,
} from "@/lib/coverWords";
import { errorText } from "@/lib/errors";

const BUTTON =
  "h-auto min-h-8 py-1 px-3 border border-line rounded text-sm hover:bg-bg-3 transition " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const PRIMARY =
  "h-auto min-h-8 py-1 px-3 rounded bg-accent text-accent-fg text-sm font-medium hover:opacity-90 disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";

export default function CoverRuleDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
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
  const query = useCoverRulePreview(true);
  const preview = query.data;
  const activate = useActivateCoverRule();
  const [changed, setChanged] = useState(false);

  const confirm = () => {
    if (!preview) return;
    setChanged(false);
    activate.mutate(preview.digest, {
      onSuccess: onClose,
      onError: (err) => {
        // What was read no longer holds: read it anew and ask again.
        if (reasonOf(err) === "rule_changed") {
          setChanged(true);
          void query.refetch();
        }
      },
    });
  };
  const words = (keys: string[], of: Record<string, string>) => keys.map((k) => of[k] ?? k);

  return (
    <>
      <Dialog.Title className="px-4 pt-3 pb-2 font-semibold text-md border-b border-line">
        Add missing covers for this library?
      </Dialog.Title>
      {/* Focusable, so that the keyboard can scroll it where it does not fit. */}
      <div
        tabIndex={0}
        role="group"
        aria-label="What the rule does"
        className="flex-1 min-h-0 overflow-y-auto px-4 py-3 space-y-3 focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent"
      >
        <Dialog.Description>
          Turning this on only prepares lists of albums that have no cover. Files change only when you approve a
          list.
        </Dialog.Description>
        {query.isError && (
          <p role="alert" className="text-err">
            The preview could not be read: {errorText(query.error, "Try again.")}
          </p>
        )}
        {!preview && !query.isError && <p className="text-fg-3">Reading the rule…</p>}
        {preview && (
          <>
            <List title="Which albums" lines={words(preview.eligibility, ELIGIBILITY_WORDS)} />
            <List title="Which image" lines={words(preview.evidence, EVIDENCE_WORDS)} />
            <List title="What it changes, once approved" lines={words(preview.effects, EFFECT_WORDS)} />
            <List title="How it can be put back" lines={words(preview.recovery, RECOVERY_WORDS)} />
            <div>
              <p className="font-medium">Where recovery information is kept</p>
              <p className="text-fg-2 break-all">{preview.recoveryLocation}</p>
            </div>
            <List title="When it runs" lines={words(preview.timing, TIMING_WORDS)} />
            <List title="What it never does" lines={words(preview.never, NEVER_WORDS)} />
            <List title="What it cannot promise" lines={words(preview.limits, LIMIT_WORDS)} />
            <List title="What stops it" lines={words(preview.stops, STOP_WORDS)} />
            <List title="Why an album is left alone" lines={preview.reasons.map((r) => r.text)} />
          </>
        )}
        {changed && (
          <p role="alert" className="text-warn">
            The rule has changed. Read it again, then turn it on.
          </p>
        )}
        {activate.isError && !changed && (
          <p role="alert" className="text-err">
            It was not turned on: {errorText(activate.error, "Try again.")}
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
          Turn on for this library
        </button>
      </div>
    </>
  );
}
