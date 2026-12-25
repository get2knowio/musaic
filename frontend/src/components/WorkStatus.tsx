import { useEligibleNames } from "@/hooks/useEligibleNames";
import { workWords, type WorkFacts } from "@/lib/workWords";

/**
 * What is known of one research request beyond its state's name: who holds it
 * and until when, what it waits for, or why it ended. Nothing where the name
 * says it all.
 */
export function WorkDetail({ item }: { item: WorkFacts }) {
  const names = useEligibleNames(item.state === "queued" && !!item.waitingForAgent);
  const { words, detail } = workWords(item, names);
  switch (item.state) {
    case "claimed":
    case "running":
      return <div className="w-full text-fg-3">{detail.join(" · ")}</div>;
    case "queued":
      return (
        <div className={`w-full break-words ${item.waitingForAgent ? "text-warn" : "text-fg-3"}`}>
          {[item.waitingForAgent ? `${words}.` : null, ...detail].filter(Boolean).join(" ")}
        </div>
      );
    case "failed":
    case "cancelled": {
      const said = [item.endReason === "stale_context" ? `${words}.` : null, ...detail].filter(Boolean);
      return said.length > 0 ? <div className="w-full break-words text-fg-3">{said.join(" ")}</div> : null;
    }
    default:
      return null;
  }
}
