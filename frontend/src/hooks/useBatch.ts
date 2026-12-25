/**
 * The prepared batch behind the preview dialog (spec 016).
 *
 * It is kept here and not in the query cache, and no event refreshes it: the
 * preview is what the collector is about to approve, so nothing may move it
 * under them. Events only lead to the question whether Review has something new,
 * and the answer changes that notice alone.
 *
 * Every request about the batch goes through one queue, so that ticks reach the
 * app in the order they were made and a page is never older than a tick sent
 * before it.
 */
import { useEffect, useRef, useState } from "react";

import { useReviewSnapshot } from "@/hooks/useReviewSnapshot";
import { ApiError, approveBatch, discardBatch, getBatchPage, prepareBatch, selectBatch } from "@/lib/api";
import { totalsText, type BatchOption } from "@/lib/albumBatch";
import { newRequestKey } from "@/lib/albumSave";
import type { BatchMember, BatchPage, BatchSort, BatchTotals } from "@/lib/types";

export const BATCH_PAGE = 50;

const RESET = "The selection was reset: every eligible change is ticked again.";

const bodyKey = (e: unknown, key: "code" | "reason"): unknown =>
  e instanceof ApiError && e.body && typeof e.body === "object" ? (e.body as Record<string, unknown>)[key] : undefined;

const isGone = (e: unknown) => bodyKey(e, "code") === "batch_gone";

const words = (e: unknown) => (e instanceof Error && e.message ? e.message : "The app did not answer.");

/** `members` with the ticks not yet answered for. */
function withIntent(members: readonly BatchMember[], intent: ReadonlyMap<string, boolean>): BatchMember[] {
  return members.map((m) => ({
    ...m,
    changes: m.changes.map((c) => ({ ...c, included: intent.get(c.id) ?? c.included })),
  }));
}

