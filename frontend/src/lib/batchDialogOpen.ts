/** Whether the batch dialog is open: it says its batch's progress itself. */
import { useSyncExternalStore } from "react";

let open = 0;
const listeners = new Set<() => void>();
const tell = () => listeners.forEach((l) => l());

/** Note one open dialog; the answer notes it closed. */
export function noteBatchDialog(): () => void {
  open++;
  tell();
  return () => {
    open--;
    tell();
  };
}

export const useBatchDialogOpen = () =>
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => open > 0,
  );
