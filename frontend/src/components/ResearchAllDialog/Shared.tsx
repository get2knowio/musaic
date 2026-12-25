/** What an assistant is given, who may take the work, and the hint. */
import { useId } from "react";

import { AGENT_DECISION_LABEL, AGENT_KIND_LABEL } from "@/lib/agentCopy";
import type { AgentDecision, AgentKind } from "@/lib/api";
import { sharedList } from "@/lib/researchWords";
import type { ResearchAllPreview } from "@/lib/types";
import { hintLength } from "./counts";


export default function Shared({
  preview,
  hint,
  onHint,
  onCompare,
  onConnect,
  connectRef,
}: {
  preview: ResearchAllPreview;
  hint: string;
  onHint: (hint: string) => void;
  /** Offered for one album when no assistant can take work. */
  onCompare?: () => void;
  /** Set an assistant up here, where none can take work. */
  onConnect: () => void;
  connectRef?: (button: HTMLButtonElement | null) => void;
}) {
  const id = useId();
  const length = hintLength(hint);
  const over = length > preview.hint_limit;
  const anyone = preview.assistants.some((a) => a.may_take_work);
  return (
    <>
      <div>
        <h3 className="font-medium">What is shared</h3>
        <p className="text-fg-2">
          An assistant that takes a request is given the {sharedList(preview.shared)}. No folder location is shared.
        </p>
      </div>
      <div>
        <h3 className="font-medium">Who may take the work</h3>
        {preview.assistants.length > 0 && (
          <ul aria-label="Assistants" className="space-y-1 text-fg-2">
            {preview.assistants.map((a) => (
              <li key={a.pairing_id}>
                <span className="font-medium break-words">{a.name}</span>
                {" · "}
                {a.may_take_work ? "May take this work" : "Cannot take this work"}
                <span className="block text-xs text-fg-3">
                  {a.permissions
                    .map(
                      (p) =>
                        `${AGENT_KIND_LABEL[p.kind as AgentKind] ?? p.kind}: ${AGENT_DECISION_LABEL[p.decision as AgentDecision] ?? p.decision}`,
                    )
                    .join("; ")}
                </span>
              </li>
            ))}
          </ul>
        )}
        {anyone ? (
          <p className="mt-1 text-fg-2">
            Any assistant that may take work can claim any of it, and may consult outside services while it works. An
            answer may be “none found”.
          </p>
        ) : (
          <div className="mt-1">
            <p className="text-warn">No assistant can take work.</p>
            <p className="flex flex-wrap items-center gap-3">
              <button
                type="button"
                ref={connectRef}
                onClick={onConnect}
                className="h-7 px-2.5 border border-line rounded text-xs hover:bg-bg-3 focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
              >
                Connect an assistant
              </button>
              {onCompare && (
                <button
                  type="button"
                  onClick={onCompare}
                  className="h-7 px-2.5 border border-line rounded text-xs hover:bg-bg-3 focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
                >
                  Compare editions
                </button>
              )}
            </p>
          </div>
        )}
      </div>
      {/* A text area outside any form: Enter is a new line and sends nothing. */}
      <div>
        <label htmlFor={id} className="block font-medium">
          Hint for the assistant (optional)
        </label>
        <textarea
          id={id}
          rows={2}
          value={hint}
          onChange={(e) => onHint(e.target.value)}
          aria-invalid={over}
          aria-describedby={`${id}-count`}
          className="w-full rounded border border-line bg-panel-2 px-2 py-1 focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent"
        />
        <p id={`${id}-count`} className={`text-xs ${over ? "text-err" : "text-fg-3"}`}>
          {over && `Use a hint of at most ${preview.hint_limit} characters. `}
          {length} of {preview.hint_limit} characters
        </p>
      </div>
    </>
  );
}
