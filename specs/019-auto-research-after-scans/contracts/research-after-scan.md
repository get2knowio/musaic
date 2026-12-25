# Contract: research after scans

All routes are desktop routes under the launch gate; each is one operation (rule 7).

| Route | Operation | Result |
|---|---|---|
| `GET /api/research/after-scan` | `research.after_scan_status` | `{state, pausedReason?, consentedAt?, assistants:[{id,name}], assistantsFingerprint, canEnable, neverScanned, unreadable}` |
| `POST /api/research/after-scan/enable` `{assistantsFingerprint}` | `research.after_scan_enable` | status; 409 with `reason` `no_assistant`, or `assistants_changed` when the fingerprint is stale; the usual no-library refusal; 422 without a fingerprint |
| `POST /api/research/after-scan/disable` | `research.after_scan_disable` | status |
| `POST /api/research/after-scan/cancel-waiting` `{scanId?}` | `research.after_scan_cancel_waiting` | `{cancelled}`; only queued requests of `after_scan` batches |

Scan summary and records gain `research`: `{state: "none"|"owed"|"done"|"skipped",
waitingReason?, reason?, queued?, leftOut?: {alreadyAsked, awaitingApproval, settled,
missing, held, notAskable}, batchId?}`. `leftOut.missing` counts the scan's new albums that are Missing,
removed or merged into another album by the time of dispatch, and is named so on screen.
`leftOut.awaitingApproval` counts albums with a match, tags, a cover or an answer waiting for
the collector's approval. An album is counted once, under the first reason that applies, and
not at all when the dispatch asked anything about it.

Work summaries' `batchOrigin` gains `after_scan`, with `scanId`.

Events: `ScanResearchChanged(scan_id)`, `SettingsChanged(["research_after_scan"])`.

`state` is `off`, `on` or `paused`. The status read writes nothing: a pause it reports may
not be written yet.

No tool an assistant can call reads or changes the preference.
