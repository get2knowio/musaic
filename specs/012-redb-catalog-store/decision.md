# Decision: does the catalog move to another store?

## 1. Rules

Fixed before the first sample (FR-001).

The clarification of the specification (session 2026-12-23), quoted:

> Stated before measuring. The other store is recommended only if it loses nothing a
> collector relies on, is no slower than SQLite by more than 10% on any measured workload,
> is better by at least 20% on start-up or on the scan's save or on build time and binary
> size together, and the work to keep its indexes by hand is judged smaller than what it
> saves. Otherwise the recommendation is to stay.

Their reading:

- *difference*: a difference counts only if the p10–p90 ranges of the two stores do not
  overlap; "slower" is then a median above 1.10 times SQLite's, "better" a median at or
  below 0.80 times it. Each cache state is judged by itself;
- *start-up* is the cold `open` workload; *the scan's save* is `snapshot_save`;
- *build time and binary size together* means both, for the app, by the estimate for the
  app on the candidate (the app, less SQLite's share, plus the candidate's share); if the
  measured shares cannot carry 20%, that branch is not met;
- *configuration*: redb's defaults decide; other cache sizes and quick repair are reported
  beside them;
- *loses nothing a collector relies on* is answered per guarantee of FR-005 and per item of
  FR-006;
- *the work is smaller than what it saves* is a judgement: list the counts it rests on, and
  say that the owner may judge otherwise.

## 2. Measurements

**Machine**: one Linux cloud container (virtual machine), 4 cores of an Intel Xeon at 2.10 GHz,
16 GB, ext4, kernel 6.18; Rust 1.99.1; `rusqlite` 0.42.0 with its bundled SQLite 3.54.1; redb
5.0.1 (`evidence/environment.json`). **Date**: 2026-12-23. **Sources**: `06e8267` plus the two new
crates, uncommitted when measured (the `commit` field of every sample carries a digest of them).
**Catalog**: 10,000 generated albums, one scan, then 100 marked Missing, 12,000 open, 2,000
ignored and 5,000 resolved findings, 3,000 research requests, 20,000 event rows (half older than
seven days), 120,000 fingerprints and 20,000 tags. 15 runs after 3 warm-ups. *Cold* means the
file's cached pages were dropped before the sample (Linux only). Durability: SQLite WAL with
`synchronous = FULL`, redb `Immediate`. Raw samples: `evidence/samples.jsonl`, repeated in
`evidence/samples-repeat.jsonl`.

**The series did not repeat well enough: SC-002 is not met.** Of the 58 medians measured twice,
19 moved by more than 15% (`evidence/checks.md`, T039): rows of `open`, `review_read`,
`findings_list` and `work_change`, for both stores. Every row of `snapshot_save`, `events_read`,
`events_trim` and `startup_copy` came back within 15%. For the first four, read the direction of a
difference where both series show it, never its size.

Medians in milliseconds (10th to 90th percentile), first series. SQLite is given as the app uses
it: a connection opened for each read and claim (`per_op`); a scan's save and a trim on an open
connection. redb uses its default cache and, but for `open` and the copy, a handle already open
(it locks the file, so the app would hold one). "Repeat" is the second series' ratio.

