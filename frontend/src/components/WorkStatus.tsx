import type { DelegatedWorkItem } from "@/lib/api";
import { ago } from "@/lib/agentCopy";

type Holding = Pick<DelegatedWorkItem, "holder" | "lastHeartbeatAt" | "leaseExpiresAt" | "waitingForAgent"> & { state: string };

/**
 * What an assistant is doing with one research request: who holds it, when
 * it was last heard from and when the claim lapses, or that nobody is
 * listening. Nothing for a request in any other state.
 */
export function WorkDetail({ item }: { item: Holding }) {
  if (item.state === "claimed" || item.state === "running") {
    return (
      <div className="w-full text-fg-3">
        {item.holder ? `Held by ${item.holder}` : "Held"}
        <span className="mx-1.5">·</span>Last heard from {ago(item.lastHeartbeatAt)}
        <span className="mx-1.5">·</span>Claim lapses{" "}
        {item.leaseExpiresAt ? new Date(item.leaseExpiresAt).toLocaleTimeString() : "unknown"}
      </div>
    );
  }
  if (item.waitingForAgent) {
    return (
      <div className="w-full text-warn">
        Waiting for an assistant. No connected assistant is listening; ask yours to process pending Musaic work.
      </div>
    );
  }
  return null;
}
