# Contract: what opening an album may request

Applies to opening, switching between and closing albums in the Library, by mouse or keyboard, and to any refresh of an open album caused by an event.

## Allowed on open (reads of stored data)

| Request | Operation | Why it is safe |
| --- | --- | --- |
| `GET /api/albums/{id}/tracks` | `library.tracks` | reads the files' tags; no guard, no write |
| `GET /api/albums/{id}/cover` (image) | `library.cover` | reads the image or the cached thumbnail |
| `GET /api/albums/{id}/resolution/stored` | `library.stored_resolution` (new, OPEN-2 option A) | returns what the resolver already holds for the album's current content, or `null`; no guard, no network, no fingerprinting, no write |
| Lists already cached app-wide | jobs, delegated work, findings, checks, settings | fetched at most once and refreshed by events, not by opening |

## Never caused by opening, switching or closing

| Request | Why |
| --- | --- |
| `GET /api/albums/{id}/resolution` | searches MusicBrainz, can fingerprint and query AcoustID, stores the anchor |
| `POST /api/albums/{id}/analyze/stream` | writes tags |
| `POST /api/scan/start`, `POST /api/scan/rescan`, `GET /api/scan/stream` | starts a scan |
| `POST /api/ai/jobs`, any `/fix`, `/quick-fix-all` | creates research or writes |
| any `POST`, `PUT`, `PATCH`, `DELETE` | a mutation |

The test for this contract records every request made while albums are opened, switched and closed and fails on anything outside the first table.

## `GET /api/albums/{id}/resolution/stored` (OPEN-2 option A)

| | |
| --- | --- |
| Operation | `library.stored_resolution(id)` wrapping `musaic_services::library_ops::stored_album_resolution` |
| 200 | the resolution in the shape `GET …/resolution` returns, or `null` when nothing is held for the album's current content |
| 404 | the album is not a row of the configured library |
| 409 | no library configured |
| Guard | none (it cannot write and must not be refused during a scan) |
| Network | none |
| Inventory | a row in `docs/operations.md` (group `library`, thin adapter) and an `EXTRA_ROUTES` entry |

## The explicit lookup

| | |
| --- | --- |
| Control | a button in the panel, "Look up this album" |
| Description (always visible beside it) | "Contacts MusicBrainz to find this album. If you have set up matching by audio, it may also identify tracks by their audio. The match it finds is saved. No file is changed." (from `lib/actionEffects.ts`, action `lookup`) |
| Request | one `GET /api/albums/{id}/resolution` per activation, for the open album |
| While running | the button is busy; the panel stays usable; switching albums does not cancel it and never shows its result on another album |
| Result: found | the match and any proposed corrections; nothing is applied until Apply |
| Result: no match | "No match found by name." and the action "Match by audio" |
| Result: unreachable | "MusicBrainz could not be reached." and Try again; never "no match" |
| Refused (409) | the server's reason (for example a restore is running) |
| Shown again | on reopening the album in the same session, while no event has invalidated it |
| Refetched | only by the collector activating the button again |

"Match by audio":

| AcoustID key | Result |
| --- | --- |
| not set | an explanation of what the key is for, that it is free for non-commercial use, and a link "Add a key in Settings" (`/settings#acoustid-key`). No request is made |
| set | one `GET /api/albums/{id}/resolution?force=true` |

## Order of the panel body

1. Artwork and heading (hero)
2. Missing notice (Missing albums only; they have no tracks)
3. Tracks (open)
4. Album info (with Show in file manager)
5. Apply progress and research banners, when present
6. Lookup: the action, its result, corrections
7. Findings
8. My Tags
9. Audio analysis

The footer keeps the one primary action (Apply, or "Remove from library…" for a Missing album).
