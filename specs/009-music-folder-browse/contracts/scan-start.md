# Contract: starting and watching a scan

Decided (owner, 2026-12-22): option A of OPEN-1 in [plan.md](../plan.md). A scan is started by `POST /api/scan/start`, and the UI watches only through `GET /api/scan/follow`.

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

Inventory: a row in `docs/operations.md` (group `scan`, thin adapter, not streamed) with the counts above the table raised by one, an `EXTRA_ROUTES` entry ("start the library scan without subscribing to it; not a route of the Python app"), and the same entry in the pinned list of `musaic-api/tests/inventory.rs`.

Unchanged: `GET /api/scan/status`, `GET /api/scan/follow`, `GET /api/scan/stream`, `POST /api/scan/rescan`, `POST /api/scan/cancel`.

## Client rules

1. **Only `lib/scanSession.ts` starts a scan.** It sends `POST /api/scan/start` (incremental) or `POST /api/scan/rescan` (forced, from the rescan command). No other module calls either.
2. **A start has a reason**: `folder-chosen`, `startup`, `scan-again`, `check-again`, `rescan`. Nothing else starts a scan: not mounting a page, not opening an album, not a reconnect, not a status "Check again" on lost contact.
3. **One at a time**: while the scan record is active or a start request is unanswered, a further call sends nothing and resolves as joined.
4. **Startup** is decided once per page load from `GET /api/config` and `GET /api/scan/status`: start when the folder exists and the status is `idle`; join when `running` or `cancelling`; nothing otherwise, except once on the reload after a database restore, whose rows no scan has compared with the disk yet.
5. **Watching** uses `GET /api/scan/follow` only. The UI never opens `GET /api/scan/stream`.
6. **After a lost connection**: `GET /api/scan/status`, then `follow` (to rejoin, or to replay the ended scan). Never a start.
7. **A refused start** shows the server's reason and is not retried by the UI.

## What tests assert

- After a folder choice: exactly one `POST /api/scan/start`, across page remounts, album opens and closes, and a visit to Review and back.
- After a payload-less stream `error`: the next requests are `GET /api/scan/status` and `GET /api/scan/follow`; no `POST` to a scan route.
- No `EventSource` is ever opened on `/api/scan/stream`.
- Server: two `start` calls in a row leave one scan; `follow` after the end starts none.

## A scan whose folder goes away

Whatever started it, a scan ends without saving (`aborted`, `LibraryScanStopped`, no album marked Missing) when the folder goes away after discovery, and when a forced rescan runs with the folder gone or empty. This is the one change to the scan service in this feature (FR-049); the wire format of the scan's events is unchanged.

Alternative considered and not taken: option B, no new route, with the start left as one `EventSource` on `/api/scan/stream` opened inside `scanSession.startScan`. A start would have stayed a side effect of a `GET`, countable only as stream opens.