| workload | cache | SQLite | redb | redb / SQLite | repeat |
|---|---|---|---|---|---|
| `open` | cold | 2.28 (1.82-2.67) | 1.32 (0.98-2.50) | 0.58, ranges overlap | 0.34 |
| `open` | warm | 0.87 (0.81-1.01) | 0.17 (0.12-0.28) | 0.20 | 0.22 |
| `snapshot_save` | cold | 493 (424-513) | 315 (301-334) | 0.64 | 0.62 |
| `snapshot_save` | warm | 480 (463-502) | 172 (155-191) | 0.36 | 0.36 |
| `review_read` | cold | 128 (106-156) | 213 (189-265) | **1.67** | **2.16** |
| `review_read` | warm | 40.1 (38.7-45.4) | 35.4 (32.0-39.6) | 0.88, ranges overlap | 0.78 |
| `findings_list` | cold | 38.9 (35.3-40.8) | 67.5 (63.2-77.9) | **1.74** | **1.52** |
| `findings_list` | warm | 26.6 (25.3-27.7) | 9.6 (8.5-13.7) | 0.36 | 0.40 |
| `work_change` | cold | 29.0 (24.1-33.2) | 3.3 (2.9-4.4) | 0.11 | 0.12 |
| `work_change` | warm | 3.32 (3.00-3.47) | 1.05 (0.82-1.27) | 0.31 | 0.36 |
| `events_read` | cold | 396 (378-403) | 44.6 (43.9-46.2) | 0.11 | 0.11 |
| `events_read` | warm | 346 (270-354) | 22.5 (22.4-24.6) | 0.07 | 0.07 |
| `events_trim` | cold | 54.1 (46.3-57.0) | 70.5 (67.9-72.0) | **1.30** | **1.27** |
| `events_trim` | warm | 13.9 (13.5-15.1) | 60.3 (58.4-61.6) | **4.35** | **4.22** |
| `startup_copy` | cold | 3660 (3554-3841) | 4295 (4136-4438) | **1.17** | **1.27** |
| `startup_copy` | warm | 3370 (3251-3413) | 2346 (2272-2420) | 0.70 | 0.75 |

With SQLite's connection **already open** the picture is the same but for two rows: `review_read`
cold 1.72 and warm 1.08 (overlap), `findings_list` cold 2.00 and warm 0.42, `work_change` cold
0.17 and warm **1.03 (no difference)**. So most of redb's gain on a warm claim is the cost of
SQLite's opening a connection per operation. redb with a 64 MiB cache differs little
(`evidence/summary.md` has every row).

Recovery: the first open after a writer was killed (15 kills, `recovery_open`):

| store | warm | cold |
|---|---|---|
| SQLite | 1.3 ms | 3.1 ms |
| redb, default | **373 ms** | **2,031 ms** |
| redb, quick repair | 0.8 ms | 1.6 ms |

With quick repair a claim took 1.57 ms warm (1.05 without) and 2.81 ms cold (3.33), taken in a
run of its own; in the second series the warm difference was 1.18 against 1.07, so what quick
repair adds to a claim is within the noise here. The recovery rows were taken once, not repeated.

File size and memory:

| | SQLite | redb |
|---|---|---|
| file as built | 549.0 MB | 570.4 MB |
| after `VACUUM` / `compact(Maximum)` | 544.5 MB | 535.6 MB |
| peak RSS, `open` / `findings_list` / `review_read` | 7 / 18 / 24 MB | 7 / 15 / 52 MB |
| peak RSS, `snapshot_save` / `events_read` | 82 / 69 MB | 81 / 55 MB |
| peak RSS, `startup_copy` | 14 MB | **1,143 MB** (default cache), 652 MB (64 MiB for the catalog, the default for the copy) |

The file sizes are not like for like: SQLite's file holds indexes the prototype has none of (see
below). Without those, SQLite's compacted file is about 527 MB, below redb's 536.

Release builds (`-j 4`, three each):

| target | store | clean | incremental | stripped binary | dependencies |
|---|---|---|---|---|---|
| store crate | SQLite | 54.7 s | 5.5 s | - | 41 |
| store crate | redb | 15.7 s | 4.8 s | - | 26 |
| minimal program | SQLite | 53.7 s | 5.8 s | 2.60 MB | 42 |
| minimal program | redb | 16.3 s | 4.9 s | 1.43 MB | 26 |
| app | SQLite | 271.0 s | 71.5 s | 32.84 MB | 406 |
| app | redb, **estimate** | 233.6 s | 70.6 s | 31.66 MB | - |

### What the numbers do not show

- SQLite's `per_op` rows include opening a connection; redb's include no opening.
- **The prototype keeps fewer indexes than SQLite does**, which favours redb in file size, the copy,
  the claim and the trim. It has no counterpart of the indexes on fingerprints (two, over 120,000
  rows), on tags by name, on findings by album, on requests by group and by batch, and on events by
  epoch. redb's trim is slower although it keeps two index entries per row to SQLite's three.
