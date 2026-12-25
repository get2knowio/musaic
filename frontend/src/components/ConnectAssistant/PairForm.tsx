import { useState } from "react";
import { Plug } from "lucide-react";

import { useCreateAgentPairing } from "@/hooks/useAgents";
import { AGENT_KINDS, type AgentKind, type AgentPairingCreated } from "@/lib/api";
import { AGENT_KIND_LABEL } from "@/lib/agentCopy";
import { errorText } from "@/lib/errors";
import { BUTTON } from "./styles";

/** Read and propose are the safe starting scopes; the rest are opt-in. */
const DEFAULT_SCOPES: readonly AgentKind[] = ["library.read", "proposal.submit"];

export default function PairForm({ onCreated }: { onCreated: (p: AgentPairingCreated) => void }) {
  const create = useCreateAgentPairing();
  const [name, setName] = useState("");
  const [scopes, setScopes] = useState<Set<string>>(() => new Set(DEFAULT_SCOPES));

  const toggle = (kind: string) =>
    setScopes((prev) => {
      const next = new Set(prev);
      if (next.has(kind)) next.delete(kind);
      else next.add(kind);
      return next;
    });

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    create.mutate(
      { name: name.trim(), scopes: AGENT_KINDS.filter((k) => scopes.has(k)) },
      {
        onSuccess: (p) => {
          onCreated(p);
          setName("");
          setScopes(new Set(DEFAULT_SCOPES));
        },
      },
    );
  };

  return (
    <form onSubmit={submit} aria-label="Add an assistant" className="rounded-md border border-line bg-panel-2 p-3 space-y-3">
      <div>
        <label htmlFor="agent-name" className="block text-sm font-medium mb-1">
          Assistant name
        </label>
        <input
          id="agent-name"
          data-settings-focus
          type="text"
          value={name}
          // The backend refuses a name over 64 characters (once trimmed).
          maxLength={64}
          onChange={(e) => setName(e.target.value)}
          placeholder="For example: My assistant"
          className="h-8 w-full max-w-xs px-2 rounded border border-line bg-panel text-sm"
        />
      </div>
      <fieldset>
        <legend className="text-sm font-medium mb-1">What it may do</legend>
        <div className="space-y-1">
          {AGENT_KINDS.map((kind) => (
            <label key={kind} className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={scopes.has(kind)} onChange={() => toggle(kind)} />
              {AGENT_KIND_LABEL[kind]}
            </label>
          ))}
        </div>
      </fieldset>
      {create.isError && (
        <p role="alert" className="text-xs text-err">
          {errorText(create.error, "Could not add the assistant")}
        </p>
      )}
      <button type="submit" disabled={!name.trim() || scopes.size === 0 || create.isPending} className={`${BUTTON} inline-flex items-center gap-1.5`}>
        <Plug className="w-3.5 h-3.5" aria-hidden />
        {create.isPending ? "Adding…" : "Add assistant"}
      </button>
    </form>
  );
}
