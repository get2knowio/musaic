/**
 * One album's changes: "Which edition do you own?" (the held editions beside
 * the files on disk), exactly what saving would change, the approval of it, and
 * what became of the save. Only Approve writes.
 *
 * What is on screen is what was read when it was asked for. When the album
 * changes underneath, it says so and keeps the rows until "Refresh". While a
 * save of this dialog's runs, its own writes are not such a change.
 */
import { useEffect, useRef, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { useMutation } from "@tanstack/react-query";
import { Disc3, X } from "lucide-react";
import { Link } from "react-router-dom";

import { ApprovalSummary, ApproveButton, whyNot } from "./Approve";
import Comparison from "./Comparison";
import Evidence from "./Evidence";
import Outcome from "./Outcome";
import Preview from "./Preview";
import { useReturnFocus } from "@/components/DetailSheet/useReturnFocus";
import { useChangePlan, useHeldEditions, useLookUpEditions } from "@/hooks/useAlbumEditions";
import { useAlbumSave, useCurrentSave } from "@/hooks/useAlbumSaves";
import { useAlbumsSnapshot } from "@/hooks/useAlbumsSnapshot";
import { ApiError, approveChanges, getAlbumEditions, getAlbumResolution, previewChanges, type PlanSource, type PreviewArgs } from "@/lib/api";
import { BUTTON } from "./style";
import { MODE_LABEL, useCleanupMode } from "@/hooks/useCleanupMode";
import type { ChangesSource } from "@/lib/albumChanges";
import { announcement as saveAnnouncement, forgetSave, newRequestKey, rememberedSave, rememberSave, staleText } from "@/lib/albumSave";
import { NO_TICKS, toggle, toggleOnly, untickedFor, type Ticks } from "@/lib/editionPlan";
import { subscribeEditionStale } from "@/lib/editionStale";
import type { AlbumSave, Approval, ChangePlan, HeldEditions, PlanChange, StagedCover } from "@/lib/types";

interface Props {
  /** The album; `null` when the dialog is closed. */
  albumId: string | null;
  /** Where the values come from; the held editions when not named. */
  source?: ChangesSource;
  onClose: () => void;
  /** Where focus goes when what opened the dialog is no longer on the page. */
  fallbackFocus?: () => void;
}

export default function AlbumChangesDialog({ albumId, source, onClose, fallbackFocus }: Props) {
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
          {albumId !== null && (
            <Session key={`${albumId} ${JSON.stringify(source ?? null)}`} openedFor={albumId} opened={source} />
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Header({ title }: { title: string }) {
  return (
    <div className="flex items-center justify-between px-4 min-h-11 border-b border-line shrink-0">
      <div className="flex items-center gap-2 min-w-0">
        <Disc3 className="w-3.5 h-3.5 text-accent shrink-0" aria-hidden />
        <Dialog.Title className="font-semibold text-md truncate">{title}</Dialog.Title>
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
  );
}

const sourceFrom = (opened: ChangesSource | undefined): PlanSource | null => {
  if (opened?.kind === "edition" && opened.releaseId) return { kind: "edition", release_id: opened.releaseId };
  if (opened?.kind === "save") return { kind: "save", save_id: opened.saveId };
  if (opened?.kind === "stored_match" || opened?.kind === "file_names" || opened?.kind === "supplied_cover") {
    return { kind: opened.kind };
  }
  return null;
};

/** What a change would write, to tell a value that moved from one that did not. */
const written = (c: PlanChange) => JSON.stringify([c.old, c.new, c.files, c.effects, c.cover?.new?.ref]);

/** What can differ between two readings of the held editions without anyone
 *  having looked anything up. */
const heldState = (h: HeldEditions) => JSON.stringify([h.presence, h.files, h.stored_match, h.editions]);

/** One opening of the dialog: its choice and ticks live no longer than it. */
function Session({ openedFor, opened }: { openedFor: string; opened: ChangesSource | undefined }) {
  // A rename gives the album a new id; the dialog follows.
  const [albumId, setAlbumId] = useState(openedFor);
  const [source, setSource] = useState<PlanSource | null>(() => sourceFrom(opened));
  const release = source?.kind === "edition" ? source.release_id : null;
  const sourceKey = JSON.stringify(source);
  const [ticks, setTicks] = useState<Ticks>(NO_TICKS);
  /** The wanted changes of an earlier save's outstanding ones; `null` until
   *  one is ticked or unticked, so its own defaults stand. */
  const [wanted, setWanted] = useState<Ticks | null>(null);
  /** The save shown in place of the preview. */
  const [saveId, setSaveId] = useState<string | null>(() =>
    opened?.kind === "show_save" ? opened.saveId : opened?.kind === "save" ? null : rememberedSave(openedFor),
  );
  const [known, setKnown] = useState<AlbumSave>();
  const [left, setLeft] = useState<ReadonlySet<string>>(
    () => new Set(opened?.kind === "save" ? [opened.saveId] : []),
  );
  const [refusal, setRefusal] = useState<string | null>(null);
  const untickMoved = useRef(false);
  const [staged, setStaged] = useState<StagedCover | null>(
    opened?.kind === "supplied_cover" ? opened.art : null,
  );
  const [stale, setStale] = useState(false);
  const [gone, setGone] = useState(false);
  // The changes on screen, and the held set they were worked out from.
  const [accepted, setAccepted] = useState<{ plan: ChangePlan; revision: number; key: string } | null>(null);

  const albums = useAlbumsSnapshot();
  const album = albums.data?.find((a) => a.id === albumId) ?? null;

  // A save that is running or was interrupted is shown first.
  const currentQ = useCurrentSave(albumId);
  const current = currentQ.data?.save ?? null;
  if (saveId === null && current && !left.has(current.save_id)) {
    setSaveId(current.save_id);
    setKnown(current);
  }
  const saveQ = useAlbumSave(saveId, known);
  const save = saveQ.data?.save ?? null;

  const approval = useMutation({
    mutationFn: async (args: PreviewArgs & { request_key: string; approval: Approval }) => {
      const done = await approveChanges(albumId, args);
      // Kept even if the dialog is closed before the answer.
      rememberSave(albumId, done.save.save_id);
      return done;
    },
  });
  const busy = saveId !== null || approval.isPending;

  const heldQ = useHeldEditions(albumId, !stale && !busy);
  const held = heldQ.data ?? null;
  const lookup = useLookUpEditions(albumId);
  const mode = useCleanupMode();
  const manual = mode === "manual";
  // Ticks not yet submitted belong to the mode they were made in.
  // Assisted and Intelligent automation propose alike, so only entering or
  // leaving Manual changes what a tick means.
  const [ticksManual, setTicksManual] = useState(manual);
  const [modeChanged, setModeChanged] = useState(false);
  if (ticksManual !== manual) {
    setTicksManual(manual);
    setTicks(NO_TICKS);
    setWanted(null);
    setModeChanged(true);
  }
  const plan = accepted && accepted.key === sourceKey ? accepted.plan : null;
  const outstanding = source?.kind === "save";
  // Sources other than an edition can offer changes that start unticked, so
  // the ticks are kept as what is wanted.
  const byWanted = !!source && source.kind !== "edition";
  const selection = byWanted
    ? wanted === null
      ? {}
      : wanted.size > 0 || manual
        ? { ticked: untickedFor(wanted) }
        : { unticked: (plan?.changes ?? []).map((c) => c.id).sort() }
    : manual
      ? { ticked: untickedFor(ticks) }
      : { unticked: untickedFor(ticks) };
  const planQ = useChangePlan(albumId, source, selection, staged?.token ?? null, !stale && !busy);

  const missing = held?.presence === "missing" || !!album?.missing_since;
  const isTicked = (id: string) => {
    if (!byWanted) return manual ? ticks.has(id) : !ticks.has(id);
    return wanted ? wanted.has(id) : !!plan?.changes.find((c) => c.id === id)?.ticked;
  };

  // An answer replaces what is shown only when it was derived from the same
  // state; another state is said, not swapped in. (Adjusted while rendering.)
  const next = planQ.data;
  if (!stale && !busy && held && next && next !== accepted?.plan) {
    if (plan && next.derived_from !== plan.derived_from) setStale(true);
    else setAccepted({ plan: next, revision: held.revision, key: sourceKey });
  }
  // A lookup that lands after the changes were worked out.
  if (!stale && !busy && plan && held && accepted && held.revision !== accepted.revision) setStale(true);

  const shown = useRef({ held, plan, source, selection, art: staged?.token ?? null, busy });
  useEffect(() => {
    shown.current = { held, plan, source, selection, art: staged?.token ?? null, busy };
  });

  useEffect(
    () =>
      subscribeEditionStale(albumId, (signal) => {
        if (signal.kind === "renamed") {
          setAlbumId(signal.albumId);
          if (!shown.current.busy) setStale(true);
        } else if (shown.current.busy) {
          // The save's own writes.
        } else if (signal.kind === "stale") setStale(true);
        else {
          // Nothing names the album: ask quietly, and only compare.
          const now = shown.current;
          void (async () => {
            if (now.held) {
              const next = await getAlbumEditions(albumId);
              if (heldState(next) !== heldState(now.held)) setStale(true);
            }
            if (now.plan && now.source) {
              const next = await previewChanges(albumId, {
                source: now.source,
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

  const clearTicks = () => {
    setTicks(NO_TICKS);
    setWanted(null);
  };

  /** After a refused approval no tick stays on a value that has moved. */
  const dropMoved = (before: ChangePlan, after: ChangePlan) => {
    const moved = after.changes.filter((c) => {
      const was = before.changes.find((b) => b.id === c.id);
      return was && written(was) !== written(c);
    });
    if (moved.length === 0) return;
    const untick = (of: Ticks, how: typeof toggle) =>
      moved.reduce((t, c) => how(t, c.id, false, after.changes), of);
    if (byWanted) {
      setWanted(untick(new Set(after.changes.filter((c) => c.ticked).map((c) => c.id)), toggleOnly));
    } else {
      setTicks((t) => untick(t, manual ? toggleOnly : toggle));
    }
  };

  const refresh = async () => {
    // A failed read still carries the answer before it: that one stays marked
    // out of date.
    const read = await heldQ.refetch();
    if (read.isError) return;
    const h = read.data;
    if (release && h && !h.editions.some((e) => e.release_id === release)) {
      setSource(null);
      setAccepted(null);
      clearTicks();
      setGone(true);
    } else if (source && h) {
      const derived = await planQ.refetch();
      if (derived.isError) return;
      const p = derived.data;
      if (p && plan && untickMoved.current) dropMoved(plan, p);
      setAccepted(p ? { plan: p, revision: h.revision, key: sourceKey } : null);
    }
    if (h) {
      untickMoved.current = false;
      setRefusal(null);
      setStale(false);
    }
  };

  const choose = (next: PlanSource | null) => {
    if (JSON.stringify(next) !== sourceKey) {
      clearTicks();
      setAccepted(null);
    }
    setGone(false);
    setRefusal(null);
    approval.reset();
    setSource(next);
  };
  const chooseEdition = (id: string | null) => choose(id === null ? null : { kind: "edition", release_id: id });

  /** Leave the outcome of a save, for the comparison or another source. */
  const leave = (next: PlanSource | null) => {
    if (saveId) setLeft((l) => new Set(l).add(saveId));
    forgetSave(albumId);
    setSaveId(null);
    setKnown(undefined);
    setStale(false);
    setAccepted(null);
    clearTicks();
    setSource(next);
    approval.reset();
    void heldQ.refetch();
  };
  // A save that is no longer kept.
  if (saveId !== null && saveQ.isError && !save) leave(null);

  // The request key of one approval: kept while its answer is lost, so a retry
  // is the same save; made anew for anything else.
  const keyRef = useRef<{ signature: string; key: string } | null>(null);
  const sending = useRef(false);
  const lookupNeeded =
    planQ.isError &&
    planQ.error instanceof ApiError &&
    (planQ.error.body as { reason?: string } | null)?.reason === "lookup_needed";
  // The stored match's corrections are held in memory only. The first lookup
  // of an album stores its match, which drops what was just worked out, so a
  // second one may be needed before they are held.
  const lookUpStored = useMutation({
    mutationFn: async () => {
      shown.current.busy = true;
      try {
        for (let i = 0; i < 2; i += 1) {
          await getAlbumResolution(albumId);
          const read = await planQ.refetch();
          if (!read.isError) return;
        }
      } finally {
        shown.current.busy = false;
      }
    },
  });
  const needsText =
    lookUpStored.isSuccess && !lookUpStored.isPending
      ? "The lookup found no match. Look up editions below to choose one, or try again."
      : "The stored match has to be looked up before its corrections can be shown.";
  const unavailable = lookupNeeded
    ? "Look up the stored match first."
    : whyNot(plan, !!plan && planQ.data === plan && !planQ.isFetching, stale);
  const approve = () => {
    if (sending.current || unavailable !== null || !plan?.approval || !source) return;
    sending.current = true;
    // Its writes are not news to this dialog from here on.
    shown.current.busy = true;
    const args = { source, ...selection, staged_art: staged?.token ?? null, approval: plan.approval };
    const signature = JSON.stringify(args);
    const key = keyRef.current?.signature === signature ? keyRef.current.key : newRequestKey();
    keyRef.current = { signature, key };
    setRefusal(null);
    setModeChanged(false);
    approval.mutate(
      { ...args, request_key: key },
      {
        onSuccess: ({ save }) => {
          keyRef.current = null;
          setKnown(save);
          setSaveId(save.save_id);
        },
        onError: (e) => {
          shown.current.busy = false;
          if (!(e instanceof ApiError)) return;
          keyRef.current = null;
          const body = e.body as { reason?: string; changed?: string[] } | null;
          if (body?.reason === "stale") {
            untickMoved.current = true;
            setRefusal(`Nothing was written: ${staleText(body.changed ?? [])}.`);
            setStale(true);
          } else setRefusal(`Nothing was written. ${e.message}`);
        },
        onSettled: () => {
          sending.current = false;
        },
      },
    );
  };

  const failure = source && planQ.isError && !lookupNeeded ? (planQ.error as Error).message : null;
  const readFailure = heldQ.isError ? (heldQ.error as Error).message : null;

  const unsent =
    approval.isError && !(approval.error instanceof ApiError)
      ? "The approval could not be sent. Activate Approve again: it will not save twice."
      : null;

  // The live region's text changes once for each: a preview worked out, out
  // of date, not to be had, or the state of a save.
  const announcement = saveId
    ? save
      ? saveAnnouncement(save)
      : ""
    : approval.isPending
      ? "Saving the approved changes."
      : // Said by the refusal itself.
        refusal
        ? ""
        : stale
          ? `This is out of date: the album has changed. ${
              readFailure || failure ? `It could not be refreshed: ${readFailure || failure}` : "Press Refresh."
            }`
          : lookupNeeded
            ? needsText
            : failure
            ? `The changes could not be worked out: ${failure}`
            : modeChanged
              ? `Cleanup mode is now ${MODE_LABEL[mode]}. Your ticks were cleared.`
              : plan
                ? "Preview ready. Nothing has been written."
                : "";

  const title = album?.title || album?.dir_name || "this album";

  return (
    <>
      <Header title={saveId || byWanted ? "Review changes" : "Which edition do you own?"} />
      <p role="status" aria-label="Comparison status" className="sr-only">
        {announcement}
      </p>
      {!saveId && refusal && (
        <p role="alert" className="px-4 py-2 border-b border-line text-sm text-err">
          {refusal}
        </p>
      )}
      {!saveId && unsent && (
        <p role="alert" className="px-4 py-2 border-b border-line text-sm text-err">
          {unsent}
        </p>
      )}
      {!saveId && stale && (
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
        {saveId ? (
          save ? (
            <Outcome
              save={save}
              onBack={() => leave(null)}
              onOutstanding={() => leave({ kind: "save", save_id: save.save_id })}
            />
          ) : (
            <p className="text-sm text-fg-3">Reading the save…</p>
          )
        ) : (
          <>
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
                {source && !missing ? (
                  <>
                    <button type="button" className={BUTTON} onClick={() => choose(null)}>
                      Back to the comparison
                    </button>
                    {outstanding && <p className="text-sm">The changes still outstanding from your save.</p>}
                    {lookupNeeded && (
                      <p className="text-sm flex flex-wrap items-center gap-2">
                        <span>{needsText}</span>
                        <button
                          type="button"
                          className={BUTTON}
                          disabled={lookUpStored.isPending}
                          onClick={() => lookUpStored.mutate()}
                        >
                          {lookUpStored.isPending ? "Looking up…" : "Look up"}
                        </button>
                        {lookUpStored.isError && <span className="text-err">{(lookUpStored.error as Error).message}</span>}
                      </p>
                    )}
                    <Preview
                      needsLookup={lookupNeeded}
                      outstanding={outstanding}
                      editions={held.editions}
                      release={release}
                      plan={plan}
                      missing={plan?.presence === "missing"}
                      isTicked={isTicked}
                      disabled={stale || approval.isPending}
                      onRelease={chooseEdition}
                      onToggle={(id, ticked) => {
                        if (!plan) return;
                        setModeChanged(false);
                        setRefusal(null);
                        approval.reset();
                        if (byWanted) {
                          const now = wanted ?? new Set(plan.changes.filter((c) => c.ticked).map((c) => c.id));
                          setWanted(toggleOnly(now, id, ticked, plan.changes));
                        } else setTicks((manual ? toggleOnly : toggle)(ticks, id, ticked, plan.changes));
                      }}
                    />
                    {plan && plan.presence !== "missing" && <ApprovalSummary plan={plan} />}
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
                    <Comparison held={held} album={album} onChoose={missing ? null : chooseEdition} />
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
          </>
        )}
      </div>
      <div className="flex flex-wrap items-center justify-end gap-2 min-h-12 px-3 py-1.5 border-t border-line bg-panel-2 shrink-0">
        {!saveId && source && !missing && (
          <ApproveButton unavailable={unavailable} pending={approval.isPending} onApprove={approve} />
        )}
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
