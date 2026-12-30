# Assistants and the agent bridge

Musaic can let an assistant you choose read your library and suggest fixes, and apply them
only when you approve. This page says what an assistant can and cannot do, how to connect
one, and what to know about it. The tools themselves are listed in
[agent-tools.md](agent-tools.md) (generated from the code; `agent-tools.json` is the same
catalog for programs).

## What an assistant can and cannot do

The catalog has 23 tools in four groups.

- **Read** (no approval ever needed, no network, nothing written): capabilities, list the
  albums, read one album (its tags, tracks and a revision), the resolution Musaic already
  stored for it, the open findings, and the state of an operation it started.
- **Propose and apply**: preview a change to one album's tags, cover or file names against the
  album's current revision, then apply the preview. Applying runs now or waits for you,
  depending on the pairing's policy (below).
- **Start work**: a library scan, health checks, or an analysis (tempo, ReplayGain) of some
  albums. Each returns a handle to poll, and can be stopped: a scan through its own
  cancel, health checks before the next album a check looks at, an analysis before the
  next file it measures. A file being written is always finished first. A health check
  stopped part-way keeps the findings it wrote, resolves none, and is run again later by
  the background sweep. An analysis stopped part-way keeps the tags of the files it wrote
  (ReplayGain then writes no album gain, which needs every track), and the album is
  rescanned as after a finished one.

- **Research** uses eleven tools: nine to list, read, claim, renew, report progress,
  release, complete, fail or cancel research requests, and two for batches, to claim up to
  25 requests at once and to renew several claims together. The pairing needs read access to
  inspect requests and permission to submit proposals to claim work. Cancellation has its
  own permission.

An assistant cannot: run SQL or a shell, read a file path, read or write keys, delete or
move anything outside the rename a proposal asks for, restore or download the database,
change settings, change its own permissions or approve its own requests, or undo a change
(only you can, below). Tool results
carry ids and bare file and folder names, never a filesystem path.

## Request research and review a result

Musaic has no built-in model: an assistant you add is the only way research is done. Open
an album and choose **Request research…** (or **Request cover research…** on the cover).
Select metadata, cover art or both, and optionally enter a hint. Musaic tries its resolver
first. What it cannot settle becomes a research request: it waits for an assistant you added,
listed in **Activity**, and appears in Review once there is something for you to decide (a
result, a question or a failure). You can keep browsing while it works. Keep Musaic open for the assistant to claim work, renew its lease or submit a result. A claim lasts five minutes and can be renewed. Quitting preserves the request. Use **Cancel research** to stop an outstanding request. A late result from the cancelled claim is refused. Activity shows who holds each request and when it was last heard from.

Open the album's row in Review to inspect each recommendation, its sources, confidence and uncertainties. **Preview changes** compares the proposal with the current files. **Apply reviewed changes** applies that preview and records the previous values for Undo. **Discard result** closes the item. **Skip for now** puts a row aside until you leave Review. If verification needs a network lookup, reopen the preview when connected. Unsupported historical results remain available for inspection. A library switch or database restore invalidates old claims and previews.

A research request follows its album: renaming the folder, a rescan that finds it under
another spelling, or merging the discs of a set moves the request with it. An album with an
unresolved request (waiting, claimed or awaiting review) cannot be merged or converted to a
multi-disc layout until the request is finished or cancelled. Research from before this
version is kept: a result that was still waiting for review is reviewed like any request,
and the rest is history you can open but not retry.

### Fix all and batches

**Fix all** on a health check settles what the resolver can. With **Send what the resolver
can't settle to my assistant** ticked (on when you have added an assistant), every album
it could not settle becomes one research request, all in one batch: Activity
shows the batch once ("B research requests from Fix all · <check>", with counts by state),
open to its requests, and can cancel what is still waiting or held. Missing albums are
skipped, and an album that already has a request is counted as already requested. A run
stopped part-way keeps the requests it made, and its batch says "from an unfinished run".
A run covers every open finding of the check in your library, and starts only for the number
you confirmed: when the list has changed since the confirmation was shown, nothing runs and
it asks again with the new number.
Review lists each of its albums once a result or failure is ready. The album list shows the
status of a batched request like any other.

**Research all** in Review queues work too: for every album, the matching ones or the
selected ones, what Musaic could not settle. Nothing changes and nothing is queued before you
confirm the list, and pairing an assistant sends nothing by itself. Each question is an
ordinary request in one batch ("B research requests from Research all"); a request to
identify an album may ask which edition it is. A question already requested is not asked again.

