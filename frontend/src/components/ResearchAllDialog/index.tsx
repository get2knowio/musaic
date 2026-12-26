/**
 * "Research all" for whatever it is opened on (spec 015): the preview, one
 * confirmation, and what came of it. Opening reads the preview and nothing
 * else; only the Send button queues requests. Beside the preview, research
 * after scans (spec 019) can be offered: a choice of its own, which neither
 * sends this run nor is made by sending it.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { X } from "lucide-react";

import ConnectAssistant from "@/components/ConnectAssistant";
import ResearchAfterScanDialog from "@/components/ResearchAfterScanDialog";
import { useReturnFocus } from "@/components/DetailSheet/useReturnFocus";
import { useResearchAfterScan } from "@/hooks/useResearchAfterScan";
import { useResearchPreview } from "@/hooks/useResearchPreview";
import { useResearchReadiness } from "@/hooks/useResearchReadiness";
import {
  runningResearchRun,
  startResearchRun,
  stopResearchRun,
  useResearchRun,
  type ResearchRun,
} from "@/lib/researchRuns";
import { counted } from "@/lib/researchWords";
import type { ResearchAllRow, ResearchScope } from "@/lib/types";
import { changesText, followTicks } from "./changes";
import { countsWithout, hintLength } from "./counts";
import Preview from "./Preview";
import Result from "./Result";
import Shared from "./Shared";

export interface ResearchRequest {
  scope: ResearchScope;
  title: string;
}

const BUTTON =
  "h-8 px-3 border border-line rounded text-sm hover:bg-bg-3 transition " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const PRIMARY =
  "h-8 px-3 rounded bg-accent text-accent-fg text-sm font-medium hover:opacity-90 disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";

interface Props {
  /** Null while closed. */
  request: ResearchRequest | null;
  onClose: () => void;
  /** Compare one album's editions by hand; the owner has that dialog. */
  onCompare?: (albumId: string) => void;
  /** Where focus goes when what opened the dialog is no longer drawn. */
  fallbackFocus?: () => void;
}

