/**
 * A list of the cover rule and its approval (spec 021, FR-012 to FR-014): which
 * albums, which image, how many files, the space needed and free, and why the
 * others are left out. The list is read once and by no event: what is read is
 * what is approved, and a refused approval reads it again and asks again.
 * Closing keeps the list waiting.
 */
import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";

import {
  useApproveCoverList,
  useCancelCoverList,
  useCoverList,
  useCoverRuns,
  usePrepareCoverList,
  useStopCoverRun,
} from "@/hooks/useCoverRule";
import { useReturnFocus } from "@/hooks/useReturnFocus";
import { ApiError, coverImageUrl } from "@/lib/api";
import { albumsText } from "@/lib/automationWords";
import {
  OUTCOME_WORDS,
  bytesText,
  coverCountsSentence,
  coverRunEndText,
  coverRunKindText,
  filesOf,
  reasonText,
} from "@/lib/coverWords";
import { errorText } from "@/lib/errors";
import { counted } from "@/lib/researchWords";
import type { CoverRun, CoverRunAlbum, CoverScope } from "@/lib/types";

const BUTTON =
  "h-auto min-h-8 py-1 px-3 border border-line rounded text-sm hover:bg-bg-3 transition disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const PRIMARY =
  "h-auto min-h-8 py-1 px-3 rounded bg-accent text-accent-fg text-sm font-medium hover:opacity-90 disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";
/** How many albums of a list are drawn before more are asked for. */
const SHOWN = 100;
const OPEN_STATES = ["owed", "evaluating", "awaiting_approval", "running"];

interface Props {
  open: boolean;
  /** A list already made; null to make one of `scope`. */
  runId: string | null;
  scope?: CoverScope;
  onClose: () => void;
}

