# Contract: batches

All under the launch gate and the Host/Origin check like every `/api` route. Each route
calls one operation of `musaic_app::ops::batches`. Errors use the existing error body.

| Route | Operation | Notes |
|---|---|---|
| `POST /api/review/batches` | `batches.prepare` | body `{scope: "category"\|"page"\|"selection"\|"all", filter?, album_ids?}` → 201 batch page (below). 403 `manual_mode`; 409 `incomplete` for `all`; 422 on a bad scope |
| `GET /api/review/batches/{id}?offset=&limit=&sort=` | `batches.page` | `sort`: `artist` (default), `album`, `kind`; `limit` ≤ 200. 410 `batch_gone` |
| `PATCH /api/review/batches/{id}` | `batches.select` | body `{exclude?: [change id], include?: [change id]}` → totals. 422 on an id outside the batch |
| `DELETE /api/review/batches/{id}` | `batches.discard` | 204, idempotent |
| `POST /api/review/batches/{id}/approve` | `batches.approve` | body `{request_key, totals_digest}` → 202 `{batch_id}` (200 on a repeat). 409 `totals_changed`, `key_reused`, `busy` (a run is going), `stale` (library changed); 403 `manual_mode`; 410 `batch_gone` unless the key names a recorded run |
| `POST /api/album-batches/{id}/stop` | `batches.stop` | 202; idempotent |
| `GET /api/album-batches` | `batches.list` | records, newest first, counts per outcome |
| `GET /api/album-batches/{id}` | `batches.get` | members with outcome, reason, save id |

## Batch page

```json
{
  "id": "…", "scope": {"kind": "category", "filter": "check:no-cover-art", "label": "No cover art"},
  "member_count": 4, "new_items_in_review": false,
  "totals": {"albums": 4, "changes": 5, "music_files": 16, "cover_files": 2, "digest": "…"},
  "left_out": [{"album_id": "…", "artist": "…", "title": "…", "reason": "nothing_eligible"}],
  "offset": 0, "limit": 50,
  "members": [
    {"album_id": "…", "artist": "…", "title": "Tides", "tracks": 8,
     "changes": [
       {"id": "…:match", "kind": "match", "included": true, "release_title": "…", "music_files": 0, "cover_files": 0},
       {"id": "…:cover", "kind": "cover", "included": true, "art": "<reference for the held-art route>", "music_files": 8, "cover_files": 1}
     ]}
  ]
}
```

No field holds a path. `left_out` is capped at 200 entries with a count of the rest.

## Order of checks in `approve`

1. Manual mode. 2. Request key shape. 3. A recorded run with this key: same digest → that
run; other → `key_reused`. 4. Batch held, same library. 5. `totals_digest` equals the held
totals. 6. Folder check on the included members. 7. No run going. 8. Record written, run
started.

## Events

`AlbumBatchChanged{batch_id}` on each record write; each member's save publishes as a
single save does. UI: `["album-batches"]` and `["album-saves"]` refresh on them.
