# Data model: spec 020

## Schema v30 (`rust/crates/musaic-db/src/automation_v30.sql`)

**`release_confirmations`** — one row per album with a confirmed release.

| Column | Meaning |
|---|---|
| `album_id` PK | the album |
| `release_mbid`, `release_group_mbid` | what was confirmed |
| `confirmed_by` | `collector` or `rule` (CHECK) |
| `rule_id` | the rule's name and version; NULL for the collector |
| `evidence_digest` | digest of the inputs evaluated; NULL for the collector |
| `decision_id` | the `automation_decisions` row; NULL for the collector |
| `confirmed_at` | time |

Invariant: an album has a row exactly when `albums.mb_anchor_chosen = 1`. Every writer of
the mark writes or deletes the row in the same transaction. The migration inserts a
`collector` row for each chosen album.

**`automation_runs`**

| Column | Meaning |
|---|---|
| `id` PK | run id |
| `kind` | `scan` or `run_now` |
| `scan_id` | UNIQUE, set for `scan` |
| `scope` | for `run_now`: `library`, `scan:<id>` or `albums` |
| `consent_id`, `rule_id` | what authorised it |
| `library_path`, `library_epoch` | where it belongs |
| `state` | `owed`, `evaluating`, `awaiting_approval`, `running`, `done`, `skipped`, `cancelled`, `interrupted` |
| `reason` | why skipped: `lapsed`, `scan_gone`, `no_albums` |
| `list_digest` | for `run_now`: digest of the list shown |
| `created_at`, `updated_at`, `ended_at` | times |

**`automation_decisions`** — UNIQUE (`run_id`, `album_id`).

| Column | Meaning |
|---|---|
| `id` PK | decision id |
| `run_id`, `album_id` | whose |
| `outcome` | `confirmed`, `would_confirm`, `not_unique`, `incomplete`, `no_fit`, `excluded`, `gone`, `could_not_evaluate`, `changed` |
| `reason` | detail: e.g. `collector_choice`, `rejected`, `prior_decision`, `open_request`, `missing`, `held`, `durations_unknown`, `list_cut_short`, `lookup_failed` |
| `release_mbid`, `release_group_mbid` | the release that fits, when one does |
| `evidence` | JSON of plain facts: release title, date, country, label; which of artist, title, count, order, durations agreed; how many releases were compared. No path, no secret. |
| `inputs_digest` | what was read |
| `tries` | failed lookups so far |
| `decided_at` | time |

Rows move with a renamed album (`renames::move_album_rows`); a merge keeps the decisions
as history under the surviving id and applies the anchor rule to the confirmation.
Runs are kept with the scan records' retention; run-now runs for 90 days.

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
`evaluating` at start → `interrupted`.
