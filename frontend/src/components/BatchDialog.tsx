/**
 * A reviewed batch (spec 016): the preview for one stated scope, the albums
 * and changes left out of it, one approval, and the run. Only the Approve
 * button, pressed, saves anything.
 */
import { useEffect, useId, useRef, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { X } from "lucide-react";

import BatchRow from "@/components/BatchRow";
import { useReturnFocus } from "@/components/DetailSheet/useReturnFocus";
import { useAlbumBatch, useBatchAnnouncement, useStopBatch } from "@/hooks/useAlbumBatches";
import { useBatch } from "@/hooks/useBatch";
import {
  BATCH_STATE_WORDS,
  countsText,
  doneOf,
  LEFT_OUT_WORDS,
  scopeWords,
  shownCounts,
  type BatchOption,
} from "@/lib/albumBatch";
import { noteBatchDialog } from "@/lib/batchDialogOpen";
import { errorText } from "@/lib/errors";
import { counted } from "@/lib/researchWords";
import type { BatchPage, BatchSort } from "@/lib/types";

export interface BatchRequest {
  options: BatchOption[];
  initial: BatchOption["key"];
  /** The Review filter it was opened from: another one prepares anew. */
  view: string;
  /** It replaces a batch that was open, which is said. */
  reset?: boolean;
}

const BUTTON =
  "h-8 px-3 border border-line rounded text-sm hover:bg-bg-3 transition disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const PRIMARY =
  "h-8 px-3 rounded bg-accent text-accent-fg text-sm font-medium hover:opacity-90 disabled:opacity-60 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent";
const SELECT =
  "h-8 max-w-full rounded border border-line bg-panel-2 px-2 text-sm " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const NOTICE = "rounded border border-warn/40 bg-warn-soft px-3 py-2";

export default function BatchDialog({
  request,
  onClose,
  fallbackFocus,
}: {
  /** Null while closed. */
  request: BatchRequest | null;
  onClose: () => void;
  /** Where focus goes when what opened the dialog is no longer drawn. */
  fallbackFocus?: () => void;
}) {
  const returnFocus = useReturnFocus(request !== null);
  const content = useRef<HTMLDivElement>(null);
  return (
    <Dialog.Root open={request !== null} onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-black/50 backdrop-blur-[1px]" />
        <Dialog.Content
          ref={content}
          tabIndex={-1}
          aria-describedby={undefined}
          className="fixed left-1/2 top-1/2 z-50 -translate-x-1/2 -translate-y-1/2 w-[min(720px,96vw)] max-h-[94vh] bg-panel border border-line rounded-md shadow-sheet outline-none flex flex-col"
          // Focus starts on the dialog, so that a stray Enter presses nothing.
          onOpenAutoFocus={(e) => {
            e.preventDefault();
            content.current?.focus();
          }}
          onCloseAutoFocus={(e) => {
            returnFocus(e);
            if (!e.defaultPrevented && fallbackFocus) {
              e.preventDefault();
              fallbackFocus();
            }
          }}
          // A stray click must not lose what was left out.
          onPointerDownOutside={(e) => e.preventDefault()}
          onInteractOutside={(e) => e.preventDefault()}
        >
          {request && (
            <Body
              // Another filter behind it is another batch.
              key={request.view}
              request={request}
              onClose={onClose}
              focusDialog={() => content.current?.focus()}
            />
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Header({ title }: { title: string }) {
  return (
    <div className="flex items-center justify-between gap-2 px-4 min-h-11 border-b border-line shrink-0">
      <Dialog.Title className="font-semibold text-md min-w-0 break-words">{title}</Dialog.Title>
      <Dialog.Close
        className="w-8 h-8 shrink-0 grid place-items-center text-fg-3 hover:text-fg hover:bg-bg-3 rounded focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
        aria-label="Close"
      >
        <X className="w-4 h-4" aria-hidden />
      </Dialog.Close>
    </div>
  );
}

/** Mounted for one opening, so nothing of the last one is left over. */
function Body({
  request,
  onClose,
  focusDialog,
}: {
  request: BatchRequest;
  onClose: () => void;
  focusDialog: () => void;
}) {
  const batch = useBatch(request.options, request.initial, request.reset);
  const scopeId = useId();
  const sortId = useId();
  const { page } = batch;

  // The announcer of the app is quiet while this says it.
  useEffect(() => noteBatchDialog(), []);
  useEffect(() => {
    if (batch.approved) focusDialog();
  }, [batch.approved, focusDialog]);

  const title = page
    ? `Batch: ${scopeWords(page.scope)} · ${counted(page.member_count, "album")}`
    : "Preview batch";

  if (batch.approved) return <Run title={title} batchId={batch.approved} onClose={onClose} />;

  const nothing = !!page && page.totals.changes === 0;
  return (
    <>
      <Header title={title} />
      <p role="status" data-batch-status className="sr-only">
        {[batch.notice, batch.failed, batch.counted].filter(Boolean).join(" ")}
      </p>
      <div className="min-h-0 overflow-y-auto px-4 py-3 space-y-3 text-sm">
        {request.options.length > 1 && (
          <div className="flex flex-wrap items-center gap-2">
            <label htmlFor={scopeId} className="text-fg-2">
              Scope
            </label>
            <select
              id={scopeId}
              className={SELECT}
              value={batch.scope}
              disabled={batch.sending}
              onChange={(e) => batch.choose(e.target.value as BatchOption["key"])}
            >
              {request.options.map((o) => (
                <option key={o.key} value={o.key}>
                  {o.name}
                </option>
              ))}
            </select>
          </div>
        )}
        {batch.notice && <p className={NOTICE}>{batch.notice}</p>}
        {batch.failed && (
          <div>
            <p className="text-err">{batch.failed}</p>
            <button type="button" className={BUTTON} onClick={batch.retry}>
              Try again
            </button>
          </div>
        )}
        {!page && !batch.failed && <p className="text-fg-3">Preparing the preview…</p>}
        {page && (
          <>
            <Totals page={page} />
            {page.new_items_in_review && (
              <p className={NOTICE}>Review has new items that are not part of this batch.</p>
            )}
            {page.not_listed > 0 && (
              <p className="text-fg-3">
                {page.not_listed} of these albums {page.not_listed === 1 ? "is" : "are"} not listed in Review.
              </p>
            )}
            {page.totals.cover_files > 0 && (
              <p className="text-fg-3">
                The covers shown here are small previews. The full-size covers are downloaded when you approve, so a
                cover can still fail to be fetched.
              </p>
            )}
            {page.member_count > 0 && (
              <div className="flex flex-wrap items-center gap-2">
                <label htmlFor={sortId} className="text-fg-2">
                  Sort by
                </label>
                <select
                  id={sortId}
                  className={SELECT}
                  value={batch.view.sort}
                  onChange={(e) => batch.show({ offset: 0, sort: e.target.value as BatchSort })}
                >
                  <option value="artist">Artist</option>
                  <option value="album">Album</option>
                  <option value="kind">Kind of change</option>
                </select>
              </div>
            )}
            {page.members.length > 0 && (
              <ul aria-label="Albums in this batch" className="rounded border border-line divide-y divide-line bg-panel-2">
                {page.members.map((m) => (
                  <BatchRow key={m.album_id} batchId={page.id} member={m} onInclude={batch.include} />
                ))}
              </ul>
            )}
            {page.member_count === 0 && <p className="font-medium">No album here has a change to approve.</p>}
            {page.member_count > page.limit && (
              <div className="flex flex-wrap items-center gap-2 text-xs text-fg-3">
                <span className="tabular-nums">
                  Albums {page.offset + 1}–{page.offset + page.members.length} of {page.member_count}
                </span>
                <button
                  type="button"
                  className={BUTTON}
                  disabled={batch.view.offset === 0}
                  onClick={() => batch.show({ ...batch.view, offset: Math.max(0, batch.view.offset - page.limit) })}
                >
                  Previous albums
                </button>
                <button
                  type="button"
                  className={BUTTON}
                  disabled={batch.view.offset + page.limit >= page.member_count}
                  onClick={() => batch.show({ ...batch.view, offset: batch.view.offset + page.limit })}
                >
                  Next albums
                </button>
              </div>
            )}
            {page.left_out.length > 0 && (
              <div>
                <h3 className="font-medium">Left out</h3>
                <ul aria-label="Left out" className="text-fg-2 space-y-0.5">
                  {page.left_out.map((l) => (
                    <li key={l.album_id} className="break-words">
                      {l.artist ? `${l.title} — ${l.artist}` : l.title}: {LEFT_OUT_WORDS[l.reason]}
                    </li>
                  ))}
                </ul>
                {page.left_out_more > 0 && <p className="text-fg-3">and {page.left_out_more} more</p>}
              </div>
            )}
          </>
        )}
      </div>
      <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-2 border-t border-line shrink-0">
        {nothing && <p className="mr-auto text-sm text-fg-2">Nothing is selected.</p>}
        <button type="button" className={BUTTON} onClick={onClose}>
          Cancel
        </button>
        {page && (
          <button
            type="button"
            className={PRIMARY}
            disabled={batch.pending || batch.sending || nothing}
            onClick={() => void batch.approve()}
          >
            {batch.sending ? "Approving…" : `Approve ${counted(page.totals.changes, "change")}`}
          </button>
        )}
      </div>
    </>
  );
}

function Totals({ page }: { page: BatchPage }) {
  const { albums, changes, music_files, cover_files } = page.totals;
  return (
    <dl data-batch-totals className="flex flex-wrap gap-x-6 gap-y-1">
      {(
        [
          ["Albums", albums],
          ["Changes", changes],
          ["Music files", music_files],
          ["Cover files", cover_files],
        ] as const
      ).map(([name, n]) => (
        <div key={name} className="flex items-baseline gap-1.5">
          <dt className="text-fg-3">{name}</dt>
          <dd className="font-medium tabular-nums">{n}</dd>
        </div>
      ))}
    </dl>
  );
}

function Run({ title, batchId, onClose }: { title: string; batchId: string; onClose: () => void }) {
  const query = useAlbumBatch(batchId);
  const run = query.data?.batch;
  const stop = useStopBatch();
  const said = useBatchAnnouncement(run);
  // Stop was taken: the album in hand is still being saved.
  const [stopping, setStopping] = useState(false);
  const running = !run || run.state === "running";
  const done = run ? doneOf(run) : 0;
  return (
    <>
      <Header title={title} />
      <p role="status" data-batch-status className="sr-only">
        {said}
      </p>
      <div className="min-h-0 overflow-y-auto px-4 py-3 space-y-3 text-sm">
        <p className="font-medium">{run ? BATCH_STATE_WORDS[run.state] : "Saving"}</p>
        {run && (
          <div>
            <p className="tabular-nums text-fg-2">
              {done} of {counted(run.member_count, "album")} done
            </p>
            <div
              role="progressbar"
              aria-label="Batch progress"
              aria-valuemin={0}
              aria-valuemax={run.member_count}
              aria-valuenow={done}
              className="h-1 bg-bg-3 rounded border border-line-2 overflow-hidden"
            >
              <div className="h-full bg-accent" style={{ width: `${(100 * done) / Math.max(1, run.member_count)}%` }} />
            </div>
            <p className="mt-1 text-fg-2">{countsText(shownCounts(run))}</p>
          </div>
        )}
        {running && stopping && <p className="text-fg-2">Finishing the album in hand…</p>}
        {query.isError && <p className="text-warn">How far the batch is could not be read.</p>}
        {stop.isError && <p className="text-err">{errorText(stop.error, "Could not stop it.")}</p>}
        <p className="text-fg-3">
          {running
            ? "You can close this: the batch goes on, and Activity shows it."
            : "Activity lists each album of this batch."}
        </p>
      </div>
      <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-2 border-t border-line shrink-0">
        {running ? (
          <button
            type="button"
            className={BUTTON}
            disabled={stopping}
            onClick={() => stop.mutate(batchId, { onSuccess: () => setStopping(true) })}
          >
            Stop
          </button>
        ) : (
          <button type="button" className={PRIMARY} onClick={onClose}>
            Done
          </button>
        )}
      </div>
    </>
  );
}
