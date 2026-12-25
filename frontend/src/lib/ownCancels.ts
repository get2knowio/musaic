/** The batches the collector just cancelled: their cancellation is said by the
 * press itself, not a second time by the announcer. */
const own = new Set<string>();

export const noteOwnCancel = (batchId: string) => void own.add(batchId);
export const wasOwnCancel = (batchId: string | null | undefined) => !!batchId && own.has(batchId);
/** Test hook. */
export const resetOwnCancels = () => own.clear();
