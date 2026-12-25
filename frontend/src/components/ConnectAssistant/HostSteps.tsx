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

export default function HostSteps({
  name,
  command,
  neverConnected = false,
}: {
  name: string;
  /** Given only when the assistant was just added. */
  command?: AgentPairingCreated["connect"];
  /** Added earlier, and its program has not connected since. */
  neverConnected?: boolean;
}) {
  const shell = canConnectClaude();
  const block = (args: string[]) => (
    <pre className="mono text-xs bg-panel rounded border border-line px-2 py-1.5 overflow-x-auto select-all">
      {commandLine({ program: command!.command, args })}
    </pre>
  );
  const manual = (
    <div className="space-y-2 text-fg-2">
      {command ? (
        <>
          <p>
            To set up Claude Code or Claude Desktop from a terminal and connect {name}, run this command on this computer
            and follow its steps:
          </p>
          {block(command.args)}
          <p>
            Any other program: Musaic cannot set it up and has not verified it. Add an MCP server named musaic to its
            list with this command (docs/agents.md has the steps):
          </p>
          {block(command.args.map((a) => (a === "setup" ? "mcp" : a)))}
        </>
      ) : (
        <>
          {neverConnected ? (
            <p>
              {name} is added, but its program has not connected. Run Musaic's setup on this computer again:{" "}
              <span className="mono">musaic-cli setup</span> (the program sits beside the Musaic app if your terminal does
              not find it). Setup shows and asks for no secret. <span className="mono">musaic-cli doctor</span> says what
              is still wrong. To see the exact command again, revoke {name} in Settings, Assistants, and add it again.
            </p>
          ) : (
            <p>
              If {name}'s program is not connected, run <span className="mono">musaic-cli doctor</span> in a terminal on
              this computer to check.
            </p>
          )}
          <p>
            Any other program: Musaic cannot set it up and has not verified it. Add an MCP server named musaic to its
            list, running Musaic's command-line program with the argument <span className="mono">mcp</span>{" "}
            (docs/agents.md has the steps).
          </p>
        </>
      )}
    </div>
  );
  if (!shell) return manual;
  return (
    <>
      <ClaudeDesktopStep />
      <details>
        <summary className="cursor-pointer text-accent">Claude Code, or another program</summary>
        {manual}
      </details>
    </>
  );
}
