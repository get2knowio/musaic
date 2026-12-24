/**
 * "Which edition do you own?": the held editions beside the files on disk, and
 * exactly what choosing one would change. It writes nothing.
 *
 * What is on screen is what was read when it was asked for. When the album
 * changes underneath, it says so and keeps the rows until "Refresh".
 */
import { useEffect, useRef, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { Disc3, X } from "lucide-react";
import { Link } from "react-router-dom";

import Comparison from "./Comparison";
import Evidence from "./Evidence";
import Preview from "./Preview";
import { useReturnFocus } from "@/components/DetailSheet/useReturnFocus";
import { useEditionPlan, useHeldEditions, useLookUpEditions } from "@/hooks/useAlbumEditions";
import { useAlbumsSnapshot } from "@/hooks/useAlbumsSnapshot";
import { getAlbumEditions, previewEdition } from "@/lib/api";
import { BUTTON } from "./style";
import { useCleanupMode } from "@/hooks/useCleanupMode";
import { NO_TICKS, toggle, toggleOnly, untickedFor, type Ticks } from "@/lib/editionPlan";
import { subscribeEditionStale } from "@/lib/editionStale";
import type { ChangePlan, HeldEditions, StagedCover } from "@/lib/types";

interface Props {
  /** The album compared; `null` when the dialog is closed. */
  albumId: string | null;
  onClose: () => void;
  /** Where focus goes when what opened the dialog is no longer on the page. */
  fallbackFocus?: () => void;
}

export default function EditionsDialog({ albumId, onClose, fallbackFocus }: Props) {
  const open = albumId !== null;
  const returnFocus = useReturnFocus(open);
  return (
    <Dialog.Root open={open} onOpenChange={(o) => { if (!o) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-black/45 backdrop-blur-[1px]" />
        <Dialog.Content
          className="fixed left-1/2 top-1/2 z-50 -translate-x-1/2 -translate-y-1/2 w-[min(1100px,96vw)] max-h-[92vh] bg-panel border border-line rounded-md shadow-sheet outline-none flex flex-col"
          aria-describedby={undefined}
          onCloseAutoFocus={(e) => {
            returnFocus(e);
            if (!e.defaultPrevented && fallbackFocus) {
              e.preventDefault();
              fallbackFocus();
            }
          }}
        >
          <div className="flex items-center justify-between px-4 h-11 border-b border-line shrink-0">
            <div className="flex items-center gap-2 min-w-0">
              <Disc3 className="w-3.5 h-3.5 text-accent shrink-0" aria-hidden />
              <Dialog.Title className="font-semibold text-md truncate">Which edition do you own?</Dialog.Title>
            </div>
            <Dialog.Close asChild>
              <button
                className="w-8 h-8 shrink-0 grid place-items-center text-fg-3 hover:text-fg hover:bg-bg-3 rounded transition"
                aria-label="Close"
              >
                <X className="w-4 h-4" />
              </button>
            </Dialog.Close>
          </div>
          {albumId !== null && <Session key={albumId} openedFor={albumId} />}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** What can differ between two readings of the held editions without anyone
 *  having looked anything up. */
const heldState = (h: HeldEditions) => JSON.stringify([h.presence, h.files, h.stored_match, h.editions]);

/** One opening of the dialog: its choice and ticks live no longer than it. */
function Session({ openedFor }: { openedFor: string }) {
  // A rename gives the album a new id; the dialog follows.
  const [albumId, setAlbumId] = useState(openedFor);
  const [release, setRelease] = useState<string | null>(null);
  const [ticks, setTicks] = useState<Ticks>(NO_TICKS);
  const [staged, setStaged] = useState<StagedCover | null>(null);
  const [stale, setStale] = useState(false);
  const [gone, setGone] = useState(false);
  // The changes on screen, and the held set they were worked out from.
  const [accepted, setAccepted] = useState<{ plan: ChangePlan; revision: number } | null>(null);

  const albums = useAlbumsSnapshot();
  const album = albums.data?.find((a) => a.id === albumId) ?? null;
  const heldQ = useHeldEditions(albumId, !stale);
  const held = heldQ.data ?? null;
  const lookup = useLookUpEditions(albumId);
  const mode = useCleanupMode();
  const manual = mode === "manual";
  // Ticks not yet submitted belong to the mode they were made in.
  const [ticksMode, setTicksMode] = useState(mode);
  const [modeChanged, setModeChanged] = useState(false);
  if (ticksMode !== mode) {
    setTicksMode(mode);
    setTicks(NO_TICKS);
    setModeChanged(true);
  }
  const chosen = untickedFor(ticks);
  const selection = manual ? { ticked: chosen } : { unticked: chosen };
  const planQ = useEditionPlan(albumId, release, selection, staged?.token ?? null, !stale);

  const missing = held?.presence === "missing" || !!album?.missing_since;
  const plan = accepted && accepted.plan.release_id === release ? accepted.plan : null;

  // An answer replaces what is shown only when it was derived from the same
  // state; another state is said, not swapped in. (Adjusted while rendering.)
  const next = planQ.data;
  if (!stale && held && next && next.release_id === release && next !== accepted?.plan) {
    if (plan && next.derived_from !== plan.derived_from) setStale(true);
    else setAccepted({ plan: next, revision: held.revision });
  }
  // A lookup that lands after the changes were worked out.
  if (!stale && plan && held && accepted && held.revision !== accepted.revision) setStale(true);

  const shown = useRef({ held, plan, release, selection, art: staged?.token ?? null });
  useEffect(() => {
    shown.current = { held, plan, release, selection, art: staged?.token ?? null };
  });

  useEffect(
    () =>
      subscribeEditionStale(albumId, (signal) => {
        if (signal.kind === "stale") setStale(true);
        else if (signal.kind === "renamed") {
          setAlbumId(signal.albumId);
          setStale(true);
        } else {
          // Nothing names the album: ask quietly, and only compare.
          const now = shown.current;
          void (async () => {
            if (now.held) {
              const next = await getAlbumEditions(albumId);
              if (heldState(next) !== heldState(now.held)) setStale(true);
            }
            if (now.plan && now.release) {
              const next = await previewEdition(albumId, {
                release_id: now.release,
                ...now.selection,
                staged_art: now.art,
              });
              if (next.derived_from !== now.plan.derived_from) setStale(true);
            }
          })().catch(() => setStale(true));
        }
      }),
    [albumId],
  );

  const refresh = async () => {
    // A failed read still carries the answer before it: that one stays marked
    // out of date.
    const read = await heldQ.refetch();
    if (read.isError) return;
    const h = read.data;
    if (release && h && !h.editions.some((e) => e.release_id === release)) {
      setRelease(null);
      setAccepted(null);
      setTicks(NO_TICKS);
      setGone(true);
    } else if (release && h) {
      const derived = await planQ.refetch();
      if (derived.isError) return;
      const p = derived.data;
      setAccepted(p ? { plan: p, revision: h.revision } : null);
    }
    if (h) setStale(false);
  };

  const choose = (id: string | null) => {
    if (id !== release) {
      setTicks(NO_TICKS);
      setAccepted(null);
    }
    setGone(false);
    setRelease(id);
  };

  const failure = release && planQ.isError ? (planQ.error as Error).message : null;
  const readFailure = heldQ.isError ? (heldQ.error as Error).message : null;

  // The live region's text changes once for each: a preview worked out, out
  // of date, or not to be had.
  const announcement = stale
    ? `This is out of date: the album has changed. ${
        readFailure || failure ? `It could not be refreshed: ${readFailure || failure}` : "Press Refresh."
      }`
    : failure
      ? `The changes could not be worked out: ${failure}`
      : modeChanged
        ? `Cleanup mode is now ${manual ? "Manual" : "Assisted"}. Your ticks were cleared.`
        : plan
          ? "Preview ready. Nothing has been written."
          : "";

  const title = album?.title || album?.dir_name || "this album";

  return (
    <>
      <p role="status" aria-label="Comparison status" className="sr-only">
        {announcement}
      </p>
      {stale && (
        <div className="flex flex-wrap items-center gap-2 px-4 py-2 border-b border-line bg-accent-soft text-sm">
          <span className="min-w-0 flex-1">
            The album has changed since this was worked out. Press Refresh to work it out again.
          </span>
          <button type="button" className={BUTTON} onClick={() => void refresh()}>
            Refresh
          </button>
        </div>
      )}
      <div
        className="flex-1 min-h-0 overflow-y-auto px-4 py-3.5 space-y-3 focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent"
        tabIndex={0}
        role="group"
        aria-label="Editions and changes"
      >
        {readFailure && <p className="text-sm text-err">The editions could not be read: {readFailure}</p>}
        {!held ? (
          !readFailure && <p className="text-sm text-fg-3">Reading what is held…</p>
        ) : (
          <>
            {gone && <p className="text-sm">That edition is no longer held, so here is the comparison again.</p>}
            {missing && (
              <p className="text-sm">The album's folder is not there, so no changes are offered.</p>
            )}
            {held.multi_disc && (
              <p className="text-sm">
                This is part of a multi-disc set.{" "}
                <Link to="/review?check=multi-disc-layout" className="text-accent underline">
                  Decide its disc layout separately
                </Link>
                .
              </p>
            )}
            {held.research_waiting && (
              <p className="text-sm">
                <Link to={`/review?album=${encodeURIComponent(albumId)}`} className="text-accent underline">
                  A suggestion from an assistant is waiting
                </Link>{" "}
                for this album. It is decided on its own.
              </p>
            )}
            {failure && <p className="text-sm text-err">The changes could not be worked out: {failure}</p>}
            {release && !missing ? (
              <>
                <button type="button" className={BUTTON} onClick={() => choose(null)}>
                  Back to the comparison
                </button>
                <Preview
                  editions={held.editions}
                  release={release}
                  plan={plan}
                  missing={plan?.presence === "missing"}
                  ticks={ticks}
                  manual={manual}
                  disabled={stale}
                  onRelease={choose}
                  onToggle={(id, ticked) => {
                    if (!plan) return;
                    setModeChanged(false);
                    setTicks((manual ? toggleOnly : toggle)(ticks, id, ticked, plan.changes));
                  }}
                />
              </>
            ) : held.editions.length === 0 ? (
              <p className="text-sm">No editions have been looked up for this album.</p>
            ) : (
              <>
                {held.truncated && (
                  <p className="text-sm text-fg-3">
                    Showing {held.truncated.shown}
                    {held.truncated.total !== null ? ` of ${held.truncated.total}` : ""} editions.
                    {held.truncated.reason ? ` ${held.truncated.reason}` : ""}
                  </p>
                )}
                {held.indistinguishable.map((ids) => (
                  <p key={ids.join()} className="text-sm">
                    Editions that cannot be told apart by anything compared:{" "}
                    {ids
                      .map((id) => held.editions.find((e) => e.release_id === id))
                      .map((e) => (e ? [e.date ?? "Date unknown", e.country, e.catalog_numbers[0]].filter(Boolean).join(" ") : ""))
                      .join("; ")}
                    .
                  </p>
                ))}
                <Comparison held={held} album={album} onChoose={missing ? null : choose} />
              </>
            )}
            <Evidence
              albumId={albumId}
              title={title}
              missing={missing}
              lookup={lookup}
              onLookUp={lookup.lookUp}
              staged={staged}
              onStaged={setStaged}
            />
          </>
        )}
      </div>
      <div className="flex items-center justify-end gap-2 h-12 px-3 border-t border-line bg-panel-2 shrink-0">
        <Dialog.Close asChild>
          <button type="button" className={BUTTON}>
            Skip
          </button>
        </Dialog.Close>
        <Dialog.Close asChild>
          <button type="button" className={BUTTON}>
            Done
          </button>
        </Dialog.Close>
      </div>
    </>
  );
}
