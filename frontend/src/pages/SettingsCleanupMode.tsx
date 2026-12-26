/**
 * The cleanup mode, kept by the server (spec 014), the automation rule of the
 * third mode (spec 020), the cover rule (spec 021) and, apart from the mode,
 * research after scans (spec 019).
 */
import { useEffect, useId, useRef, useState } from "react";
import { toast } from "sonner";

import AutomationRuleDialog from "@/components/AutomationRuleDialog";
import CoverRuleSection from "@/components/CoverRuleSection";
import AutomationRunNowDialog from "@/components/AutomationRunNowDialog";
import ResearchAfterScanDialog from "@/components/ResearchAfterScanDialog";
import {
  useAutomationRuns,
  useAutomationStatus,
  useDeactivateAutomation,
  usePauseAutomation,
  useResumeAutomation,
} from "@/hooks/useAutomation";
import { useCleanupMode, useSetCleanupMode } from "@/hooks/useCleanupMode";
import {
  useCancelWaitingAfterScan,
  useDisableResearchAfterScan,
  useResearchAfterScan,
} from "@/hooks/useResearchAfterScan";
import { useResearchBatches } from "@/hooks/useResearchBatches";
import { PAUSED_WORDS } from "@/lib/afterScanWords";
import { LAPSED_WORDS } from "@/lib/automationWords";
import { errorText } from "@/lib/errors";
import { scanTime } from "@/lib/scanSummary";
import { FOCUS_TARGET_ATTR } from "@/lib/settingsSections";
import type { CleanupMode } from "@/lib/types";

const MODES: { value: CleanupMode; label: string; help: string }[] = [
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
  {
    value: "intelligent",
    label: "Intelligent automation",
    help: "As Assisted, and, once you activate it, Musaic may confirm the one release that fits an album. Nothing changes until you activate it.",
  },
];

export default function CleanupModePanel() {
  return (
    <>
      <Mode />
      <AutomationRule />
      <CoverRuleSection />
      <ResearchAfterScans />
    </>
  );
}

const BUTTON =
  "h-8 px-3 border border-line rounded text-sm hover:bg-bg-3 transition disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";

/** Where the rule stands, with only what can be done from there. */
function AutomationRule() {
  const heading = useId();
  const query = useAutomationStatus();
  const status = query.data;
  const runs = useAutomationRuns().data?.runs ?? [];
  const pause = usePauseAutomation();
  const resume = useResumeAutomation();
  const off = useDeactivateAutomation();
  const [asking, setAsking] = useState(false);
  const [running, setRunning] = useState(false);
  const state = status?.status;
  const line = useRef<HTMLParagraphElement>(null);
  // The button pressed goes away with the state it belonged to.
  const acted = useRef(false);
  useEffect(() => {
    const later = setTimeout(() => {
      if (acted.current && document.activeElement === document.body) line.current?.focus();
    });
    return () => clearTimeout(later);
  }, [state, asking, running]);
  const open = runs.some(
    (r) => r.kind === "run_now" && ["evaluating", "awaiting_approval", "running"].includes(r.state),
  );
  const failed = [pause, resume, off].find((m) => m.isError);
  const act = (run: () => void) => () => {
    acted.current = true;
    pause.reset();
    resume.reset();
    off.reset();
    run();
  };
  const button = (label: string, run: () => void, disabled = false) => (
    <button type="button" className={BUTTON} disabled={disabled} onClick={act(run)}>
      {label}
    </button>
  );
  return (
    <section
      aria-labelledby={heading}
      className="border border-line rounded-md bg-panel-2 px-4 py-3 mb-6 space-y-2 text-sm"
    >
      <h3 id={heading} className="font-medium">
        Automation rule
      </h3>
      <p className="text-xs text-fg-3">
        {status?.rule?.name ?? "Confirm a uniquely evidenced release"}: records the one release that fits an album
        as its confirmed match, in the catalog only. No file is written.
      </p>
      {query.isError && !status && (
        <p role="alert" className="text-err">
          Could not read the rule: {errorText(query.error, "Try again.")}
        </p>
      )}
      {status && (
        <>
          <p
            ref={line}
            tabIndex={-1}
            className="rounded break-words focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
          >
            {state === "off" && "Off. Choose Intelligent automation above to use it."}
            {state === "not_activated" && "Not activated. Musaic behaves as in Assisted until you activate the rule."}
            {state === "active" &&
              `Active${status.activatedAt ? ` since ${scanTime(status.activatedAt)}` : ""}. It runs after each scan you start.`}
            {state === "paused" &&
              "Paused. Nothing more is confirmed until you resume. A scan that finishes while paused is not evaluated later; Run now can cover its albums."}
            {state === "lapsed" &&
              `Stopped: ${status.lapsedReason ? LAPSED_WORDS[status.lapsedReason] : "what was agreed to changed"}. Look at the preview and activate again.`}
            {state === "unreadable" &&
              "The recorded activation could not be read, so the rule is inactive. Activating records it anew."}
            {state === "unavailable" &&
              "Unavailable: Musaic cannot tell reliably which matches you or the rule confirmed from those a lookup only saw, so the rule is not offered for this database."}
          </p>
          <div className="flex flex-wrap items-center gap-2">
            {(state === "not_activated" || state === "lapsed" || state === "unreadable") &&
              button("Preview and activate…", () => setAsking(true))}
            {state === "active" && button("Pause", () => pause.mutate(undefined), pause.isPending)}
            {state === "paused" && button("Resume", () => resume.mutate(undefined), resume.isPending)}
            {state === "active" &&
              button(open ? "Show the list…" : "Run now on the library…", () => setRunning(true))}
            {(state === "active" || state === "paused") &&
              button("Turn off", () => off.mutate(undefined), off.isPending)}
          </div>
          {failed && (
            <p role="alert" className="text-err">
              That did not work: {errorText(failed.error, "Try again.")}
            </p>
          )}
        </>
      )}
      <AutomationRuleDialog open={asking} onClose={() => setAsking(false)} />
      <AutomationRunNowDialog
        open={running}
        scope={{ scope: "library" }}
        count={null}
        onClose={() => setRunning(false)}
      />
    </section>
  );
}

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
          return (
            <div key={m.value} className="flex items-start gap-2">
              <input
                id={id}
                type="radio"
                name={name}
                className="mt-1 accent-[var(--accent)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
                checked={mode === m.value}
                disabled={save.isPending}
                aria-describedby={`${id}-help`}
                {...(mode === m.value ? { [FOCUS_TARGET_ATTR]: true } : {})}
                onChange={() => save.mutate(m.value)}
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
