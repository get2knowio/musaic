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
  `state` (`owed` | `done` | `skipped`), `consent_id`, `batch_id` (null until started),
  `queued`, `left_out_already_asked`, `left_out_settled`, `left_out_missing`,
  `left_out_held`, `left_out_not_askable`, `reason` (for `skipped`), `waiting_reason`
  (for `owed`), `updated_at`.
- `work_batches`: rebuilt so `origin` allows `after_scan`; new nullable `scan_id`.
- Fixture `rust/testdata/db/v28-*.db` written by a v28 build before the bump.

## State of a dispatch

`owed` → `done` (requests queued, possibly zero) or `skipped` (`scan_gone`,
`consent_lapsed`). Nothing leaves `done` or `skipped`.

## Status the UI reads

`off` | `on` | `paused(reason)` | `unavailable` (no eligible assistant), with the
assistants now eligible and a fingerprint of them.
