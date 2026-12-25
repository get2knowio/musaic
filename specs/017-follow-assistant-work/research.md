# Research: Connect once and follow assistant work back to Review

Anchors are on `main` at `4c1aad4`. Each decision says what was chosen, why, and what was
set aside.

## D1. Setup is a step of the Research all dialog

**Decision**: `frontend/src/components/ResearchAllDialog/` gains a phase `setup` beside
its preview and result phases. It renders a new shared component, `ConnectAssistant`,
built from the pieces of `pages/SettingsAgents.tsx` (`PairForm` `:160`, the Claude
Desktop action `:131`, the terminal command `:229`), which move into
`components/ConnectAssistant/` and are used by both places.
**Why**: the dialog's ticks and hint are component state (`index.tsx:86-96`) and die on
unmount; staying mounted is the simplest way to keep them. Settings and the dialog then
cannot drift.
**Set aside**: navigating to Settings with a return link (loses dialog state, needs a
store and a restore path); a second dialog stacked on the first (two focus traps).

## D2. Re-preview after setup, compare by album id

**Decision**: when setup ends, the dialog asks `research.preview` again with the same
scope and the same excluded ids, and shows the new preview with a notice built from the
difference of the two lists (ids only). Albums new to a "matching" scope are listed as
they would be on any fresh preview; a "selected" scope cannot grow because it is a list
of ids.
**Why**: the preview's identity includes the eligible assistant ids
(`musaic-app/src/ops/research.rs:370-378`) and confirm refuses on a change (`:465-482`).
That refusal is the safety property; setup must go through it, not around it.
**Set aside**: letting confirm accept an older preview when only assistants were added
(weakens "what is sent is what was shown": the assistant list is part of what was shown).

## D3. One operation tells the UI what setup needs

**Decision**: a new read, `agent.research_readiness`, returns for each unrevoked pairing:
setup state (added / authenticated), listening (now, or last time), and which of the two
research rights it lacks; plus the host report that already exists
(`agent/claude_desktop.rs:147-161`). The dialog and Settings both read it.
**Why**: eligibility today is computed in three places with three rules
(`agent/delegation.rs:428`, `desktop_research.rs:834` `waitingForAgent` ignores rights,
`BulkQuickFixDialog.tsx:85` uses "any unrevoked pairing"). One answer, one rule.
**Follow-on**: `waitingForAgent` and the Fix all default use the same rule.

## D4. Granting a research right is its own operation

**Decision**: `agent.grant_research_rights(pairing)` adds `library.read` and
`proposal.submit` (the two kinds `delegation.rs:428` requires) to the pairing's scope where
missing and sets them to Allow, in one transaction, and touches nothing else (N1, N2). It is the only write setup can make to rights.
**Why**: FR-003. The general permissions editor stays in Settings.
**Checked**: the names are `library.read` and `proposal.submit` (`musaic-commands/src/kinds.rs`).

## D5. Last listened is stored

**Decision**: add `last_listened_at` to the pairing row (schema v27, nullable), written
at most once a minute per pairing when a poll arrives or a parked poll ends, and once at
shutdown for assistants listening then. "Listening now" stays in memory
(`agent/mod.rs:49,172-188`).
**Why**: FR-009. Today the value resets on restart (`agent/hosts.rs:41-58`).
**Set aside**: writing on every poll (a write every 30 s per host for no reader).
**Note**: if `016` merges first it does not change the schema; if another change takes
v27, this takes the next number.

## D6. "Waiting for a prompt" is derived, never stored

**Decision**: the work list's existing `waitingForAgent` becomes "queued and no eligible
pairing is listening" (D3's rule). `holder`, `attempts`, `lastHeartbeatAt` and
`leaseExpiresAt` exist already; only `claimedAt`, `outcome`, `endReason` and `batchOrigin`
are added (N5).
**Why**: FR-010–012; the wire shape (`desktop_research.rs:792`) omits all of these.
Rule 2: derived at read time.
**Refresh**: a listener starting or stopping publishes `AgentStateChanged(hosts)`
already; the hook invalidates work on `hosts` (check `useLibraryEventsStream.ts:330-347`).

## D7. Copy instructions is one text, one component

