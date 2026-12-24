# Quickstart: checking "Research all" by hand

Never against `~/.musaic` or a real library; generated data, offline.

```bash
(cd frontend && npm ci && npm run build)
cd rust
cargo test -p musaic-services research_classify
cargo test -p musaic-app --test ops_research
cargo test -p musaic-api --test research_http
cargo run -p musaic-cli -- catalog --check
```

In the app. Offline every lookup fails, so a fresh scan previews nothing: the ignored
fixture test `research_fixture` (`musaic-api`) writes a scratch config dir with invented
albums and a recorded lookup of every outcome. From `rust/`:

```bash
export MUSAIC_FIXTURE_DIR="$(mktemp -d)"
cargo test -p musaic-api --test research_fixture -- --ignored --nocapture
cargo run -p musaic-api -- --config-dir "$MUSAIC_FIXTURE_DIR/config" \
  --verification-memory-secrets --network offline
```

Pair an assistant in **Settings, Assistants** (any name, leaving "Read your library" and
"Suggest fixes" allowed). It is held in memory, so it is gone when the server stops.

1. Unfiltered Review → "Research all unresolved albums": counts, exclusions, shared fields,
   assistants. Confirm. Compare the library folder and the catalog tables before and after:
   only request rows differ.
2. Preview, then revoke the pairing in Settings, confirm: refused, nothing queued.
3. Filter, select two rows with the keyboard, use the selected variant: two albums.
4. Activity: the batch; cancel it after one item finished.
5. Repeat 1 at 720 × 480 and 1280 × 860 with text at 200%, keyboard only.
