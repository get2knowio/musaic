# Quickstart: checking the evaluation

From the repository root, after `(cd frontend && npm ci && npm run build)`.

```bash
# the venv and pinned packages of scripts/bench/README.md, activated
python3 scripts/bench/gen_bench_library.py --out "$SCRATCH/library"      # as scripts/bench/README.md
cd rust
cargo run --release -p musaic-store-bench -- prepare --library "$SCRATCH/library" --work "$SCRATCH/work"
cargo run --release -p musaic-store-bench -- run --work "$SCRATCH/work" --store sqlite --runs 15
cargo run --release -p musaic-store-bench -- run --work "$SCRATCH/work" --store redb --runs 15   # or --store both
cargo run --release -p musaic-store-bench -- summary --work "$SCRATCH/work"
python3 ../scripts/bench/store/inventory.py --check ../specs/012-redb-catalog-store/inventory.md
```

Expect: every workload "equal" for both stores; the inventory check reports the same statement
count as the table; `cargo tree -p musaic-app` shows one store; the only tests that fail are
those that fail before this change. Compare `summary.md` with `evidence/summary.md`: the
direction of each difference should hold; on a shared virtual machine about a third of the
medians moved by more than 15% between two series (`evidence/checks.md`, T039). On a full
collection, `run --store both` passes ten minutes: use `--workloads` (see
`scripts/bench/store/README.md`).

`--store redb` works only at the commit that `decision.md` records (the prototype is not merged
unless the recommendation is to move). The inventory check is run at the commit `inventory.md`
names.
