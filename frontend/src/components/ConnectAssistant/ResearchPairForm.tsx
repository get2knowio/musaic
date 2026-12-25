import { useRef, useState } from "react";

import { useCreateAgentPairing } from "@/hooks/useAgents";
import type { AgentKind, AgentPairingCreated } from "@/lib/api";
import { AGENT_KIND_LABEL } from "@/lib/agentCopy";
import { errorText } from "@/lib/errors";
import { BUTTON } from "./styles";

/** The two rights research needs, and all that this form gives. */
const RESEARCH_RIGHTS: AgentKind[] = ["library.read", "proposal.submit"];

export default function ResearchPairForm({ onCreated }: { onCreated: (p: AgentPairingCreated) => void }) {
  const create = useCreateAgentPairing();
  const [name, setName] = useState("");
  // `isPending` comes a render later: a second Enter before it would add two.
  const sent = useRef(false);
  return (
    <form
      aria-label="Add an assistant"
      className="rounded border border-line bg-panel-2 p-3 space-y-2"
      onSubmit={(e) => {
        e.preventDefault();
        if (sent.current) return;
        sent.current = true;
        create.mutate(
          { name: name.trim(), scopes: RESEARCH_RIGHTS },
          { onSuccess: onCreated, onSettled: () => (sent.current = false) },
        );
      }}
    >
      <div>
        <label htmlFor="research-agent-name" className="block font-medium">
          Assistant name
        </label>
        <input
          id="research-agent-name"
          type="text"
          value={name}
          maxLength={64}
          onChange={(e) => setName(e.target.value)}
          placeholder="For example: My assistant"
          className="h-8 w-full max-w-xs px-2 rounded border border-line bg-panel"
        />
      </div>
      <div>
        <p>A new assistant gets two rights:</p>
        <ul className="list-disc pl-5 text-fg-2">
          {RESEARCH_RIGHTS.map((k) => (
            <li key={k}>{AGENT_KIND_LABEL[k]}</li>
          ))}
        </ul>
      </div>
      <p className="text-fg-2">No other right is given.</p>
      {create.isError && (
        <p role="alert" className="text-xs text-err">
          {errorText(create.error, "Could not add the assistant")}
        </p>
      )}
      <button type="submit" disabled={!name.trim() || create.isPending} className={BUTTON}>
        {create.isPending ? "Adding…" : "Add assistant"}
      </button>
    </form>
  );
}
