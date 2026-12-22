# Data model: Choose a music folder and browse without side effects

Nothing is added to the database. The entities below are either existing records read as they are, or values derived in the UI and never stored.

## Existing records (unchanged)

| Record | Where | Fields this feature reads |
| --- | --- | --- |
| Library configuration | `config.json` through `library.config` | `library_dir` (as stored), `exists` (the folder is there now) |
| Scan state | `scan.status` (`ScanState`) | `status`: `idle`, `running`, `cancelling`, `done`, `aborted`, `cancelled`, `error`; `scanned`, `total`, `error` |
| Scan events | `scan.follow` | `start`, `album`, `progress`, `marked_missing`, `adopted`, `cancelling`, then one of `done` (`count`, `marked_missing_count`, `scanned_at`, optional `skipped_non_utf8_count`), `aborted`, `cancelled`, `error` |
| Album | `library.list_albums`, `library.album` | id, path, `missing_since`, `mb_release_group_mbid`, `mb_last_checked_at`, display fields |
| Library snapshot | `library.list_albums` | `scanned_at`: when the last scan saved |
| Resolution (held) | the resolver's in-memory memo | Read through `library.stored_resolution`; absent after a restart until filled |

## Scan session (UI, in memory)

Owned by `lib/scanSession.ts`.

| Field | Meaning |
| --- | --- |
| `startupDecided` | The startup decision was made in this page load. Set once. |
| `inFlight` | The promise of a start request not yet answered; a second call returns it. |
| `lastStart` | `{ reason, at }` of the last start this module made: `folder-chosen`, `startup`, `scan-again`, `check-again`, `rescan`. Used for wording only. |

Rules:

- A start is made only when the scan record is not active and no start is in flight.
- `decideStartupScan(config, status)`: `start` when `config.exists` and `status.status == "idle"`; `join` when `running` or `cancelling`; otherwise `none`.
- A refused start (`409`) is reported to the caller with the server's reason and changes nothing.

## Scan record (UI, existing, extended)

`lib/scanActivity.ts` `ScanActivity`, with one field added:

| Field | Change |
| --- | --- |
| `phase` | unchanged: `idle`, `starting`, `running`, `cancelling`, `done`, `cancelled`, `aborted`, `error`, `lost` |
| `skipped` | **new**: `done.skipped_non_utf8_count`, else 0 |
| `scanned`, `total`, `fresh`, `markedMissing`, `message`, `startedAt`, `endedAt`, `updatedAt` | unchanged |

Transitions added: `running | cancelling → lost` when the reader's connection drops (exists); `lost → running | cancelling | done | cancelled | aborted | error` only from `GET /api/scan/status` followed by `follow` (never from a start).

## Shown scan status (UI, derived)

`lib/scanStatus.ts`. Inputs: the scan record, the number of saved albums, the check sweep status, the Review count, whether a folder was just chosen, the dismissed scan key. Output: one row of [contracts/scan-status.md](./contracts/scan-status.md).

| Shown | Condition (first match wins) |
| --- | --- |
| `lost-contact` | `phase == lost` |
| `scanning` | `phase` is `starting`, `running` or `cancelling` |
| `cancelled` | `phase == cancelled` |
| `failed` | `phase` is `error` or `aborted` |
| `verified-empty` | `phase == done` and no saved album |
| `partial` | `phase == done` and `skipped > 0` |
| `checking` | `phase == done` and the sweep is `running` or `waiting` |
| `complete` | `phase == done` |
| `none` | `phase == idle`, or the status was dismissed for this scan |

The dismissal key is the scan's `endedAt`; a newer scan has a newer key.

## Album lookup (UI, session cache)

| Value | Source | Lifetime |
| --- | --- | --- |
| Stored match | the album record (`mb_release_group_mbid`, `mb_last_checked_at`) | as long as the record |
| Held resolution | `GET /api/albums/{id}/resolution/stored` | refreshed by events; may be absent |
| Lookup result | `GET /api/albums/{id}/resolution`, only from `lookup()` | the session, until an event invalidates it |
| Lookup state | `idle`, `running`, `found`, `no-match`, `unreachable` | per album; `running` survives switching albums and never shows on another album |

The panel shows the lookup result when it has a current one, else the held resolution, else only the stored match.

## Library view state (UI, existing)

| Part | Kept in | Notes |
| --- | --- | --- |
| Collection (`filter`), search (`q`), sort, view, open album | the address; last one in `sessionStorage` `mm.library.lastUrl` | **change**: an album address opened from another page is not saved |
| Where an album was opened from | `sessionStorage` `mm.library.openedFrom` | unchanged |
| Scroll | `sessionStorage` `mm.library.scroll.<view>` | **change**: restored when the list first has height |
| Focused entry | not stored; the closing album's tile, else the list region | **change**: list region before `<main>` |

## Action effects (UI, static table)

`lib/actionEffects.ts`. One row per action; see [contracts/action-effects.md](./contracts/action-effects.md).

| Field | Meaning |
| --- | --- |
| `action` | `my-tags`, `artwork`, `analysis`, `reveal`, `lookup`, `backup`, `remove-album` |
| `fileEffects` | kinds from 008's `FileEffect`, extended with `folder-sidecar`; `none` when no music file or folder changes |
| `contactsNetwork` | the action can send a request outside the machine |
| `statement` | the sentence shown beside the action |
| `lostRecords` | `remove-album` only: the records removed, in the words shown |
| `kept` | `remove-album` only: what is not touched |

## Missing album (existing record, new presentation)

| Shown | Source |
| --- | --- |
| Last path | `album.path` |
| Missing since | `album.missing_since` |
| Last checked | the snapshot's `scanned_at` |
| Check state | the scan record: idle, running (with counts), did not finish (with the reason) |

Presence changes only when a scan saves (`AlbumMarkedMissing`, `AlbumTagsChanged(missing_since)`); the UI never sets it.
