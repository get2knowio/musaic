# Contract: the cover rule's operations and routes

All routes are under `/api/cover-rule`, behind the existing Host / Origin check and launch
cookie. Reads change nothing. Errors use the existing `OpError` rendering with these codes.

| Route | Operation | Notes |
|---|---|---|
| `GET /` | `cover_rule.status` | `state` (`off`, `active`, `paused`, `lapsed`, `unavailable`, `unreadable`), `reason` (`manual` when unavailable; why it lapsed), `mode`, `rule` (id, version, digest), `activatedAt`, `recovery` (`bytes`, `runs`), `lists` (the ids of the lists that wait) |
| `GET /preview` | `cover_rule.preview` | the rule's text lists (eligibility, evidence, effects, recovery, timing, never, limits, stops), `reasons` (every reason an album is left alone, with words), `recoveryLocation` and `digest` |
| `POST /activate` `{digest}` | `cover_rule.activate` | 409 `rule_changed`, 409 `mode_manual`, 409 `no_library`, 409 `restore_running` |
| `POST /pause`, `/resume`, `/deactivate` | same names | 409 `not_active` / `not_paused`. Never refused for a restore: the consent file changes at once, and the answer (and, for `/deactivate`, the end of the waiting lists) comes when the database file is there again |
| `GET /runs` | `cover_rule.runs` | newest first, counts per outcome, `restorable`, `recoveryBytes` |
| `GET /runs/{id}` | `cover_rule.run` | members with outcome, reason, per-file state; `digest` and `free` (`{recoveryBytes, libraryBytes}`, the free space now, each null when it cannot be read) only while `awaiting_approval`; 404 `run_gone` |
| `POST /prepare` `{scope}` | `cover_rule.prepare` | scope `library`, `{scan}`, `{albums:[…]}`; 409 `not_active`, 409 `list_open`, 410 `scan_gone` |
| `POST /runs/{id}/approve` `{digest, albums?}` | `cover_rule.approve` | 409 `list_changed`, 409 `not_awaiting_approval`, 409 `not_active`, 409 `mode_manual`, 409 `restore_running`; 422 for no album or one not on the list |
| `POST /runs/{id}/cancel` | `cover_rule.cancel` | a list not yet approved; changes nothing in the library; 409 `not_awaiting_approval` |
| `POST /runs/{id}/stop` | `cover_rule.stop` | a running run stops before its next album; 409 `not_running` |
| `POST /runs/{id}/albums/{album}/restore` | `cover_rule.restore` | result per file: `restored`, `left_edited`, `left_missing` (also when its name holds another track of the run now), `left_copies` (not under its name, and which file it is cannot be told: more files have its content than tracks had it, or another track differed from it only before the write), `left_renamed` (the cover file has another name now), `recovery_damaged`, and `untouched` for a file that would have been restored had another file's recovery not been damaged; 409 `other_library`, 409 `album_missing` (its folder is, or the library has no album under the recorded name), 409 `album_held`, 409 `run_active`, 409 `nothing_to_restore`, 409 `scan_running`, 410 `recovery_discarded`. For discs of the run merged into one album since, all of them: `files` lists each disc's, and with one disc's recovery damaged nothing is restored |
| `POST /runs/{id}/discard-recovery` `{confirm:true}` | `cover_rule.discard_recovery` | 409 `run_active`, 409 `partly_done` (an album of the run is partly done), 409 `nothing_to_discard`; 422 without the confirmation |
| `GET /runs/{id}/albums/{album}/image` | `cover_rule.image` | the kept JPEG of a listed album, and nothing else; 404 otherwise |
| `POST /runs/{id}/albums/{album}/keep` | `cover_rule.keep` | a partly done album is kept as it is: ends the hold, writes no file, discards nothing (every disc of the run merged into this album); 409 `not_partly_done`, 409 `album_held` |

No response carries a filesystem path except the recovery location shown in `preview`, which
is the config dir settings already show.

Events: `CoverRuleChanged {run_id}` (report); `SettingsChanged ["cover_rule"]`; a write
publishes `AlbumCoverChanged` and `AlbumTagsChanged`; a run publishes one
`BulkBatchCompleted`.

Scan summary and scan records gain `coverRule`: `{runId, state, eligible, written, leftOut}`
or null.
