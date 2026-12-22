# Contract: what opening an album may request

Applies to opening, switching between and closing albums in the Library, by mouse or keyboard, and to any refresh of an open album caused by an event.

## Allowed on open (reads of stored data)

| Request | Operation | Why it is safe |
| --- | --- | --- |
| `GET /api/albums/{id}/tracks` | `library.tracks` | reads the files' tags; no guard, no write |
| `GET /api/albums/{id}/cover` (image) | `library.cover` | reads the image or the cached thumbnail |
| `GET /api/albums/{id}/resolution/stored` | `library.stored_resolution` (new; decided, option A of OPEN-2) | returns what the resolver already holds for the album's current content, or `null`; no guard, no network, no fingerprinting, no write |
| Lists already cached app-wide | jobs, delegated work, findings, checks, settings | fetched at most once and refreshed by events, not by opening |

## Never caused by opening, switching or closing

| Request | Why |
| --- | --- |
| `GET /api/albums/{id}/resolution` | searches MusicBrainz, can fingerprint and query AcoustID, stores the anchor |
| `GET /api/albums/{id}/cover-preview` | fetches the image from the Cover Art Archive; only after the collector asked for the MusicBrainz cover, or for a lookup of an album with no cover |
| `POST /api/albums/{id}/analyze/stream` | writes tags |
| `POST /api/scan/start`, `POST /api/scan/rescan`, `GET /api/scan/stream` | starts a scan |
| `POST /api/ai/jobs`, any `/fix`, `/quick-fix-all` | creates research or writes |
| any `POST`, `PUT`, `PATCH`, `DELETE` | a mutation |

The test for this contract records every request made while albums are opened, switched and closed and fails on anything outside the first table.

## `GET /api/albums/{id}/resolution/stored`

Decided (owner, 2026-12-22): option A of OPEN-2 in [plan.md](../plan.md).

| | |
| --- | --- |
| Operation | `library.stored_resolution(id)` wrapping `musaic_services::library_ops::stored_album_resolution` |
| 200 | the resolution in the shape `GET …/resolution` returns, or `null` when nothing is held for the album's current content |
| 404 | the album is not a row of the configured library |
| 409 | no library configured |
| Guard | none (it cannot write and must not be refused during a scan) |
| Network | none |
| Inventory | a row in `docs/operations.md` (group `library`, thin adapter) with the counts raised by one, an `EXTRA_ROUTES` entry, and the same entry in the pinned list of `musaic-api/tests/inventory.rs` |
| After a lookup | may be `null`: storing a match publishes `AlbumMbAnchorSet`, which drops the resolver's entry for the album. The panel then shows the lookup result it kept (below) |

## The explicit lookup

| | |
| --- | --- |
| Control | a button in the panel, "Look up this album" |
| Description (always visible beside it) | "Contacts MusicBrainz to find this album. If you have set up matching by audio, it may also identify tracks by their audio. The match it finds is saved. No file is changed." (from `lib/actionEffects.ts`, action `lookup`) |
| Request | one `GET /api/albums/{id}/resolution` per activation, for the open album; a second activation while it runs sends nothing |
| Answer | as today, plus `"incomplete": true` when a request to the catalog failed during the lookup, and only then (the usual body is unchanged). Likewise `"audio_incomplete": true` when matching by audio was tried and did not finish (AcoustID down or refusing the key, or the album could not be fingerprinted). The operation `library.resolution` returns both flags typed; the route only renders them |
| While running | the button is busy; the panel stays usable; switching albums does not cancel it and never shows its result on another album |
| Result: found | the match and any proposed corrections; nothing is applied until Apply. With `incomplete` set and something to propose, it also says that part of the catalog could not be reached |
| Result: no match | no `incomplete` key and no match: "No match found by name." and the action "Match by audio" |
| Result: unreachable | `incomplete` set and nothing to propose: "MusicBrainz could not be reached." and Try again; never "no match" |
| Refused (409) | the server's reason (for example a restore is running) |
| Shown again | on reopening the album in the same session, while the album record is still what the lookup saw: the same `dir_mtime`, path and presence, and a `mb_release_group_mbid` equal to the one before the lookup or to the one the lookup found (only the latter once the album has it: rejecting the match withdraws the answer that proposed it). The lookup's own `AlbumMbAnchorSet` and `TrackFingerprinted`, a scan that changes nothing and a reconnect keep it; a tag write, a cover change, a rename or a cleared match withdraw it |
| Kept | under its own query key (`["album-lookup", id]`), not in the event stream's invalidation map, with `staleTime: Infinity` and `gcTime: Infinity` and a comment saying why: under `["album-resolution", id]` a successful lookup would be invalidated by its own event, and the default `gcTime` would drop it five minutes after the panel closes |
| Refetched | only by the collector activating the button again; no event causes a request to this route |
| Not offered | for a Missing album |

"Match by audio":

| AcoustID key | Result |
| --- | --- |
| not set | an explanation of what the key is for, that it is free for non-commercial use, and a link "Add a key in Settings" (`/settings#acoustid-key`). No request is made |
| set | one `GET /api/albums/{id}/resolution?force=true`. No match: "No match found by name or by audio."; with `audio_incomplete` set: "No match found by name. Matching by audio did not finish. Check your connection and the AcoustID key in Settings.", and "Match by audio" again |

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

The badge in the hero (`ResolutionBadge.tsx`, drawn by `AlbumHero.tsx`) follows the same rule as the panel: it shows the stored match from the album record and the held or looked-up resolution, makes no lookup on render, has no retry of its own, and says nothing rather than "Not identified" when nothing is held.
