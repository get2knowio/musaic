# Contract: automation operations and routes

Group `ops::automation`. Every route parses, calls one operation and renders.

| Route | Operation | Notes |
|---|---|---|
| `GET /api/automation` | `automation.status` | Writes nothing. `{ mode, rule: {id, version, name}, status, lapsedReason?, unavailableReason?, activatedAt?, researchAfterScan: bool }` |
| `GET /api/automation/preview` | `automation.preview` | No lookup. `{ rule, digest, eligible, excluded: {confirmed, rejected, priorDecision, openRequest, missing, held}, timing, effects, never, lookups, stops }` (the lists are keys the UI words) |
| `POST /api/automation/activate` | `automation.activate` | Body `{ digest }`. 409 `preview_changed` when the digest differs, `not_intelligent_mode`, `no_library`, `restore_running`. Evaluates nothing. |
| `POST /api/automation/pause` | `automation.pause` | 409 `not_active` |
| `POST /api/automation/resume` | `automation.resume` | 409 `not_paused`; never lifts a lapse |
| `POST /api/automation/deactivate` | `automation.deactivate` | Removes consent |
| `GET /api/automation/runs` | `automation.runs` | `{ runs }`, newest first: `{ id, kind, scanId?, scope?, state, reason?, waiting?, counts: {confirmed, wouldConfirm, notUnique, incomplete, noFit, excluded, gone, couldNotEvaluate, changed, pending}, createdAt, endedAt? }` |
| `GET /api/automation/runs/{id}` | `automation.run` | The run with `albums`: `{ albumId (null once removed), title, artist, outcome (null while pending), reason?, release?: {id, title, date, country, labels}, agreed?: [...], compared?: {releases, tracks}, decidedAt? }`, and `digest` while it waits for approval; 404 `run_gone` |
| `POST /api/automation/run-now` | `automation.run_now_prepare` | Body `{ scope: "library" } | { scan } | { albums: [...] }`. 409 `not_active`, `run_now_open`. Returns `{ runId }`; progress by events. 410 `scan_gone`. |
| `POST /api/automation/runs/{id}/approve` | `automation.run_now_approve` | Body `{ digest }`; returns the run; 409 `list_changed`, `not_awaiting_approval`, `not_active` |
| `POST /api/automation/runs/{id}/cancel` | `automation.run_now_cancel` | Changes nothing in the catalog; what was already confirmed stays. A finished run is answered as it is; a scan's run is 409 `not_run_now` |

`PUT /api/settings/cleanup-mode` accepts `intelligent`; leaving it lapses consent.

Scan summary and records gain `automation`: `{ runId, state, confirmed, notConfirmed,
reason?, waiting? }` or null.

`waiting` says why an unfinished run (`owed`, `evaluating`, `running`) is not moving:
`paused`, `unreadable`, `no_library`, `scan`, `restore`, `checks` or `offline`, the first
that holds in that order; absent when nothing is in its way. It is computed on read
(added with the UI, which must not call a waiting run done).

Events: `AutomationChanged { run_id }` (relayed like every event; not in the assistants' catalog), and
`SettingsChanged(["automation"])`. A confirmation publishes
`AlbumMbAnchorSet { album_id, source: "rule" }`.

No tool is added for assistants, and no assistant tool can activate, pause or run the
rule.
