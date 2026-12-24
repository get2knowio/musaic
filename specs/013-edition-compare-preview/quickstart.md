# Quickstart: validating edition comparison and the change preview

Never use `~/.musaic` or a real library. Everything below runs on generated data in a
temp dir, with catalog answers made for the tests.

## Prerequisites

```bash
(cd frontend && npm ci && npm run build)
cd rust   # all cargo commands from here
```

## Automated

```bash
cargo test -p musaic-resolve compare
cargo test -p musaic-services change_plan
cargo test -p musaic-services --test agent_proposal_plan
cargo test -p musaic-app --test ops_agent --test agent_changes_roundtrip
cargo test -p musaic-app --test ops_editions
cargo test -p musaic-api --test editions_http
cargo test -p musaic-api --test browse_reads_only
cargo test -p musaic-app --test ops_boundary
cargo test -p musaic-api --test thin_handlers --test operations_inventory
(cd ../frontend && npx vitest run src/components/EditionsDialog src/lib/editionPlan.test.ts)
```

Expected: all pass. `editions_http` shows that opening sends no outside request, that a
lookup leaves the stored match and every table as they were, and that a preview changes
no file.

## The real app, on replayed answers

```bash
W="$(mktemp -d)"
export MUSAIC_FIXTURE_DIR="$W"
cargo test -p musaic-api --test editions_fixture -- --ignored --nocapture   # prints the library and replay dirs it wrote under $MUSAIC_FIXTURE_DIR
cargo run -p musaic-api -- --config-dir "$W/config" --verification-memory-secrets \
  --network replay --replay-dir "$W/replay" --net-log "$W/net"
(cd ../frontend && npm run dev)
```

1. Set the music folder to the generated library and scan.
2. Open Night Drive from Review, choose "Compare editions". Expect "Which edition do you
   own?", nothing held, and no new line in
   `$W/net`.
3. Type a hint and press Enter: nothing happens. Press "Look up editions": two editions
   appear, eight and ten tracks; the reissue lists two tracks not on disk.
4. Pick the reissue, then the original: no value from the reissue remains.
5. Open Tides, look up, pick its edition, untick the match: the cover row leaves and a
   line says it needed the match. Tick the match: the cover is back, unticked.
6. Change a tag of the album from the detail view in another window: the preview is
   marked stale; "Refresh" derives it again.
7. Leave with "Skip". Compare the library folder and the database with their copies from
   before step 2: identical.
8. Repeat steps 2 to 5 by keyboard only at 720 × 480 and at 1280 × 860 with enlarged text.

## Not covered here

The packaged desktop window, a screen reader and live catalog answers; see
`scripts/mac-checks/50-spec-013-edition-preview.sh` and the spec's evidence file.
