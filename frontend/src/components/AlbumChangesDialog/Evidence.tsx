/**
 * What the collector adds: a hint for the lookup, the lookup itself, artwork
 * from the sleeve, and an assistant's help. Only the buttons send anything.
 */
import { useId, useRef, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { Loader2 } from "lucide-react";
import { toast } from "sonner";

import EditionArt from "./EditionArt";
import { BUTTON } from "./style";
import HintDialog from "@/components/DetailSheet/HintDialog";
import { useAgentPairings } from "@/hooks/useAgents";
import { useDelegatedWork } from "@/hooks/useDelegatedWork";
import { useActiveJobForAlbum, useEnqueueJob } from "@/hooks/useJobs";
import type { useLookUpEditions } from "@/hooks/useAlbumEditions";
import { ACTION_EFFECTS } from "@/lib/actionEffects";
import { stageEditionCover } from "@/lib/api";
import { isComposingKey } from "@/lib/ime";
import type { StagedCover } from "@/lib/types";

const INPUT =
  "h-8 min-w-0 flex-1 rounded border border-line bg-panel px-2 text-sm focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";
const UNRESOLVED = new Set(["queued", "claimed", "running", "awaiting_review"]);

function lookupOutcome(error: Error & { status?: number }): string {
  if (error.status === 503) return `Can't look up now: ${error.message}`;
  return `The lookup ${error.status === 409 ? "was refused" : "failed"}: ${error.message}`;
}

function Assistant({ albumId, title, hint }: { albumId: string; title: string; hint: string }) {
  const [asking, setAsking] = useState(false);
  const pairings = useAgentPairings();
  const job = useActiveJobForAlbum(albumId);
  const work = useDelegatedWork();
  const enqueue = useEnqueueJob();
  const connected = !!pairings.data?.some((p) => p.revokedAt === null);
  const waiting =
    !!job || (Array.isArray(work.data) ? work.data : []).some((w) => w.albumId === albumId && UNRESOLVED.has(w.state));
  if (!connected || waiting) return null;
  const submit = async (text: string, attachCover: boolean) => {
    setAsking(false);
    try {
      await enqueue.mutateAsync({ albumId, jobType: "metadata", hint: text, attachCover });
      toast("Metadata research requested", { duration: 3000 });
    } catch (e) {
      toast.error("Could not request research", { description: (e as Error).message || undefined });
    }
  };
  return (
    <div className="space-y-1">
      <p className="text-xs text-fg-3">
        Asking your assistant sends a research request for this album, with any hint, to it. No file is changed.
      </p>
      <button type="button" className={BUTTON} onClick={() => setAsking(true)}>
        Ask your assistant…
      </button>
      <HintDialog
        open={asking}
        purpose="research"
        mode="metadata"
        albumTitle={title}
        initialHint={hint}
        pending={enqueue.isPending}
        onSubmit={submit}
        onCancel={() => setAsking(false)}
      />
    </div>
  );
}

export default function Evidence({
  albumId,
  title,
  missing,
  lookup,
  onLookUp,
  staged,
  onStaged,
}: {
  albumId: string;
  title: string;
  missing: boolean;
  lookup: ReturnType<typeof useLookUpEditions>;
  onLookUp: (hint: string) => void;
  staged: StagedCover | null;
  onStaged: (cover: StagedCover | null) => void;
}) {
  const [hint, setHint] = useState("");
  const [address, setAddress] = useState("");
  const ids = { hint: useId(), file: useId(), address: useId(), statement: useId() };
  const file = useRef<HTMLInputElement>(null);
  const stage = useMutation({
    mutationFn: (source: File | { url: string }) => stageEditionCover(albumId, source),
    onSuccess: onStaged,
  });
  const take = (f: File | undefined | null) => {
    if (f) stage.mutate(f);
  };
  return (
    <div className="space-y-3 border-t border-line pt-3">
      <div className="space-y-1">
        <label htmlFor={ids.hint} className="block text-sm text-fg-2">
          A hint, such as a catalog number
        </label>
        {/* Not in a form: Enter and leaving the field send nothing. */}
        <div className="flex flex-wrap gap-2">
          <input id={ids.hint} className={INPUT} value={hint} maxLength={200} onChange={(e) => setHint(e.target.value)} />
          <button
            type="button"
            className={BUTTON}
            aria-describedby={ids.statement}
            aria-disabled={lookup.running}
            aria-busy={lookup.running}
            onClick={() => {
              if (!lookup.running) onLookUp(hint.trim());
            }}
          >
            {lookup.running && <Loader2 className="w-3.5 h-3.5 spin" aria-hidden />}
            Look up editions
          </button>
        </div>
        <p id={ids.statement} className="text-xs text-fg-3">
          {ACTION_EFFECTS["look-up-editions"].statement}
        </p>
        {lookup.running && <p className="text-xs text-fg-3">Looking up…</p>}
        {lookup.error && <p className="text-sm text-err">{lookupOutcome(lookup.error)}</p>}
      </div>

      {!missing && (
        <div
          role="group"
          aria-label="Artwork of your own"
          className="space-y-1"
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => {
            e.preventDefault();
            take(e.dataTransfer?.files?.[0]);
          }}
          onPaste={(e) => {
            const image = Array.from(e.clipboardData?.files ?? []).find((f) => f.type.startsWith("image/"));
            if (image) {
              e.preventDefault();
              take(image);
            }
          }}
        >
          <p className="text-sm text-fg-2">Artwork of your own, to see it in the changes. It is written only if you approve it.</p>
          <input
            ref={file}
            id={ids.file}
            type="file"
            accept="image/*"
            className="sr-only"
            tabIndex={-1}
            aria-label="Cover from a file"
            onChange={(e) => {
              take(e.target.files?.[0]);
              e.target.value = "";
            }}
          />
          <button type="button" className={BUTTON} onClick={() => file.current?.click()}>
            Choose a cover file…
          </button>
          <div className="flex flex-wrap gap-2">
            <label htmlFor={ids.address} className="sr-only">
              Cover from a web address
            </label>
            <input
              id={ids.address}
              className={INPUT}
              value={address}
              placeholder="https://…"
              onChange={(e) => setAddress(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !isComposingKey(e)) e.preventDefault();
              }}
            />
            <button
              type="button"
              className={BUTTON}
              disabled={!address.trim() || stage.isPending}
              onClick={() => stage.mutate({ url: address.trim() })}
            >
              Use this address
            </button>
          </div>
          {stage.isPending && <p className="text-xs text-fg-3">Reading the image…</p>}
          {stage.error && <p className="text-sm text-err">{(stage.error as Error).message}</p>}
          {staged && (
            <div className="flex items-center gap-2">
              <EditionArt albumId={albumId} reference={staged.token} alt="Artwork you supplied" />
              <span className="text-xs text-fg-3">
                Supplied by you
                {staged.width && staged.height ? `: ${staged.width} × ${staged.height}` : ""}
              </span>
              <button type="button" className={BUTTON} onClick={() => onStaged(null)}>
                Remove it
              </button>
            </div>
          )}
        </div>
      )}

      {!missing && <Assistant albumId={albumId} title={title} hint={hint.trim()} />}
    </div>
  );
}
