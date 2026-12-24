# Quickstart: checking the evaluation

From the repository root, after `(cd frontend && npm ci && npm run build)`.

```bash
# the venv and pinned packages of scripts/bench/README.md, activated
python3 scripts/bench/gen_bench_library.py --out "$SCRATCH/library"      # as scripts/bench/README.md
cd rust
cargo run --release -p musaic-store-bench -- prepare --library "$SCRATCH/library" --work "$SCRATCH/work"
cargo run --release -p musaic-store-bench -- run --work "$SCRATCH/work" --store sqlite --runs 15
cargo run --release -p musaic-store-bench -- summary --work "$SCRATCH/work"
python3 ../scripts/bench/store/inventory.py --check ../specs/012-redb-catalog-store/inventory.md
```

Expect: every workload "equal"; the inventory check reports the same statement
count as the table; `cargo tree -p musaic-app` shows one store; the only tests that fail are
those that fail before this change. Compare the SQLite rows of `summary.md` with those of
`evidence/summary.md`; on a shared virtual machine about a third of the medians moved by more
than 15% between two series (`evidence/checks.md`, T039). On a full collection a run may pass
ten minutes: use `--workloads` (see `scripts/bench/store/README.md`).

The redb half of the evaluation (`--store redb` or `both`, and equal answers for both stores)
works only at commit `c2ef25b1a6fed8dc558aea45d0fa6ca79c92d987`, which holds the prototype
(`scripts/bench/store/README.md` says how to fetch it). The inventory check is run at the
commit `inventory.md` names.