An assistant sees the batch id (`batchId`) on each request and event. It can list the
requests of one batch, claim up to 25 with `musaic_work_claim_many` and renew them with
`musaic_work_renew_many`; each request is still completed, failed or released on its own.

### Research after scans

Off until the collector turns it on in Settings → Cleanup (or from the Research all
preview). From then on, after each scan the collector starts, Musaic looks the new albums up
in MusicBrainz and AcoustID without a button press, and queues what stays unsettled as
ordinary research requests, one batch per scan. A scan an assistant starts sends nothing.

The consent covers the library folder, the database and the set of assistants that may take
research (unrevoked, with `library.read` and `proposal.submit` allowed) at the time. It
pauses, and nothing is sent until the collector agrees again, when that set changes, the
library folder changes or a backup is restored. Scans saved while it was off or paused are
never sent later. A database file put back outside the app is not noticed. Turning it off
leaves queued requests; they can be cancelled separately.

An assistant sees these requests as any others, with the `batchId` of the scan's group; that
they follow a scan (`batchOrigin` `after_scan`) is said only in the app. No tool
reads or changes the preference.

### Set up an assistant from the preview

Where the **Research all** preview finds no assistant that may take work, **Connect an
assistant** opens setup inside the same dialog: your ticks and your hint stay. It offers an
assistant that may already take the work, or **Grant to <name>** for one that lacks it, or
adds a new one. Research needs two rights, read access (`library.read`) and permission to
submit proposals (`proposal.submit`); granting and adding give those two and no other.
**Show the preview again** reads the library anew and says what changed. Nothing is queued
until you then confirm the list, and connecting starts no program.

For an assistant you added earlier whose program never connected, run `musaic-cli setup`
again (it shows and asks for no secret), or revoke it and add it again to see the exact
command.

### Following a request

| What Musaic says | What it means |
|---|---|
| Waiting for you to ask your assistant to start | queued, and no assistant that may take it is listening |
| Queued | queued, and one is listening |
| Claimed, Running | an assistant holds it, with its name, the attempt, and when the claim runs out |
| Ready to review | a suggestion, "no match" or a question has come back |
| Applied, Discarded | you decided |
| Failed, Cancelled | with the reason: the claim ran out, the assistant gave it back or could not do it, the assistant was revoked, the album changed, or applying failed |

**Listening** means an open event stream or a poll in the last 90 seconds. The last time an
assistant listened is kept across restarts. Musaic never says that work will start by itself.
Where requests wait, **Copy instructions** gives the sentence to paste into your assistant;
if the clipboard refuses, the text is shown selected.

