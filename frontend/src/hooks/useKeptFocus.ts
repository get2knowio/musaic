/**
 * Keeps the keyboard on a row whose focused control goes away when the row
 * changes (spec 017, FR-014): the focus moves to the row, never to the top of
 * the page or of a dialog. Spread the result on an element with `tabIndex={-1}`.
 */
import { useLayoutEffect, useRef, type FocusEvent } from "react";

export function useKeptFocus<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const held = useRef<Element | null>(null);
  // After every render, and before a focus trap notices the control is gone.
  useLayoutEffect(() => {
    const was = held.current;
    if (!was || was.isConnected) return;
    held.current = null;
    const active = document.activeElement;
    if (ref.current && (!active || active === document.body)) ref.current.focus({ preventScroll: true });
  });
  return {
    ref,
    onFocus: (e: FocusEvent) => {
      held.current = e.target;
    },
    // Left by the collector, not by the control going: forgotten.
    onBlur: (e: FocusEvent) => {
      const left: Element = e.target;
      queueMicrotask(() => {
        if (held.current === left && left.isConnected && !ref.current?.contains(document.activeElement)) {
          held.current = null;
        }
      });
    },
  };
}
