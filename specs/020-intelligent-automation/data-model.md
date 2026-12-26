# Data model: spec 020

## Schema v30 (`rust/crates/musaic-db/src/automation_v30.sql`)

**`release_confirmations`** — one row per album with a confirmed release.

| Column | Meaning |
|---|---|
| `album_id` PK | the album; follows a rename, goes with a removal |
| `release_mbid`, `release_group_mbid` | what was confirmed (group nullable) |
| `confirmed_by` | `collector` or `rule` (CHECK) |
| `rule_id` | the rule's name and version; NULL for the collector |
| `evidence_digest` | digest of the inputs evaluated; NULL for the collector |
| `decision_id` | the `automation_decisions` row; NULL for the collector. No foreign key: the history is pruned |
| `prior_question_digest` | the question digest before the rule's write; NULL for the collector |
| `confirmed_at` | time; NULL when unknown (a match chosen before this feature) |

Every writer of the mark `albums.mb_anchor_chosen` writes or deletes the row in the same
transaction. A mark without a row (an older build, or a chosen mark with no release) reads
as the collector's. Identity cannot be told apart only when a `rule` row exists on an album
whose mark is not set or whose release differs, or when the tables cannot be read. The
migration inserts a `collector` row for each chosen album that has a release.

**`automation_runs`**

| Column | Meaning |
|---|---|
| `id` PK | run id |
| `kind` | `scan` or `run_now` |
| `scan_id` | UNIQUE, set for `scan`; the run goes with its scan record |
| `scope` | for `run_now`: `library`, `scan:<id>` or `albums` |
| `consent_id`, `rule_id` | what authorised it |
| `library_path`, `library_epoch` | where it belongs |
| `state` | `owed`, `evaluating`, `awaiting_approval`, `running`, `done`, `skipped`, `cancelled`, `interrupted` |
| `reason` | why skipped: `lapsed`, `scan_gone`, `no_albums`, `paused` |
| `list_digest` | for `run_now`: digest of the list shown |
| `created_at`, `updated_at`, `ended_at` | times |

**`automation_decisions`** — UNIQUE (`run_id`, `album_id`).

| Column | Meaning |
|---|---|
| `id` PK | decision id |
| `run_id`, `album_id` | whose; `album_id` is nullable, follows a rename and becomes NULL when the album is removed |
| `title`, `artist` | so that history can name a removed album |
| `outcome` | NULL while pending; `confirmed`, `would_confirm`, `not_unique`, `incomplete`, `no_fit`, `excluded`, `gone`, `could_not_evaluate`, `changed` |
| `reason` | detail: e.g. `collector_choice`, `rejected`, `prior_decision`, `open_request`, `missing`, `held`, `durations_unknown`, `list_cut_short`, `lookup_failed` |
| `release_mbid`, `release_group_mbid` | the release that fits, when one does |
| `evidence` | JSON of plain facts: release title, date, country, label; which of artist, title, count, order, durations agreed; how many releases were compared. No path, no secret. |
| `inputs_digest` | what was read |
| `tries` | failed lookups so far |
| `refreshed` | 1 once a library-wide refresh covered this confirmation |
| `decided_at` | time; NULL while pending |

A decision is made once: a pending row, or a `would_confirm` row of an approved list,
takes its final outcome in place.

A scan's run is written with one pending decision for each new album, in the snapshot
save's transaction, so what becomes of an album before the rule looks is recorded against
the run. Rows follow a renamed album by the foreign keys. A merge ends what a run had not
decided about a merged album (pending, or `would_confirm`) as `gone`, with no album; what was
decided moves to the surviving album, one per run (`confirmed` is kept over anything else;
where that run has still to decide the survivor, the row stays behind), and the anchor rule
applies to the confirmation: the collector's choice wins over a rule's, two different
collector choices cancel each other.
Runs are kept with the scan records' retention (a record with an unfinished run is never
trimmed); finished run-now runs for 90 days.

## Consent file (`<config dir>/automation.json`)

`{ "state": "active" | "paused" | "lapsed", "consent_id", "library_path",
"library_epoch", "rule": { "id", "version", "digest" }, "activated_at",
"lapsed_reason"?: "restored" | "library_changed" | "mode_changed" | "rule_changed" }`

Written atomically (temporary file, rename). Absent: never activated.

## State

Rule status shown: `off` (mode is not Intelligent), `not_activated`, `active`, `paused`,
`lapsed(reason)`, `unreadable`, `unavailable(reason)`.

Run of a scan: `owed` → `running` → `done`; `owed`/`running` → `skipped(lapsed)`.
Run now: `evaluating` → `awaiting_approval` → `running` → `done`; any → `cancelled`;
`evaluating` at start → `interrupted`. A lapsed consent ends one as `skipped(lapsed)`, a
restore or another library folder as `skipped(scan_gone)`.
