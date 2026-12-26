/**
 * The cover rule in Activity (spec 021, US5): where it stands, each list and
 * run with what became of each album and why, restore, keep, stop, and the
 * recovery information with its discard.
 */
import { useId, useRef, useState } from "react";
import { Link, useLocation } from "react-router-dom";

import CoverListDialog from "@/components/CoverListDialog";
import {
  useCoverRuleStatus,
  useCoverRun,
  useCoverRuns,
  useDiscardCoverRecovery,
  useKeepCoverAlbum,
  usePauseCoverRule,
  useRestoreCoverAlbum,
  useResumeCoverRule,
  useStopCoverRun,
} from "@/hooks/useCoverRule";
import { useKeptFocus } from "@/hooks/useKeptFocus";
import {
  FILE_STATE_WORDS,
  OUTCOME_WORDS,
  bytesText,
  coverCountsSentence,
  coverRunEndText,
  coverRunKindText,
  coverRunStateText,
  coverStatusLine,
  reasonText,
  recoveryText,
  restoredText,
} from "@/lib/coverWords";
import { errorText } from "@/lib/errors";
import { withoutFinding } from "@/lib/libraryLinks";
import { scanTime } from "@/lib/scanSummary";
import type { CoverRun, CoverRunAlbum } from "@/lib/types";

const BUTTON =
  "h-auto min-h-7 py-0.5 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 transition disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const LINK = "text-accent hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent rounded-sm";
const ROW = "focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent";
/** Runs and albums listed before "Show all". */
const RUNS_SHOWN = 5;
const ALBUMS_SHOWN = 50;
/** Outcomes whose work a restore can put back. */
const RESTORABLE = ["written", "partly_done", "partly_restored", "kept"];

