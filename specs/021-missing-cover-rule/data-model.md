# Data model: Add missing covers only with verified recovery

## Schema v31 (`musaic-db`)

- `automation_runs.rule TEXT NOT NULL DEFAULT 'confirm-unique-release'`; uniqueness of
  `scan_id` becomes `(scan_id, rule)`.
- Run states for the cover rule: `owed` (list to prepare), `evaluating` (preparing),
  `awaiting_approval`, `running`, `done`, `skipped`, `cancelled`, `interrupted`.
- `automation_decisions.outcome` gains: `eligible`, `written`, `left_out`, `partly_done`,
  `restored`, `partly_restored`; existing `gone`, `could_not_evaluate`, `changed`,
  `excluded` are reused.
- Reasons (text, checked list): `not_confirmed`, `no_release_id`, `image_unavailable`,
  `image_invalid`, `image_changed`, `embedded_art`, `cover_file_present`, `unreadable`,
  `not_writable`, `same_file`, `layout_unsupported`, `held`, `missing`, `checks_unfinished`,
  `insufficient_recovery_capacity`, `space_unknown`, `content_changed`, `release_changed`,
  `consent_ended`, `offline`, `io`.
- Fixture `rust/testdata/db/v30-*.db` written by a v30 build before the constant is raised.
- Rename moves decisions; a merged-away album's undecided decision ends `gone` (as v30).

## Files in the config dir

| Path | Holds |
|---|---|
| `cover-rule.json` | the consent: state, consent id, library path and epoch, rule id, version, digest, lapse reason |
| `cover-images/<sha256>.jpg` | a verified, converted front image |
| `cover-runs/<run id>.json` | the list's members as approved, each album's state, each file's state and digests |
| `cover-runs/<run id>/<album id>/<n>.lead` | a track's bytes before its audio |

## Cover list member (in the run's decision row and the record)

`album_id`, `release_id`, `image_sha256`, `image_bytes`, per track: file name, length,
content fingerprint, whole-file SHA-256, lead length; `space_needed` (recovery, library).

## List digest

SHA-256 over the rule digest, consent id, and each member's album id, release id, image
digest and track fingerprints, in order. An approval names it.

## Recovery record states

`intact` → `used` (restored) or `discarded`; `damaged` when its own digest fails.
