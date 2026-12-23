# Implementation Plan: Decide with evidence whether the catalog moves to another store

**Branch**: `012-redb-catalog-store` | **Date**: 2026-12-23 | **Spec**: [spec.md](spec.md)

## Summary

Part 1 only is planned in detail: a store measurement, a query inventory, a prototype that
never ships, and a decision document. Then the work stops for the owner (FR-010). Part 3 is
outlined and gets its own plan after a go-ahead.

## Technical Context

**Language**: Rust 1.99.1 (workspace), Python 3 for the inventory script and the existing
generator. **Stores**: `rusqlite` 0.42.0 bundled (today); redb 5.0.1 (candidate, prototype
only). **Testing**: `cargo test`; the measurement's equality checks. **Platform**: measured
on Linux in the development container. **Constraints**: `unsafe` forbidden in workspace
code; the app is the catalog's only owner; one store ships; generated data only.
**Scale**: 10,000 albums, 34 tables, about 437 statements in `musaic-db` and 71 outside.

## Constitution Check

- Principles I–VI (CLAUDE.md rules 1–7): part 1 changes no operation, event, route or UI.
  The measurement and prototype are dev-only crates the app does not depend on. **Pass.**
- Technical constraint "Storage is the SQLite database, migrated in place with a snapshot
  first": part 1 keeps it. Part 3 would break it and so **must begin with an amendment**,
  by pull request, on the owner's go-ahead. Recorded as open for the owner, not decided.
- `musaic-cli` must link no storage: the new crates are not in its dependency closure;
  `tests/no_db_owner.rs` gains `redb` to its forbidden list in slice 3.
- Development runs never touch `~/.musaic`: the harness refuses such a config directory.

## Slices (each leaves the workspace green)

1. **Inventory.** `scripts/bench/store/inventory.py` lists every SQL statement in non-test
   sources; `specs/…/inventory.md` classifies each; a check compares counts (SC-003).
2. **Measurement on SQLite.** Dev-only crate `musaic-store-bench` (an ordinary workspace member
   with `publish = false`: a crate cannot be left out of the default build and still be gated) with `prepare`, `run`,
   `build`, `summary`; the fixture generator; README under `scripts/bench/store/`; SQLite
   samples and summary in `evidence/`.
3. **Prototype and its measurement.** Dev-only crate `musaic-db-proto` on redb for the
   measured workloads with hand-kept indexes
   (depends on `redb`, `musaic-core`, `serde`, `serde_json`, `thiserror`; never on `musaic-db`); equality checks; redb samples; the
   candidate's facts verified from its source; kill and full-disk trials on the prototype.
4. **Decision.** `decision.md` per its contract; the prototype crate removed from the pull
   request unless the recommendation is to move (research D4); CHANGELOG untouched (nothing
   a collector sees changes); the stop.

## Files

```
scripts/bench/store/inventory.py, README.md       new
rust/crates/musaic-store-bench/                    new, dev-only, publish = false
rust/crates/musaic-db-proto/                       new on the branch; removed before merge unless "move"
rust/crates/musaic-cli/tests/no_db_owner.rs        forbid redb too
specs/012-redb-catalog-store/inventory.md, decision.md, evidence/   new
CLAUDE.md                                          crate map row for musaic-store-bench; Commands note
```

## Part 3 in outline (not planned until the go-ahead)

Amend the constitution; close the boundary first, on SQLite, in its own pull requests (move
the 71 outside statements behind `musaic-db`, remove `rusqlite` from eight crates, give
tests typed helpers); replace the connection-per-operation pattern with one shared handle;
then the new store behind the unchanged API, the one-time move with a migration record,
verification, kept old file, restart and failure paths, backups and key scrub, fixtures and
goldens, three platforms.

## Deferred, as issues at the stop

Only if the recommendation is "stay" and the inventory found work worth doing anyway:
closing the storage boundary on SQLite; a store measurement kept in CI.
