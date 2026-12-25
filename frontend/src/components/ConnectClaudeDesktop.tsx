import * as Dialog from "@radix-ui/react-dialog";
import { useRef } from "react";

import { useReturnFocus } from "@/components/DetailSheet/useReturnFocus";
import { CLAUDE_COPY } from "@/lib/agentCopy";
import {
  ClaudeDesktopBody,
  ClaudeDesktopConfirm,
} from "@/components/ConnectAssistant/ClaudeDesktop";
import { BUTTON } from "@/components/ConnectAssistant/styles";
import { useClaudeDesktopConnect } from "@/components/ConnectAssistant/useClaudeDesktopConnect";

/**
 * Connect Claude Desktop: the readiness report, the exact program the
 * extension will run, and one confirm button. Nothing is created until the
 * button is pressed, and only the desktop window can press it.
 */
export default function ConnectClaudeDesktop({ onClose }: { onClose: () => void }) {
  const desktop = useClaudeDesktopConnect();
  const returnFocus = useReturnFocus(true);
  const closeRef = useRef<HTMLButtonElement>(null);

  return (
    <Dialog.Root
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-[60] bg-black/45 backdrop-blur-[1px]" />
        <Dialog.Content
          className="fixed top-1/2 left-1/2 z-[61] -translate-x-1/2 -translate-y-1/2 w-[min(520px,95vw)] max-h-[90vh] overflow-y-auto bg-panel border border-line rounded-md shadow-sheet outline-none"
          onOpenAutoFocus={(e) => {
            e.preventDefault();
            closeRef.current?.focus();
          }}
          onCloseAutoFocus={returnFocus}
          aria-describedby={undefined}
        >
          <div className="px-4 py-3 border-b border-line">
            <Dialog.Title className="font-semibold text-md">{CLAUDE_COPY.connectAction}</Dialog.Title>
          </div>
          <div className="px-4 py-3.5 space-y-3">
            <ClaudeDesktopBody desktop={desktop} />
          </div>
          <div className="flex items-center justify-end gap-2 px-4 py-3 border-t border-line bg-panel-2 rounded-b-md">
            <button ref={closeRef} type="button" onClick={onClose} className={BUTTON}>
              Close
            </button>
            <ClaudeDesktopConfirm desktop={desktop} />
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
