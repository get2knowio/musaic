# Checks

## T001: gate

- Pull request #438 (spec 011) is on `origin/main` (`0f5b4ba`), and `main` is already merged into
  `012-redb-catalog-store`. Base commit of everything here: `06e8267`.
- So `review_read` is `musaic_db::review::begin` + `review::read` (N3, second branch), not the
  separate reads the note lists for the older code.
- File and line references of N3 to N6 re-checked at `06e8267`. Unchanged: `delegated_work.rs:122`,
  `:209`, `:786`; `albums.rs:184`, `:205`; `scan.rs:1489`; `runner.rs:454`;
  `agent/events.rs:192`, `:310`; `delegation_events.rs:77`, `:93`, `:120`, `:167`;
  `startup.rs:330`; `backup.rs:267`; `musaic-scan/src/scan.rs:266`; `verification.rs:95`.
  Off by a few lines: `Db::open_or_create` starts at `lib.rs:275` (not 270), `open_connection` at
  `lib.rs:128`, `list_findings` at `findings.rs:434` (423 is its filter), `open_counts` at `:464`.
  New: `review::begin` `review.rs:68`, `review::read` `review.rs:78`. The references in research.md
  are to the older `c362a9a` and are left as that survey's.

## T004: rules fixed before the first sample

Section 1 of `decision.md` was written at 2026-12-23T19:35:09Z, before any measurement. SHA-256
of the file when it held only that section:
`22ed902f2cb57c3cf5ee4e32dd2caa8f398aee2e8521c5a9136f7772b1b29f9f`. It could not be committed
by the run that wrote it, so no commit older than the samples exists; the hash and the
timestamps in `samples.jsonl` are what shows the order.

## T010: inventory counts

```
$ python3 scripts/bench/store/inventory.py --check specs/012-redb-catalog-store/inventory.md
519 statements in the sources, 519 rows in the table
```

(at `06e8267`, no Rust source changed). Second way: `grep -rnE '\b(SELECT|INSERT|UPDATE|DELETE) '`
over `rust/crates/*/src`, then 28 lines drawn at random (seed 12). 26 are SQL statements and each
has a row (at its line, or at the line its literal starts). The other two are not statements in
scope: an HTTP route name in `musaic-api/src/lib.rs:376` and a `#[cfg(test)]` helper at
`musaic-db/src/migrate.rs:540`.

## T026: slice 2 gate

`cargo fmt --all --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings`
clean. `cargo test --workspace --locked --no-fail-fast -- --skip unwritable_config_dir_exits_1`:
2011 passed, 17 failed, 7 ignored. The 17 are the known tests that need a file root cannot
write (this machine runs as root; on `main` the suite is 1996 passed, 17 failed, 7 ignored,
and the skipped test hangs there too). The new crate and the test beside `no_db_owner` add 15
tests; the crate's own run in about 6 s once built.

## T025: repeatability of the SQLite series (SC-002)

Two series of 15 runs, each after a fresh `prepare` (same content digest
`75f7dbc5953d37a8`). Medians of the second within 15% of the first: 17 of 24 rows. Not
within: `open` cold, `review_read` cold (open connection), `findings_list` warm (open
connection), `snapshot_save` warm, and all four `work_change` rows (-27% to -47%). Those
series are commits of a few milliseconds that wait for the disk of a shared virtual machine.

## T025: the order of the SQLite build rows

The two SQLite series are `samples-t025.jsonl` (with `summary-t025.md`) and
`samples-t025-repeat.jsonl`. They were taken before the prototype existed. The SQLite build rows
were taken later, with the candidate's, in `builds.jsonl`. `--count 200` was tried first and the
README needed one addition (`--workloads`, so that a call stays short).

## T037: recovery after a killed writer

`tests/recovery.rs` (ignored; run once, 15 kills per store and cache state, the stores taking
turns). Its rows are in `samples.jsonl` under `recovery_open`, with `cache_setting` `default` or
`quick_repair`; medians are in `summary.md`. The writer made three claims before the kill. What
quick repair adds to a claim is the `work_change` row with `cache_setting` `quick_repair`, taken
in a run of its own (not alternating with the others).

## T038 and T039: two series with both stores

