import type { AgentPairingCreated } from "@/lib/api";
import { commandLine } from "@/lib/agentCopy";
import { BUTTON } from "./styles";

export default function ConnectInfo({ pairing, onDone }: { pairing: AgentPairingCreated; onDone: () => void }) {
  const command = commandLine({ program: pairing.connect.command, args: pairing.connect.args });
  return (
    <section aria-label="Connect the assistant" className="rounded-md border border-accent-line bg-accent-soft p-3 space-y-2 text-sm">
      <h3 className="font-medium">{pairing.name} is added. Now connect it.</h3>
      <p className="text-fg-2">Run this command in a terminal on this computer and follow its steps:</p>
      <pre className="mono text-xs bg-panel rounded border border-line px-2 py-1.5 overflow-x-auto select-all">{command}</pre>
      <p className="text-fg-3 text-xs">
        To set it up by hand instead, see docs/agents.md. Musaic never shows a secret here.
      </p>
      <button type="button" onClick={onDone} className={BUTTON}>
        Done
      </button>
    </section>
  );
}
