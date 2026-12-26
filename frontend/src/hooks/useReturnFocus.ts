/**
 * For a dialog with no `Dialog.Trigger` (one opened by several controls, or
 * from state): focus goes back to what had it when the dialog opened.
 */
import { useRef } from "react";

export function useReturnFocus() {
  const back = useRef<HTMLElement | null>(null);
  return {
    onOpenAutoFocus: () => {
      const before = document.activeElement;
      back.current = before instanceof HTMLElement && before !== document.body ? before : null;
    },
    onCloseAutoFocus: (e: Event) => {
      // A control that is gone since: the page's own effect places focus.
      e.preventDefault();
      if (back.current?.isConnected) back.current.focus();
      back.current = null;
    },
  };
}
