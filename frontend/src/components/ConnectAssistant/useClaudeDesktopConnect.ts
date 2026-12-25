import { useRef } from "react";

import { useClaudeDesktopStatus, useConnectClaudeDesktop } from "@/hooks/useAgents";
import { canConnectClaude } from "@/lib/desktop";

export function useClaudeDesktopConnect() {
  const status = useClaudeDesktopStatus(true);
  const connect = useConnectClaudeDesktop();
  // The mutation's pending flag lands a render later; this stops a second click in between.
  const sent = useRef(false);
  const confirm = () => {
    if (sent.current) return;
    sent.current = true;
    connect.mutate(undefined, { onSettled: () => (sent.current = false) });
  };
  return { status, connect, confirm, inShell: canConnectClaude() };
}

export type ClaudeDesktopConnect = ReturnType<typeof useClaudeDesktopConnect>;
