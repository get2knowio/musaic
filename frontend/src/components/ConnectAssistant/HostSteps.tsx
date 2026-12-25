/** Connecting the assistant's own program. Connecting starts nothing. */
import type { AgentPairingCreated } from "@/lib/api";
import { CLAUDE_COPY, commandLine } from "@/lib/agentCopy";
import { canConnectClaude } from "@/lib/desktop";
import { ClaudeDesktopBody, ClaudeDesktopConfirm } from "./ClaudeDesktop";
import { useClaudeDesktopConnect } from "./useClaudeDesktopConnect";

/** The one-click route, which only the desktop window has. */
function ClaudeDesktopStep() {
  const desktop = useClaudeDesktopConnect();
  return (
    <section aria-label={CLAUDE_COPY.connectAction} className="rounded border border-line bg-panel-2 p-3 space-y-3">
      <h4 className="font-medium">{CLAUDE_COPY.connectAction}</h4>
      <ClaudeDesktopBody desktop={desktop} />
      <ClaudeDesktopConfirm desktop={desktop} />
    </section>
  );
}

export default function HostSteps({ name, command }: { name: string; command?: AgentPairingCreated["connect"] }) {
  const shell = canConnectClaude();
  const manual = (
    <div className="space-y-2 text-fg-2">
      {command ? (
        <>
          <p>To connect {name}, run this command in a terminal on this computer and follow its steps:</p>
          <pre className="mono text-xs bg-panel rounded border border-line px-2 py-1.5 overflow-x-auto select-all">
            {commandLine({ program: command.command, args: command.args })}
          </pre>
        </>
      ) : (
        <p>
          If {name}'s program is not connected, run <span className="mono">musaic-cli doctor</span> in a terminal on this
          computer to check.
        </p>
      )}
      <p>
        For another program, add an MCP server named musaic to its list, running Musaic's command-line program with the
        argument <span className="mono">mcp</span> (docs/agents.md has the steps). Other programs are not verified.
      </p>
    </div>
  );
  if (!shell) return manual;
  return (
    <>
      <ClaudeDesktopStep />
      <details>
        <summary className="cursor-pointer text-accent">Another program</summary>
        {manual}
      </details>
    </>
  );
}
