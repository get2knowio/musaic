/**
 * Run now (spec 020, FR-024): names its scope, has the albums looked up, shows
 * what the rule would confirm and what not, and changes nothing until that
 * list is approved. The list is read once and by no event: what is read is
 * what is approved. Closing keeps the list waiting.
 */
import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";

import {
  useApproveRunNow,
  useAutomationPreview,
  useAutomationRuns,
  useCancelRunNow,
  usePrepareRunNow,
  useRunNowList,
} from "@/hooks/useAutomation";
import { useReturnFocus } from "@/hooks/useReturnFocus";
import { ApiError } from "@/lib/api";
import {
  SKIPPED_WORDS,
  albumsText,
  countsSentence,
  outcomeText,
  releaseText,
  runKindText,
  totalOf,
  waitingText,
} from "@/lib/automationWords";
import { errorText } from "@/lib/errors";
import type { AutomationRun, AutomationRunAlbum, RunNowScope } from "@/lib/types";

const BUTTON =
  "h-auto min-h-8 py-1 px-3 border border-line rounded text-sm hover:bg-bg-3 transition disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const PRIMARY =
  "h-auto min-h-8 py-1 px-3 rounded bg-accent text-accent-fg text-sm font-medium hover:opacity-90 disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";
/** How many albums of a list are drawn before more are asked for. */
const SHOWN = 200;
const OPEN_STATES = ["evaluating", "awaiting_approval", "running"];

interface Props {
  open: boolean;
  scope: RunNowScope;
  /** How many albums the scope holds; null for the library, which is counted. */
  count: number | null;
  onClose: () => void;
}

