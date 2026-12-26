/**
 * The automation rule in Activity (spec 020, FR-030): where it stands, pause
 * and resume, and each run with what it decided about each album and why.
 */
import { useState } from "react";
import { Link, useLocation } from "react-router-dom";

import {
  useAutomationRun,
  useAutomationRuns,
  useAutomationStatus,
  usePauseAutomation,
  useResumeAutomation,
} from "@/hooks/useAutomation";
import { useKeptFocus } from "@/hooks/useKeptFocus";
import {
  LAPSED_WORDS,
  countsSentence,
  evidenceText,
  outcomeText,
  releaseText,
  runKindText,
  runStateText,
} from "@/lib/automationWords";
import { errorText } from "@/lib/errors";
import { withoutFinding } from "@/lib/libraryLinks";
import { scanTime } from "@/lib/scanSummary";
import type { AutomationRun, AutomationRunState, AutomationStatus } from "@/lib/types";

const BUTTON =
  "h-auto min-h-7 py-0.5 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 transition disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const LINK = "text-accent hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent rounded-sm";
/** Runs and albums listed before "Show all". */
const RUNS_SHOWN = 5;
const ALBUMS_SHOWN = 50;

function statusLine(s: AutomationStatus): string {
  switch (s.status) {
    case "active":
      return "Active.";
    case "paused":
      return "Paused. Nothing more is confirmed until you resume.";
    case "lapsed":
      return `Stopped: ${s.lapsedReason ? LAPSED_WORDS[s.lapsedReason] : "what was agreed to changed"}. Activate it again in Settings.`;
    case "not_activated":
      return "Not activated.";
    case "unreadable":
      return "Inactive: the recorded activation could not be read.";
    case "unavailable":
      return "Unavailable for this database.";
    case "off":
      return "Off: another cleanup mode is chosen.";
  }
}

export default function AutomationRuns({ onNavigate }: { onNavigate: () => void }) {
  const status = useAutomationStatus().data;
  const query = useAutomationRuns();
  const runs = query.data?.runs ?? [];
  const pause = usePauseAutomation();
  const resume = useResumeAutomation();
  const [all, setAll] = useState(false);
  // Pause and Resume replace each other: focus stays in the card. Neither is
  // disabled while it runs, as a disabled button loses the focus.
  const focus = useKeptFocus<HTMLElement>();
  // With no run, only a rule that was activated has something to say.
  const inUse = status && ["active", "paused", "lapsed"].includes(status.status);
  if (runs.length === 0 && !inUse) return null;
  const failed = pause.isError ? pause : resume.isError ? resume : null;
  return (
    <section
      {...focus}
      tabIndex={-1}
      aria-labelledby="activity-automation-heading"
      data-activity="automation"
      className="rounded-md border border-line bg-panel-2 px-3 py-2.5 outline-none focus-visible:ring-2 focus-visible:ring-accent"
    >
      <h3 id="activity-automation-heading" className="text-sm font-medium">
        Automation rule
      </h3>
      <div className="mt-1 flex flex-wrap items-center gap-2 text-xs text-fg-3">
        {status && <p className="break-words">{statusLine(status)}</p>}
        {status?.status === "active" && (
          <button type="button" className={BUTTON} onClick={() => !pause.isPending && pause.mutate(undefined)}>
            Pause
          </button>
        )}
        {status?.status === "paused" && (
          <button type="button" className={BUTTON} onClick={() => !resume.isPending && resume.mutate(undefined)}>
            Resume
          </button>
        )}
      </div>
      {failed && (
        <p role="alert" className="text-xs text-err">
          That did not work: {errorText(failed.error, "Try again.")}
        </p>
      )}
      {query.isError && <p className="text-xs text-warn">The runs could not be loaded.</p>}
      {runs.length > 0 && (
        <ul aria-label="Automation runs" className="mt-2 rounded border border-line bg-panel divide-y divide-line">
          {(all ? runs : runs.slice(0, RUNS_SHOWN)).map((run) => (
            <Run key={run.id} run={run} rule={status?.rule?.name ?? ""} onNavigate={onNavigate} />
          ))}
        </ul>
      )}
      {!all && runs.length > RUNS_SHOWN && (
        <button type="button" className={`mt-2 ${BUTTON}`} onClick={() => setAll(true)}>
          Show all {runs.length} runs
        </button>
      )}
    </section>
  );
}

function Run({ run, rule, onNavigate }: { run: AutomationRun; rule: string; onNavigate: () => void }) {
  const [open, setOpen] = useState(false);
  const when = scanTime(run.createdAt);
  return (
    <li className="px-2 py-1.5 text-xs text-fg-3">
      <p className="text-fg-2 break-words">
        {runKindText(run)} · {when} · {runStateText(run)}
      </p>
      <p className="break-words">
        {rule && <span>{rule}. </span>}
        {countsSentence(run)}
      </p>
      <button type="button" className={`mt-1 ${BUTTON}`} aria-expanded={open} onClick={() => setOpen(!open)}>
        {open ? "Hide albums" : "Show albums"}
        <span className="sr-only"> of the run of {when}</span>
      </button>
      {open && <Albums id={run.id} state={run.state} when={when} onNavigate={onNavigate} />}
    </li>
  );
}

function Albums({
  id,
  state,
  when,
  onNavigate,
}: {
  id: string;
  state: AutomationRunState;
  when: string;
  onNavigate: () => void;
}) {
  const query = useAutomationRun(id);
  const [shown, setShown] = useState(ALBUMS_SHOWN);
  const location = useLocation();
  // On Library, keep its filters so closing the album lands on the same view.
  const onLibrary = location.pathname === "/library" || location.pathname.startsWith("/library/");
  const href = (album: string) =>
    `/library/${encodeURIComponent(album)}${onLibrary ? withoutFinding(location.search) : ""}`;
  if (query.isError) {
    return <p className="text-warn">The albums could not be loaded: {errorText(query.error, "Try again.")}</p>;
  }
  const albums = query.data?.albums;
  if (!albums) return <p>Loading…</p>;
  return (
    <>
      <ul aria-label={`Albums of the run of ${when}`} className="mt-1 divide-y divide-line border-t border-line">
        {albums.slice(0, shown).map((a, i) => (
          <li key={a.albumId ?? `gone-${i}`} className="py-1 break-words">
            {a.albumId ? (
              <Link to={href(a.albumId)} onClick={onNavigate} className={LINK}>
                {a.title}
              </Link>
            ) : (
              <span className="text-fg-2">{a.title}</span>
            )}
            {a.artist && <span> — {a.artist}</span>}
            <span className="block text-fg-2">{outcomeText(a.outcome, a.reason, state)}</span>
            {a.release && <span className="block">{releaseText(a.release)}</span>}
            {evidenceText(a) && <span className="block">{evidenceText(a)}</span>}
            {a.decidedAt && <span className="block">{scanTime(a.decidedAt)}</span>}
          </li>
        ))}
      </ul>
      {albums.length > shown && (
        <button type="button" className={BUTTON} onClick={() => setShown(shown + ALBUMS_SHOWN)}>
          Show more albums ({albums.length - shown} left)
        </button>
      )}
    </>
  );
}
