/** A confirmation under way, and what came of it. */
import { useEffect, useRef } from "react";

import WaitingNotice from "@/components/WaitingNotice";
import { useAlbumsSnapshot } from "@/hooks/useAlbumsSnapshot";
import { useDelegatedWork } from "@/hooks/useDelegatedWork";
import type { ResearchRun } from "@/lib/researchRuns";
import { counted, reasonWords } from "@/lib/researchWords";
import type { ResearchConfirmResult } from "@/lib/types";

export default function Result({ run }: { run: ResearchRun }) {
  // The button that was pressed is gone: keep focus where the news is.
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), [run.phase]);
  // The last count that arrived: the run may have queued a few more before it noticed.
  const of = run.started ? ` after at least ${run.done} of ${run.total}` : "";
  return (
    <>
      <h3
        ref={heading}
        tabIndex={-1}
        className="font-medium rounded focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
      >
        {run.phase === "running"
          ? run.started
            ? `Asked ${run.done} of ${run.total}`
            : "Starting…"
          : run.phase === "stopped"
            ? `Stopped${of}.`
            : run.phase === "interrupted"
              ? `The connection was lost${of}.`
              : "Finished"}
      </h3>
      {run.phase === "running" && (
        <>
          <progress
            className="w-full"
            aria-label="Requests asked"
            value={run.done}
            max={Math.max(run.total, 1)}
          />
          <p className="text-fg-3">Closing this window leaves it running. The requests are listed in Activity.</p>
        </>
      )}
      {(run.phase === "stopped" || run.phase === "interrupted") && (
        <p className="text-fg-2">What was queued stays, and is listed in Activity. Continuing asks only the rest.</p>
      )}
      {run.result?.batch_id && <Sent batchId={run.result.batch_id} />}
      {run.result && <Totals result={run.result} />}
    </>
  );
}

/** Who has what was just sent, or that it waits for a prompt. */
function Sent({ batchId }: { batchId: string }) {
  const { data } = useDelegatedWork();
  const sent = (Array.isArray(data) ? data : []).filter((i) => i.batchId === batchId);
  const held = new Map<string, number>();
  for (const i of sent) {
    if (i.holder) held.set(i.holder, (held.get(i.holder) ?? 0) + 1);
  }
  return (
    <>
      <WaitingNotice count={sent.filter((i) => i.waitingForAgent).length} />
      {[...held].map(([holder, n]) => (
        <p key={holder} className="text-fg-2 break-words">
          {counted(n, "request")} held by {holder}.
        </p>
      ))}
    </>
  );
}

function Totals({ result }: { result: ResearchConfirmResult }) {
  const { data: albums } = useAlbumsSnapshot();
  const name = (id: string) => {
    const a = albums?.find((x) => x.id === id);
    return a ? a.title || a.dir_name : id;
  };
  const list = (label: string, of: { album_id: string; reason: string }[]) =>
    of.length > 0 && (
      <div>
        <h4 className="font-medium">{label}</h4>
        <ul aria-label={label} className="text-fg-2">
          {of.map((a, i) => (
            <li key={`${a.album_id}-${i}`} className="break-words">
              {name(a.album_id)}: {reasonWords(a.reason)}
            </li>
          ))}
        </ul>
      </div>
    );
  return (
    <>
      <ul aria-label="Result" className="tabular-nums">
        <li>{result.queued} queued</li>
        <li>{result.already_requested} already requested</li>
        <li>{result.settled} settled meanwhile</li>
        <li>{result.blocked} blocked</li>
        <li>{result.failed} failed</li>
      </ul>
      {list("Blocked", result.blocked_albums)}
      {list("Failed", result.failed_albums)}
    </>
  );
}
