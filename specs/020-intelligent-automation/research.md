# Research: decisions for spec 020

Anchors were read on `main` at `aad247d`.

**D1. The mode is a stored value only.** `CleanupMode` (`musaic-services/src/settings_patch.rs:262-307`)
gains `Intelligent`, stored as `intelligent`. Every place that branches on Manual treats
Intelligent as Assisted. An unknown stored value (the old placeholder `automatic`
included) still reads as Assisted. *Alternative rejected*: making the mode itself the
consent; the prompt says choosing it alone does nothing.

**D2. Consent is a file outside the database**, `<config dir>/automation.json`, modelled
on `research_consent.rs`: `state` (`active`, `paused`, `lapsed`), `consent_id`, library
path and database epoch, rule id and version, `lapsed_reason` (`restored`,
`library_changed`, `mode_changed`, `rule_changed`). No file means never activated. A
lapse is written and stays until a new activation. An unreadable file is inactive and
reported. It is checked where the research consent is checked (start, folder change,
after a restore, before each effect) and when the mode is set. *Why a file*: a restored
database must not bring consent back (FR-006).

**D3. Who confirmed is a row, not a flag.** `albums.mb_anchor_chosen` cannot say who
chose. v30 adds `release_confirmations` (one row per album: release, group,
`confirmed_by` `collector` or `rule`, rule id, evidence digest, decision id, time),
written in the transaction that sets the chosen anchor, deleted in the one that clears
it, moved by a rename, and settled by a merge with the anchor. The migration writes a
`collector` row for every album already marked chosen (FR-017). The rule's write refuses
when the album is chosen, has a row, or the group is blocked, so it can never replace a
decision. *Alternative rejected*: a second flag on `albums`; it would not carry evidence
or time and merges would need another rule.

**D4. Uniqueness needs a complete list.** `matched` from the resolver does not mean one
release fits (`find_release.rs:515-543` treats equal pressings as settled) and Tier 1
reads one page of releases. The rule therefore uses the paged editions listing
(`musaic-services/src/editions.rs`, up to 100, reports `truncated`) for each candidate
release group: the group a completed lookup observed, and any other group the lookup's
outcome names as a candidate. More than one candidate group with a fitting release, a
truncated list, or an ambiguous lookup outcome means no confirmation.

**D5. The fit is stricter than `compare()`.** `musaic-resolve/src/compare.rs` tolerates a
minority of differing titles or durations and does not look at artist or album title. A
new pure function (`unique_fit.rs`) takes the album's files and one release and answers
`Fits` or the first reason it does not: artist, title, disc count, track count per disc,
pairing by disc and number with none unpaired, every track title, every duration known
and within the same 3% per-track tolerance. Names are compared with the existing
normalised comparison at its exact-match level. It reuses the pairing code; it does not
change `compare()`.

**D6. One guarded write.** `musaic-db` `confirm_by_rule(album, release, group, inputs
digest, decision)` is a single transaction that re-reads the album and refuses unless it
is present, not chosen, without a confirmation row, its group not blocked, with no
unresolved research request, and its inputs digest unchanged; then sets the release, the
group and the chosen mark, writes the confirmation row and the decision. The caller
holds the work gate and the album's slot and publishes `AlbumMbAnchorSet` (source
`rule`) after the commit. The match score and the last-checked time are left as they
are, so the album's revision changes as little as possible.

**D7. Runs are rows.** `automation_runs` (kind `scan` or `run_now`; for a scan, one per
scan id, written `owed` inside the snapshot save when consent is active, the mode is
Intelligent, the scan was started in the desktop app and it lists new albums) and
`automation_decisions` (one per run and album, unique, with outcome, reason, release,
evidence in plain facts and the inputs digest). Everything the runner does is decided
from these rows, the consent file and the album rows, so a repeated completion, a
restart or a crash repeats nothing (FR-021).

**D8. One thread, the rule first.** The after-scan thread of spec 019
(`musaic-app/src/research_after_scan/dispatch.rs`) looks at owed automation runs before
owed dispatches, and a dispatch waits while the run of its scan is owed or running and
the rule is active. A paused or lapsed rule does not hold research (FR-029): the run
stays owed, or is ended `skipped` on a lapse. The runner yields to scans, restores and
writers as the dispatcher does, waits offline and while the library folder is absent,
and works under `in_bulk_run`, publishing `BulkBatchCompleted` once per run with at
least one confirmation.

**D9. Lookups.** Evaluating an album needs its ordinary lookup (as spec 019 does for new
albums) and the editions listing. Both go through the background transport. Failures are
counted on the decision row; after three the album is `could_not_evaluate`. Offline
nothing is tried. Editions held in memory are not trusted across a restart: an
evaluation is used only in the pass that made it, or re-made.

**D10. Run now is a stored, approved list.** `prepare(scope)` creates a `run_now` run in
state `evaluating`, evaluates the scope on the same thread, and ends `awaiting_approval`
with a decision per album (`would_confirm` or a reason) and a digest of the list.
`approve(run, digest)` confirms each listed album through D6, which rechecks it;
`cancel` ends the run with nothing changed. A run found `evaluating` at start is marked
`interrupted`. One run-now may be open at a time.

**D11. The preview makes no lookup.** It is counts from the catalog: present albums not
yet confirmed that the rule could evaluate, and exclusions by reason (already confirmed,
rejected match, prior decision, open request, missing). It carries a digest of the rule
text and version; activation must echo it, so the collector activates what was shown.

**D12. Research questions.** An album with an unresolved request or a decided suggestion
is excluded (spec clarification), so a confirmation never invalidates a queued request.
The question digest includes the chosen mark (`attempt.rs:45-62`); a test proves that a
confirmed album's remaining questions are asked at most once, and the digest is adjusted
if it proves otherwise.

**D13. Events.** `AutomationChanged(run_id)` is a report like `ScanResearchChanged`: no
rerun subscriber, no sweep wake, no findings notify; the relay carries it. Consent and
pause changes publish `SettingsChanged(["automation"])`.

**D14. Availability.** At v30 identity can always be told apart. The status reports
`unavailable` with a reason when the consent file's directory cannot be written or the
confirmation table cannot be read, and the UI explains it (FR-033).
