import { useCallback, useEffect, useRef, useState } from "react";

/** Own writes still on their way back; more than this and the oldest are forgotten. */
const PENDING_MAX = 64;

/**
 * A text field whose value is stored somewhere that answers late (the address).
 * The field shows what was typed, at once; `stored` only replaces it when it
 * is not one of the values this field wrote and has not yet seen come back.
 * Without that, a key typed before the last one arrived is lost when the
 * stored value is drawn over the field.
 */
export function useTypedText(
  stored: string,
  write: (value: string) => void,
): [string, (value: string) => void] {
  const [text, setText] = useState(stored);
  const pending = useRef<string[]>([]);

  useEffect(() => {
    const at = pending.current.indexOf(stored);
    if (at >= 0) {
      // One of ours, come back: everything written before it is settled too.
      pending.current = pending.current.slice(at + 1);
      return;
    }
    // Changed by something else (a link, Back, a command).
    pending.current = [];
    setText(stored);
  }, [stored]);

  const type = useCallback(
    (value: string) => {
      pending.current = [...pending.current.slice(-(PENDING_MAX - 1)), value];
      setText(value);
      write(value);
    },
    [write],
  );

  return [text, type];
}
