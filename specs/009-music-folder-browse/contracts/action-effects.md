# Contract: what each album action writes

One table in `frontend/src/lib/actionEffects.ts`, shaped like `fixConsequences.ts` from spec 008 and sharing its `FileEffect` type, which gains the kind `folder-sidecar` for the My Tags file (no check uses it). Every place an action is offered reads its sentence from the table. The behaviour described is the backend's; change the sentence with the code.

| Action | Writes to music files or the album folder | Contacts outside services | Statement |
| --- | --- | --- | --- |
| `my-tags` | a small hidden file in the album's folder; no music file | no | "My Tags are saved in Musaic and in a small file in the album's folder. Your music files are not changed." |
| `artwork` | every track (embedded cover) and the album's cover file | only when a cover is fetched from an address you give | "The cover is embedded in every track and written as the album's cover file, replacing the one there." |
| `analysis` | tempo and loudness tags in every track | no | "Tempo (BPM) and loudness (ReplayGain) are measured and written as tags into the album's tracks." |
| `reveal` | nothing | no | "Opens the album's folder. Nothing is changed." |
| `lookup` | nothing | yes | see [album-panel-requests.md](./album-panel-requests.md) |
| `backup` | nothing in the music folder | no | "A backup copies Musaic's records. It does not copy or change your music files." |
| `remove-album` | nothing | no | the confirmation below |

No action of this table is offered for a Missing album except `remove-album` and "Check again".

## The catalog-removal confirmation

Follows the conventions of spec 008's confirmations: a separate dialog; its own text names the scope, the file effects and what is lost; Cancel has focus when it opens; Escape and Cancel change nothing; focus returns to the control that opened it; the description is not suppressed for assistive technology.

| Part | Text |
| --- | --- |
| Title | "Remove “`<album>`” from Musaic?" |
| Scope | "This removes Musaic's record of this one album. No other album is affected." |
| Lost records | a list: the album details shown in this panel; its MusicBrainz match, and the matches you rejected for it; its audio fingerprints; Musaic's copy of the My Tags on its tracks |
| Kept | "Findings and research history recorded for this album stay in Musaic's records." |
| File effects | "Your music files and folders are not touched." |
| If it returns | "If the folder comes back, the next scan adds it as a new album, without its previous match and fingerprints. Its My Tags come back if the small file that holds them is still in the folder." |
| Buttons | Cancel (focused first), "Remove from library" |
| While removing | both buttons disabled; the dialog cannot be dismissed |
| Refused by the window | while a scan is running (the scan's state is read once before sending, so a scan an assistant started is seen) or the album has unresolved research, or the album is no longer missing (its record is read once before sending): the reason in the dialog; nothing is sent; nothing removed; the dialog stays open |
| The folder comes back while it is open | the dialog closes; nothing is removed |
| Refused by the server | the server's reason in the dialog; nothing removed; the dialog stays open |

Offered only from the panel of a Missing album, after its notice (last path, missing since, last checked, "Check again").

The lost-records list is pinned by a database test of what deleting an album row removes (`musaic-db/tests/remove_album_records.rs`): `track_fingerprints`, `fingerprint_rejects`, `track_tags`, `album_blocked_mb_release_groups` and the row with its match go; findings, check inputs, research history, delegated work and an assistant's proposals and change records stay.

**The wording about My Tags follows a test** (`musaic-app/tests/ops_library.rs`, `a_removed_album_that_returns_is_new_but_keeps_its_my_tags`). Removing the album deletes its My Tags rows, but My Tags are also kept in the small file in the album's folder, and a scan imports that file for a row it inserts. A folder that returns gets its My Tags back, so the first draft ("without its previous … My Tags") was wrong and is corrected above.

**The operation refuses too.** `library.remove_album` answers a conflict that says why, and removes nothing, while a scan runs, when the album is present, and while the album has unresolved research, so every client is covered. The window's own check gives the reason before anything is sent; a refusal that comes back from the operation is shown in the dialog.

## "Check again" on a Missing album

| | |
| --- | --- |
| Control | a button in the Missing notice |
| Description | "Scans your music folder again to look for this album." |
| Request | `startScan("check-again")` ([scan-start.md](./scan-start.md)); joins a running scan; one start however often it is activated |
| While running | the notice shows the scan's progress |
| Saved, album found | the panel shows the album as present, with everything recorded about it |
| Saved, still missing | "Still not found. Last checked `<time>`." ("not known" when the library has no saved scan time, as after a full rescan that did not save) |
| Ended without saving | "The check did not finish: `<reason>`. Nothing was changed." |
