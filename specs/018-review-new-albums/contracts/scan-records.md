# Contracts

Each route is a face over one operation, with a row in `docs/operations.md`.

- `GET /api/scan/summary` → `scan.summary`. 200
  `{ "scan": {id, committedAt, firstScan, albumCount,
  counts:{new,changed,returned,missing}} | null,
  "checks": {"state": "final|running|incomplete",
  "incomplete": [{"check": "check-id", "reason": "failed|not_evaluated|needs_network"}]} | null,
  "latest": {id, committedAt} | null }`
  (`checks` and `latest` are null when `scan` is). `scan` is the newest current record
  that listed an album, else the newest; `latest` is the newest current record. `running` wins over `incomplete`; `incomplete` then
  already lists what is known not to have finished. A run stopped to make way for other
  work (`check run interrupted`) counts as not run.
- `GET /api/scan/records` → `scan.records`. 200 `{ "records": [ {id, committedAt, firstScan,
  albumCount, counts, current} ] }`, newest first.
- `GET /api/scan/records/{id}/albums?kind=new` → `scan.record` (one of its lists). 200
  `{ "scanId": id, "kind": kind, "albumIds": [..] }`; 400 for a missing or unknown `kind`;
  410 `scan_gone` when unknown or not current.
- `POST /api/scan/records/{id}/retry-checks` → `scan.retry_checks`. Runs the incomplete
  checks for the record's new albums. 200 `{ "ran": ["check-id"], "checks": {..} }`; 410 as
  above; 409 while a scan runs or a restore holds the gate.

Changed: `done` on the scan stream and `LibraryScanCompleted` carry `scan_id`; `done`
also `new_count`, `changed_count`. Review's address accepts `scan=<id>`. Batch
preparation takes an optional `scan` with `category`, `page` and `selection` (refused
with `all`); a research preview takes it inside a `matching` or `selected` scope. An
empty `scan` is 400, an unknown or stale one 410 `scan_gone`, an album outside the scan
422.

No path beyond what scan routes already return; no write to any music file.