**Decision**: `CopyInstructions` component over `PROCESS_PENDING_INSTRUCTIONS`
(`lib/agentCopy.ts:127`), reworded to say "process what is pending, then keep
listening", shown beside waiting work in the dialog's result, Review rows, the album
sheet, and Activity. Clipboard failure shows the text selected in a read-only field.

## D8. The album links to its own answer

**Decision**: the sheet's banner for batched answers (`DetailSheet/index.tsx:1108-1148`)
links to Review filtered to that album (the album link Review already accepts) and takes
its wording from the batch's origin (`research_all` / fix all), fixing `:1129`.
**Why**: FR-016. Showing every batched answer inline was set aside: `decisionFirst`
(`:268-274`) exists because the sheet and Review must not both own the decision.

## D9. Contributor and conflicts on a suggestion

**Decision**: `ReviewChild` (`desktop_research.rs:500`) gains `contributor` (pairing
name at completion; "an assistant that was removed" when revoked) and the UI
(`ResearchGroup.tsx`) shows it with the evidence and uncertainties it already has.
"Conflicts" are derived by the existing preview (the plan's diff against stored and
on-disk values); the group shows a line when the preview reports one. No new stored
field.

## D10. Approval in every mode is pinned by a test, not new code

**Decision**: the research path does not read the cleanup mode today. Add a test that,
for every value the setting accepts (`settings_patch.rs:265`), completes a request and
asserts no file or row changes before `decision`. A future mode fails the test until it
is listed.

## D11. Late replies stay refused; the collector sees the truth

**Decision**: no stored late answer. The request row already ends in the right state;
the UI wording for `cancelled` with `stale_context` becomes "The album changed after
this was asked" with "Ask again".

## D12. The skill tells hosts to list after the first cursor

**Decision**: `SKILL.md` step 2 becomes: get a cursor, then list pending work, then
listen; list again on reconnect and on `truncated`; remember handled event ids. Version
1.1.0 → 1.2.0, lock and catalog regenerated; `docs/mcp.md` and `docs/agents.md` say the
same. A test drives the race with a simulated listener.
**Why**: a cursorless poll returns the head and no events (`agent/events.rs:211`), so a
request queued between "list" and "first poll" is missed today.

## D13. Verified hosts are a table in the docs

**Decision**: `docs/agents.md` gains "Hosts observed working unattended": columns host,
version, platform, observed on, by whom; it starts empty, with every known host listed
under "unverified". The usability study's script and record sheet go under
`specs/017-follow-assistant-work/study/`.

## What the code changed (settled before implementation)

Each note of `tasks.md` was settled with its recommended resolution.

- N1: the rights are `library.read` and `proposal.submit`.
- N2: a grant widens `scopes` as well as setting the policy, in one transaction, and drops
  the pairing's tokens when the scope grew.
- N3: no audit row for a grant; a log line and `AgentStateChanged(pairings)`.
- N4, N5: one eligibility rule (`agent::assistants()`); the work item gains four fields only.
- N6: end reasons are derived; a cancel is `cancelled` whoever made it.
- N7: a revoke releases held work in its own transaction, by the rule an expiry uses, and
  raises the claim generation.
- N8: a claim or completion refused because the album's facts changed cancels that request.
  "Changed" means the album's row reads, its folder is there, the revision differs and the
  request's context names the album's present id. The last condition keeps a rename, in the
  moment before its subscriber re-derives the request, from cancelling it. An album that an
  unfinished save or conversion holds is not judged: its files and row need not agree yet.
  A request held while its album was renamed is re-derived when it is back in the queue.
- N9: `hosts` and `pairings` refresh the readiness key, the work list and the batches.
- N10, N11, N12: the dialog keeps its unticked ids across the preview after setup; the
  preview takes `compare_with` and, then only, tolerates a selected album that has gone. The
  answer also names renamed albums, so an unticked album stays unticked.
- N13: setup shares Settings' pieces, with a form that sends exactly the two rights.
- N14: the readiness answer holds no host report.
- N15: one throttled update under the work guard, skipped during a restore.
- N16 to N24, N26, N27: taken as written, for the later slices. N25: the copied text keeps
  its first words.
