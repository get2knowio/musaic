# Quickstart: checking the evaluation

From the repository root, after `(cd frontend && npm ci && npm run build)`.

```bash
python3 scripts/bench/gen_bench_library.py --out "$SCRATCH/library"      # as scripts/bench/README.md
cd rust
cargo run --release -p musaic-store-bench -- prepare --library "$SCRATCH/library" --work "$SCRATCH/work"
cargo run --release -p musaic-store-bench -- run --work "$SCRATCH/work" --store sqlite --runs 15
cargo run --release -p musaic-store-bench -- run --work "$SCRATCH/work" --store redb --runs 15
cargo run --release -p musaic-store-bench -- summary --work "$SCRATCH/work"
python3 ../scripts/bench/store/inventory.py --check ../specs/012-redb-catalog-store/inventory.md
```

Expect: every workload "equal" for both stores; `summary.md` medians within 15% of
`evidence/summary.md`; the inventory check reports the same statement count as the table;
`cargo tree -p musaic-app` shows one store; the whole test suite is unchanged.
