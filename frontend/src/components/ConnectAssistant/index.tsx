/**
 * Setting up an assistant for research, in place (spec 017): use one that may
 * take the work, give one the two rights it lacks, or add one with just those
 * two, then connect its program. Nothing is written without a press, and
 * nothing here queues work.
 */
import { useEffect, useRef, useState } from "react";

import { useGrantResearchRights } from "@/hooks/useAgents";
import { useResearchReadiness } from "@/hooks/useResearchReadiness";
import type { AgentPairingCreated, AssistantReadiness } from "@/lib/api";
import { AGENT_KIND_LABEL, ago } from "@/lib/agentCopy";
import { errorText } from "@/lib/errors";
import HostSteps from "./HostSteps";
import ResearchPairForm from "./ResearchPairForm";
import { BUTTON } from "./styles";

/** What is true of it now; never what it will do. */
function stateWords(a: AssistantReadiness): string {
  if (a.listening.state === "now") return "Listening now. It may take the work at once.";
  const then =
    a.listening.state === "last"
      ? `Last listened ${ago(a.listening.at)}.`
      : a.setup === "added"
        ? "Added. Its program has not connected yet."
        : "Connected before. Not listening now.";
  return `${then} Work begins when you ask your assistant.`;
}

export default function ConnectAssistant({ onCreated }: { onCreated?: (name: string) => void }) {
  const readiness = useResearchReadiness();
  const grant = useGrantResearchRights();
  const [created, setCreated] = useState<AgentPairingCreated | null>(null);
  const [adding, setAdding] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);

  const assistants = Array.isArray(readiness.data) ? readiness.data : null;
  // The ones that may take the work come first.
  const listed = [...(assistants ?? [])].sort((a, b) => Number(b.eligible) - Number(a.eligible));
  const formOpen = !created && (adding || (assistants !== null && assistants.length === 0));
  const toConnect = created ?? listed.find((a) => a.eligible);

  return (
    <div className="space-y-3">
      <h3 ref={heading} tabIndex={-1} className="font-medium outline-none">
        Connect an assistant
      </h3>
      {readiness.isPending && <p className="text-fg-3">Reading your assistants…</p>}
      {readiness.isError && !assistants && (
        <div role="alert">
          <p className="text-err">Couldn't load your assistants.</p>
          <button type="button" className={BUTTON} onClick={() => void readiness.refetch()}>
            Try again
          </button>
        </div>
      )}
      {listed.length > 0 && (
        <ul aria-label="Your assistants" className="rounded border border-line divide-y divide-line bg-panel-2">
          {listed.map((a) => (
            <li key={a.id} className="px-2 py-2 space-y-1">
              {a.eligible ? (
                <>
                  <p>
                    <span className="font-medium break-words">{a.name}</span> may already take this work.
                  </p>
                  <p className="text-xs text-fg-3">{stateWords(a)}</p>
                </>
              ) : (
                <>
                  <p>
                    <span className="font-medium break-words">{a.name}</span> is added but may not take this work. It
                    lacks: {a.missingRights.map((k) => AGENT_KIND_LABEL[k]).join("; ")}.
                  </p>
                  <button
                    type="button"
                    className={BUTTON}
                    disabled={grant.isPending}
                    onClick={() => grant.mutate(a.id)}
                  >
                    Grant to {a.name}
                  </button>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
      {listed.some((a) => !a.eligible) && <p className="text-fg-2">No other right is given.</p>}
      {grant.isError && (
        <p role="alert" className="text-err">
          {errorText(grant.error, "Could not grant the rights")}
        </p>
      )}
      {!formOpen && !created && assistants !== null && (
        <button type="button" className={BUTTON} onClick={() => setAdding(true)}>
          Add a different assistant
        </button>
      )}
      {formOpen && (
        <ResearchPairForm
          onCreated={(p) => {
            setCreated(p);
            setAdding(false);
            onCreated?.(p.name);
          }}
        />
      )}
      {toConnect && (
        <HostSteps
          name={toConnect.name}
          command={created?.connect}
          neverConnected={!created && "setup" in toConnect && toConnect.setup === "added"}
        />
      )}
    </div>
  );
}
