# Research: automatic research after scans (spec 019)

Anchors are on `main` at `4781072`. Paths are under `rust/crates/` or `frontend/src/`.

## What the code offers today

- Research all: `musaic-app/src/ops/research.rs` (`preview` :377, `confirm` :623). A
  question is (album, kind); kinds map to `metadata.identify`, `metadata.correct`,
  `cover.research` (`musaic-services/src/research_classify.rs:16-38`). It accepts a scan
  scope limited to that scan's new albums (:401, `ops/scan_records.rs:104`).
- Duplicate suppression today: `delegated_work::enqueue_new`
  (`musaic-db/src/delegated_work.rs:534`) skips only a request that is queued, claimed,
  running or awaiting review; a failed or cancelled one is asked again.
- Batch origins: `BatchOrigin` (`delegated_work.rs:427`), with a table constraint
  `CHECK (origin IN ('fix_all','research_all'))` (`musaic-db/src/research_v26.sql:17`).
- Scan records: `musaic-db/src/scan_commits.rs:68`, written in the save transaction
  (`albums.rs:520`); current only for the same library path and epoch (:277); a restore
  and a real folder change rotate the epoch (`backup.rs:456`, `ops/library.rs:133`).
- Check state of a scan: `musaic-services/src/scan_checks.rs:129`, computed when asked;
  no event says "final". Checks can end without any event (the UI polls).
- Eligibility: `agent::assistants()` (`musaic-app/src/agent/mod.rs:744`), `may_take_work`
  (`agent/delegation.rs:438`). Pairing changes publish `AgentStateChanged(pairings)`.
- Digest of what a request was made from: `delegated_work.attempt_digest`, from
  `musaic-services/src/attempt.rs:13` (album facts and rejected release groups; no time).
- Work states: queued, claimed, running, awaiting_review, applied, discarded, failed,
  cancelled (`delegated_work.sql:16`).
- Cleanup mode: `cleanup_mode` setting, Assisted or Manual
  (`musaic-services/src/settings_patch.rs:265`); no automatic mode exists.
- Settings live in the database and come back with a restore; records that must survive a
  restore live as files under the config dir (`album_save_record.rs:21`).
- A scan's origin (desktop or assistant) is recorded nowhere; desktop scans enter at
  `ops/scan.rs:225` / `:266`, an assistant's at `agent/run.rs:1020`, and either may join
  a running scan.
- A 30-second housekeeping tick exists (`agent/delegation.rs` `tick`).

## Decisions

**D1. Consent is a file outside the database**: `<config dir>/research-after-scan.json`.
It holds: `state` (`on` | `paused`), `consented_at`, the library path and database epoch
it was given for, the eligible assistants it was given for (pairing id and the two
research rights each), a random `consent_id`, and when paused, `paused_reason`
(`assistants_changed`, `restored`, `library_changed`) and `paused_at`. No file means off.
*Why*: a restored database must not bring back or remove consent; the epoch binding makes
a restore pause it. *Rejected*: a settings row (comes back with a restore).

**D2. A pause is sticky.** The current binding is compared with the file at every read
and at every wake; a mismatch is written to the file as `paused`. Returning to the old set
of assistants does not resume it. Only the collector's renewed consent writes `on`.

**D3. The scan's origin is fixed when the scan is created** and carried to the save: a
new column `scan_commits.origin` (`desktop` | `assistant`). A caller that joins a running
scan does not change it.

**D4. What is owed is decided inside the snapshot save.** The scan service asks the app,
when it builds the save, whether research is owed (consent `on` for this library and
epoch, origin `desktop`), and the save writes a row in a new table `scan_dispatches`
(`scan_id` primary key, `state` `owed`, `consent_id`) in the same transaction as the
record. A scan committed while the preference is off or paused has no row, so nothing can
be sent for it later (no retroactive dispatch), and a replayed completion finds the same
row.