export default function AutomationRunNowDialog({ open, scope, count, onClose }: Props) {
  const focus = useReturnFocus();
  return (
    <Dialog.Root open={open} onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-[60] bg-black/50" />
        <Dialog.Content
          className="fixed left-1/2 top-1/2 z-[60] -translate-x-1/2 -translate-y-1/2 w-[min(600px,95vw)] max-h-[92vh] bg-panel border border-line rounded-md shadow-sheet outline-none flex flex-col text-sm"
          onPointerDownOutside={(e) => e.preventDefault()}
          {...focus}
        >
          <Body scope={scope} count={count} onClose={onClose} />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** A lower bound: two requests an album, one a second. */
function atLeast(albums: number): string {
  const seconds = albums * 2;
  if (seconds < 120) return `${seconds} seconds`;
  if (seconds < 5400) return `${Math.floor(seconds / 60)} minutes`;
  const minutes = Math.floor(seconds / 60);
  return `${Math.floor(minutes / 60)} hours ${minutes % 60} minutes`;
}

const scopeWords = (scope: RunNowScope) =>
  "scope" in scope ? "the whole library" : "scan" in scope ? "the new albums of the scan" : "the selected albums";

/** The scope as a run records it. */
const scopeLabel = (scope: RunNowScope) =>
  "scope" in scope ? "library" : "scan" in scope ? `scan:${scope.scan}` : "albums";

const reasonOf = (err: unknown) =>
  err instanceof ApiError ? ((err.body as { reason?: unknown } | null)?.reason ?? null) : null;

function Albums({ label, albums, line }: { label: string; albums: AutomationRunAlbum[]; line: (a: AutomationRunAlbum) => string }) {
  const [shown, setShown] = useState(SHOWN);
  if (albums.length === 0) return null;
  return (
    <div>
      <p className="font-medium">{label}</p>
      <ul aria-label={label} className="text-fg-2 divide-y divide-line">
        {albums.slice(0, shown).map((a, i) => (
          <li key={a.albumId ?? `gone-${i}`} className="py-1 break-words">
            <span className="text-fg">{a.title}</span>
            {a.artist && <span> — {a.artist}</span>}
            <span className="block text-xs text-fg-3">{line(a)}</span>
          </li>
        ))}
      </ul>
      {albums.length > shown && (
        <button type="button" className={BUTTON} onClick={() => setShown(shown + SHOWN)}>
          Show more ({albums.length - shown} left)
        </button>
      )}
    </div>
  );
}

function ended(run: AutomationRun): string {
  if (run.counts.confirmed > 0) {
    const kept = `${albumsText(run.counts.confirmed)} confirmed before that.`;
    if (run.state === "cancelled") return `Confirming was stopped. ${kept}`;
    return `Confirming ended early: ${run.reason ? SKIPPED_WORDS[run.reason] : "it was skipped"}. ${kept}`;
  }
  if (run.state === "cancelled") return "The list was discarded.";
  if (run.state === "interrupted") return "Looking was interrupted by a restart. Start again.";
  return `The list is no longer waiting: ${run.reason ? SKIPPED_WORDS[run.reason] : "it was skipped"}.`;
}

function Body({ scope, count, onClose }: Omit<Props, "open">) {
  const runsQuery = useAutomationRuns();
  const runs = runsQuery.data?.runs ?? [];
  const [tracked, setTracked] = useState<string | null>(null);
  // A list already being worked on is shown: there is one at a time.
  const open = runs.find((r) => r.kind === "run_now" && OPEN_STATES.includes(r.state));
  if (tracked === null && open) setTracked(open.id);
  const run = runs.find((r) => r.id === tracked);
  const state = run?.state;

  const preview = useAutomationPreview("scope" in scope && tracked === null);
  const albums = "scope" in scope ? (preview.data?.eligible ?? null) : count;
  const prepare = usePrepareRunNow();
  const approve = useApproveRunNow();
  const cancel = useCancelRunNow();
  const list = useRunNowList(tracked, state === "awaiting_approval" ? "waiting" : state === "done" ? "done" : null);
  const [changed, setChanged] = useState(false);

  const detail = list.data;
  const toConfirm = detail?.albums.filter((a) => a.outcome === (state === "done" ? "confirmed" : "would_confirm")) ?? [];
  const leftOut = detail?.albums.filter((a) => !toConfirm.includes(a)) ?? [];
  const failed = [prepare, approve, cancel].find((m) => m.isError);
  const refused = failed && reasonOf(failed.error) !== "list_changed";

  const confirm = () => {
    if (!tracked || !detail?.digest) return;
    setChanged(false);
    approve.mutate(
      { id: tracked, digest: detail.digest },
      {
        onError: (err) => {
          if (reasonOf(err) !== "list_changed") return;
          setChanged(true);
          void list.refetch();
        },
      },
    );
  };
  const start = () =>
    prepare.mutate(scope, {
      onSuccess: ({ runId }) => {
        setTracked(runId);
        void runsQuery.refetch();
      },
    });
  const discard = () => tracked && cancel.mutate(tracked, { onSuccess: onClose });

  const total = run ? totalOf(run.counts) : 0;
  // Of a list being made, the albums looked at; of an approved one, those done with.
  const through = run ? total - (state === "evaluating" ? run.counts.pending : run.counts.wouldConfirm) : 0;
  const busy = state === "evaluating" || state === "running";
  const progress =
    state === "evaluating"
      ? `Looked at ${through} of ${albumsText(total)}.`
      : state === "running" && run
        ? `Confirming the approved list: ${run.counts.wouldConfirm} of them still to do.`
        : "";

  return (
    <>
      <Dialog.Title className="px-4 pt-3 pb-2 font-semibold text-md border-b border-line">
        Run the automation rule now
      </Dialog.Title>
      {/* Focusable, so that the keyboard can scroll it where it does not fit. */}
      <div
        tabIndex={0}
        role="group"
        aria-label="Run now"
        className="flex-1 min-h-0 overflow-y-auto px-4 py-3 space-y-3 focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent"
      >
        <Dialog.Description>
          Scope:{" "}
          {run && run.scope !== scopeLabel(scope)
            ? `the list already being worked on (${runKindText(run)})`
            : scopeWords(scope)}
          . Nothing changes until you approve the list.
        </Dialog.Description>
        {tracked === null && (
          <p className="text-fg-2">
            {albums === null
              ? "Counting the albums…"
              : `Musaic will look at ${albumsText(albums)}. Each one that qualifies is looked up in MusicBrainz, at least two requests at one request a second, so looking all of them up takes at least ${atLeast(albums)}. You can close this and come back.`}
          </p>
        )}
        {tracked !== null && !run && <p role="status">Starting…</p>}
        {busy && (
          <div>
            <p>{progress}</p>
            <div
              role="progressbar"
              aria-label="Run now progress"
              aria-valuemin={0}
              aria-valuemax={total}
              aria-valuenow={through}
              aria-valuetext={progress}
              className="h-1 bg-bg-3 rounded border border-line-2 overflow-hidden"
            >
              <div
                className="h-full bg-accent"
                style={{ width: total ? `${Math.round((through / total) * 100)}%` : "0%" }}
              />
            </div>
            {run?.waiting && <p className="text-warn">Waiting: {waitingText(run.waiting)}.</p>}
          </div>
        )}
        {/* Said when the state changes, not for every album. */}
        <p role="status" className="sr-only">
          {state === "evaluating"
            ? "Looking the albums up."
            : state === "awaiting_approval" && run
              ? `The list is ready: ${albumsText(run.counts.wouldConfirm)} to confirm.`
              : state === "running"
                ? "Confirming the approved list."
                : state === "done" && run
                  ? `Finished. ${countsSentence(run)}`
                  : ""}
        </p>
        {run && ["cancelled", "interrupted", "skipped"].includes(run.state) && <p>{ended(run)}</p>}
        {list.isError && (
          <p role="alert" className="text-err">
            The list could not be read: {errorText(list.error, "Try again.")}
          </p>
        )}
        {state === "awaiting_approval" && detail && (
          <>
            <p className="font-medium">
              {albumsText(toConfirm.length)} to confirm, {leftOut.length} left out.
            </p>
            <Albums
              label="Albums to confirm"
              albums={toConfirm}
              line={(a) => (a.release ? releaseText(a.release) : "")}
            />
            <Albums label="Albums left out" albums={leftOut} line={(a) => outcomeText(a.outcome, a.reason, state)} />
          </>
        )}
        {state === "done" && run && (
          <>
            <p className="font-medium">Finished. {countsSentence(run)}</p>
            <Albums label="Albums confirmed" albums={toConfirm} line={(a) => (a.release ? releaseText(a.release) : "")} />
            <Albums label="Albums not confirmed" albums={leftOut} line={(a) => outcomeText(a.outcome, a.reason, state)} />
          </>
        )}
        {changed && (
          <p role="alert" className="text-warn">
            The list changed. Look at it again before you approve it.
          </p>
        )}
        {refused && (
          <p role="alert" className="text-err">
            That did not work: {errorText(failed.error, "Try again.")}
          </p>
        )}
      </div>
      <div className="flex flex-wrap justify-end gap-2 px-4 py-2 border-t border-line">
        <button type="button" className={BUTTON} onClick={onClose}>
          Close
        </button>
        {tracked !== null && run && OPEN_STATES.includes(run.state) && (
          <button type="button" className={BUTTON} disabled={cancel.isPending} onClick={discard}>
            {state === "running" ? "Stop confirming" : state === "evaluating" ? "Stop and discard" : "Discard the list"}
          </button>
        )}
        {tracked === null && (
          <button
            type="button"
            className={PRIMARY}
            disabled={albums === null || albums === 0 || prepare.isPending || runsQuery.isPending}
            onClick={start}
          >
            Start looking
          </button>
        )}
        {state === "awaiting_approval" && (
          <button
            type="button"
            className={PRIMARY}
            disabled={!detail?.digest || toConfirm.length === 0 || approve.isPending || list.isFetching}
            onClick={confirm}
          >
            Confirm the {albumsText(toConfirm.length)}
          </button>
        )}
      </div>
    </>
  );
}
