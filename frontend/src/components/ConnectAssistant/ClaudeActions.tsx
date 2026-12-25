import { useState } from "react";

import ConnectClaudeDesktop from "@/components/ConnectClaudeDesktop";
import { SKILL_ARCHIVE_URL } from "@/lib/api";
import { CLAUDE_COPY } from "@/lib/agentCopy";
import { BUTTON } from "./styles";

/** Connect Claude Desktop, save the skill for Claude, and the assistants
 * that cannot reach Musaic yet (no control: nothing to press). */
export default function ClaudeActions() {
  const [connecting, setConnecting] = useState(false);
  return (
    <section aria-label="Connect and skill" className="rounded-md border border-line bg-panel-2 p-3 space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <button type="button" onClick={() => setConnecting(true)} className={BUTTON}>
          {CLAUDE_COPY.connectAction}
        </button>
        <a href={SKILL_ARCHIVE_URL} download className={`${BUTTON} inline-flex items-center`}>
          {CLAUDE_COPY.skillAction}
        </a>
      </div>
      <div className="text-xs text-fg-3 space-y-1">
        <ol aria-label="Add the skill in Claude" className="list-decimal pl-5">
          {CLAUDE_COPY.skillSteps.map((step) => (
            <li key={step}>{step}</li>
          ))}
        </ol>
        <p>{CLAUDE_COPY.skillNote}</p>
      </div>
      <div className="text-xs text-fg-3">
        <h3 className="font-medium text-fg-2">{CLAUDE_COPY.otherHeading}</h3>
        <p>{CLAUDE_COPY.otherBody}</p>
      </div>
      {connecting && <ConnectClaudeDesktop onClose={() => setConnecting(false)} />}
    </section>
  );
}