export default function ResearchAllDialog({ request, onClose, onCompare, fallbackFocus }: Props) {
  const returnFocus = useReturnFocus(request !== null);
  // Set while Escape means "back one step", not "close".
  const back = useRef<(() => void) | null>(null);
  const setBack = useCallback((step: (() => void) | null) => {
    back.current = step;
  }, []);
  return (
    <Dialog.Root open={request !== null} onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-black/50 backdrop-blur-[1px]" />
        <Dialog.Content
          aria-describedby={undefined}
          onEscapeKeyDown={(e) => {
            if (!back.current) return;
            e.preventDefault();
            back.current();
          }}
          className="fixed left-1/2 top-1/2 z-50 -translate-x-1/2 -translate-y-1/2 w-[min(640px,95vw)] max-h-[92vh] bg-panel border border-line rounded-md shadow-sheet outline-none flex flex-col"
          onCloseAutoFocus={(e) => {
            returnFocus(e);
            if (!e.defaultPrevented && fallbackFocus) {
              e.preventDefault();
              fallbackFocus();
            }
          }}
          // A stray click must not lose a hint or hide a run.
          onPointerDownOutside={(e) => e.preventDefault()}
          onInteractOutside={(e) => e.preventDefault()}
        >
          {request && <Body request={request} onClose={onClose} onCompare={onCompare} setBack={setBack} />}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** Mounted for one opening, so nothing of the last one is left over. */
function Body({
  request,
  onClose,
  onCompare,
  setBack,
}: {
  request: ResearchRequest;
  onClose: () => void;
  onCompare?: (albumId: string) => void;
  setBack: (step: (() => void) | null) => void;
}) {
  // A run started earlier and still going is what there is to show.
  const [runId, setRunId] = useState<number | null>(() => runningResearchRun()?.id ?? null);
  const run = useResearchRun(runId);
  const [offset, setOffset] = useState(0);
  // Another round reads the preview anew, after a refusal.
  const [round, setRound] = useState(0);
  const [removed, setRemoved] = useState<ReadonlyMap<string, ResearchAllRow>>(new Map());
  const [hint, setHint] = useState("");
  const [refusal, setRefusal] = useState<string | null>(null);
  const [shown, setShown] = useState<{ id: string; text: string; changed: string | null } | null>(null);
  // The run went on from one that was stopped or lost, so something may be queued.
  const [continued, setContinued] = useState(false);
  // Setup is a step of this dialog, so the ticks and the hint stay (spec 017).
  const [setup, setSetup] = useState(false);
  const [added, setAdded] = useState<string | null>(null);
  // The preview a later read is compared with.
  const [compareWith, setCompareWith] = useState<string | null>(null);
  const [heldIds, setHeldIds] = useState<readonly string[]>([]);
  // The answer the taken-out rows were last refreshed from.
  const [refreshed, setRefreshed] = useState<object | null>(null);
  const query = useResearchPreview(request.scope, offset, round, runId === null, compareWith, heldIds);
  const preview = query.data;
  const notice = useRef<HTMLParagraphElement>(null);

  // Another list than the one seen: it is shown from its top and the change is
  // said where everyone sees it. Compared with the one seen, the ticks follow
  // the albums; otherwise they were of that list and are dropped.
  if (preview && !query.isPlaceholderData && preview !== refreshed) {
    setRefreshed(preview);
    let ticks = removed;
    if (preview.preview_id !== shown?.id) {
      const compared = shown ? preview.changes : undefined;
      const changed = !shown
        ? null
        : compared
          ? changesText(compared, removed.size > 0)
          : `The list changed.${removed.size > 0 ? " The albums you took out are listed again." : ""}`;
      ticks = compared?.comparable ? followTicks(removed, compared) : new Map();
      setOffset(0);
      const ready = `Preview ready: ${countsWithout(preview, new Map()).text}.`;
      setShown({ id: preview.preview_id, text: changed ? `${changed} ${ready}` : ready, changed });
    }
    // The counts leave out what the taken-out albums ask now, not when ticked.
    const now = new Map([...preview.rows, ...(preview.changes?.rows ?? [])].map((r) => [r.album_id, r]));
    setRemoved(new Map([...ticks].map(([id, row]) => [id, now.get(id) ?? row])));
  }

  // Read the preview as it is now, saying what changed since the one shown.
  function readAgain() {
    setCompareWith(shown?.id ?? null);
    setHeldIds([...removed.keys()]);
    setOffset(0);
    setRound((r) => r + 1);
  }

  // Refused: say so and read the preview as it is now, to be sent again.
  if (run?.phase === "refused") {
    const sent = continued ? "Nothing more was sent. What was queued before stays." : "Nothing was sent.";
    setRefusal(`${sent} ${run.error} Check the list below, then send again.`);
    setRunId(null);
    readAgain();
  }
  useEffect(() => notice.current?.focus(), [refusal]);

  // Where focus goes when setup is left: the button that opened it.
  const returning = useRef(false);
  const connectButton = useCallback((button: HTMLButtonElement | null) => {
    if (button && returning.current) {
      returning.current = false;
      button.focus();
    }
  }, []);
  const leaveSetup = useCallback(() => {
    returning.current = true;
    setSetup(false);
  }, []);
  useEffect(() => {
    setBack(setup ? leaveSetup : null);
    return () => setBack(null);
  }, [setBack, setup, leaveSetup]);
  const readiness = useResearchReadiness(setup);
  const anyoneReady = Array.isArray(readiness.data) && readiness.data.some((a) => a.eligible);
  // After setup the button is gone, so focus goes to what changed.
  const toChanges = useRef(false);
  const changedNotice = useCallback((notice: HTMLParagraphElement | null) => {
    if (notice && toChanges.current) {
      toChanges.current = false;
      notice.focus();
    }
  }, []);
  const finishSetup = () => {
    toChanges.current = true;
    returning.current = false;
    setSetup(false);
    setAdded(null);
    readAgain();
  };

  const going: ResearchRun | null = run && run.phase !== "refused" ? run : null;
  const counts = preview ? countsWithout(preview, removed) : null;
  const nothing = !!preview && preview.not_confirmable_reason === "nothing_eligible";
  const canSend =
    !!preview &&
    !query.isPlaceholderData &&
    !query.isFetching &&
    preview.assistants.some((a) => a.may_take_work) &&
    !!counts &&
    counts.toSend > 0 &&
    hintLength(hint) <= preview.hint_limit;

  const send = () => {
    if (!canSend || !preview) return;
    setRefusal(null);
    setContinued(false);
    setRunId(startResearchRun(request.title, { preview_id: preview.preview_id, removed: [...removed.keys()], hint: hint || null }));
  };

  const resume = () => {
    if (!going) return;
    setContinued(true);
    setRunId(startResearchRun(going.title, going.body));
  };

  const oneAlbum =
    request.scope.kind === "album"
      ? request.scope.album_id
      : request.scope.kind === "selected" && request.scope.album_ids.length === 1
        ? request.scope.album_ids[0]!
        : null;

  const announcement = going
    ? going.phase === "done"
      ? `Finished. ${going.result?.queued ?? 0} queued.`
      : going.phase === "stopped"
        ? "Stopped. What was queued stays."
        : going.phase === "interrupted"
          ? "The connection was lost. What was queued stays."
          : ""
    : [refusal, shown?.text].filter(Boolean).join(" ");

  const running = going?.phase === "running";
  return (
    <>
      <div className="flex items-center justify-between gap-2 px-4 min-h-11 border-b border-line">
        <Dialog.Title className="font-semibold text-md">{going?.title ?? request.title}</Dialog.Title>
        <button
          type="button"
          onClick={onClose}
          className="w-8 h-8 shrink-0 grid place-items-center text-fg-3 hover:text-fg hover:bg-bg-3 rounded focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
          aria-label={running ? "Close (the run continues)" : "Close"}
        >
          <X className="w-4 h-4" aria-hidden />
        </button>
      </div>
      <p role="status" data-research-status className="sr-only">
        {announcement}
      </p>
      <div className="min-h-0 overflow-y-auto px-4 py-3 space-y-3 text-sm">
        {going ? (
          <Result run={going} />
        ) : setup ? (
          <ConnectAssistant onCreated={setAdded} />
        ) : (
          <>
            {refusal && (
              <p ref={notice} tabIndex={-1} className="rounded border border-warn/40 bg-warn-soft px-3 py-2">
                {refusal}
              </p>
            )}
            {added && (
              <p className="rounded border border-line bg-panel-2 px-3 py-2">
                {added} stays in Settings, Assistants, where you can revoke it.
              </p>
            )}
            {shown?.changed && (
              <p
                key={shown.id}
                ref={changedNotice}
                tabIndex={-1}
                className="rounded border border-warn/40 bg-warn-soft px-3 py-2"
              >
                {shown.changed}
              </p>
            )}
            {!preview && !query.isError && <p className="text-fg-3">Reading what there is to ask…</p>}
            {query.isError && (
              <div>
                <p className="text-err">{(query.error as Error).message || "The preview could not be read."}</p>
                <button type="button" className={BUTTON} onClick={() => void query.refetch()}>
                  Try again
                </button>
              </div>
            )}
            {preview && (
              <>
                <Preview
                  preview={preview}
                  removed={removed}
                  onToggle={(row) =>
                    setRemoved((before) => {
                      const next = new Map(before);
                      if (!next.delete(row.album_id)) next.set(row.album_id, row);
                      return next;
                    })
                  }
                  offset={offset}
                  onPage={setOffset}
                  busy={query.isFetching}
                />
                <Shared
                  preview={preview}
                  hint={hint}
                  onHint={setHint}
                  onCompare={oneAlbum && onCompare ? () => onCompare(oneAlbum) : undefined}
                  onConnect={() => {
                    setAdded(null);
                    setSetup(true);
                  }}
                  connectRef={connectButton}
                />
                <AfterScanOffer />
              </>
            )}
          </>
        )}
      </div>
      <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-2 border-t border-line">
        {setup && !going ? (
          <>
            <button type="button" className={BUTTON} onClick={leaveSetup}>
              Cancel
            </button>
            <button type="button" className={PRIMARY} disabled={!anyoneReady} onClick={finishSetup}>
              Show the preview again
            </button>
          </>
        ) : running ? (
          <button type="button" className={BUTTON} onClick={() => stopResearchRun(going.id)}>
            Stop
          </button>
        ) : (
          <button type="button" className={BUTTON} onClick={onClose}>
            {going ? "Close" : "Cancel"}
          </button>
        )}
        {(going?.phase === "stopped" || going?.phase === "interrupted") && (
          <button type="button" className={PRIMARY} onClick={resume}>
            Continue
          </button>
        )}
        {!going && !setup && preview && !nothing && counts && (
          <button type="button" className={PRIMARY} disabled={!canSend} onClick={send}>
            Send {counted(counts.toSend, "request")}
          </button>
        )}
      </div>
    </>
  );
}

/** "From now on too", at the end of the preview and apart from Send. */
function AfterScanOffer() {
  const status = useResearchAfterScan().data;
  const [asking, setAsking] = useState(false);
  const offered = !!status && status.state !== "on" && status.canEnable;
  return (
    <>
      {offered && (
        <div className="border-t border-line pt-3">
          <p className="text-fg-2">From now on, the albums a scan finds new can be sent the same way.</p>
          <button type="button" className={`mt-1 ${BUTTON}`} onClick={() => setAsking(true)}>
            Also send new albums after each scan…
          </button>
        </div>
      )}
      <ResearchAfterScanDialog open={asking} onClose={() => setAsking(false)} />
    </>
  );
}