- **It also has an index SQLite lacks**: open findings in the order the list wants, where SQLite
  sorts. Part of redb's gain on the warm findings list is that index.
- **Much of redb's gain on the scan's save may not be redb's.** `musaic-db` prepares its statement
  again for every row and never reuses one. In a check outside the series (`evidence/checks.md`,
  "Prepared statements"), the save's two statements on 10,000 albums took 66 ms when reused and
  521 ms when not; redb's warm save took 172 ms. The per-row lookup of the event history does the same.
- The store-crate and minimal-program builds compare a prototype of 1,722 lines with `musaic-db`'s
  10,158, so they understate the build time and size of a whole store on redb.
- `startup_copy` is **not start-up**: the app copies only before a schema step, on a copy made to
  say it is one version behind. The prototype's copy does less than the SQLite call (no second
  compaction, no retention), so its figure favours redb.
- The 64 MiB rows of `startup_copy` limit only the handle on the catalog: the copy's own handle
  kept redb's 1 GiB default, so 652 MB is not what the copy needs with small caches. The harness
  now gives both handles the setting; that was not measured again. The rules use the defaults.
- `events_read` reads all retained history (10,000 rows); a real poll reads at most a page or a
  few, so the absolute time overstates what a user meets.
- The prototype is a first design: rows as whole records found through index-then-row lookups.
  Some of redb's slower rows (cold reads, the trim with two index entries per row) may come from
  that design rather than from redb. It was not tuned after the numbers were seen.
- The generated albums have one track each; a real catalog's shape differs.
- Recovery and copy times grow with the file; only one size was measured.

## 3. Inventory

`inventory.md` lists every statement at `06e8267` with its class; `scripts/bench/store/inventory.py
--check` agrees with it at that commit: **519 statements**.

| crate | point | range | index | join | aggregate | json | hard | all |
|---|---|---|---|---|---|---|---|---|
| `musaic-db` | 221 | 47 | 124 | 14 | 23 | 2 | 25 | 456 |
| `musaic-checks` | 5 | 3 | 7 | 2 | 0 | 1 | 1 | 19 |
| `musaic-services` | 9 | 2 | 6 | 0 | 1 | 0 | 3 | 21 |
| `musaic-secrets` | 12 | 0 | 0 | 0 | 1 | 0 | 4 | 17 |
| `musaic-fsops` | 4 | 1 | 1 | 0 | 0 | 0 | 0 | 6 |
| all | 251 | 53 | 138 | 16 | 25 | 3 | 33 | 519 |

The hard cases (sketched in `inventory.md`, H1 to H17): anti-joins and grouped subqueries (H1, H2,
H8), derived group status and ranked request lists in SQL (H3, H5), reads and rewrites inside
stored JSON (H4, H9), re-keying and deleting an album with its child rows, where a forgotten child
table orphans rows silently (H10, H11), insert order by `rowid` (H12), SQLite's date functions
(H13), a case-insensitive key (H14), the copy (H15), removing a secret from the file (H16) and
`integrity_check` (H17).

## 4. Guarantees

"Holds" = redb's write or read transaction gives it. "Holds in code we would write" = a
transaction gives atomicity, but a constraint SQLite enforces becomes code. "Tried" names what a
test here showed; the rest was not built.

