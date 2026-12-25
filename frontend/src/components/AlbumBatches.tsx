/**
 * Approved batches in Activity (spec 016): one entry each, with its albums
 * counted by outcome and listed beneath, each with its own save's detail. And
 * what is said of a running batch when nothing that shows it is open.
 */
import { useId, useState } from "react";

import { SaveChanges, useOpenSave } from "@/components/AlbumSaves";
import {
  useAlbumBatch,
  useAlbumBatches,
  useBatchAnnouncement,
  useDismissBatch,
  useStopBatch,
} from "@/hooks/useAlbumBatches";
import { BATCH_STATE_WORDS, countsText, OUTCOME_WORDS, reasonWords, scopeWords, shownCounts } from "@/lib/albumBatch";
import { useBatchDialogOpen } from "@/lib/batchDialogOpen";
import { errorText } from "@/lib/errors";
import { fmtRelative } from "@/lib/relativeTime";
import { counted } from "@/lib/researchWords";
import type { AlbumBatch, BatchOutcome, BatchResult, BatchState } from "@/lib/types";

const BUTTON =
  "h-7 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 transition inline-flex items-center " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent disabled:opacity-60";

const TONE: Record<BatchState, string> = {
  running: "text-accent border-accent/40 bg-accent-soft",
  finished: "text-ok border-ok/40 bg-ok/10",
  finished_with_problems: "text-warn border-warn/40 bg-warn-soft",
  stopped: "text-warn border-warn/40 bg-warn-soft",
  interrupted: "text-warn border-warn/40 bg-warn-soft",
};

/** What needs a look comes first. */
const ORDER: (BatchOutcome | null)[] = [
  "partly_saved",
  "failed",
  "unfinished",
  "skipped",
  "not_reached",
  null,
  "saved",
];

/** How many albums of a batch are listed before "Show all". */
const LISTED = 50;

