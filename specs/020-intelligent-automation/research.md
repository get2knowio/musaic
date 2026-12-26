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

**D4. Uniqueness needs a complete list, and the rule makes its own.** `matched` from the
resolver does not mean one release fits (`find_release.rs` treats equal pressings as
settled), and the editions lookup browses only the stored group, or the first three of a
search limited to five, without saying what it left out. The rule's own search asks for 25
results in the same single request. The rule's listing
(`musaic-services/src/automation_listing.rs`) reads the album's observed group and every
group of the name search whose artist and title agree by the strict comparison of D5,
blocked groups excepted, every page of each. It is cut short, and the evidence
incomplete, when the search counts more groups than it lists (whether or not those listed
all agree: hits are not listed in the order in which they agree), a listed group may agree
and cannot be told or read, a group is not read whole, a page carries no total, or more
than 100 releases would be read. Releases are counted once by id. No ordinary lookup, fingerprint, AcoustID request
or artwork is needed. What the search does not find cannot be excluded.

**D5. The fit is its own, and stricter than `compare()`.** A new pure function
(`musaic-resolve/src/unique_fit.rs`) answers for one release: ruled out, fits, or cannot
be told. Files and tracks are sorted by (disc, number), which must be present and unique,
with equal counts per disc; a file without a disc counts as disc 1 only when the release
has one disc. Files that name more discs than the folder holds are one part of a set, and
their evidence is incomplete: the set's own releases are ruled out by the track count, so a
release of that disc alone would look like the only fit. Artist, album and track titles must agree; where the usual normalisation
drops a letter or digit, the case-folded text with whitespace collapsed is compared.
Durations must be known on both sides and within `DURATION_TOLERANCE`. A release ruled
out by known facts is not made undecidable by a missing fact. `pair_files` is not used
and `compare()` is unchanged.

**D6. One guarded write.** `musaic-db` `confirm_by_rule` is one immediate transaction that
re-reads the album and refuses unless it is present, not chosen, without a confirmation
row, without a blocked group, with no unresolved research request, its inputs unchanged
(the database part, compared inside the transaction, together with the exclusions), in
the run's database, the run `running` and the album undecided. It then sets the release,
the group and the chosen mark and writes the confirmation row and the decision. A refusal
writes a decision (`changed`, `excluded` or `gone`); where the run is not running or the
album already has its decision, it writes nothing. The caller holds the work gate, the
album's slot and the consent lock (in that order), has recomputed the file part of the
inputs under the slot, and publishes `AlbumMbAnchorSet` (source `rule`) after the commit.
The match score and the last-checked time are left as they are.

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
and publishes under `in_bulk_run`. It publishes `BulkBatchCompleted` whenever it stops
working on a run that has confirmations not yet refreshed (end, pause, lapse, wait,
restart), decided from the decision rows. A scan that commits during a pause is recorded
`skipped` (`paused`).

**D9. Lookups.** Evaluating an album needs only the listing of D4, through the background
transport. Failures are counted on the decision row; after three the album is
`could_not_evaluate`. Offline nothing is tried and nothing counts. An evaluation is used
only in the pass that made it, or re-made.

**D10. Run now is a stored, approved list.** `prepare(scope)` creates a `run_now` run in
state `evaluating`, evaluates the scope on the same thread, and ends `awaiting_approval`
with a decision per album (`would_confirm` or a reason) and a digest of the list.
`approve(run, digest)` confirms each listed album through D6, which rechecks it;
`cancel` ends the run with nothing changed. A run found `evaluating` at start is marked
`interrupted`. One run-now may be open at a time.

**D11. The preview makes no lookup.** It is counts from the catalog, read with one query and
no file: present albums the rule could evaluate, and exclusions, each album counted once
in the order collector's match, rejected, prior decision, open request, missing, held.
It names MusicBrainz as the only service. Its digest covers the rule's id, version and
text, the library's path, the database epoch and the mode, not the counts, which move
with fingerprinting and lookups.

**D12. Research questions.** An album with an unresolved request or a decided suggestion
is excluded, so a confirmation never invalidates a queued request. The question digest
includes the group, release and chosen mark (`attempt.rs`), so a confirmation changes it:
the confirmation row keeps `prior_question_digest`, and a request made from either digest
counts as asked.

**D13. Events.** `AutomationChanged(run_id)` is a report like `ScanResearchChanged`: no
rerun subscriber, no sweep wake, no findings notify; the relay carries it. Consent and
pause changes publish `SettingsChanged(["automation"])`.

**D14. Availability.** At v30 identity can always be told apart. The status reports
`unavailable` with a reason (`identity_unclear`) when the confirmation table cannot be
read or disagrees with the album rows, and the UI explains it (FR-033). A config directory
that cannot be written is not probed for, because a status read writes nothing; activating
there fails and records nothing.
