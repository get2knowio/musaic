/** What Connect Claude Desktop says and does, apart from the dialog it is
 * shown in: Settings frames it in a dialog, research setup shows it in place. */
import { useState } from "react";

import type { ClaudeCommand, ClaudeDesktopStatus } from "@/lib/api";
import { CLAUDE_COPY, commandLine } from "@/lib/agentCopy";
import { errorText } from "@/lib/errors";
import { BUTTON, PRIMARY } from "./styles";
import type { ClaudeDesktopConnect } from "./useClaudeDesktopConnect";

/** One command in a block, with a control to copy it. */
function CommandBlock({ command, label }: { command: ClaudeCommand; label: string }) {
  const [copied, setCopied] = useState(false);
  const text = commandLine(command);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  };
  return (
    <div className="space-y-1.5">
      <pre aria-label={label} className="mono text-xs bg-panel rounded border border-line px-2 py-1.5 whitespace-pre-wrap break-all select-all">
        {text}
      </pre>
      <button type="button" onClick={() => void copy()} className={BUTTON}>
        {copied ? "Copied" : "Copy command"}
      </button>
    </div>
  );
}

/** What the extension's folder says, in words. Nothing at all when it was not
 * found: that is not proof that no extension is installed. */
function ExtensionNotes({ s }: { s: ClaudeDesktopStatus }) {
  if (s.extension !== "detected") return null;
  const both = s.configEntry === "ours" || s.configEntry === "foreign";
  // Reinstalling is offered only where the file can be opened from here.
  const reinstall = s.route === "bundle" ? ` ${CLAUDE_COPY.extensionReinstall}` : "";
  return (
    <div className="space-y-1.5 text-sm text-fg-2">
      <p>
        {CLAUDE_COPY.extensionDetected}
        {reinstall}
      </p>
      {both && <p>{CLAUDE_COPY.extensionAndEntry}</p>}
    </div>
  );
}

/** The sentence for why the one-click route is closed, with whatever
 * command the person can use instead. Null when the route is open. */
function Unavailable({ s }: { s: ClaudeDesktopStatus }) {
  const parts: React.ReactNode[] = [];
  const setup = s.setupCommand && s.configEntry === "absent" && s.route !== "bundle" ? s.setupCommand : null;
  if (!s.bundleSupported) {
    // "Use the command below" only when there is one below.
    parts.push(
      <p key="linux">
        {CLAUDE_COPY.linux}
        {setup ? ` ${CLAUDE_COPY.linuxUseBelow}` : ""}
      </p>,
    );
  }
  if (!s.claudeFound) {
    parts.push(<p key="nf">{CLAUDE_COPY.notFound}</p>);
  } else if (s.configEntry === "ours") {
    // Where there is no extension there is nothing to switch to.
    parts.push(
      <div key="ours" className="space-y-1.5">
        <p>
          {CLAUDE_COPY.ownEntry}
          {s.bundleSupported ? ` ${CLAUDE_COPY.ownEntrySwitch}` : ""}
        </p>
        {s.bundleSupported && s.uninstallCommand && (
          <CommandBlock command={s.uninstallCommand} label="Remove the configuration entry" />
        )}
      </div>,
    );
  } else if (s.configEntry === "foreign") {
    parts.push(<p key="foreign">{CLAUDE_COPY.foreignEntry}</p>);
  } else if (s.configEntry === "unreadable") {
    parts.push(<p key="unreadable">{CLAUDE_COPY.unreadable}</p>);
  } else if (s.bundleSupported && s.cli.state === "missing") {
    parts.push(<p key="missing">{CLAUDE_COPY.programMissing}</p>);
  } else if (s.bundleSupported && s.cli.state === "unstable") {
    parts.push(<p key="unstable">{CLAUDE_COPY.unstable}</p>);
  }
  if (setup) {
    parts.push(
      <div key="setup" className="space-y-1.5">
        <p>{CLAUDE_COPY.setupInstead}</p>
        <CommandBlock command={setup} label="Set up through the configuration file" />
      </div>,
    );
  }
  return <div className="space-y-2.5 text-sm text-fg-2">{parts}</div>;
}

export function ClaudeDesktopBody({ desktop }: { desktop: ClaudeDesktopConnect }) {
  const { status, connect, inShell } = desktop;
  const s = status.data;
  const result = connect.data;
  return (
    <>
    {status.isPending ? (
      <p className="text-sm text-fg-3">Checking this computer…</p>
    ) : status.isError || !s ? (
      <p role="alert" className="text-sm text-err">
        {errorText(status.error, "Could not check this computer")}
      </p>
    ) : s.route === "bundle" && s.cli.state === "found" ? (
      <>
        <ExtensionNotes s={s} />
        <p className="text-sm text-fg-2">{CLAUDE_COPY.dialogLead}</p>
        <p className="text-sm text-fg-2">{CLAUDE_COPY.commandLabel}</p>
        <CommandBlock command={s.cli.command} label="The program the extension runs" />
        <p className="text-xs text-fg-3">{CLAUDE_COPY.unsignedNote}</p>
        {!inShell && <p className="text-sm text-fg-2">{CLAUDE_COPY.outsideShell}</p>}
      </>
    ) : (
      <>
        <ExtensionNotes s={s} />
        <Unavailable s={s} />
      </>
    )}
    {connect.isError && (
      <p role="alert" className="text-sm text-err">
        {CLAUDE_COPY.openFailed} {errorText(connect.error, "")}
      </p>
    )}
    {result &&
      (result.opened ? (
        <p role="status" className="text-sm text-fg">
          {CLAUDE_COPY.opened}
        </p>
      ) : (
        <p role="alert" className="text-sm text-err">
          {CLAUDE_COPY.openFailed} {result.message}
        </p>
      ))}
    </>
  );
}

/** The one confirmation, where the route is open. */
export function ClaudeDesktopConfirm({ desktop }: { desktop: ClaudeDesktopConnect }) {
  const { status, connect, confirm, inShell } = desktop;
  if (status.data?.route !== "bundle" || !inShell || connect.data?.opened) return null;
  return (
    <button type="button" disabled={connect.isPending} onClick={confirm} className={PRIMARY}>
      {connect.isPending ? "Opening…" : "Create and open the extension"}
    </button>
  );
}