export function AlbumBatchesSection({ onNavigate }: { onNavigate: () => void }) {
  const id = useId();
  const { data, isError } = useAlbumBatches();
  const batches = data?.batches ?? [];
  return (
    <>
      {isError && !data && <p className="text-xs text-warn">The batches could not be read.</p>}
      {batches.length > 0 && (
        <section aria-labelledby={id} data-activity="album-batches" className="rounded-md border border-line bg-panel-2 px-3 py-2.5">
          <h3 id={id} className="text-sm font-medium">
            Batches
          </h3>
          <ul className="mt-2 rounded border border-line bg-panel divide-y divide-line">
            {batches.map((b) => (
              <BatchEntry key={b.batch_id} batch={b} onNavigate={onNavigate} />
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

function BatchEntry({ batch, onNavigate }: { batch: AlbumBatch; onNavigate: () => void }) {
  const albumsId = useId();
  const stop = useStopBatch();
  const dismiss = useDismissBatch();
  const [asked, setAsked] = useState<boolean | null>(null);
  const [stopping, setStopping] = useState(false);
  const running = batch.state === "running";
  // What waits for the collector is shown open.
  const expanded = asked ?? (!batch.resolved && !running);
  const name = `${scopeWords(batch.scope)}, ${counted(batch.member_count, "album")}`;
  return (
    <li data-batch={batch.batch_id} className="px-2 py-1.5 text-xs space-y-1">
      <div className="flex items-center gap-2 min-w-0">
        <span className={`inline-flex items-center h-5 px-1.5 rounded border whitespace-nowrap ${TONE[batch.state]}`}>
          {BATCH_STATE_WORDS[batch.state]}
        </span>
        <span className="flex-1 min-w-0 break-words text-fg">{name}</span>
        <time className="text-fg-4 shrink-0" dateTime={batch.started_at}>
          {fmtRelative(batch.started_at)}
        </time>
      </div>
      <p className="text-fg-3">{countsText(shownCounts(batch))}</p>
      {batch.other_library && <p className="text-fg-3">Belongs to another library.</p>}
      {running && stopping && <p className="text-fg-3">Finishing the album in hand…</p>}
      {expanded && <Albums id={albumsId} batch={batch} onNavigate={onNavigate} />}
      {stop.isError && <p className="text-err">{errorText(stop.error, "Could not stop it.")}</p>}
      {dismiss.isError && <p className="text-err">{errorText(dismiss.error, "Could not dismiss it.")}</p>}
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          className={BUTTON}
          aria-expanded={expanded}
          aria-controls={expanded ? albumsId : undefined}
          aria-label={`${expanded ? "Hide" : "Show"} albums of the batch: ${name}`}
          onClick={() => setAsked(!expanded)}
        >
          {expanded ? "Hide albums" : "Show albums"}
        </button>
        {running && (
          <button
            type="button"
            className={BUTTON}
            disabled={stopping || stop.isPending}
            aria-label={`Stop the batch: ${name}`}
            onClick={() => stop.mutate(batch.batch_id, { onSuccess: () => setStopping(true) })}
          >
            Stop
          </button>
        )}
        {!running && !batch.resolved && (
          <button
            type="button"
            className={BUTTON}
            disabled={dismiss.isPending}
            aria-label={`Dismiss the batch: ${name}`}
            onClick={() => dismiss.mutate(batch.batch_id)}
          >
            Dismiss
          </button>
        )}
      </div>
    </li>
  );
}

function Albums({ id, batch, onNavigate }: { id: string; batch: AlbumBatch; onNavigate: () => void }) {
  const query = useAlbumBatch(batch.batch_id);
  const [all, setAll] = useState(false);
  const members = [...(query.data?.batch.members ?? [])].sort(
    (a, b) => ORDER.indexOf(a.outcome) - ORDER.indexOf(b.outcome),
  );
  const shown = all ? members : members.slice(0, LISTED);
  return (
    <div id={id}>
      {query.isError && <p className="text-warn">The albums could not be read.</p>}
      {members.length > 0 && (
        <ul aria-label="Albums of this batch" className="border-t border-line divide-y divide-line">
          {shown.map((m) => (
            <Album
              key={m.album_id}
              member={m}
              other={batch.other_library}
              running={batch.state === "running"}
              onNavigate={onNavigate}
            />
          ))}
        </ul>
      )}
      {shown.length < members.length && (
        <button type="button" className={BUTTON} onClick={() => setAll(true)}>
          Show all {members.length}
        </button>
      )}
    </div>
  );
}

function Album({
  member,
  other,
  running,
  onNavigate,
}: {
  member: BatchResult;
  other: boolean;
  running: boolean;
  onNavigate: () => void;
}) {
  const changesId = useId();
  const [shown, setShown] = useState(false);
  const open = useOpenSave(onNavigate);
  const inHand = running && (member.outcome === "unfinished" || !member.outcome);
  const outcome = inHand || !member.outcome ? "Waiting" : OUTCOME_WORDS[member.outcome];
  const saveId = member.save_id;
  return (
    <li className="py-1 space-y-1">
      <p data-batch-album className="break-words text-fg-2">
        {member.title}: {outcome}
        {member.reason && `, ${reasonWords(member.reason)}`}
      </p>
      {shown && saveId && <SaveChanges id={changesId} saveId={saveId} />}
      {saveId && (
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className={BUTTON}
            aria-expanded={shown}
            aria-controls={shown ? changesId : undefined}
            aria-label={`${shown ? "Hide" : "Show"} changes of ${member.title}`}
            onClick={() => setShown(!shown)}
          >
            {shown ? "Hide changes" : "Show changes"}
          </button>
          {!other && (
            <button
              type="button"
              className={BUTTON}
              aria-label={`Open the save of ${member.title}`}
              onClick={() => open(member.album_id, saveId)}
            >
              Open
            </button>
          )}
        </div>
      )}
    </li>
  );
}

/** For a batch that runs or ends while its dialog, which says it itself, is
 *  not open. */
export function AlbumBatchAnnouncer() {
  const dialog = useBatchDialogOpen();
  const { data } = useAlbumBatches();
  const batches = data?.batches ?? [];
  // The one running, else the one that was followed to its end.
  const [followed, setFollowed] = useState<string | null>(null);
  const running = batches.find((b) => b.state === "running");
  if (running && running.batch_id !== followed) setFollowed(running.batch_id);
  const run = running ?? batches.find((b) => b.batch_id === followed);
  const said = useBatchAnnouncement(run, dialog);
  return (
    <p role="status" aria-label="Batch progress" aria-live="polite" className="sr-only">
      {said}
    </p>
  );
}