**D5. One dispatcher, woken by many things, deciding from stored state only.** A
background subscriber in `musaic-app` (`research_after_scan.rs`) is woken by
`LibraryScanCompleted`, `ChecksRerunFinished`, `TrackFingerprinted`, `AlbumSaveChanged`,
`AlbumBatchChanged`, `BulkBatchCompleted`, `AgentStateChanged(pairings)`, at startup, and
by the existing 30-second tick (the fallback for checks that end without an event). A
wake carries no meaning: each time, it reads the `owed` rows oldest first and, for each:

1. record not current (pruned, restore, folder change) → `skipped` (`scan_gone`);
2. consent not `on`, or a different `consent_id` → `skipped` (`consent_lapsed`);
3. a scan is running, or the check state is `running` → leave owed;
4. check state `incomplete` → leave owed, with `waiting_reason` `checks_incomplete`;
5. a save, batch or conversion holds one of the scan's new albums → leave owed;
6. otherwise dispatch.

It never calls a rerun (rule 1) and takes the work guard like Research all.

**D6. The dispatch reuses the Research all path.** The classification and enqueue of
`ops/research.rs` are factored so that both callers share them: scope = the scan's new
albums, origin `after_scan`, one `work_batches` row whose id is stored on the dispatch row
before the first request (so a restart continues the same batch), one transaction per
request, publishing every 128 requests and at the end. Finishing writes `done` with
counts (queued, left out by reason) in one transaction. It runs under `in_bulk_run` only
if Research all does.

**D7. Equivalence is by digest, across every state.** Before queuing, the dispatcher
looks for any `delegated_work` row of the same album and kind with the same
`attempt_digest`, in any state; if one exists the question is left out
(`already_asked`). This is stricter than `enqueue_new` and applies to the automatic path
only; Research all and "Send to assistant again" keep their behaviour. The digest holds
no time. The states the planning text calls inconclusive, rejected and ignored do not
exist as work states: an inconclusive or rejected answer ends `failed` or `discarded`,
and an ignored finding already excludes the album in classification.

**D8. New batch origin** `after_scan`, with `work_batches.scan_id`. The constraint means
a table rebuild in the migration (schema v29), and `BatchOrigin::parse` must stop reading
unknown values as `fix_all`.

**D9. Operations** (group `research`): `after_scan_status`, `after_scan_enable`,
`after_scan_disable`, `after_scan_cancel_waiting`. `enable` takes the fingerprint of the
assistants shown to the collector and refuses if they changed since. Scan records and the
summary gain the dispatch (`research`: state, counts, batch id, reason).

**D10. Events.** A new report event `ScanResearchChanged(scan_id)` (references only; no
rerun subscriber, no sweep wake, like `AlbumBatchChanged`) when a dispatch row changes;
the consent's changes publish `SettingsChanged(["research_after_scan"])`. The UI maps
both to `["research-after-scan"]`, `["scan-summary"]` and `["scan-records"]`.

**D11. UI.** Settings → Cleanup gets a "Research after scans" block under the mode, with
its own confirmation dialog; the Research all dialog offers it after a confirmed run;
Activity's scan cards show the dispatch and "Cancel waiting requests"; the scan status
line gains one sentence. Announcements go through the existing announcer.

**D12. First scan.** Dispatched like any other when consent was given before it; the
confirmation says that the next scan may send every album it finds when the library has
never been scanned.

## Risks to settle in the first task

- Whether the save can learn "consent in force" without `musaic-db` or `musaic-services`
  depending on `musaic-app` (pass a value in, as `set_held` does).
- Whether a merge or removal leaves `delegated_work` rows in place for D7.
- An album with no completed lookup is not askable (`NoAttempt`); if the lookup happens
  after the dispatch the album is not sent. Count it as left out and say so.
- Whether `TrackFingerprinted` wakes are too frequent; the wake must be cheap when
  nothing is owed (one indexed read).
