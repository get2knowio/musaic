/**
 * Read queries again because an event said they changed, where events can come
 * far faster than a read is answered and drawn: a batch of saves, a Fix all.
 *
 * A read already running may predate the change, so another follows it; it is
 * not cancelled, since a steady stream of events would then never let one
 * finish (and a read that cannot be aborted would go on beside its successor
 * until the browser refused more). After a read that was not quick, the next
 * one waits: drawing a large library takes longer than reading it, and the
 * page has to stay usable (Stop is pressed while this goes on). However many
 * events arrive meanwhile, one read is owed.
 */
import type { QueryClient, QueryKey } from "@tanstack/react-query";

/** How long the next read is held back: several times what the last one took,
 *  within these bounds. */
const MIN_REST_MS = 2000;
const MAX_REST_MS = 8000;
/** A read this quick costs nothing worth resting after. */
const QUICK_MS = 50;

/** Per client, the keys with a read running or resting; true when another is owed. */
const busy = new WeakMap<QueryClient, Map<string, boolean>>();

export function refreshSteadily(qc: QueryClient, queryKey: QueryKey): void {
  const keys = busy.get(qc) ?? new Map<string, boolean>();
  busy.set(qc, keys);
  const name = JSON.stringify(queryKey);
  if (keys.has(name)) {
    keys.set(name, true);
    return;
  }
  const filters = { queryKey };
  // Someone else's read is running: it may predate this change.
  keys.set(name, qc.isFetching(filters) > 0);
  const started = Date.now();
  const rest = () => {
    const next = () => {
      const owed = keys.get(name);
      keys.delete(name);
      if (owed) refreshSteadily(qc, queryKey);
    };
    const took = Date.now() - started;
    // A read that nothing on screen waits for is not awaited above, so it can
    // still run here: looked at again at once, that would never let it end.
    if (took < QUICK_MS && qc.isFetching(filters) === 0) next();
    else setTimeout(next, Math.min(Math.max(4 * took, MIN_REST_MS), MAX_REST_MS));
  };
  // Nothing of its own to cancel when none runs; one that runs is let finish.
  const read = keys.get(name)
    ? qc.invalidateQueries(filters, { cancelRefetch: false })
    : qc.invalidateQueries(filters);
  void Promise.resolve(read).then(rest, rest);
}
