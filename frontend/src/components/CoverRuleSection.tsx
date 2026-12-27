/**
 * The cover rule in Settings (spec 021): where it stands, with only what can be
 * done from there. It is separate from the cleanup mode and from the
 * automation rule; Manual offers none of it.
 */
import { useEffect, useId, useRef, useState } from "react";

import CoverListDialog from "@/components/CoverListDialog";
import CoverRuleDialog from "@/components/CoverRuleDialog";
import {
  useCoverRuleStatus,
  useDeactivateCoverRule,
  usePauseCoverRule,
  useResumeCoverRule,
} from "@/hooks/useCoverRule";
import { coverStatusLine, recoveryText } from "@/lib/coverWords";
import { errorText } from "@/lib/errors";
import { scanTime } from "@/lib/scanSummary";

const BUTTON =
  "h-auto min-h-8 max-w-full break-words py-1 px-3 border border-line rounded text-sm hover:bg-bg-3 transition disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";

export default function CoverRuleSection() {
  const heading = useId();
  const query = useCoverRuleStatus();
  // An answer with no state is not a status.
  const status = query.data?.state ? query.data : undefined;
  const pause = usePauseCoverRule();
  const resume = useResumeCoverRule();
  const off = useDeactivateCoverRule();
  const [asking, setAsking] = useState(false);
  const [list, setList] = useState<{ runId: string | null } | null>(null);
  const state = status?.state;
  const line = useRef<HTMLParagraphElement>(null);
  // The button pressed goes away with the state it belonged to.
  const acted = useRef(false);
  useEffect(() => {
    const later = setTimeout(() => {
      if (acted.current && document.activeElement === document.body) line.current?.focus();
    });
    return () => clearTimeout(later);
  }, [state, asking, list]);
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
  const waiting = status?.lists ?? [];
  return (
    <section
      aria-labelledby={heading}
      className="border border-line rounded-md bg-panel-2 px-4 py-3 mb-6 space-y-2 text-sm"
    >
      <h3 id={heading} className="font-medium">
        Cover rule
      </h3>
      <p className="text-xs text-fg-3">
        Adds the front cover of the confirmed release to albums that have none. Turning it on only prepares lists:
        files change only when you approve a list, and each album can be restored while its files stay unedited.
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
            {coverStatusLine(status, status.activatedAt ? scanTime(status.activatedAt) : null)}
          </p>
          {(status.recovery?.bytes ?? 0) > 0 && (
            <p className="text-fg-2">{recoveryText(status.recovery.bytes, status.recovery.runs)}</p>
          )}
          <div className="flex flex-wrap items-center gap-2">
            {(state === "off" || state === "lapsed" || state === "unreadable") &&
              button("Preview and turn on…", () => setAsking(true))}
            {state === "active" &&
              waiting.length > 0 &&
              button("Review the waiting list…", () => setList({ runId: waiting[0]! }))}
            {state === "active" && button("Pause", () => pause.mutate(undefined), pause.isPending)}
            {state === "paused" && button("Resume", () => resume.mutate(undefined), resume.isPending)}
            {state === "active" && button("Prepare a list now…", () => setList({ runId: null }))}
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
      <CoverRuleDialog open={asking} onClose={() => setAsking(false)} />
      <CoverListDialog
        open={list !== null}
        runId={list?.runId ?? null}
        scope="library"
        onClose={() => setList(null)}
      />
    </section>
  );
}