`samples.jsonl` and `samples-repeat.jsonl`: one set of sources (the `commit` field is the same in
every line: `06e8267` plus a digest of the two new crates' sources, since nothing was committed),
the same prepared catalog (content digest `75f7dbc5953d37a8`), the stores alternating per
workload, redb with its default cache and with 64 MiB. Every workload reported equal before it
was timed. Deviations: a series was taken in several calls (`--workloads`); the first call for
`snapshot_save,startup_copy` hit the ten-minute limit, and all `startup_copy` lines were
discarded and taken again in one call.

The sources changed after these series, so a digest taken now differs from the one in the
samples. In a review, the harness was changed to give the start-up copy's own redb handle the
measured cache setting (before, the 64 MiB and quick-repair settings reached only the handle on
the catalog), to record failures per store and setting as each happens, to clear them at
`prepare`, and to refuse `build` in a folder it did not make. Nothing timed at redb's default setting or on SQLite changed.
The 64 MiB rows of `startup_copy`, time and memory, are from before that change.

Repeatability (SC-002), medians of the second series against the first, recovery rows left
out: 39 of 58 within 15%, 19 not:

| workload | rows outside 15% |
|---|---|
| `open` | redb cold default, redb warm default and 64 MiB, SQLite warm |
| `review_read` | redb warm default and 64 MiB; SQLite cold (both connections) and warm (open) |
| `findings_list` | redb cold and warm default; SQLite cold and warm (`per_op`) |
| `work_change` | redb cold default and quick repair, warm 64 MiB and quick repair; SQLite cold (both connections) |

`snapshot_save`, `events_read`, `events_trim` and `startup_copy` came back within 15% in every
row. The rows outside are mostly of a few milliseconds or less, or cold reads, on a shared
virtual machine. In the decision they are read as: the direction (slower or better) held in both
series except where the table of section 7 says otherwise; the size of the difference is not
reproducible.

## Prepared statements and missing indexes (review, outside the series)

On a freshly prepared catalog of the same 10,000 albums, by throwaway programs that are not kept.
Medians of 9, warm, SQLite 3.54.1 through `rusqlite` 0.42.0 in a release build, the save with
`synchronous = FULL`:

| statements | prepared for each row, as `musaic-db` does | reused (`prepare_cached`) |
|---|---|---|
| the save's `EXISTS` and upsert, 10,000 albums, one transaction | 521 ms | 66 ms |
| `SELECT * FROM delegated_work WHERE id = ?1`, 10,000 times | 134 ms | 26 ms |

The first is the statements of `save_snapshot`, not the function: it leaves out the presence pass
and marks nobody Missing. `prepare_cached` occurs nowhere in `musaic-db/src`.

SQLite indexes with no counterpart in the prototype: `idx_track_fingerprints_recording`,
`idx_track_fingerprints_inputs`, `idx_track_tags_tag`, `idx_findings_album`,
`delegated_work_groups`, `delegated_work_batch`, `delegation_events_epoch`. After `VACUUM` the
catalog was 544.5 MB with them and 526.9 MB without. The other way round, `ix_open_by_seen` has no
SQLite counterpart: with such an index the default findings list took 14 ms instead of 25 (measured
from Python's `sqlite3`, SQLite 3.55.0).

## T040: the work of keeping by hand

The prototype keeps 12 index tables by code, 3 of them unique constraints (album path, finding
key, unresolved request). It does **not** keep: the 38 `CHECK`s, 18 `REFERENCES` (6 with
`ON DELETE CASCADE`), `json_valid`, or the size caps. SQLite's catalog has 34 tables, 24 named
indexes and 30 automatic ones.

Lines (function bodies, counted by brace matching; rough, and the two sides do not do exactly
the same, see below):

| workload | `musaic-db` (and `startup.rs`) | prototype |
|---|---|---|
| `snapshot_save` | 198 | 129 |
| `review_read` | 95 | 120 |
| `findings_list` | 28 | 27 |
| `work_change` | 225 | 187 |
| `events_read` | 65 | 48 |
| `events_trim` | 25 | 31 |
| `startup_copy` | 104 | 22 |

Beside these the prototype needed 320 lines of store plumbing (`lib.rs`: keys, records, index
upkeep, rebuild check) and 431 lines of table declarations and encoding (`tables.rs`); 1,722
lines of source in all, against 10,158 lines in `musaic-db/src`.

Left out: adoptions in the scan's save; lease expiry of other requests; the copy's retention,
naming and second compaction (so `startup_copy` does less than the SQLite call); every write path
of `musaic-db` but the few the tests need; 12 of the 34 tables; migration; backup and restore;
merge, rename, epoch rotation.

**Estimate** for all 34 tables, not measured: `musaic-db` has 456 statements by the inventory,
and the measured workloads exercise a few dozen. Each further query needs code, each further
filter or order an index kept by hand. The prototype's 1,700 lines do not scale linearly, but a
replacement of `musaic-db` should be expected to be at least as large as `musaic-db` is now
(about 10,000 lines), plus a one-time migration.

## T041: builds

`builds.jsonl`: three clean and incremental release builds of each target, `-j 4`, each in an
empty target directory under the scratch folder, which the harness removes afterwards. Table and
estimate in `summary.md`. The estimate's arithmetic: clean 271.0 - 53.7 + 16.3 = 233.6 s;
incremental 71.5 - 5.8 + 4.9 = 70.6 s; binary 32,835,240 - 2,598,824 + 1,428,368 = 31,664,784
bytes. Cargo builds crates in parallel, so subtracting a small program's whole build time from the
app's overstates what leaving SQLite out would save: the time estimate is a bound, not a forecast.
The dependency counts come from `cargo tree -e normal`, not `cargo metadata`.

## T046: the decision against the specification

| item | result |
|---|---|
| FR-001 rules before measuring | section 1, unchanged since it was written (compared byte for byte with the copy taken then); not committed before the first sample (T004) |
| FR-002 same machine, same collection, every workload | met; section 2 |
| FR-003 times, size, memory, build, runs, median, spread, raw samples | met; app on redb is an estimate |
| FR-004 every kind of question | `inventory.md`, section 3 |
| FR-005 guarantees | section 4 |
| FR-006 lost and gained with evidence | section 5 |
| FR-007 the candidate | section 6, `candidate.md`; open issues not verified |
| FR-008 repeatable procedure, generated data, no network | `scripts/bench/store/README.md`; followed with `--count 200` on a copy of the working tree (a clean checkout does not exist before a commit). One fault found and fixed: `cargo run` needed `default-run` |
| FR-009 prototype behind the boundary, not on the main line | separate crates nothing the app links depends on; removal is the parent's step (T048) |
| FR-024 the unverified reported | section 8 |
| SC-001 a number or a reason for every measure | met |
| SC-002 within 15% | **not met** for 19 of 58 medians (T039); said in the decision |
| SC-003 inventory and count agree | 519 = 519 |
| SC-004 the recommendation follows the rules | section 7 |

## T049: the app is unchanged

`git diff origin/main --stat -- rust frontend docs` (tracked files): `rust/Cargo.lock` and
`rust/crates/musaic-cli/tests/no_db_owner.rs`; untracked: the two new crates.
`cargo tree -e normal`: `musaic-app` and `musaic-desktop` have `rusqlite` and no `redb`;
`musaic-cli` has neither. `CHANGELOG.md` is untouched. `Cargo.lock` gains three packages:
`redb` and the two new members. `scripts/desktop_notices.py` asks `cargo about` for the desktop
crate's dependencies only, so `redb` is not in the notices; the script itself was not run
(`cargo-about` is not installed here).

## Final gate

On the tree without the prototype (commit `3236f25`), Linux, running as root, 2026-12-23:

- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean.
- `cargo run -p musaic-cli --locked -- catalog --check`: passes.
- `python3 -m unittest discover -s scripts/bench/store -p "test_*.py"`: 6 pass.
- `cargo test --workspace --locked` with `unwritable_config_dir_exits_1` skipped (it hangs as root): 2017 passed, 17 failed, 7 ignored. The 17 are the tests that need a file the process cannot write, which root can always write; the same 17 fail on `main` in this container, and none is in a crate this change touches.
- The frontend is untouched; its checks are left to CI.
- macOS and Windows: CI on the pull request (#439).

## Follow-up issues

Filed after the owner answered "stay": #440 (reuse prepared statements), #441 (connection per operation), #442 (ordered index for open findings), #443 (SQL outside `musaic-db`), #444 (a store measurement in CI).
