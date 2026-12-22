# Contract: starting and watching a scan

Recommended option of OPEN-1 in [plan.md](../plan.md). Under option B this file's server section does not apply and the client rules keep one exception, noted at the end.

## Server: `POST /api/scan/start`

| | |
| --- | --- |
| Operation | `scan.start` (`musaic_app::ops::scan::Scan::start(false)`), existing |
| Request | no body, no query parameter |
| 200 | the scan state, rendered as `GET /api/scan/status` renders it. `status` is `running` whether this request started the scan or one was already running |
| 409 | `Busy` (a restore or another exclusive operation holds the gate), then `NoLibrary` (no folder configured, or the folder is not there). Same bodies as `GET /api/scan/stream` gives for them |
| Order | guard, library, start (the order `scan.subscribe` uses) |
| Effects | at most one scan runs. A request while one runs starts nothing and changes nothing |
| Events | none of its own; the scan publishes what a scan publishes |
| Guards | Host/Origin check and the launch cookie, as every `/api` route |

Inventory: a row in `docs/operations.md` (group `scan`, thin adapter, not streamed) and an `EXTRA_ROUTES` entry ("start the library scan without subscribing to it; not a route of the Python app").

Unchanged: `GET /api/scan/status`, `GET /api/scan/follow`, `GET /api/scan/stream`, `POST /api/scan/rescan`, `POST /api/scan/cancel`.

## Client rules

1. **Only `lib/scanSession.ts` starts a scan.** It sends `POST /api/scan/start` (incremental) or `POST /api/scan/rescan` (forced, from the rescan command). No other module calls either.
2. **A start has a reason**: `folder-chosen`, `startup`, `scan-again`, `check-again`, `rescan`. Nothing else starts a scan: not mounting a page, not opening an album, not a reconnect, not a status "Check again" on lost contact.
3. **One at a time**: while the scan record is active or a start request is unanswered, a further call sends nothing and resolves as joined.
4. **Startup** is decided once per page load from `GET /api/config` and `GET /api/scan/status`: start when the folder exists and the status is `idle`; join when `running` or `cancelling`; nothing otherwise.
5. **Watching** uses `GET /api/scan/follow` only. The UI never opens `GET /api/scan/stream`.
6. **After a lost connection**: `GET /api/scan/status`, then `follow` (to rejoin, or to replay the ended scan). Never a start.
7. **A refused start** shows the server's reason and is not retried by the UI.

## What tests assert

- After a folder choice: exactly one `POST /api/scan/start`, across page remounts, album opens and closes, and a visit to Review and back.
- After a payload-less stream `error`: the next requests are `GET /api/scan/status` and `GET /api/scan/follow`; no `POST` to a scan route.
- No `EventSource` is ever opened on `/api/scan/stream`.
- Server: two `start` calls in a row leave one scan; `follow` after the end starts none.

Under option B (no new route): rule 1's start is one `EventSource` on `/api/scan/stream` opened inside `scanSession.startScan`, rule 5 excepts that one call, and the first assertion counts opens of that URL.
