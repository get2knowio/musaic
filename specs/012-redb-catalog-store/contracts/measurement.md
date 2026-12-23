# Contract: the store measurement

`scripts/bench/store/` (README there). Generated data, isolated config directory, no
network; refuses a config directory outside the system temp directory or a `work` folder.

1. `prepare`: generate the 10,000-album collection (the existing generator), scan it with
   the app's scan into a fresh catalog, add findings and research requests in every state
   through `musaic-db`, write the catalog's digest.
2. `run --store sqlite|redb --runs N` (`redb` only at the prototype's commit, `c2ef25b`): for each workload, check equality of results, then
   time it; append to `samples.jsonl`.
3. `build`: time clean and incremental release builds and record binary sizes.
4. `summary`: write `summary.md` with the summary and build rows.

Guarantees (of the evaluation, at that commit): both stores are measured by the same harness binary, one child process per workload and store, on
the same catalog content; a
workload whose results differ is reported as failed, not timed; raw samples are kept in
`specs/012-redb-catalog-store/evidence/`; nothing writes outside the scratch directory and
the evidence folder.