export default function CoverRuns({ onNavigate }: { onNavigate: () => void }) {
  const data = useCoverRuleStatus().data;
  const status = data?.state ? data : undefined;
  const query = useCoverRuns();
  const runs = query.data?.runs ?? [];
  const pause = usePauseCoverRule();
  const resume = useResumeCoverRule();
  const [all, setAll] = useState(false);
  // Pause and Resume replace each other: focus stays in the card. Neither is
  // disabled while it runs, as a disabled button loses the focus.
  const focus = useKeptFocus<HTMLElement>();
  const inUse = status && ["active", "paused", "lapsed"].includes(status.state);
  if (runs.length === 0 && !inUse && !query.isError) return null;
  const failed = pause.isError ? pause : resume.isError ? resume : null;
  return (
    <section
      {...focus}
      tabIndex={-1}
      aria-labelledby="activity-covers-heading"
      data-activity="covers"
      className="rounded-md border border-line bg-panel-2 px-3 py-2.5 outline-none focus-visible:ring-2 focus-visible:ring-accent"
    >
      <h3 id="activity-covers-heading" className="text-sm font-medium">
        Cover rule
      </h3>
      <div className="mt-1 flex flex-wrap items-center gap-2 text-xs text-fg-3">
        {status && <p className="break-words">{coverStatusLine(status)}</p>}
        {status?.state === "active" && (
          <button type="button" className={BUTTON} onClick={() => !pause.isPending && pause.mutate(undefined)}>
            Pause
          </button>
        )}
        {status?.state === "paused" && (
          <button type="button" className={BUTTON} onClick={() => !resume.isPending && resume.mutate(undefined)}>
            Resume
          </button>
        )}
      </div>
      {status && (status.recovery?.bytes ?? 0) > 0 && (
        <p className="text-xs text-fg-3">{recoveryText(status.recovery.bytes, status.recovery.runs)}</p>
      )}
      {failed && (
        <p role="alert" className="text-xs text-err">
          That did not work: {errorText(failed.error, "Try again.")}
        </p>
      )}
      {query.isError && <p className="text-xs text-warn">The runs could not be loaded.</p>}
      {runs.length > 0 && (
        <ul aria-label="Cover runs" className="mt-2 rounded border border-line bg-panel divide-y divide-line">
          {(all ? runs : runs.slice(0, RUNS_SHOWN)).map((run) => (
            <Run key={run.id} run={run} paused={status?.state === "paused"} onNavigate={onNavigate} />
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

function Run({ run, paused, onNavigate }: { run: CoverRun; paused: boolean; onNavigate: () => void }) {
  const [open, setOpen] = useState(false);
  const [listing, setListing] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const stop = useStopCoverRun();
  const discard = useDiscardCoverRecovery();
  // Buttons go as the run moves: the focus stays on its row.
  const focus = useKeptFocus<HTMLLIElement>();
  const discardButton = useRef<HTMLButtonElement>(null);
  const when = scanTime(run.createdAt);
  const ended = coverRunEndText(run);
  const canDiscard = run.recoveryBytes > 0 && !run.recoveryDiscarded && run.state !== "running";
  return (
    <li {...focus} tabIndex={-1} className={`px-2 py-1.5 text-xs text-fg-3 ${ROW}`}>
      <p className="text-fg-2 break-words">
        {coverRunKindText(run)} · {when} · {coverRunStateText(run, paused)}
      </p>
      <p className="break-words">{coverCountsSentence(run)}</p>
      {ended && <p className="break-words">{ended}</p>}
      {!run.here && <p className="text-warn">Made in another library: it cannot be restored here.</p>}
      {run.recoveryBytes > 0 && <p>Recovery information: {bytesText(run.recoveryBytes)}.</p>}
      {run.recoveryDiscarded && <p>Its recovery information was discarded.</p>}
      <div className="mt-1 flex flex-wrap items-center gap-1.5">
        {run.state === "awaiting_approval" && (
          <button type="button" className={BUTTON} onClick={() => setListing(true)}>
            Review the list…<span className="sr-only"> of {when}</span>
          </button>
        )}
        {run.state === "running" && (
          <button type="button" className={BUTTON} onClick={() => !stop.isPending && stop.mutate(run.id)}>
            Stop writing<span className="sr-only"> the run of {when}</span>
          </button>
        )}
        <button type="button" className={BUTTON} aria-expanded={open} onClick={() => setOpen(!open)}>
          {open ? "Hide albums" : "Show albums"}
          <span className="sr-only"> of the run of {when}</span>
        </button>
        {canDiscard && !confirming && (
          <button ref={discardButton} type="button" className={BUTTON} onClick={() => setConfirming(true)}>
            Discard recovery information…<span className="sr-only"> of the run of {when}</span>
          </button>
        )}
      </div>
      {confirming && (
        <ConfirmDiscard
          run={run}
          pending={discard.isPending}
          onKeep={() => {
            setConfirming(false);
            setTimeout(() => discardButton.current?.focus());
          }}
          onDiscard={() => discard.mutate(run.id, { onSuccess: () => setConfirming(false) })}
        />
      )}
      {[stop, discard].map((m, i) =>
        m.isError ? (
          <p key={i} role="alert" className="text-err">
            That did not work: {errorText(m.error, "Try again.")}
          </p>
        ) : null,
      )}
      {open && <Albums run={run} when={when} onNavigate={onNavigate} />}
      <CoverListDialog open={listing} runId={run.id} onClose={() => setListing(false)} />
    </li>
  );
}

function ConfirmDiscard({
  run,
  pending,
  onKeep,
  onDiscard,
}: {
  run: CoverRun;
  pending: boolean;
  onKeep: () => void;
  onDiscard: () => void;
}) {
  const heading = useId();
  const query = useCoverRun(run.id);
  const lost = query.data?.albums.filter((a) => RESTORABLE.includes(a.outcome ?? "")) ?? null;
  return (
    <div
      role="group"
      aria-label="Confirm discarding"
      aria-describedby={heading}
      className="mt-1 rounded border border-line bg-panel-2 px-2 py-1.5 text-fg-2"
    >
      <p id={heading}>
        {lost === null
          ? "Reading which albums this affects…"
          : lost.length === 0
            ? "No album of this run can be restored from it any more."
            : "These albums can no longer be restored:"}
      </p>
      {lost && lost.length > 0 && (
        <ul className="list-disc pl-5 max-h-32 overflow-y-auto" tabIndex={0} aria-label="Albums affected">
          {lost.map((a, i) => (
            <li key={i} className="break-words">
              {a.title}
              {a.artist && ` — ${a.artist}`}
            </li>
          ))}
        </ul>
      )}
      <p>The covers already written stay.</p>
      <div className="mt-1 flex flex-wrap gap-1.5">
        {/* Focused first: discarding is never one Enter away. */}
        <button type="button" autoFocus className={BUTTON} onClick={onKeep}>
          Keep it
        </button>
        <button type="button" className={BUTTON} disabled={lost === null || pending} onClick={onDiscard}>
          Discard
        </button>
      </div>
    </div>
  );
}

function Albums({ run, when, onNavigate }: { run: CoverRun; when: string; onNavigate: () => void }) {
  const query = useCoverRun(run.id);
  const [shown, setShown] = useState(ALBUMS_SHOWN);
  if (query.isError) {
    return <p className="text-warn">The albums could not be loaded: {errorText(query.error, "Try again.")}</p>;
  }
  const albums = query.data?.albums;
  if (!albums) return <p>Loading…</p>;
  return (
    <>
      <ul aria-label={`Albums of the run of ${when}`} className="mt-1 divide-y divide-line border-t border-line">
        {/* By place, which does not move: discs merged since share an album. */}
        {albums.slice(0, shown).map((a, i) => (
          <Album key={i} run={run} album={a} onNavigate={onNavigate} />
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

function Album({ run, album: a, onNavigate }: { run: CoverRun; album: CoverRunAlbum; onNavigate: () => void }) {
  const restore = useRestoreCoverAlbum();
  const keep = useKeepCoverAlbum();
  // A button pressed goes with the outcome it belonged to: focus stays here.
  const focus = useKeptFocus<HTMLLIElement>();
  const location = useLocation();
  // On Library, keep its filters so closing the album lands on the same view.
  const onLibrary = location.pathname === "/library" || location.pathname.startsWith("/library/");
  const outcome = a.outcome ?? "";
  const restorable = a.albumId !== null && run.here && !run.recoveryDiscarded && RESTORABLE.includes(outcome);
  const inBetween = ["partly_done", "partly_restored", "writing", "restoring"].includes(outcome);
  const failed = restore.isError ? restore : keep.isError ? keep : null;
  const id = a.albumId;
  return (
    <li {...focus} tabIndex={-1} className={`py-1 break-words ${ROW}`}>
      {id ? (
        <Link
          to={`/library/${encodeURIComponent(id)}${onLibrary ? withoutFinding(location.search) : ""}`}
          onClick={onNavigate}
          className={LINK}
        >
          {a.title}
        </Link>
      ) : (
        <span className="text-fg-2">{a.title}</span>
      )}
      {a.artist && <span> — {a.artist}</span>}
      <span className="block text-fg-2">
        {OUTCOME_WORDS[outcome] ?? (outcome || "Not looked at")}
        {a.reason ? `: ${reasonText(a.reason)}` : ""}
      </span>
      {inBetween && a.files.length > 0 && (
        <ul aria-label={`Files of ${a.title}`} className="pl-3">
          {a.files.map((f, i) => (
            <li key={`${i} ${f.name}`} className="break-all">
              {f.name}: {FILE_STATE_WORDS[f.state] ?? f.state}
            </li>
          ))}
          {a.sidecar && <li>cover.jpg: {FILE_STATE_WORDS[a.sidecar] ?? a.sidecar}</li>}
        </ul>
      )}
      {(restorable || (outcome === "partly_done" && run.here && id)) && id && (
        <span className="mt-1 flex flex-wrap gap-1.5">
          {restorable && (
            <button
              type="button"
              className={BUTTON}
              onClick={() => !restore.isPending && restore.mutate({ id: run.id, album: id })}
            >
              Restore<span className="sr-only"> {a.title}</span>
            </button>
          )}
          {outcome === "partly_done" && run.here && (
            <button
              type="button"
              className={BUTTON}
              onClick={() => !keep.isPending && keep.mutate({ id: run.id, album: id })}
            >
              Keep it as it is<span className="sr-only">: {a.title}</span>
            </button>
          )}
        </span>
      )}
      <span role="status" className="block">
        {restore.data ? restoredText(restore.data) : ""}
      </span>
      {failed && (
        <span role="alert" className="block text-err">
          {errorText(failed.error, "That did not work. Try again.")}
        </span>
      )}
    </li>
  );
}
