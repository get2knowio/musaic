# Contract: `review.snapshot` and `GET /api/review`

**Operation** `app.ops().review().snapshot()` → `ReviewSnapshot` (see `data-model.md`).
Read-only: takes no work guard, publishes nothing, touches no file. One read transaction
for findings, albums, requests, approvals and last runs.

**Route** `GET /api/review` → 200 with the snapshot. Keys are camelCase like the other
research and agent routes. The handler parses nothing, calls the operation, renders. Row in
`docs/operations.md`; listed in `EXTRA_ROUTES` and the pinned extra-route list. The golden
route files do not change.

**Errors**: a part that cannot be read does not fail the whole answer when the rest can be
given: its name goes in `incomplete` (`findings`, `requests`, `approvals`, `runs`). A
failure to open the store is the usual `OpError`.

**Guarantees tested at the operation**

1. Eight albums, eleven findings on five → five album rows; counts say five.
2. An album with a failed request, a suggestion and two findings → `next.kind` is
   `failed_request`; four items in order.
3. An album with only queued research → absent; `counts.waiting` is 1.
4. The same album plus one finding → present, `in_progress` 1.
5. A cancelled request alone → absent.
6. A cluster finding → one group, in no album's items.
7. A Missing album with a finding → present, `missing`, `next.kind` `open_album`.
8. An ignored finding → absent; the album leaves when it was its last item.
9. A finding whose album has no row or belongs to another library folder, and a request of
   another library epoch → absent.
10. One pending approval and no album → `counts.albums` 0, `counts.requests` 1.
11. A check whose last run failed → listed in `checks_failed`.
12. The same data read twice → identical rows in identical order.