| id | guarantee | on redb | tried |
|---|---|---|---|
| G1 | a scan's save is all or none | holds in code we would write (unique path, library reference) | save killed half way; full disk |
| G2 | a merge moves everything, then deletes | holds in code we would write (cascades, refusal list) | no |
| G3 | a rename or adoption re-keys together | holds in code we would write (H10) | no |
| G4 | a change, its audit, outbox and event together | holds | kill, full disk, lost unsynced writes |
| G5 | one holder; the same key, the same answer | holds in code we would write (writers are serial) | the claim and its replay; expiry of another's lease is not built |
| G6 | a decision checks revision and epoch in the write | holds in code we would write | stale revision, other epoch, expired lease refused |
| G7 | one unresolved request per album, kind, digest | holds in code we would write (hand-kept unique index) | yes |
| G8 | removal checks research and deletes together | holds | no |
| G9 | reads agree from one snapshot | holds | no concurrent writer was tried |
| G10 | finding upsert and carried ignore | holds in code we would write | upsert only |
| G11 | pruning moves the mark with the delete | holds | yes |
| G12 | an epoch change drops the others' history | holds in code we would write | no |
| G13 | each schema step is atomic | holds in code we would write (no `CHECK`s while rewriting) | no |
| G14 | secret rows removed **and** scrubbed | the transaction holds; **the scrub would not hold** as it is: no `secure_delete` found, the live file would have to be rewritten | the copy leaves secrets out |
| G15 | the pairing limit | holds | no |
| G16 | vocabulary and tags change together | holds in code we would write (folded key, H14) | no |
| G17 | a sidecar import replaces at once | holds | no |
| - | foreign keys, cascades, `CHECK`s, JSON validity, size caps | holds in code we would write | no |
| - | a connection per operation, readers beside a writer | would not hold in the default mode: one handle, other processes locked out. Readers run beside the writer within it | no |
| - | reading an old catalog at migration | needs SQLite to stay linked for as long as old catalogs are read: two engines for that time | no |

## 5. Lost, gained, costs

### Lost

| item | evidence |
|---|---|
| questions asked on the spot | every query becomes code; 519 statements today |
| joins, indexes, ordering done by the store | H1-H8; 12 index tables kept by hand for eight workloads |
| constraints | 38 `CHECK`s, 18 references (6 cascading) the prototype does not keep (`evidence/checks.md`, T040) |
| inspection and repair with a standard tool | the values are the app's own encoding; `sqlite3` reads nothing of it. redb's `check_integrity` checks pages, not records |
| the file shared with the earlier Python app | the Python app reads SQLite only |
| going back after later changes | the documented way back would end at the migration |
| crash recovery without a setting | 2 s cold by default on this catalog; quick repair avoids it |
| a damaged file reported rather than trusted | a plain redb open "may panic" on outside corruption (`evidence/candidate.md`); not tried |

### Gained

| item | number |
|---|---|
| the scan's save | 36% less cold, 64% less warm; SQLite may gain as much by reusing statements (section 2) |
| the claim | 3.3 against 29.0 ms cold, 1.05 against 3.32 ms warm (warm: no different from SQLite on an open connection) |
| reading the event history | 9 to 15 times faster, part of it for the same reason |
| warm findings list, warm copy | 64% and 30% less |
| build | 39 s less to compile the store's crate (a prototype with a sixth of the code); app estimate 14% less clean time, 4% smaller |
| dependencies | 26 against 42 for the minimal program; no C code to compile |

### Costs

- Closing the boundary first: 63 statements outside `musaic-db` (planning had guessed 58 to 71),
  173 source files outside it naming `rusqlite` or `open_connection`, and about 446 lines with
  SQL in other crates' tests (both found by pattern search, not by the script).
- 34 tables' indexes and constraints kept by hand; the prototype needed 1,722 lines for 22 tables
  and eight calls. Estimate, not measured: a replacement at least as large as `musaic-db` (10,158
  lines), and a migration.
- Replacing `VACUUM INTO`, the backup API, the key scrub and the integrity check.
- One handle instead of a connection per operation.
- New fixture catalogs; the README's way back to the Python app; the constitution's storage line.
- Following redb's format: three major versions in the last 24 months.

## 6. The candidate

redb 5.0.1 (2026-12-02), `MIT OR Apache-2.0`, minimum Rust 1.90; read from its source, with file
and line, in `evidence/candidate.md`. Maintained: 24 releases in 24 months, 777 commits, mostly by
one author. Format: version 3; the major versions of the last two years each broke something
(dropped format, removed type, changed encodings); "stable" is the README's claim. It uses
`unsafe` (locks, casts, positioned I/O, file locking, vector checksums), which this repository forbids in its own
code. By default one process holds the file exclusively; other modes exist and were not measured.
Default cache 1 GiB.

