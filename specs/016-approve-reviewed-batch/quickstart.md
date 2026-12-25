# Quickstart: verifying the batch

Never against `~/.musaic` or a real library. Offline unless a step says otherwise (none
does).

## Tests

```bash
cd rust
cargo test -p musaic-services --test batch_plan --test batch_run
cargo test -p musaic-app --test ops_batches
cargo test -p musaic-api --test batches_http --test operations_inventory --test thin_handlers
cd ../frontend && npx vitest run src/components/BatchDialog.test.tsx src/pages/reviewBatch.test.tsx
```

## Acceptance data

Five problem albums and three clean ones, eight tracks each, built by the test fixtures
(Night Drive, Sunday, Tides, Burn Bright, Horizon; West, Mirror, Morning), with matches
stored and covers held through the stub transport.

1. All matching: five changes, four albums, 16 music files, two cover files.
2. Leave out Sunday: four, three, eight, one. Sort, change page, return: unchanged.
3. Approve all five: files and catalog differ only in the five changes; Review lists three
   albums.
4. Stop during the second album; kill the server during a batch and start again.
5. Edit any tag of a member's music file before its turn: skipped as changed.
6. Send the approval twice with one key: one run.
7. 10,000-album catalog (`scripts/bench/gen_bench_library.py` or the store bench fixture):
   prepare all matching, make one more album eligible, approve, compare that album.

## Real app

`All matching` needs a completed run of every check: offline on a fresh config the sweep
skips the network checks, so first complete them with replayed answers (`--network replay`,
as `musaic-api/tests/editions_fixture.rs` does for spec 014) or run each check by hand, then
go offline.

`cargo run -p musaic-api -- --config-dir "$(mktemp -d)/config" --verification-memory-secrets --network offline`
with a copy of the generated library; keyboard only, 720 × 480 and 1280 × 860, text at 200%:
open Review, Preview batch, exclude, approve, stop, Activity. Record what could not be
verified (screen reader, packaged window) in `evidence/checks.md` and add Mac checks.

For covers to be held in the real app, `musaic-api/tests/batch_fixture.rs` writes these
albums and their replayed answers (see `scripts/mac-checks/80-spec-016-batch.sh`); its
`write_the_large_library` and `store_the_large_matches` make a 10,000-album batch of
matches.