export function useBatch(options: readonly BatchOption[], initial: BatchOption["key"], reset = false) {
  const [scope, setScope] = useState(initial);
  const [page, setPage] = useState<BatchPage | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [counted, setCounted] = useState<string>("");
  const [view, setViewState] = useState<{ offset: number; sort: BatchSort }>({ offset: 0, sort: "artist" });
  /** The view as last asked for: an answer can come long after its question. */
  const viewNow = useRef(view);
  const setView = (next: { offset: number; sort: BatchSort }) => {
    viewNow.current = next;
    setViewState(next);
  };
  const [unanswered, setUnanswered] = useState(0);
  const [sending, setSending] = useState(false);
  const [approved, setApproved] = useState<string | null>(null);

  /** The batch now held, and whether approval took it over. */
  const held = useRef<{ id: string | null; approved: boolean }>({ id: null, approved: false });
  const generation = useRef(0);
  const queue = useRef<Promise<void>>(Promise.resolve());
  /** Ticks sent and not yet answered, by change id, with how many are out. */
  const intent = useRef(new Map<string, { included: boolean; out: number }>());
  const requestKey = useRef<{ batch: string; key: string } | null>(null);
  const busy = useRef(false);

  const enqueue = (work: () => Promise<void>) => {
    queue.current = queue.current.then(work).catch(() => {});
  };
  const forget = () => {
    const { id, approved } = held.current;
    held.current = { id: null, approved: false };
    // One being approved is the app's now: dropping it could undo the press.
    if (id && !approved && !busy.current) void discardBatch(id).catch(() => {});
  };
  const intended = () => new Map([...intent.current].map(([id, v]) => [id, v.included]));

  const prepare = (key: BatchOption["key"], why: string | null) => {
    const option = options.find((o) => o.key === key) ?? options[0];
    if (!option) return;
    const mine = ++generation.current;
    forget();
    intent.current.clear();
    requestKey.current = null;
    setScope(option.key);
    setPage(null);
    setFailed(null);
    setNotice(why);
    setCounted("");
    setUnanswered(0);
    setView({ offset: 0, sort: "artist" });
    enqueue(async () => {
      try {
        const next = await prepareBatch(option.request);
        // Asked for something else, or closed, while this was made.
        if (mine !== generation.current) return void discardBatch(next.id).catch(() => {});
        held.current = { id: next.id, approved: false };
        setPage(next);
      } catch (e) {
        if (mine === generation.current) setFailed(words(e));
      }
    });
  };

  const again = (why: string) => prepare(scope, `${why} ${RESET}`);

  /** Read a page of the batch held, then `apply` it, unless another is asked. */
  const read = (next: { offset: number; sort: BatchSort }, apply: (page: BatchPage) => void) => {
    const mine = generation.current;
    enqueue(async () => {
      const id = held.current.id;
      if (!id || mine !== generation.current) return;
      try {
        const answer = await getBatchPage(id, { ...next, limit: BATCH_PAGE });
        if (mine === generation.current) apply(answer);
      } catch (e) {
        // Approving takes the batch away: that is no loss.
        if (mine !== generation.current || busy.current || held.current.approved) return;
        if (isGone(e)) again("This preview was no longer held, so it was prepared again.");
        else setNotice(words(e));
      }
    });
  };

  const show = (next: { offset: number; sort: BatchSort }) => {
    if (busy.current) return;
    setView(next);
    read(next, (answer) => setPage({ ...answer, members: withIntent(answer.members, intended()) }));
  };

  const include = (changes: readonly string[], included: boolean) => {
    // What is being approved is what was shown when Approve was pressed.
    if (busy.current) return;
    const mine = generation.current;
    for (const id of changes) intent.current.set(id, { included, out: (intent.current.get(id)?.out ?? 0) + 1 });
    setPage((p) => p && { ...p, members: withIntent(p.members, intended()) });
    setUnanswered((n) => n + 1);
    setCounted("");
    enqueue(async () => {
      const id = held.current.id;
      if (!id || mine !== generation.current) return;
      let totals: BatchTotals | null = null;
      try {
        ({ totals } = await selectBatch(id, included ? { include: [...changes] } : { exclude: [...changes] }));
      } catch (e) {
        if (mine !== generation.current) return;
        if (isGone(e)) return again("This preview was no longer held, so it was prepared again.");
        setNotice(words(e));
      }
      if (mine !== generation.current) return;
      for (const change of changes) {
        const entry = intent.current.get(change);
        if (entry && --entry.out <= 0) intent.current.delete(change);
      }
      setUnanswered((n) => n - 1);
      if (totals) {
        setPage((p) => p && { ...p, totals: totals! });
        setCounted(`${totalsText(totals)}.`);
      } else {
        // What the app holds is not known: ask.
        read(viewNow.current, (answer) => setPage({ ...answer, members: withIntent(answer.members, intended()) }));
      }
    });
  };

  const approve = async () => {
    if (!page || unanswered > 0 || page.totals.changes === 0 || busy.current) return;
    busy.current = true;
    const mine = generation.current;
    setSending(true);
    setNotice(null);
    if (requestKey.current?.batch !== page.id) requestKey.current = { batch: page.id, key: newRequestKey() };
    try {
      const { batch_id } = await approveBatch(page.id, {
        request_key: requestKey.current.key,
        totals_digest: page.totals.digest,
      });
      held.current.approved = true;
      setApproved(batch_id);
    } catch (e) {
      busy.current = false;
      // Closed meanwhile: nothing here to prepare or to say. The app drops an
      // old preview by itself.
      if (mine !== generation.current) return;
      const reason = bodyKey(e, "reason");
      if (isGone(e) || reason === "totals_changed" || reason === "shared_folder" || reason === "library_changed") {
        again(`Nothing was saved. ${words(e)} The preview was prepared again.`);
      } else if (e instanceof ApiError && e.status < 500) {
        setNotice(`Nothing was saved. ${words(e)}`);
      } else {
        setNotice("No answer came back. Press Approve again: nothing is saved twice.");
      }
    } finally {
      busy.current = false;
      setSending(false);
    }
  };

  // Prepared once per opening; discarded when the dialog goes without approval.
  const started = useRef(false);
  const alive = useRef(false);
  useEffect(() => {
    alive.current = true;
    if (!started.current) {
      started.current = true;
      prepare(initial, reset ? RESET : null);
    }
    return () => {
      alive.current = false;
      // An effect run again at once (development) is not a close.
      setTimeout(() => {
        if (alive.current) return;
        generation.current++;
        forget();
      }, 0);
    };
    // Once: what it was opened with.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Review moved: ask whether it has something this batch does not. One
  // question at a time, and the answer is all that changes.
  const revision = useReviewSnapshot().snapshot?.revision;
  const seen = useRef<number | undefined>(undefined);
  const asking = useRef(false);
  useEffect(() => {
    const before = seen.current;
    seen.current = revision;
    if (before === undefined || before === revision || asking.current) return;
    if (!page || page.new_items_in_review || approved) return;
    asking.current = true;
    read(view, (answer) => {
      if (answer.new_items_in_review) setPage((p) => p && { ...p, new_items_in_review: true });
    });
    enqueue(async () => void (asking.current = false));
    // Only a new revision asks.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [revision]);

  return {
    scope,
    page,
    failed,
    notice,
    /** The totals as last answered after a change, to be said. */
    counted,
    view,
    /** Totals are still to come. */
    pending: unanswered > 0,
    sending,
    approved,
    choose: (key: BatchOption["key"]) => prepare(key, RESET),
    retry: () => prepare(scope, null),
    show,
    include,
    approve,
  };
}
