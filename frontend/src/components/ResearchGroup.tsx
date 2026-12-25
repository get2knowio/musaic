import { useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import {
  decideResearch,
  previewResearch,
  researchItems,
  undoAgentChange,
  type DelegatedWorkItem,
  type ResearchItem,
  type ResearchPreview,
} from "@/lib/api";
import { useDelegatedWork } from "@/hooks/useDelegatedWork";
import { useEligibleNames } from "@/hooks/useEligibleNames";
import { useKeptFocus } from "@/hooks/useKeptFocus";
import { workWords } from "@/lib/workWords";
import type { Job } from "@/lib/types";
import ResearchAllDialog from "@/components/ResearchAllDialog";
import { useCancelResearchGroup } from "@/hooks/useJobs";

const CANCELLABLE = ["queued", "claimed", "running"];

const button =
  "rounded border border-line px-2 py-1 text-sm hover:bg-bg-3 focus-visible:outline-accent disabled:opacity-50";
/** What a request's note says, when it is Musaic's own code. */
const NOTES: Record<string, string> = {
  legacy_result_unconverted: "Historical result. Its original evidence could not be verified.",
  review_interrupted_check_backup_and_refresh:
    "Musaic stopped during this edit. Check the backup and request a fresh preview for any remaining changes.",
  review_apply_failed: "Applying the changes did not finish.",
  stale_context: "The album changed after this was asked.",
  lease_expired: "The claim ran out.",
  revoked: "The assistant that held it was removed.",
};

/** A note with no result behind it is what the assistant wrote when it gave
 * the request back or failed it; with one, it is Musaic's. */
const noteWords = (item: ResearchItem) =>
  NOTES[item.note!] ?? (item.result ? item.note : `The assistant said: ${item.note}`);

const kinds: Record<string, string> = {
  "metadata.identify": "Identify the release",
  "metadata.correct": "Research metadata",
  "cover.research": "Find cover art",
};

function Child({
  item,
  alone,
  missing,
  held,
  names,
  onAskAgain,
}: {
  item: ResearchItem;
  alone: boolean;
  missing: boolean;
  /** What the work list knows of it: holder, listening, attempts. */
  held: DelegatedWorkItem | undefined;
  names: readonly string[] | null;
  /** Ask about the album as it is now, through a preview of its own. */
  onAskAgain: () => void;
}) {
  const [preview, setPreview] = useState<ResearchPreview | null>(null);
  const [message, setMessage] = useState("");
  const [confirmUndo, setConfirmUndo] = useState(false);
  const undo = useMutation({
    mutationFn: undoAgentChange,
    onSuccess: (result) => {
      setConfirmUndo(false);
      setMessage(
        result.complete
          ? "Previous values restored."
          : (result.message ?? "Some changes could not be restored."),
      );
    },
  });
  const fetchPreview = useMutation({
    mutationFn: () => previewResearch(item),
    onSuccess: setPreview,
  });
  const decide = useMutation({
    mutationFn: (action: "apply" | "discard" | "retry" | "cancel") =>
      decideResearch(
        item,
        action,
        action === "apply" ? (preview ?? undefined) : undefined,
      ),
    onError: () => setPreview(null),
    onSuccess: (_, action) => {
      setPreview(null);
      setMessage(
        action === "apply"
          ? "Applied."
          : action === "retry"
            ? "Queued again."
            : action === "cancel"
              ? "Cancelled."
              : "Discarded.",
      );
    },
  });
  const result = item.result;
  const said = workWords(
    {
      ...held,
      state: item.state,
      outcome: (result?.outcome as DelegatedWorkItem["outcome"]) ?? held?.outcome ?? null,
      endReason: item.note === "stale_context" ? "stale_context" : (held?.endReason ?? null),
      // The note below is the assistant's own words.
      lastError: null,
    },
    names,
  );
  // Claimed only once the preview has compared them.
  const differing = preview?.diff.tags.filter((t) => t.before).length ?? 0;
  const stale = item.state === "cancelled" && item.note === "stale_context";
  const error = undo.error ?? decide.error ?? fetchPreview.error;
  const busy = fetchPreview.isPending || decide.isPending || undo.isPending;
  return (
    <section className="grid min-w-0 gap-2 border-t border-line py-2 break-words">
      <p>
        <strong>{kinds[item.kind] ?? item.kind}</strong> · {said.words}
      </p>
      {said.detail.length > 0 && <p className="text-fg-3">{said.detail.join(" · ")}</p>}
      {item.note && item.note !== "stale_context" && <p>{noteWords(item)}</p>}
      {item.state === "failed" && item.applyOutcome && (
        <details>
          <summary>Confirmed file results</summary>
          <ul>
            {item.applyOutcome.files.map((file, index) => (
              <li key={index}>{file.fileName} · {file.status} {file.message}</li>
            ))}
            {item.applyOutcome.cover && <li>Cover · {item.applyOutcome.cover.status}</li>}
            {item.applyOutcome.renamed && <li>Files renamed</li>}
          </ul>
        </details>
      )}
      {item.historicalResult && (
        <details>
          <summary>Original result</summary>
          <pre className="whitespace-pre-wrap break-all">
            {item.historicalResult}
          </pre>
        </details>
      )}
      {result && item.contributor !== undefined && (
        <p>
          {item.contributor
            ? `From ${item.contributor.name}${item.contributor.removed ? " (removed)" : ""}.`
            : "Made by Musaic itself, not by an assistant."}
        </p>
      )}
      {result && (
        <>
          {result.recommendation.rationale && (
            <p>{result.recommendation.rationale}</p>
          )}
          {result.recommendation.url && (
            <p className="break-all">
              Proposed cover: {result.recommendation.url}
            </p>
          )}
          {result.recommendation.rightsUncertainty && (
            <p>Usage rights: {result.recommendation.rightsUncertainty}</p>
          )}
          {result.recommendation.identifiers?.map((x) => (
            <p key={x.type + x.id}>
              MusicBrainz {x.type.replace("_", " ")}: {x.id}
            </p>
          ))}
          {result.recommendation.explanation && (
            <p>{result.recommendation.explanation}</p>
          )}
          {result.recommendation.question && (
            <p>{result.recommendation.question}</p>
          )}
          {result.evidence.length > 0 && (
            <details>
              <summary>Evidence ({result.evidence.length})</summary>
              <ul className="pl-4 list-disc">
                {result.evidence.map((e, i) => (
                  <li key={i}>
                    {e.claim}{" "}
                    <span className="break-all text-fg-3">
                      {e.source} · {e.retrievedAt}
                    </span>{" "}
                    {e.limitations.join(" ")}
                  </li>
                ))}
              </ul>
            </details>
          )}
          <p>Assistant confidence: {Math.round(result.confidence * 100)}%</p>
          {result.uncertainties.length > 0 && (
            <p>Uncertainties: {result.uncertainties.join(" ")}</p>
          )}
          {item.validation === "pending" && (
            <p>
              Verification is pending. Preview again when Musaic is connected.
            </p>
          )}
        </>
      )}
      {preview && (
        <div aria-label="Proposed changes">
          {differing > 0 && (
            <p className="text-warn">
              {differing === 1 ? "1 value differs" : `${differing} values differ`} from what is stored or on disk.
            </p>
          )}
          <ul>
            {preview.diff.tags.map((t, i) => (
              <li key={i}>
                {t.scope} · {t.field}: {t.before ?? "(empty)"} →{" "}
                {t.after ?? "(empty)"}
              </li>
            ))}
          </ul>
          {preview.diff.files.map((file) => (
            <p key={file.from}>Rename file: {file.from} → {file.to}</p>
          ))}
          {preview.diff.folder && (
            <p>Rename folder: {preview.diff.folder.from} → {preview.diff.folder.to}</p>
          )}
          {preview.diff.cover && <p>{preview.diff.cover}</p>}
          {preview.coverThumbnail && (
            <img
              src={preview.coverThumbnail}
              width={128}
              alt="Proposed album cover"
            />
          )}
        </div>
      )}
      <div className="flex flex-wrap gap-2">
        {item.state === "awaiting_review" && (
          <>
            {!missing && result?.outcome === "proposal" &&
              (preview ? (
                <button
                  className={button}
                  disabled={busy}
                  onClick={() => decide.mutate("apply")}
                >
                  Apply reviewed changes
                </button>
              ) : (
                <button
                  className={button}
                  disabled={busy}
                  onClick={() => fetchPreview.mutate()}
                >
                  Preview changes
                </button>
              ))}
            <button
              className={button}
              disabled={busy}
              onClick={() => decide.mutate("discard")}
            >
              Discard result
            </button>
          </>
        )}
        {/* A card of one request is cancelled by the card's Cancel. */}
        {!alone && CANCELLABLE.includes(item.state) && (
          <button
            className={button}
            disabled={busy}
            onClick={() => decide.mutate("cancel")}
          >
            Cancel research
          </button>
        )}
        {!missing &&
          item.changeId &&
          (confirmUndo ? (
            <>
              <p>Restore the previous values for this change?</p>
              <button
                className={button}
                disabled={busy}
                onClick={() => item.changeId && undo.mutate(item.changeId)}
              >
                Restore previous values
              </button>
              <button className={button} onClick={() => setConfirmUndo(false)}>
                Keep changes
              </button>
            </>
          ) : (
            <button className={button} onClick={() => setConfirmUndo(true)}>
              Undo change
            </button>
          ))}
        {!missing && stale && (
          <button className={button} onClick={onAskAgain}>
            Ask again
          </button>
        )}
        {!missing && !stale && (item.state === "failed" || item.state === "cancelled") && (
          <button
            className={button}
            disabled={busy}
            onClick={() => decide.mutate("retry")}
          >
            Send to assistant again
          </button>
        )}
      </div>
      {error && <p role="alert">{error.message}</p>}
      {message && <p role="status">{message}</p>}
    </section>
  );
}

export function ResearchGroup({
  job,
  groupId = job?.id ?? "",
  albumId = job?.album_id ?? "",
  title = job?.album_title,
  highlight = false,
  missing = false,
  embedded = false,
  onCompare,
}: {
  /** The job card of the group. A batched request has none. */
  job?: Job;
  groupId?: string;
  albumId?: string;
  title?: string | null;
  highlight?: boolean;
  /** The album's folder is missing: nothing that touches its files is offered. */
  missing?: boolean;
  /** Inside a row that already names the album. */
  embedded?: boolean;
  /** Compare the album's editions by hand; whoever shows the group owns the dialog. */
  onCompare?: (albumId: string) => void;
}) {
  const q = useQuery({
    queryKey: ["research", groupId],
    queryFn: () => researchItems(groupId),
    staleTime: Infinity,
  });
  // Cancel on the card cancels every waiting, held or running request of it
  // (FR-036, `POST /api/ai/jobs/{id}/cancel`); a result awaiting review
  // stays. The `work` events refresh the card (rule 5).
  const cancel = useCancelResearchGroup();
  const work = useDelegatedWork();
  const held = new Map((Array.isArray(work.data) ? work.data : []).map((w) => [w.workId, w]));
  const names = useEligibleNames(!!q.data?.some((i) => held.get(i.id)?.waitingForAgent));
  const focus = useKeptFocus<HTMLDivElement>();
  const [asking, setAsking] = useState(false);
  const cancellable = q.data?.some((item) => CANCELLABLE.includes(item.state)) ?? false;
  // The card's error is one of its requests' notes, which that request shows
  // itself and in plain words; it is said here only when none does.
  const error =
    job?.status === "failed" && !q.isPending && !q.data?.some((item) => item.note === job.error) ? job.error : null;
  return (
    <div
      {...focus}
      data-job-id={groupId}
      tabIndex={-1}
      className={
        (embedded ? "" : "m-3 rounded border border-line p-3 ") +
        "text-sm break-words focus:outline focus:outline-2 focus:outline-accent " +
        (highlight ? "bg-accent-soft" : "")
      }
    >
      {!embedded && (
        <Link className="font-semibold underline" to={`/library/${encodeURIComponent(albumId)}`}>
          {title || "Album research"}
        </Link>
      )}
      {missing && (
        <p className="text-fg-3">
          This album's folder is missing, so nothing can be previewed, applied or sent again until it is back.
        </p>
      )}
      {error && <p className="text-err break-words">{error}</p>}
      {job?.hint && <p className="text-fg-3 italic break-words">{job.hint}</p>}
      {q.isPending && <p>Loading research…</p>}
      {q.error && <p role="alert">{q.error.message}</p>}
      {q.data?.map((item) => (
        <Child
          key={item.id + ":" + item.digest}
          item={item}
          alone={q.data.length === 1}
          missing={missing}
          held={held.get(item.id)}
          names={names}
          onAskAgain={() => setAsking(true)}
        />
      ))}
      {cancellable && (
        <>
          <p className="text-xs text-fg-3">
            Keep Musaic open for your assistant to claim or update this research.
          </p>
          <button
            type="button"
            className={button + " mt-2"}
            disabled={cancel.isPending}
            onClick={() => cancel.mutate(groupId)}
            title="Cancel this research request"
          >
            {cancel.isPending ? "Cancelling…" : "Cancel request"}
          </button>
        </>
      )}
      {cancel.error && <p role="alert">{cancel.error.message}</p>}
      {cancel.isSuccess && <p role="status">Cancelled.</p>}
      {asking && (
        <ResearchAllDialog
          request={{ scope: { kind: "album", album_id: albumId }, title: "Research this album" }}
          onClose={() => setAsking(false)}
          onCompare={
            onCompare &&
            ((id) => {
              setAsking(false);
              onCompare(id);
            })
          }
        />
      )}
    </div>
  );
}