**The prototype's commit**: `c2ef25b1a6fed8dc558aea45d0fa6ca79c92d987`. It holds
`rust/crates/musaic-db-proto` and the redb half of the harness, which are not in what is merged.
`scripts/bench/store/README.md` says how to fetch it.

## 7. Recommendation

**Stay on SQLite.**

| rule | numbers | met? |
|---|---|---|
| loses nothing a collector relies on | section 5: inspection with a standard tool, the shared file, the way back to the Python app, the secret scrub, constraints become code | **no** |
| no slower by more than 10% on any measured workload | cold `review_read` 1.67 (repeat 2.16), cold `findings_list` 1.74 (1.52), `events_trim` 1.30 cold and 4.35 warm (1.27, 4.22), cold `startup_copy` 1.17 (1.27); ranges do not overlap in either series | **no** |
| better by at least 20% on start-up, or the scan's save, or build time and binary size together | start-up (cold `open`): ranges overlap in the first series (the second: 0.34). Scan's save: 0.64 cold, 0.36 warm. App estimate: 14% time, 4% size | **yes**, by the scan's save (both states, both series) |
| the work to keep indexes by hand is smaller than what it saves | 12 hand-kept indexes and 1,722 lines for eight calls; about 500 more statements to replace; savings of at most some hundreds of milliseconds per scan and event read, a claim's few milliseconds | **judged no**. A judgement: the owner may judge otherwise |

Two rules fail on their own. The speed rule fails by five rows, slower with ranges apart in both
series. Three of them (`events_trim` cold and warm, cold `startup_copy`) also came back within 15%,
and `events_trim` alone fails the rule. The other two (cold `review_read` and `findings_list`) held
in direction only: a median behind each moved by more than 15%, so the recommendation does not lean
on them. Any of the five may owe something to the prototype's design (section 2). The first rule
would fail whatever the speeds were. Recovery after a kill (373 ms warm, 2 s cold by
default) was not one of the eight workloads and is not counted; it would be another failure
without quick repair.

Two possible gains do not depend on redb. Reusing prepared statements in the scan's save looks
at least as large as what redb brought there; it was tried on the statements alone, not in the app.
And SQLite's connection per operation costs about 2 ms on a warm claim in both series (on a cold
claim the second series showed no cost).

## 8. Not verified

- That the rules are older than the samples, by a commit: a hash and timestamps are all that shows
  it (`evidence/checks.md`, T004).
- What the indexes the prototype lacks would cost redb.
- macOS and Windows: no timing was taken, and the two new crates have not yet run in CI on them.
- A real power cut. It was imitated by dropping writes since the last sync, on redb only.
- A full disk for SQLite's copy (`max_page_count` does not reach `VACUUM INTO`'s target).
- A damaged file, on either store.
- Catalogs of real collections, other sizes, other disks, a machine that is not virtual.
- Readers beside a writer under load; redb's multi-process modes.
- The app on redb: build time and size are **estimates** (nine crates link `rusqlite`).
- The migration, and every write path the prototype does not have (merge, rename, backup,
  restore, adoption).
- redb's open issues (the GitHub API for it is not reachable from this session) and its README's
  claim of a stable format.
- The UI: no measure here is what a person sees.
- Whether a better prototype design would remove the slower rows.
- CI results for the pull request (#439) on macOS and Windows: see the pull request; they are not recorded here.

## 9. The owner's answer

2026-12-23: the owner answered **stay on SQLite**. There is no migration and no amendment to the
constitution.

The owner's condition was that staying must not require unsafe code. It does not. Musaic's own
crates forbid `unsafe` (`unsafe_code = "forbid"` in `rust/Cargo.toml`). Both stores have unsafe
code beneath them, as dependencies: SQLite is a C library behind `rusqlite`, and redb uses
`unsafe` for file locking, file reads and a faster hash. So the condition does not tell the two
apart.
