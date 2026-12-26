/**
 * Assisted or Manual, kept by the server (spec 014), and below it, apart from
 * the mode, research after scans (spec 019).
 */
import { useEffect, useId, useRef, useState } from "react";
import { toast } from "sonner";

import ResearchAfterScanDialog from "@/components/ResearchAfterScanDialog";
import { useCleanupMode, useSetCleanupMode } from "@/hooks/useCleanupMode";
import {
  useCancelWaitingAfterScan,
  useDisableResearchAfterScan,
  useResearchAfterScan,
} from "@/hooks/useResearchAfterScan";
import { useResearchBatches } from "@/hooks/useResearchBatches";
import { PAUSED_WORDS } from "@/lib/afterScanWords";
import { errorText } from "@/lib/errors";
import { scanTime } from "@/lib/scanSummary";
import { FOCUS_TARGET_ATTR } from "@/lib/settingsSections";
import type { CleanupMode } from "@/lib/types";

const MODES: { value: CleanupMode | "automatic"; label: string; help: string }[] = [
  {
    value: "assisted",
    label: "Assisted",
    help: "Musaic proposes changes and ticks the ones it trusts. Nothing is saved until you approve it.",
  },
  {
    value: "manual",
    label: "Manual",
    help: "Every preview opens with nothing ticked, and several albums are never changed at once.",
  },
  { value: "automatic", label: "Automatic", help: "Not available yet." },
];

export default function CleanupModePanel() {
  return (
    <>
      <Mode />
      <ResearchAfterScans />
    </>
  );
}

const BUTTON =
  "h-8 px-3 border border-line rounded text-sm hover:bg-bg-3 transition disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";

function ResearchAfterScans() {
  const heading = useId();
  const query = useResearchAfterScan();
  const status = query.data;
  const off = useDisableResearchAfterScan();
  const cancel = useCancelWaitingAfterScan();
  const batches = useResearchBatches().data;
  const waiting = (Array.isArray(batches) ? batches : [])
    .filter((b) => b.origin === "after_scan")
    .reduce((n, b) => n + (b.counts.queued ?? 0), 0);
  const [asking, setAsking] = useState(false);
  // The button pressed goes away with the state it belonged to: the focus
  // goes to the line that says how things stand.
  const line = useRef<HTMLParagraphElement>(null);
  const state = status?.state;
  // It goes later than the answer (the event's refresh), and the dialog gives
  // the focus back on a timer: so look after each change, and after those.
  const acted = useRef(false);
  useEffect(() => {
    const later = setTimeout(() => {
      if (acted.current && document.activeElement === document.body) line.current?.focus();
    });
    return () => clearTimeout(later);
  }, [state, asking, waiting]);
  return (
    <section
      aria-labelledby={heading}
      className="border border-line rounded-md bg-panel-2 px-4 py-3 mb-6 space-y-2 text-sm"
    >
      <h3 id={heading} className="font-medium">
        Research after scans
      </h3>
      <p className="text-xs text-fg-3">
        After each scan you start, look the new albums up and queue what cannot be settled for an assistant.
        Nothing is changed without your approval. This is separate from the mode above.
      </p>
      {query.isError && !status && (
        <p role="alert" className="text-err">
          Could not read this setting: {errorText(query.error, "Try again.")}
        </p>
      )}
      {status && (
        <>
          <p
            ref={line}
            tabIndex={-1}
            className="rounded break-words focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
          >
            {state === "on" &&
              `On${status.consentedAt ? `, since ${scanTime(status.consentedAt)}` : ""}, for ${status.assistants
                .map((a) => a.name)
                .join(", ")}.`}
            {state === "paused" &&
              `Paused: ${status.pausedReason ? PAUSED_WORDS[status.pausedReason] : "what was agreed to changed"}. Nothing is sent until you agree again.`}
            {state === "off" && "Off."}
          </p>
          {status.unreadable && (
            <p className="text-warn">
              The recorded choice could not be read, so it is off. Turning it on records it anew.
            </p>
          )}
          {state !== "on" && !status.canEnable && (
            <p className="text-fg-3">
              {status.assistants.length === 0
                ? "To turn this on, connect an assistant that may take research work first (Settings → Assistants)."
                : "To turn this on, choose a library folder first."}
            </p>
          )}
          <div className="flex flex-wrap items-center gap-2">
            {state !== "on" && status.canEnable && (
              <button
                type="button"
                className={BUTTON}
                onClick={() => {
                  acted.current = true;
                  setAsking(true);
                }}
              >
                {state === "paused" ? "Agree again…" : "Turn on…"}
              </button>
            )}
            {(state === "on" || state === "paused") && (
              <button
                type="button"
                className={BUTTON}
                disabled={off.isPending}
                onClick={() => {
                  acted.current = true;
                  off.mutate(undefined);
                }}
              >
                Turn off
              </button>
            )}
          </div>
          {off.isError && (
            <p role="alert" className="text-err">
              It was not turned off: {errorText(off.error, "Try again.")}
            </p>
          )}
          {state !== "on" && waiting > 0 && (
            <div className="flex flex-wrap items-center gap-2">
              <p className="text-fg-2">
                {waiting} {waiting === 1 ? "request" : "requests"} sent after scans{" "}
                {waiting === 1 ? "is" : "are"} still waiting.
              </p>
              <button
                type="button"
                className={BUTTON}
                disabled={cancel.isPending}
                onClick={() => {
                  acted.current = true;
                  cancel.mutate(undefined, {
                    onSuccess: ({ cancelled }) =>
                      toast.success(`Cancelled ${cancelled} waiting ${cancelled === 1 ? "request" : "requests"}.`, {
                        duration: 4000,
                      }),
                    onError: (err) => toast.error(errorText(err, "Could not cancel the requests"), { duration: 4000 }),
                  });
                }}
              >
                Cancel waiting requests
              </button>
            </div>
          )}
        </>
      )}
      <ResearchAfterScanDialog open={asking} onClose={() => setAsking(false)} />
    </section>
  );
}

function Mode() {
  const mode = useCleanupMode();
  const save = useSetCleanupMode();
  const name = useId();
  return (
    <section className="border border-line rounded-md bg-panel-2 overflow-hidden mb-6">
      <fieldset className="px-4 py-3 space-y-2">
        <legend className="sr-only">Cleanup mode</legend>
        {MODES.map((m) => {
          const id = `${name}-${m.value}`;
          const unavailable = m.value === "automatic";
          return (
            <div key={m.value} className="flex items-start gap-2">
              <input
                id={id}
                type="radio"
                name={name}
                className="mt-1 accent-[var(--accent)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
                checked={mode === m.value}
                disabled={unavailable || save.isPending}
                aria-describedby={`${id}-help`}
                {...(mode === m.value ? { [FOCUS_TARGET_ATTR]: true } : {})}
                onChange={() => {
                  if (m.value !== "automatic") save.mutate(m.value);
                }}
              />
              <div className="min-w-0">
                <label htmlFor={id} className="block text-sm font-medium">
                  {m.label}
                </label>
                <p id={`${id}-help`} className="text-xs text-fg-3">
                  {m.help}
                </p>
              </div>
            </div>
          );
        })}
        {save.isError && (
          <p role="alert" className="text-sm text-err">
            The mode was not changed: {errorText(save.error, "Try again.")}
          </p>
        )}
      </fieldset>
    </section>
  );
}
