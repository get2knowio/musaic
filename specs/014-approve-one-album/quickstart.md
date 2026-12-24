# Quickstart: checking the album save by hand

Never against `~/.musaic` or a real library. Everything below runs on generated data,
offline.

```bash
(cd frontend && npm ci && npm run build)
cd rust
cargo test -p musaic-services album_save
cargo test -p musaic-app --test ops_album_saves
cargo test -p musaic-api --test album_saves_http
cargo test -p musaic-db v25
```

## The app

```bash
cd rust
cargo run -p musaic-api -- --config-dir "$(mktemp -d)/config" \
  --verification-memory-secrets --network replay --replay-dir <recorded answers>
(cd frontend && npm run dev)
```

Point it at a copy of the synthetic library.

1. **Approve.** Open an album, look up editions, pick one, untick two changes, Approve.
   The approval shows four groups and the sentence about backups. Afterwards only the
   ticked changes are on disk (`metaflac --list`, `ls`), and Activity lists the save.
2. **Stale.** Open a preview; in a terminal replace one track with another file of the
   same name. Approve: refused, "a file changed", nothing written.
3. **Twice.** Send the same `POST …/saves` body twice with `curl`: the second answers with
   the first save and no file's time changes. Change `unticked` under the same key: 409.
4. **Interrupted.** Start the server with the test seam that stops after the first file
   (see `album_save.rs`), approve, start again: the album shows an unfinished save, one
   change confirmed, the rest not saved; the fresh preview offers only the rest.
5. **Manual.** Settings → Manual, restart: previews open unticked; "Fix all" is absent and
   `POST …/quick-fix-all` answers 403.
6. **Keyboard and size.** Repeat 1 with the keyboard only at 720 × 480 and 1280 × 860 with
   text at 200%.

What a container cannot check goes in `scripts/mac-checks/60-spec-014-album-save.sh`.
