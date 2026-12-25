/**
 * The instructions for an assistant, copied (spec 017). A clipboard that is
 * absent or refuses is said, and the text is shown selected to copy by hand.
 */
import { useLayoutEffect, useRef, useState } from "react";

import { PROCESS_PENDING_INSTRUCTIONS } from "@/lib/agentCopy";

const BUTTON =
  "h-7 px-2.5 border border-line rounded text-xs text-fg-2 hover:bg-bg-3 " +
  "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent";

export default function CopyInstructions({ label = "Copy instructions" }: { label?: string }) {
  const [result, setResult] = useState<"copied" | "failed" | null>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    if (result === "failed") field.current?.select();
  }, [result]);
  const copy = async () => {
    try {
      // Absent on an insecure origin and in some webviews.
      if (!navigator.clipboard) throw new Error("no clipboard");
      await navigator.clipboard.writeText(PROCESS_PENDING_INSTRUCTIONS);
      setResult("copied");
    } catch {
      setResult("failed");
    }
  };
  return (
    <div className="space-y-1 text-fg-2">
      <button type="button" className={BUTTON} onClick={() => void copy()}>
        {label}
      </button>
      {result && (
        <p role="status" className="text-xs">
          {result === "copied" ? "Instructions copied." : "Couldn't copy. Select the text below and copy it."}
        </p>
      )}
      {result === "failed" && (
        <textarea
          ref={field}
          readOnly
          rows={4}
          aria-label="Instructions for your assistant"
          value={PROCESS_PENDING_INSTRUCTIONS}
          className="w-full mono text-xs bg-panel rounded border border-line px-2 py-1.5 focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
        />
      )}
    </div>
  );
}
