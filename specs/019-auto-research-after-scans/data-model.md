# Data model (spec 019)

## File `<config dir>/research-after-scan.json`

| Field | Meaning |
|---|---|
| `version` | 1 |
| `state` | `on` or `paused` (no file: off) |
| `consent_id` | random id of this consent |
| `consented_at` | when the collector agreed |
| `library_path`, `epoch` | the library the consent is for |
| `assistants` | list of `{pairing_id, rights}` agreed to |
| `paused_reason`, `paused_at` | when paused: `assistants_changed`, `restored`, `library_changed` |

Written atomically (temporary file, rename). Unreadable or of another version: treated as
off, and reported in the status.

## Schema v29

- `scan_commits.origin TEXT NOT NULL DEFAULT 'desktop'` (`desktop` | `assistant`).
- `scan_dispatches`: `scan_id` (primary key, references `scan_commits`, removed with it),
  `state` (`owed` | `done` | `skipped`), `consent_id` (null for a row skipped at commit),
  `batch_id` (null until started), `queued` (requests), `left_out_already_asked`, `left_out_awaiting`,
  `left_out_settled`, `left_out_missing`, `left_out_held`, `left_out_not_askable` (albums),
  `reason` (only when `skipped`: `off`, `paused`, `assistant_scan`, `scan_gone`,
  `consent_lapsed`), `waiting_reason` (only when `owed`: `checks_incomplete`,
  `looking_up`, `lookups_incomplete`), `lookup_failures` (null, or a JSON object of album
  id to `[digest, count]`: how often the catalog service failed for an album as it was, so
  that a restart grants no new tries), `updated_at`.
- `work_batches`: new nullable `scan_id`, no foreign key. The table is not rebuilt: a
  batch of a scan is stored as `research_all` and read as `after_scan`.
- `delegated_work`: new nullable `question_digest`; index on `(album_id, kind)`.
- Fixture `rust/testdata/db/v28-research.db` written by a v28 build before the bump.

## State of a dispatch

`owed` → `done` (requests queued, possibly zero) or `skipped` (`scan_gone`,
`consent_lapsed`); or `skipped` from the start (`off`, `paused`, `assistant_scan`).
Nothing leaves `done` or `skipped`. A scan that lists no new album has no row. A pruned
record takes its row with it.

## Status the UI reads

`off` | `on` | `paused(reason)`, with the assistants now eligible, a fingerprint of them,
`canEnable` (an eligible assistant and a library folder) and `unreadable`.
