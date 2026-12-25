# Contract: batches

All under the launch gate and the Host/Origin check like every `/api` route. Each route
calls one operation of `musaic_app::ops::batches`. Errors use the existing error body.

| Route | Operation | Notes |
|---|---|---|
| `POST /api/review/batches` | `batches.prepare` | body `{scope: "category"\|"page"\|"selection"\|"all", filter?, album_ids?, skipped?}` (`filter`: `all_open`, `check:<id>`, `proposed`, `failed`) → 201 batch page (below). 403 `manual_mode`; 409 `incomplete` with `why[]` for `all`; 422 on a bad scope or filter |
| `GET /api/review/batches/{id}?offset=&limit=&sort=` | `batches.page` | `sort`: `artist` (default), `album`, `kind`; `limit` ≤ 200. 410 `batch_gone` |
| `PATCH /api/review/batches/{id}` | `batches.select` | body `{exclude?: [change id], include?: [change id]}` → totals. 422 on an id outside the batch |
| `DELETE /api/review/batches/{id}` | `batches.discard` | 204, idempotent |
| `GET /api/review/batches/{id}/covers/{album_id}` | `batches.cover` | the image from the batch's own copy. 404 for an album with no cover change; 410 `batch_gone` |
| `POST /api/review/batches/{id}/approve` | `batches.approve` | body `{request_key, totals_digest}` → 202 `{batch_id}` (200 on a repeat). 409 `totals_changed`, `key_reused`, `batch_busy` (a run is going), `library_changed`, `shared_folder`, `scan_running`, or busy (a restore); 422 nothing included; 403 `manual_mode`; 410 `batch_gone` unless the key names a recorded run |
| `POST /api/album-batches/{id}/stop` | `batches.stop` | 202; idempotent; 404 |
| `POST /api/album-batches/{id}/dismiss` | `batches.dismiss` | the batch and its ended saves; 409 while it runs or one of its saves is open; 404 |
| `GET /api/album-batches` | `batches.list` | records, newest first, counts per outcome |
| `GET /api/album-batches/{id}` | `batches.get` | members with outcome, reason, save id |

## Batch page

```json
{
  "id": "…", "scope": {"kind": "category", "filter": "check:no-cover-art", "label": "No cover art"},
  "member_count": 4, "new_items_in_review": false, "not_listed": 1,
  "totals": {"albums": 4, "changes": 5, "music_files": 16, "cover_files": 2, "digest": "…"},
  "left_out": [{"album_id": "…", "artist": "…", "title": "…", "reason": "nothing_eligible"}],
  "offset": 0, "limit": 50,
  "members": [
    {"album_id": "…", "artist": "…", "title": "Tides", "tracks": 8, "editions_compared": true,
     "listed_in_review": true,
     "changes": [
       {"id": "…:match", "kind": "match", "included": true, "release_title": "…", "music_files": 0, "cover_files": 0},
       {"id": "…:cover", "kind": "cover", "included": true, "music_files": 8, "cover_files": 1}
     ]}
  ]
}
```

`not_listed` counts the members, on every page, that have no row in Review. Each record of
`GET /api/album-batches` and `GET /api/album-batches/{id}` carries `other_library`: whether it
was made in another library than the one open.

`release_title` is from the held edition or the stored resolution, else null. No field holds a
path. `left_out` is capped at 200 entries; `left_out_more` counts the rest.

## Order of checks in `approve`

1. Request key shape. 2. A recorded run with this key: same content (batch id and totals
digest) → that run; other → `key_reused`. A replay writes nothing, so it is answered in
Manual too. 3. Manual mode. 4. Batch held. 5. Same library. 6. `totals_digest` equals the
held totals. 7. Something included. 8. Folder check on the included members. 9. No scan
running. 10. No run going. 11. Work guard (a restore). 12. Record written, run started.

## Events

`AlbumBatchChanged{batch_id}` as in data-model.md; each member's save publishes as a single
save does. UI: `["album-batches"]` refreshes on it, `["album-saves"]` on
`AlbumSaveChanged`. `GET /api/album-saves` leaves a batch's saves out unless `batch=` (or
`album=`) is given; each save gains `batch_id`.
