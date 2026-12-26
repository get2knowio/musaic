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
| `GET /api/automation/runs` | `automation.runs` | Newest first: `{ id, kind, scanId?, scope?, state, reason?, counts: {confirmed, notUnique, incomplete, noFit, excluded, gone, couldNotEvaluate, changed}, createdAt, endedAt? }` |
| `GET /api/automation/runs/{id}` | `automation.run` | The run and its decisions: `{ albumId, title, artist, outcome, reason?, release?: {id, title, date, country, label}, agreed: [...], compared, decidedAt }`; 404 `run_gone` |
| `POST /api/automation/run-now` | `automation.run_now_prepare` | Body `{ scope: "library" } | { scan } | { albums: [...] }`. 409 `not_active`, `run_now_open`. Returns the run id; progress by events. |
| `POST /api/automation/runs/{id}/approve` | `automation.run_now_approve` | Body `{ digest }`; 409 `list_changed`, `not_awaiting_approval`, `not_active` |
| `POST /api/automation/runs/{id}/cancel` | `automation.run_now_cancel` | Changes nothing in the catalog |

`PUT /api/settings/cleanup-mode` accepts `intelligent`; leaving it lapses consent.

Scan summary and records gain `automation`: `{ runId, state, confirmed, notConfirmed }`
or null.

Events: `AutomationChanged { run_id }` (relayed like every event; not in the assistants' catalog), and
`SettingsChanged(["automation"])`. A confirmation publishes
`AlbumMbAnchorSet { album_id, source: "rule" }`.

No tool is added for assistants, and no assistant tool can activate, pause or run the
rule.
