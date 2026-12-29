# Measuring the store

How long the app's catalog store takes for the things the app does with it, on a
catalog of 10,000 generated albums, with the raw samples kept. It was made to judge
whether the catalog should move to another store
([`specs/012-redb-catalog-store/`](../../../specs/012-redb-catalog-store/)).

Run by hand or by an agent. Nothing here runs in CI, and **no script applies a
threshold to a duration**: rules belong in the document that reads the numbers.

| File | What it is |
| --- | --- |
| `inventory.py` | Every SQL statement of the app, checked against `specs/012-redb-catalog-store/inventory.md` |
| `test_inventory.py` | Its tests: `python3 -m unittest discover -s scripts/bench/store -p "test_*.py"` |
| `rust/crates/musaic-store-bench` | The harness: `prepare`, `run`, `build`, `summary` |

## What is measured, and what is not

Eight workloads, each a set of calls the app makes (`musaic-db`): `open`,
`snapshot_save` (the scan's save, with 100 albums newly Missing), `review_read`,
`findings_list`, `work_change` (one claim with its audit, outbox and event),
`events_read` (all retained event rows, in pages of 100), `events_trim` and
`startup_copy`. Peak memory per workload, the catalog's size as built and compacted,
and release build times and stripped sizes.

Not measured: the app's own code around the store, the UI, the scan itself, a second
process or connection writing at the same time, other operating systems, and any
real collection. The generated albums have one track each, so the generator adds 12
fingerprint rows and 2 tags an album. The other numbers (12,000 open findings, 3,000
research requests, 20,000 event rows, 100 Missing albums) are chosen, not observed.

`startup_copy` is **not start-up time**: the app copies the catalog only before a
schema step, and the harness makes a throwaway copy say it is one step behind.

## Procedure

From a clean checkout, with the Python environment and collection of
[`../README.md`](../README.md). `$SCRATCH` is a folder under the temp directory (on a
real disk, not tmpfs) or one inside a folder named `work`; the harness refuses any
other, and always `~/.musaic`.

```bash
(cd frontend && npm ci && npm run build)          # the workspace needs frontend/dist
work/bench/venv/bin/python scripts/bench/gen_bench_library.py --out "$SCRATCH/library"
cd rust
export CARGO_TARGET_DIR="$SCRATCH/target"
cargo build --release -p musaic-store-bench
bench="$CARGO_TARGET_DIR/release/musaic-store-bench"
"$bench" prepare --library "$SCRATCH/library" --work "$SCRATCH/work"
"$bench" run --work "$SCRATCH/work" --store sqlite --runs 15
"$bench" build --work "$SCRATCH/work"             # three builds of each target
"$bench" summary --work "$SCRATCH/work"           # writes $SCRATCH/work/summary.md
```

**Run nothing else while samples are taken.** `run` appends to `samples.jsonl`, so
start from a fresh `prepare` for a new series. Every workload first has to give the
reference answer; one that differs is reported, gets no sample and makes `run` fail.
`--workloads open,review_read`
takes a part of a series, so that each call stays short.
Each workload and store then runs in a child process of its own: 3 warm-ups and
`--runs` samples, warm and (on Linux) cold, where the catalog's cached pages are
dropped with `dd iflag=nocache` before each sample. SQLite's reads and `work_change`
are taken both with a connection opened inside the time (`per_op`, as the app does)
and with one already open.

### The redb prototype and the recovery test

SQLite was once measured beside a redb prototype, and the catalog stayed on SQLite
(`specs/012-redb-catalog-store/decision.md`). The prototype is not in this tree. Two things
work only at the commit that holds it:

- `run --store redb`, `--store both` and `--store redb-quick-repair`. Here they stop with a
  message naming the commit.
- Recovery after a killed writer, on both stores, by an ignored test on the same prepared
  folder, which appends to `samples.jsonl`:

  ```bash
  MUSAIC_STORE_BENCH_WORK="$SCRATCH/work" cargo test --release -p musaic-store-bench \
      --test recovery -- --ignored
  ```

**The prototype's commit**: `c2ef25b1a6fed8dc558aea45d0fa6ca79c92d987`. Fetch it by its id:

```bash
git fetch origin c2ef25b1a6fed8dc558aea45d0fa6ca79c92d987 && git checkout c2ef25b1a6fed8dc558aea45d0fa6ca79c92d987
```

If the server does not serve it by id (its branch is gone), fetch the pull request's ref
first:

```bash
git fetch origin pull/439/head && git checkout c2ef25b1a6fed8dc558aea45d0fa6ca79c92d987
```

Run the procedure above from that checkout, with a fresh `prepare`.

`build --only TARGET:STORE` makes one target (`store-crate`, `minimal-binary`, `app`),
so that each call stays short. It builds into `$SCRATCH/work/build-target` and removes
it afterwards.

The inventory check holds at the commit the inventory names:

```bash
python3 scripts/bench/store/inventory.py --check specs/012-redb-catalog-store/inventory.md
```

### The check sweep with nothing to do

Every wake of the background check sweep that finds nothing to rerun still reads the whole
catalog. An ignored test times such a pass on the same prepared folder, on a copy in which
every check has just finished. It prints its numbers and appends nothing:

```bash
MUSAIC_STORE_BENCH_WORK="$SCRATCH/work" cargo test --release -p musaic-store-bench \
    --test sweep_idle_pass -- --ignored --nocapture
```

As observed on 4 cores, release build, 25 runs after 3 warm-ups: a pass takes 144 ms
(median; 150 to 212 ms at worst over three series), nearly all of it processor time.
Computing the digests of the albums is about 105 ms of it, most of that reading the 120,000
fingerprint rows and hashing them; comparing them with what each check recorded is about
25 ms, and removing orphaned rows about 12 ms. Before the digests were computed without a
key per album and check, a pass took 280 to 310 ms on the same machine. It takes no work guard; a restore waits for the
connection it has open. The generated albums have one track each, so a real collection's
rows are larger. That is why the sweep is not woken by changes no check reads, such as an
assistant's progress reports.

## Time and disk

As observed on 4 cores (2.1 GHz): the collection takes under a minute and 306 MB, `prepare`
under a minute and 1.1 GB, a full `run --store sqlite` about 5 minutes (at the prototype's commit,
`--store both` about 20; the start-up copy is most of it), and `build` about 25 minutes. Allow 15 GB of free disk
for the builds and the copies.

## Cleaning up

```bash
rm -rf "$SCRATCH"
```