export default function CoverListDialog({ open, runId, scope = "library", onClose }: Props) {
  const focus = useReturnFocus();
  return (
    <Dialog.Root open={open} onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-[60] bg-black/50" />
        <Dialog.Content
          className="fixed left-1/2 top-1/2 z-[60] -translate-x-1/2 -translate-y-1/2 w-[min(640px,95vw)] max-h-[92vh] bg-panel border border-line rounded-md shadow-sheet outline-none flex flex-col text-sm"
          onPointerDownOutside={(e) => e.preventDefault()}
          {...focus}
        >
          <Body runId={runId} scope={scope} onClose={onClose} />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

const reasonOf = (err: unknown) =>
  err instanceof ApiError ? ((err.body as { reason?: unknown } | null)?.reason ?? null) : null;

const scopeWords = (scope: CoverScope) => {
  if (scope === "library") return "the whole library";
  return "scan" in scope ? "the new albums of the scan" : counted(scope.albums.length, "selected album");
};

/** Whether `run` was made of `scope`, as a run records it. */
const ofScope = (run: CoverRun, scope: CoverScope) =>
  run.scope === (scope === "library" ? "library" : "scan" in scope ? `scan:${scope.scan}` : "albums");

function Body({ runId, scope, onClose }: { runId: string | null; scope: CoverScope; onClose: () => void }) {
  const runsQuery = useCoverRuns();
  const runs = runsQuery.data?.runs ?? [];
  const [tracked, setTracked] = useState<string | null>(runId);
  // A list already asked for is shown: there is one at a time.
  const open = runs.find((r) => r.kind === "asked" && OPEN_STATES.includes(r.state));
  if (tracked === null && open) setTracked(open.id);
  const run = runs.find((r) => r.id === tracked);
  const state = run?.state;

  const prepare = usePrepareCoverList();
  const approve = useApproveCoverList();
  const cancel = useCancelCoverList();
  const stop = useStopCoverRun();
  const phase = state === "awaiting_approval" ? "waiting" : state === "done" || state === "interrupted" ? "ended" : null;
  const list = useCoverList(tracked, phase);
  const detail = list.data;
  const [unticked, setUnticked] = useState<ReadonlySet<string>>(new Set());
  const [changed, setChanged] = useState(false);
  const [shown, setShown] = useState(SHOWN);

  const ready = detail?.albums.filter((a) => a.outcome === "eligible" && a.albumId) ?? [];
  const others = detail?.albums.filter((a) => !ready.includes(a)) ?? [];
  const chosen = ready.filter((a) => !unticked.has(a.albumId!));
  const failed = [prepare, approve, cancel, stop].find((m) => m.isError);
  const refused = failed && reasonOf(failed.error) !== "list_changed";

  const confirm = () => {
    if (!tracked || !detail?.digest) return;
    setChanged(false);
    approve.mutate(
      {
        id: tracked,
        digest: detail.digest,
        albums: chosen.length === ready.length ? undefined : chosen.map((a) => a.albumId!),
      },
      {
        onSuccess: () => void runsQuery.refetch(),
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
      onSuccess: (made) => {
        setTracked(made.id);
        void runsQuery.refetch();
      },
    });
  const discard = () => tracked && cancel.mutate(tracked, { onSuccess: onClose });
  const tick = (id: string, on: boolean) => {
    const next = new Set(unticked);
    if (on) next.delete(id);
    else next.add(id);
    setUnticked(next);
  };

  const n = run?.counts;
  const lookedAt = n ? n.eligible + n.leftOut + n.gone : 0;
  const total = n ? lookedAt + n.pending : 0;
  const preparing = state === "owed" || state === "evaluating";
  const progress = preparing
    ? `Looked at ${lookedAt} of ${albumsText(total)}.`
    : state === "running" && run
      ? coverCountsSentence(run)
      : "";
  const announced = preparing
    ? "Preparing the list."
    : state === "awaiting_approval" && run
      ? `The list is ready: ${albumsText(run.counts.eligible)} can get a cover.`
      : state === "running"
        ? "Writing covers."
        : state === "done" && run
          ? `Finished. ${coverCountsSentence(run)}`
          : "";
  const ended = run ? coverRunEndText(run) : null;

  return (
    <>
      <Dialog.Title className="px-4 pt-3 pb-2 font-semibold text-md border-b border-line">
        Add missing covers
      </Dialog.Title>
      {/* Focusable, so that the keyboard can scroll it where it does not fit. */}
      <div
        tabIndex={0}
        role="group"
        aria-label="Covers list"
        className="flex-1 min-h-0 overflow-y-auto px-4 py-3 space-y-3 focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent"
      >
        <Dialog.Description>
          {run ? `${coverRunKindText(run)}. ` : `Scope: ${scopeWords(scope)}. `}
          No file is changed until you approve the list.
        </Dialog.Description>
        {run && scope !== "library" && runId === null && !ofScope(run, scope) && (
          <p className="text-warn">A list is already being worked on, so it is shown instead.</p>
        )}
        {tracked === null && (
          <p className="text-fg-2">
            Musaic reads the files of each album and asks the Cover Art Archive for the front image of its confirmed
            release. Preparing changes nothing in the library.
          </p>
        )}
        {tracked !== null && !run && !runsQuery.isError && <p role="status">Starting…</p>}
        {runsQuery.isError && (
          <p role="alert" className="text-err">
            The lists could not be read: {errorText(runsQuery.error, "Try again.")}
          </p>
        )}
        {(preparing || state === "running") && (
          <div>
            <p>{progress}</p>
            {preparing && (
              <div
                role="progressbar"
                aria-label="Preparing progress"
                aria-valuemin={0}
                aria-valuemax={total}
                aria-valuenow={lookedAt}
                aria-valuetext={progress}
                className="h-1 bg-bg-3 rounded border border-line-2 overflow-hidden"
              >
                <div
                  className="h-full bg-accent"
                  style={{ width: total ? `${Math.round((lookedAt / total) * 100)}%` : "0%" }}
                />
              </div>
            )}
          </div>
        )}
        {/* Said when the state changes, not for every album. */}
        <p role="status" className="sr-only">
          {announced}
        </p>
        {ended && <p>{ended}</p>}
        {state === "cancelled" && <p>The list was discarded.</p>}
        {list.isError && (
          <p role="alert" className="text-err">
            The list could not be read: {errorText(list.error, "Try again.")}
          </p>
        )}
        {state === "awaiting_approval" && detail && tracked && (
          <>
            <p>
              Each image is the front cover of its confirmed release. Before a file is written, what it was is kept,
              so an album can be restored as long as nothing edits its files afterwards.
            </p>
            {chosen.length > 0 && <Totals chosen={chosen} free={detail.free} />}
            {ready.length > 0 && (
              <ul aria-label="Albums to write" className="divide-y divide-line">
                {ready.slice(0, shown).map((a) => (
                  <li key={a.albumId} className="py-2">
                    <label className="flex flex-wrap items-start gap-2 cursor-pointer">
                      <input
                        type="checkbox"
                        className="mt-1 accent-[var(--accent)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
                        checked={!unticked.has(a.albumId!)}
                        onChange={(e) => tick(a.albumId!, e.target.checked)}
                      />
                      {a.hasImage ? (
                        <img
                          src={coverImageUrl(tracked, a.albumId!)}
                          alt={`Front cover of ${a.title}`}
                          loading="lazy"
                          className="w-14 h-14 object-cover rounded border border-line shrink-0"
                        />
                      ) : (
                        <span className="text-xs text-warn">Image no longer kept</span>
                      )}
                      <span className="min-w-[min(10rem,100%)] flex-1 break-words">
                        <span className="text-fg">{a.title}</span>
                        {a.artist && <span className="text-fg-2"> — {a.artist}</span>}
                        <span className="block text-xs text-fg-3">
                          {counted(a.tracks, "track")} and cover.jpg · recovery {bytesText(a.recoveryBytes)} · library{" "}
                          {bytesText(a.libraryBytes)}
                        </span>
                        {a.releaseMbid && (
                          <span className="block text-xs text-fg-3 break-all">
                            MusicBrainz release {a.releaseMbid}
                          </span>
                        )}
                      </span>
                    </label>
                  </li>
                ))}
              </ul>
            )}
            {ready.length > shown && (
              <button type="button" className={BUTTON} onClick={() => setShown(shown + SHOWN)}>
                Show more ({ready.length - shown} left)
              </button>
            )}
            <Albums label="Albums left out" albums={others} />
          </>
        )}
        {(state === "done" || state === "interrupted") && run && detail && (
          <>
            <p className="font-medium">{coverCountsSentence(run)}</p>
            <Albums label="Albums of this run" albums={detail.albums} />
            <p className="text-fg-3">Restore an album from Activity.</p>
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
        {(preparing || state === "awaiting_approval") && (
          <button type="button" className={BUTTON} disabled={cancel.isPending} onClick={discard}>
            {preparing ? "Stop and discard" : "Discard the list"}
          </button>
        )}
        {state === "running" && tracked && (
          <button type="button" className={BUTTON} disabled={stop.isPending} onClick={() => stop.mutate(tracked)}>
            Stop writing
          </button>
        )}
        {tracked === null && (
          <button
            type="button"
            className={PRIMARY}
            disabled={prepare.isPending || runsQuery.isPending}
            onClick={start}
          >
            Prepare the list
          </button>
        )}
        {state === "awaiting_approval" && (
          <button
            type="button"
            className={PRIMARY}
            disabled={!detail?.digest || chosen.length === 0 || approve.isPending || list.isFetching}
            onClick={confirm}
          >
            {detail ? `Write covers to ${albumsText(chosen.length)}` : "Write covers"}
          </button>
        )}
      </div>
    </>
  );
}

/** How many files would be written, and the space needed beside what is free. */
function Totals({
  chosen,
  free,
}: {
  chosen: CoverRunAlbum[];
  free: { recoveryBytes: number | null; libraryBytes: number | null } | undefined;
}) {
  const recovery = chosen.reduce((sum, a) => sum + a.recoveryBytes, 0);
  const largest = chosen.reduce((max, a) => Math.max(max, a.libraryBytes), 0);
  const freeText = (n: number | null | undefined) => (n == null ? "free space unknown" : `${bytesText(n)} free`);
  return (
    <ul aria-label="What approving writes" className="rounded border border-line bg-panel-2 px-3 py-2">
      <li>
        {counted(filesOf(chosen), "file")} written: the picture into each track, and one cover.jpg per album.
      </li>
      <li>
        Recovery information: {bytesText(recovery)} needed, {freeText(free?.recoveryBytes)}.
      </li>
      <li>
        Where the library is: up to {bytesText(largest)} for one album while it is written,{" "}
        {freeText(free?.libraryBytes)}.
      </li>
    </ul>
  );
}

function Albums({ label, albums }: { label: string; albums: CoverRunAlbum[] }) {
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
            <span className="block text-xs text-fg-3">
              {a.outcome ? (OUTCOME_WORDS[a.outcome] ?? a.outcome) : "Not looked at"}
              {a.reason ? `: ${reasonText(a.reason)}` : ""}
            </span>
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
