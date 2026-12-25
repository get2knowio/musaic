# Contracts

Each route is a face over one operation, with a row in `docs/operations.md`.

- `GET /api/scan/summary` → `scan.summary`. 200 `{ "scan": {id, committedAt, firstScan,
  counts:{new,changed,returned,missing}} | null, "newNeedingReview": n,
  "checks": {"state": "final|running|incomplete", "incomplete": ["check-id"]} }`.
- `GET /api/scan/records` → `scan.records` (the kept records, newest first, with `current`).
- `GET /api/scan/records/{id}/albums?kind=new` → `scan.record_albums`. 200 ids;
  410 `scan_gone` when unknown or not current.
- `POST /api/scan/records/{id}/retry-checks` → `scan.retry_checks`. Runs the incomplete
  checks for the record's new albums; 410 as above; 409 while a scan runs.

Changed: `done` on the scan stream and `LibraryScanCompleted` carry `scan_id`; `done`
also `new_count`, `changed_count`. Review's address accepts `scan=<id>`; batch
preparation and research preview accept scope `scan` with an id.

No path beyond what scan routes already return; no write to any music file.
