/**
 * The explicit lookup (spec 009): opening an album searches nothing; this is
 * where the collector asks, and where the answer is told apart — found, no
 * match, not reachable, refused.
 */
import { useId, useState } from "react";
import { Loader2, Search } from "lucide-react";

import AcoustidKeyExplanation from "@/components/AcoustidKeyExplanation";
import type { useAlbumLookup } from "@/hooks/useAlbumResolution";
import { useSettings } from "@/hooks/useJobs";
import { ACTION_EFFECTS } from "@/lib/actionEffects";

interface Props {
  lookup: ReturnType<typeof useAlbumLookup>;
  /** Called before every request. */
  onLookup?: () => void;
  /** Compare the album's editions; the panel owns the dialog. */
  onCompare?: () => void;
}

const BUTTON =
  "h-8 px-3 rounded border border-line bg-panel text-sm text-fg-2 hover:bg-bg-3 hover:text-fg transition inline-flex items-center gap-1.5 whitespace-nowrap aria-disabled:opacity-60";

export default function LookupSection({ lookup, onLookup, onCompare }: Props) {
  const statementId = useId();
  const settings = useSettings();
  const [explaining, setExplaining] = useState(false);
  const { answer, forced, isRunning, error } = lookup;

  const run = (force: boolean) => {
    if (isRunning) return;
    setExplaining(false);
    onLookup?.();
    lookup.lookup({ force });
  };

  const unreachable = !!answer?.incomplete && !answer.anchor;
  const noMatch = !!answer && !answer.anchor && !answer.incomplete;
  // Asked for, but AcoustID did not answer (offline, a wrong key) or the
  // tracks could not be read: nothing is known about their audio.
  const audioUnfinished = noMatch && forced && !!answer.audio_incomplete;

  let outcome = "";
  if (!isRunning) {
    if (error) {
      const refused = (error as Error & { status?: number }).status === 409;
      outcome = `The lookup ${refused ? "was refused" : "failed"}: ${error.message}`;
    } else if (unreachable) {
      outcome = "MusicBrainz could not be reached.";
    } else if (audioUnfinished) {
      outcome =
        "No match found by name. Matching by audio did not finish. Check your connection and the AcoustID key in Settings.";
    } else if (noMatch) {
      outcome = forced ? "No match found by name or by audio." : "No match found by name.";
    } else if (answer) {
      outcome = answer.incomplete
        ? "Match found. Part of MusicBrainz could not be reached, so some of it may be missing."
        : "Match found.";
    }
  }

  const onMatchByAudio = () => {
    if (settings.data?.acoustid_api_key_set) run(true);
    else setExplaining(true);
  };

  return (
    <div className="px-4 py-3 border-b border-line flex flex-col items-start gap-2">
      <div className="flex items-center gap-2">
        <button
          type="button"
          className={BUTTON}
          aria-describedby={statementId}
          aria-busy={isRunning}
          aria-disabled={isRunning}
          onClick={() => run(false)}
        >
          {isRunning ? <Loader2 className="w-3.5 h-3.5 spin" /> : <Search className="w-3.5 h-3.5" />}
          Look up this album
        </button>
        {isRunning && <span className="text-xs text-fg-3">Looking up…</span>}
      </div>
      <p id={statementId} className="text-xs text-fg-3 leading-relaxed">
        {ACTION_EFFECTS.lookup.statement}
      </p>
      {/* Always mounted, so the outcome is announced when it arrives. */}
      <p role="status" aria-label="Lookup result" className="text-sm text-fg-2 empty:hidden">
        {outcome}
      </p>
      {!isRunning && !error && unreachable && (
        <button type="button" className={BUTTON} onClick={() => run(forced)}>
          Try again
        </button>
      )}
      {!isRunning && !error && noMatch && (!forced || audioUnfinished) && (
        <button type="button" className={BUTTON} onClick={onMatchByAudio}>
          Match by audio
        </button>
      )}
      {explaining && noMatch && <AcoustidKeyExplanation />}
      {onCompare && (
        <button type="button" className={BUTTON} onClick={onCompare}>
          Compare editions
        </button>
      )}
    </div>
  );
}
