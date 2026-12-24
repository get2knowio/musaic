# redb 5.0.1, as read from its source

Read in the crate as `cargo fetch` unpacked it (`redb-5.0.1/`, paths below are inside it).
"Tried" means a test or a run here; "claimed" means only the project's own words.

## Handles, readers and writers

- The default mode is `ConcurrencyMode::ExclusiveWriter`: a writer locks the whole file, and
  another open gets `DatabaseAlreadyOpen` (`src/db.rs:2307-2317`). `SingleWriter` (one writing
  process, readers in others) and `MultiWriter` (several writing processes, one write
  transaction at a time) exist (`src/db.rs:2318-2323`). Only the default was measured.
- One write transaction at a time; `begin_write` blocks until the other ends
  (`src/db.rs:1950-1957`). Read transactions capture a snapshot and run beside the writer
  (`src/db.rs:606-612`).

## Durability and crash recovery

- `Durability::None` and `Durability::Immediate`; with the latter a commit is persistent once
  `commit` returns (`src/transactions.rs:378-385`). The prototype uses `Immediate` only.
- After an unclean shutdown the next open repairs: a full repair walks the whole database to
  verify checksums and rebuild the allocator state, "very slow if the database is large"
  (`src/transactions.rs:1478-1484`, `docs/design.md:458-470`). With `set_quick_repair(true)` each
  commit saves that state and uses a two-phase commit: slower commits, near-instant recovery
  (`src/transactions.rs:1485-1501`). Tried with a killed process; a power cut was only imitated.

## Damaged files and I/O errors

- A plain open trusts the file: if it was corrupted outside redb, the open and later reads "may
  panic" (`src/db.rs:690-693`, `878-881`). `set_check_integrity_on_open` reports `Corrupted`
  instead (`src/db.rs:2441`), and `check_integrity` checks on demand, "quite slow"
  (`src/db.rs:1018-1035`). Not tried, on either store.
- After a failed write or sync the handle answers `PreviousIo` until the database is closed and
  opened again (`src/tree_store/page_store/cached_file.rs:260-268`, `src/error.rs:243-250`).
  Tried.

## Format and versions

- File format version 3 (`src/tree_store/page_store/page_manager.rs:60-70`); versions above it are
  refused and 1 and 2 are not read (`src/tree_store/page_store/header.rs:551-558`).
- Major versions (`CHANGELOG.md`): 2.0.0 (2024-03) a new, incompatible file format; 3.0.0
  (2025-08) dropped file format v2, with `Database::upgrade()` in 2.6 as the path; 4.0.0
  (2026-04) removed the `Legacy` type, so tables using it must be migrated with 3.x first; 5.0.0
  (2026-11) changed the encoding of `Option<&str>`, `Option<String>`, `Option<bool>` and
  `Option<char>` (old tables fail to open, a custom type built on them "will silently misread"),
  and changed many APIs and the file locking. The prototype stores byte keys and byte values,
  which none of these encodings touch.
- README claim (not verified): "The file format is stable, and a reasonable effort will be made
  to provide an upgrade path" (`README.md:39`).

## `unsafe`, dependencies, licence, toolchain

- The crate does not forbid `unsafe`. It is used in `src/sync.rs` (its own locks, for builds
  without `std`), `src/transactions.rs` and `src/tree_store/multimap_btree.rs` (slice casts),
  `src/tree_store/page_store/file_backend/optimized.rs` (positioned reads and writes) and
  `file_backend/range_lock.rs` (file locks through the system's calls), and
  `src/tree_store/page_store/xxh3.rs` (checksums with vector instructions). The workspace's
  `unsafe_code = "forbid"` covers this repository's code, not dependencies; SQLite, which the app
  uses today, is C.
- Dependencies with default features: `libc` on Linux, Apple and WASI; none on Windows
  (`Cargo.toml:159-163`; `log` and `uuid` are optional, `Cargo.toml:137-143`).
- Licence `MIT OR Apache-2.0` (`Cargo.toml:44`). Minimum Rust 1.90 (`Cargo.toml:14`); the
  workspace pins 1.99.1.

## Maintenance (looked up 2026-12-23)

- Releases from 2024-12-23 to 2026-12-23 in `CHANGELOG.md`: 24, including three major ones
  (3.0.0, 4.0.0, 5.0.0); the latest is 5.0.1 (2026-12-02).
- From a clone of `github.com/cberner/redb` (commits dated to 2026-12-19): 777 commits in those
  24 months by 28 author addresses, 694 of them by one; 54 addresses over the whole history.
  The same person may have more than one address.
- Open issues: **not verified**. The GitHub API for that repository is not reachable from this
  session.
