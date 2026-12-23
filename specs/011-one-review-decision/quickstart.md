# Quickstart: checking spec 011

Generated data only; a scratch config dir; offline. Never `~/.musaic` or a real library.

## Automated

```bash
cd rust
cargo test -p musaic-app --test ops_review
cargo test -p musaic-api --test operations_inventory --test thin_handlers
cargo test -p musaic-app --test ops_boundary --test ops_all_groups
cd ../frontend
npx vitest run src/pages/review.test.tsx src/pages/reviewRows.test.tsx src/hooks/useReviewSnapshot.test.tsx src/lib/reviewEmpty.test.ts
```

Then the whole chain in `CLAUDE.md` (fmt, clippy, workspace tests, lint, typechecks,
vitest, build).

## In the app

```bash
(cd frontend && npm run build)
cd rust
cargo run -p musaic-api -- --config-dir "$(mktemp -d)/config" --verification-memory-secrets --network offline
```

Point it at a copy of the synthetic library, scan, and at 1280 × 860 and 720 × 480, by
keyboard, with the text enlarged:

1. The sidebar number, the scan sentence and Review's heading are equal.
2. Each album is listed once; expanding a row shows all its items with their controls.
3. Filter to one check: "M of N albums"; the check's own number is labelled findings.
4. Queue research on an album: listed in Activity; an album with nothing else open (none in
   the synthetic library) is not in Review. Activity opens over Review and focus returns on
   close.
5. Skip a row; it leaves; "Show skipped" returns it; the sidebar number did not change.
6. Ignore one of two findings; the row stays. Ignore the other; it goes. Restore it.
7. Follow a link to a finding from the inspector: its row is expanded and the finding
   focused. Open the album from a row and go back: focus is on the row.
8. Stop the server's findings from loading (see the tests for the stub) is covered by
   tests only; in the app, check the empty states that can be produced: a filter with no
   match. All clear needs every check to complete, which the tag check does not offline.

A 10,000-album check uses `scripts/bench/gen_bench_library.py` and a count of requests
while scrolling Review.