Revoking an assistant returns the requests it holds to the queue, or fails those with no
attempt left. A request whose album changed ends ("the album changed after this was
asked"); **Ask again** opens a new preview for that album. Cancelling a request refuses a
reply that arrives later, and nothing of it is kept. Nothing a result says is applied
without your approval, in any cleanup mode. No assistant can activate, pause or run the
automation rule of Intelligent automation: no tool reaches it. The same holds for the rule that
adds missing covers: no assistant can turn it on, approve a list, restore an album or discard
what a restore needs.

## Skills, events and your own host

Musaic also serves a work-delegation skill and a history of delegated-work events over MCP, and
shows what each connected host has done in **Settings, Assistants** and **Activity**.
You connect and run your own agent; Musaic never starts one. See [mcp.md](mcp.md) for the
profiles, the skill, `musaic-cli setup --skill`, events, cursors and the diagnostics.

## Follow a long-running tool call

On the 2026-07-28 profile, hosts that declare Tasks support on a supported request receive a Task handle. Keep the operation ID as well. A host can reconnect and poll the same Task, respond to a pending input or request cancellation. Desktop approval is still required for a research proposal. Cancellation finishes at a safe boundary and preserves any changes already made. An interrupted file write requires a new preview before any remaining changes can be applied.

Active Tasks have an open-ended lifetime. Terminal results remain available for seven days. After expiry, look up the operation ID with `musaic_operation_get`. Other calls, including those from 2025-11-25 clients, retain the operation-handle interface.

## Adding an assistant

Musaic calls a connected assistant a *pairing* in its tools, errors and files; the desktop
says **Add an assistant**.

1. In Musaic, open **Settings, Assistants** and choose **Add an assistant**: give it a name
   and tick what it may ever do (reading and proposing are ticked by default), then
   **Add assistant**. Musaic makes a secret, keeps it in your operating system's keyring
   and never shows it.
2. Connect the host:

   ```bash
   musaic-cli setup --dry-run     # what would change, nothing written
   musaic-cli setup               # Claude Desktop and Claude Code, with a backup of each file
   musaic-cli doctor              # is the app running, is the pairing active, which profile
   ```

   Each assistant in Settings shows four facts with their times: **Added**, **Connected**
   (the host reached Musaic), **Listening for work** (it subscribed to work events in the
   last 90 seconds) and **Last request picked up**. **Revoke** removes it.

   `setup` writes one entry named `musaic` into the host's `mcpServers`, using the
   absolute path of `musaic-cli`. It backs each file up first
   (`<file>.musaic-backup-<time>`), keeps every other entry exactly as it was, refuses a file
   that is not valid JSON or a `musaic` entry it did not write, and puts every file back if
   any step fails. `musaic-cli uninstall` removes only an entry it wrote.

3. For any other MCP host, add this by hand to its server list (the absolute path is what
   `setup` prints as `manualEntry`):

   ```json
   {"mcpServers": {"musaic": {"type": "stdio", "command": "/absolute/path/to/musaic-cli", "args": ["mcp"], "env": {}}}}
   ```

   Always use the absolute path: a host started from a launcher or the Dock does not have
   your shell's `PATH`.

**Hosts observed working unattended.** A host is listed here only when somebody saw it take
a request on its own, without being prompted again.

| Host | Version | Platform | Observed on | By whom |
|---|---|---|---|---|
| (none) | | | | |

**Unverified:** Claude Desktop on macOS, Windows and Linux; Claude Code on macOS, Windows and
Linux; any other MCP host. The recorded connections below show that a host connected, not
that it picks up work unattended.

Tested hosts: Claude Code 2.1.330 on macOS, with both profiles (it negotiates
2026-07-28 by default, and 2025-11-25 with `MCP_PROTOCOL_NEGOTIATION=legacy`); see
[the recorded connection](../specs/003-agent-bridge/evidence/host-connection.md). Claude
Desktop: see below.

**Claude Desktop.** Either use **Connect Claude Desktop** in Settings, Assistants (the app
writes a bundle and opens it; Claude Desktop asks before installing), or run
`musaic-cli setup --host claude-desktop`. Not both: Claude would run two Musaic servers. Claude
Desktop's list shows Musaic once even then, and removing the listed item stopped both in the
recorded test. To remove: the extension is removed in Claude Desktop's extension settings;
`musaic-cli uninstall --host claude-desktop` removes only the configuration entry it wrote, and
says when the extension is still installed. The app finds an installed extension from the folder
Claude Desktop unpacks it into (observed on macOS, Claude Desktop 6.28899.6; not documented, so
"not detected" never proves nothing is installed). The extension runs the `musaic-cli` inside the
app: if you move the app, connect again. The extension is not signed. Observed on macOS, Claude
Desktop 6.28899.6; Windows is unverified (see
`specs/007-claude-desktop-bundle/evidence/compatibility.md`).

The CLI never starts Musaic. If the app is not running, a tool call answers
`APP_NOT_RUNNING` ("Start Musaic, then try again"). With a non-default config folder pass
`--config-dir` (the entry `setup` writes includes it when you gave one).

## Where the CLI is

| Platform | Location |
|---|---|
| macOS | `Musaic.app/Contents/MacOS/musaic-cli` |
| Windows | `musaic-cli.exe` in the install folder, next to the app's `musaic-desktop.exe` (`%LOCALAPPDATA%\Musaic` unless you chose another folder) |
| Linux, deb | `/usr/bin/musaic-cli` |
| Linux, AppImage | `usr/bin/musaic-cli` inside the image, which is not a stable path: `setup` refuses it. Copy it out and run setup from there, for example: `./Musaic_<version>_amd64.AppImage --appimage-extract`, then copy `squashfs-root/usr/bin/musaic-cli` to `~/.local/bin` |

Every installer the release builds is checked for these locations before it is published
(`scripts/check_bundled_cli.sh`): the CLI must be there and answer `--version` and
`doctor`.

On macOS the Keychain may ask once whether `musaic-cli` may read the pairing's entry.

## Permissions and approvals

Each pairing has a scope (the permissions it may ever use: `library.read`,
`proposal.submit`, `compute.scan`, `compute.analyze`, `tags.write`, `covers.write`,
`files.rename`) and, inside it, a policy per permission: **Allow**, **Ask** or **Refuse**.
A permission outside the scope is refused whatever the policy says. Defaults: reading and
proposing Allow; scanning, analysing and every write Ask. When an action needs several
permissions the strictest wins. Reading and proposing can only be Allow or Refuse.

An action you set to Ask appears as a card in the **Review inbox**: what the assistant wants
to do, the change in words, and how long is left. Approve or Deny. Opening a card does
nothing. Only you can decide; no tool can.

- A card expires after **30 minutes** (a stale card cannot be approved). Restarting Musaic
  expires every pending card (the assistant must ask again).
- Approving does not apply a stored plan: Musaic re-derives the change from the files as
  they are and refuses if anything moved (the album's revision, its files, the pairing,
  the proposal's expiry). A refusal after your approval changes no file.
- Denied, expired, refused, stale and cancelled requests change no file.
- Reads keep working while a request waits.

## Before-images

Before an assistant's change writes anything, Musaic records the prior value (or absence) of
every tag field it touches, the prior file and folder names, and, for a cover, a copy of
all the prior cover art (the `cover.*` sidecar files and every picture embedded in each
track), under `<config>/agent-changes/<id>/` (and in the database). The record is
kept for 90 days. It is on the disk, synced, before the change starts; if it cannot be
written the change is refused and nothing is written.
Once the change finishes, Musaic also notes what it left: each file's name now, the
values of the same fields, and fingerprints of the cover art it wrote.

## Undoing an assistant's change

In Settings → Assistants, open **Recent changes** under a pairing (revoked ones too) and
press **Undo** beside a change. After you confirm ("Put back the tags, names and cover
this assistant changed on <Album>?"), Musaic renames the files and folder back, puts
every tag field the change touched back to its old value (several values and the other
spellings of a removed field included), and restores the cover art byte for byte: the
`cover.*` files and every picture embedded in each track. The library, the checks and
any open album update as after any edit.

Undo refuses, and changes nothing, when:

- anything the change wrote has changed since: a later edit of one of the same fields, a
  new cover, a renamed or moved file or folder. The message lists the files and fields;
  your later edits are never overwritten;
- the album is missing from disk (rescan once its folder is back);
- a restore or other work is running (try again when it ends);
- the change was already undone, wrote nothing, or is itself an undo;
- its record is older than 90 days (pruned) or was made before Undo existed;
- a saved copy of the old cover art is missing or is not what was saved.

An undo is recorded like a change (what it overwrote is kept), and shows in the pairing's
activity as `undo`. Only you can undo: no assistant tool does it. Undo covers changes an
assistant made; your own edits in Musaic cannot be undone this way yet.

## Tokens, restarts, revoking

The CLI proves it holds the pairing's secret and gets a **15-minute** token, renewed a
minute before it ends. Restarting Musaic invalidates every token (the pairing survives; the
CLI finds the new instance by itself). **Revoking** a pairing stops its tokens at once, deletes
its keyring entry and denies its waiting cards. After five failed attempts within a minute
the app refuses further attempts for a minute, then longer.

To rotate a credential, revoke the pairing and create a new one.

## What a pairing really authenticates

A pairing proves that the caller holds the secret in your keyring. Any process running as
you can read that entry, so a pairing identifies **whoever holds the local credential, not
a particular assistant program or model**. Keep the scope small, leave writes on Ask, and
revoke pairings you no longer use.

## Troubleshooting

`musaic-cli doctor` prints one JSON document: the executable and version, the descriptor
(`ok`, `absent`, `stale`, `invalid`, or `contract_mismatch` when the running app speaks
another tool contract than this program), the pairing's status, its scopes, the transport and
the MCP profiles the server speaks (`mcp-2026-07-28`, `mcp-2025-11-25`), the extensions
the server offers (Tasks, Skills, Events), the installed skill version and what the host
reported about itself. It prints no secret and makes no tool call but `capabilities`. Exit code 0 means
healthy, 1 means a problem was found. For the other commands: 0 success, 2 a tool error,
3 a transport error (app not running and similar), 64 usage.

When the running app is another version than `musaic-cli`, `doctor` says so
(`versionNote`) and `musaic-cli mcp` writes one line to stderr at start; both keep
working. When the two use different tool contracts every call is refused with
`PROFILE_UNSUPPORTED` and the words "Connect again from the Musaic app", which replaces
the program the assistant runs with the app's own.

The descriptor (`<config>/agent-instance.json`) is `invalid` when someone else could read
it. On Unix the app writes it with mode 0600. On Windows the app gives it an access
control list that grants only you and does not inherit from the folder, using the
system's `icacls.exe`; the CLI refuses one that inherits, grants anyone else (SYSTEM
aside), or whose list it cannot read. Quitting and reopening Musaic writes a fresh one.
