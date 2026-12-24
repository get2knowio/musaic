# Query inventory

Commit: `06e826763462102cd692fddb5f6d929ac6dd3ba2`

Every SQL statement in the app's non-test sources, with how it would be answered by a
key-value store with typed tables. Made and checked by `scripts/bench/store/inventory.py`
(`--write`, `--check`); what counts as one statement is defined in that script's opening
text. The check is run at the commit above; line numbers move with later changes, so no
test or CI step runs it.

## Totals

519 statements. A quick pattern search during planning had suggested about 508; this
script's definition decides.

| crate | point | range | index | join | aggregate | json | hard | all |
|---|---|---|---|---|---|---|---|---|
| `musaic-db` | 221 | 47 | 124 | 14 | 23 | 2 | 25 | 456 |
| `musaic-checks` | 5 | 3 | 7 | 2 | 0 | 1 | 1 | 19 |
| `musaic-services` | 9 | 2 | 6 | 0 | 1 | 0 | 3 | 21 |
| `musaic-secrets` | 12 | 0 | 0 | 0 | 1 | 0 | 4 | 17 |
| `musaic-fsops` | 4 | 1 | 1 | 0 | 0 | 0 | 0 | 6 |
| all | 251 | 53 | 138 | 16 | 25 | 3 | 33 | 519 |

63 statements are outside `musaic-db`.

The classes, decided by hand for each row:

- **point**: one record by its primary key, a table definition, or a connection setting.
- **range**: a walk of one table, or of a primary-key prefix, in key order, with any other
  filter or order applied in code. No second structure.
- **index**: needs a secondary table kept by hand: a lookup or order by another column, a
  unique rule, or a write that must maintain such a table.
- **join**: reads a second table to answer.
- **aggregate**: a count, maximum or group, done by walking.
- **json**: reads inside stored JSON text.
- **hard**: needs a design of its own (below).

The class says what the statement would need, not how long it would take to write.
Statements in the `.sql` files and the migration sources are schema history (sketch `M`).

## Sketches

Keys are written `(a, b)`; `->` gives the value. All hand-kept tables are written in the
same transaction as the record they index.

| id | sketch |
|---|---|
| K-albums | `albums: id -> row`; `albums_by_library: (library, id)`; `albums_by_path: path -> id` (stands for `UNIQUE(path)`). Insert, delete, re-key and library change update all three. |
| K-findings | `findings: id -> row` (a counter replaces `AUTOINCREMENT`); `finding_key: (check, album, summary) -> id` (the unique rule; a missing album is its own key value); `open_by_seen: (newest first, id)` and `open_by_check: (check, newest first, id)` hold open, not ignored findings; `by_album: (album, id)`. `check_runs: (check, id)`; `check_inputs: (library, check, album)`. |
| K-work | `work: id -> row`; `unresolved: (epoch, album, kind, digest) -> id` (the partial unique index); `eligible: (epoch, state, available_at, id)`; `group: (group, id)`; `lease: (expires, id)`; `batch: (batch, state, id)`. Every state change moves the row between keys. |
| K-events | `events: sequence -> row`; `events_by_time: (committed_at, sequence)`; `events_by_work: (work, sequence)`; `audit: sequence` and `outbox: sequence` with counters; the pruned-through mark is one record. |
| K-track | `fingerprints: (album, file)`, `rejects: (album, file)`, `tags: (album, file, tag)`; `tags_by_tag: (tag, album, file)`; `by_recording: (recording, album, file)` if a query needs it. An album's rows are a key prefix. |
| K-vocab | `vocabulary: folded tag -> row` (see H14); order by `(sort_order, folded tag)` in code (the list is small). |
| K-agent | `pairings`, `policies (pairing, kind)`, `proposals`, `approvals`, `changes`, `activity (pairing, sequence)`, each by id; small tables are walked and filtered in code, with `(state, id)` for approvals and `(proposal, sequence)` for changes. |
| K-ops | `operations: id`; `operation_key: (epoch, principal, tool, key) -> id` (the unique rule); `active: (epoch, state, id)`; `tasks: id`, `task_by_operation`, `task_expiry: (expires, id)`, `task_inputs: (task, key)`. |
| K-history | `history: id`; `history_by_album: (album, id)`; `history_by_created: (created, id)`. |
| J1 | Read the second record by key inside the same read transaction (`albums[id]`, `pairings[id]`, `results[id]`, `proposals[id]`); `EXISTS` becomes a lookup in the index named above. |
| A1 | Walk the range and count or keep the maximum. A counter record only where the walk proves long; most counts were not measured. |
| N1 | Parse with `serde_json` in code; `IN (SELECT value FROM json_each(?))` becomes a set built from the argument. |
| M | Schema history. A move to another store would not re-run it: part 3 would keep today's SQLite migration code (`rusqlite` included) to bring an old file to v24 before reading it, then drop it some releases later. New shape changes become code that rewrites records under a format version. |

## Hard cases

| id | where | what is asked, and how it would be answered | relies on |
|---|---|---|---|
| H1 | `musaic-checks/src/checks/no_cover_art.rs:49` | Present albums without any cover, and without a findable alternative (`NOT EXISTS`). Walk `albums_by_library`, filter in code, look up the excluding record by album key. | nothing implicit |
| H2 | `musaic-db/src/fingerprints_ext.rs:241` | Albums with fewer fingerprints than tracks (grouped subquery joined). Walk albums, count the key prefix in `fingerprints` per album, or keep `fingerprint_count: album -> n` written with every fingerprint write and delete. | `ORDER BY` of the query, redone in code |
| H3 | `musaic-db/src/research_jobs.rs:31`, `:55` | Request groups with a status derived from their members' states, newest first, filtered and limited; counts by derived status. Either walk all requests and group in code (3,000 rows here), or keep `group_status: (newest, group)` updated by every state change. The status rule is SQL today (`CASE` over aggregates) and becomes one function. | the status `CASE` expression |
| H4 | `musaic-db/src/research_jobs.rs:186` | Delete the replays whose stored JSON names a request. Keep `replay_by_work: (work, replay key)` when a replay is saved, instead of reading inside JSON at delete time. | JSON functions |
| H5 | `musaic-db/src/delegated_work.rs:269` and `:1596` | The desktop's request list: two outer joins and an order by a state rank, then newest, then id. Walk, join by key (J1), sort in code. | the rank `CASE` |
| H6 | `musaic-db/src/delegated_work.rs:347` | Old-job requests whose base revision is empty or stale, paged by id. Walk `work` by id from the cursor and filter. | id order |
| H7 | `musaic-db/src/findings.rs:339`, `:382` | Resolve every unseen open finding of a check, but never one of a Missing album or (second form) of another library. Walk `open_by_check`, look up each album's row, skip as the rule says. The dynamic `IN` lists become sets. A walk per check run. | nothing implicit |
| H8 | `musaic-db/src/findings.rs:146`, `:163` | Latest (and latest finished) run per check (group maximum). Walk `(check, id)` backwards and take the first per check. | autoincrement ids rising |
| H9 | `musaic-db/src/renames.rs:140` | Re-key that rewrites an `albumId` inside stored JSON when it is valid JSON. Parse, change and write in code, leaving unreadable text as it is. | `json_valid`, `json_set` |
| H10 | `musaic-db/src/renames.rs:90`, `:92` | Changing an album's primary key with foreign keys deferred: move the row, then every child key, in one transaction. There is no cascade to lean on: the list of child tables must be kept in code, and a new one that is forgotten leaves orphans silently. | `defer_foreign_keys`, `ON DELETE CASCADE` |
| H11 | `musaic-db/src/albums.rs:362`, `merge.rs:664` | Deleting an album row removes its fingerprints, tags and blocked releases by cascade. Becomes explicit deletes of each child prefix. Same list and same risk as H10. | `ON DELETE CASCADE` |
| H12 | `agent.rs:448`, `:493`, `migrate.rs:428`, `musaic-services/src/scan.rs:1191` | Order by SQLite's implicit `rowid` (insert order), used as a tie-break, to copy rows in order, and by the scan to report new albums in row order. Store an explicit sequence number at insert. | implicit `rowid` |
| H13 | `musaic-db/src/delegated_work.rs:181`, `schema_migrations.rs:185` | SQLite date functions turn stored text into epoch milliseconds, or make "now". Parse and format in code, matching SQLite's accepted forms for old data. | `unixepoch`, `strftime` |
| H14 | `musaic-db/src/track_tags.rs` vocabulary (`:253`, `:367`), `schema_migrations.rs:151`, `schema_v16.rs:183` | The vocabulary's primary key is `COLLATE NOCASE`, so two tags that differ in ASCII case are one; some statements then ask for `COLLATE BINARY`. Key by the ASCII-folded tag and keep the spelling in the value. SQLite folds ASCII only; code must fold exactly that. | `COLLATE NOCASE` |
| H15 | `musaic-db/src/backup.rs:275` | `VACUUM INTO` makes a clean one-file copy while the app runs. Becomes a walk of every table from one read transaction into a new file; every new table must be added to the copy. | SQLite's own copy |
| H16 | `musaic-secrets/src/migrate.rs:297-325`, `musaic-services/src/startup.rs:401-407` | Removing a secret so that no byte of it stays in the file (`secure_delete`, `VACUUM`). redb has no such switch found; the copy walk must leave secret records out, and removing one from the live file needs a rewrite of the file. | `secure_delete`, `VACUUM` |
| H17 | `musaic-secrets/src/migrate.rs:447`, `:823` | `PRAGMA integrity_check` on a backup before trusting it. redb offers `Database::check_integrity`, which checks its pages, not the records' meaning. | `integrity_check` |

## Guarantees

What rests on a transaction today. "In code" means a constraint the store enforces now and
a typed key-value store would not.

| id | guarantee | where | what breaks without it | with one writer and typed tables | constraint that becomes code |
|---|---|---|---|---|---|
| G1 | A scan's save is the commit point: rows, Missing marks and adoptions all or none | `musaic-db/src/albums.rs:205` | A half-saved scan marks albums Missing that are not, or loses adopted rows | One write transaction holds the whole save | `UNIQUE(path)`, foreign key to the library |
| G2 | The merge of album rows moves everything, then deletes, or nothing | `musaic-db/src/merge.rs:363`, `:448`, row moves `:263` | Fingerprints, tags or findings lost with the deleted rows | One write transaction | cascades, the refusal list over child tables |
| G3 | A rename or adoption re-keys an album and its rows together | `musaic-db/src/renames.rs:64`, `:83` | Orphaned decisions and anchors under an id nothing names | One write transaction | foreign keys, deferred checks (H10) |
| G4 | A work change, its audit row, outbox row and event row commit together | `musaic-db/src/delegated_work.rs:616-655`, `delegation_events.rs:32` | An assistant or the UI never hears of a change, or hears of one that did not happen | One write transaction | outbox's reference to audit |
| G5 | Claim, lease and replay: one holder; the same key gets the same answer | `musaic-db/src/delegated_work.rs:790`, expiry `:1438` | Two assistants on one request; a retried call claims twice | Writers are serial, so read-then-write is safe | the replay table's primary key, lease `CHECK`s |
| G6 | A completion or decision is checked against base revision, revision and library epoch inside the write | `musaic-db/src/delegated_work.rs:1196`, `:1714`, `:1772` | A stale answer is applied over newer data | Read and write in one write transaction | state `CHECK`s |
| G7 | At most one unresolved request per album, kind and input digest | `delegated_work.sql:42`, `delegated_work.rs:466`, `:1862` | Duplicate requests and duplicate work | A keyed table checked before insert, in the write | the partial unique index |
| G8 | Removal checks for unresolved research and deletes in one write | `musaic-services/src/library_ops.rs:248-262` | An album removed under a held request | One write transaction | none |
| G9 | Reads that agree come from one snapshot: Review, event pages, tasks | `musaic-db/src/review.rs:68`, `musaic-app/src/agent/events.rs:201`, `agent/tasks.rs:124` | Counts that disagree with rows; a cursor that skips an event | A read transaction is a snapshot | none |
| G10 | A finding's upsert and the carrying of an ignore are read-then-write | `musaic-db/src/findings.rs:209`, `:262` | Duplicate findings, or an ignore lost or carried twice | One write transaction | `UNIQUE(check, album, summary)` |
| G11 | Pruning events moves the pruned-through mark with the delete | `musaic-db/src/delegation_events.rs:167` | A cursor silently misses events instead of being told it was cut | One write transaction | none |
| G12 | An epoch change drops other epochs' history and outbox together | `musaic-db/src/delegated_work.rs:1966`, `delegation_events.rs:195` | Events of another library delivered | One write transaction | none |
| G13 | Each schema step is atomic and checks the version inside | `musaic-db/src/migrate.rs:323-535` | A half-migrated catalog | One write transaction per step | all `CHECK`s and uniques while rewriting |
| G14 | Removing secret rows is one transaction, then physically scrubbed | `musaic-secrets/src/migrate.rs:292` | A key half removed, or left in free pages | The transaction holds; the physical scrub does not (H16) | none |
| G15 | The active-pairing limit | `musaic-db/src/agent.rs:44` | More pairings than allowed | Count and insert in one write transaction | none |
| G16 | A vocabulary rename, merge or delete changes tags and vocabulary together | `musaic-db/src/track_tags.rs:537`, `:668` | Tags naming a word that is gone | One write transaction | `COLLATE NOCASE` key (H14) |
| G17 | A sidecar import replaces an album's tags at once | `musaic-services/src/sidecar_import.rs:110` | An album left with half its tags | One write transaction | foreign key to the album |

Constraints with no statement of their own, which the schema enforces now and code would
have to: foreign keys (`albums` to `libraries`; fingerprints, tags and blocked releases to
`albums`; policies, changes, operations and tasks to pairings; attempts and results to
work), `ON DELETE CASCADE`, `CHECK`s on states, leases and counters, `json_valid` and the
256 KiB cap on request and result text. Not SQL statements, but replaced with the store:
the backup API used to copy a v16 file (`musaic-db/src/migrate.rs:216`), the transaction
constructors, and one connection per operation with readers beside a writer.

## Statements

<!-- statements:begin -->
| file | line | module | kind | tables | class | transactional | sketch | statement |
|---|---|---|---|---|---|---|---|---|
| musaic-checks/src/checks/duplicate_tracks.rs | 238 | musaic-checks::checks::duplicate_tracks | select | track_fingerprints, albums | join | - | J1 | `SELECT tf.album_id, tf.filename, tf.duration_s, tf.fingerprint, tf.acoustid_recording_mbid` … 50602d |
| musaic-checks/src/checks/duplicate_tracks.rs | 287 | musaic-checks::checks::duplicate_tracks | select | track_fingerprints | range | - | - | `SELECT album_id, filename, duration_s, fingerprint, acoustid_recording_mbid, fingerprint_i` … 93a62c |
| musaic-checks/src/checks/duplicate_tracks.rs | 478 | musaic-checks::checks::duplicate_tracks | select | albums | point | - | - | `SELECT path, dir_name FROM albums WHERE id = ?1 AND library_path = ?2` |
| musaic-checks/src/checks/duplicate_tracks.rs | 511 | musaic-checks::checks::duplicate_tracks | delete | track_fingerprints | point | - | - | `DELETE FROM track_fingerprints WHERE album_id = ?1 AND filename = ?2` |
| musaic-checks/src/checks/filename_mismatch.rs | 81 | musaic-checks::checks::filename_mismatch | select | albums | index | - | K-albums | `SELECT {COLS} FROM albums WHERE library_path = ? AND id IN ({}) AND missing_since IS NULL` |
| musaic-checks/src/checks/filename_mismatch.rs | 91 | musaic-checks::checks::filename_mismatch | select | albums | index | - | K-albums | `SELECT {COLS} FROM albums WHERE library_path = ?1 AND missing_since IS NULL` |
| musaic-checks/src/checks/inconsistent_artist_sort.rs | 511 | musaic-checks::checks::inconsistent_artist_sort | select | albums | index | - | K-albums | `SELECT id, dir_name, album_artist, album_artist_sort, track_artists_json, artist, is_compi` … c02193 |
| musaic-checks/src/checks/no_cover_art.rs | 49 | musaic-checks::checks::no_cover_art | select | albums, research_history, delegated_work, work_results | hard | - | H1 | `SELECT id, dir_name, dir_artist, dir_album FROM albums WHERE library_path = ?1 AND missing` … a0d94a |
| musaic-checks/src/checks/tags_out_of_sync.rs | 568 | musaic-checks::checks::tags_out_of_sync | select | albums | index | - | K-albums | `SELECT id, dir_name, path, title, artist, album_artist, year, genre, album_artist_sort, ar` … 530f09 |
| musaic-checks/src/checks/unidentified_album.rs | 57 | musaic-checks::checks::unidentified_album | select | track_fingerprints, albums | join | - | J1 | `SELECT a.id, a.dir_name, a.dir_artist, a.dir_album, a.title, a.album_artist, a.track_count` … 57aabe |
| musaic-checks/src/inputs.rs | 133 | musaic-checks::inputs | select | albums | json | - | N1 | `SELECT * FROM albums WHERE library_path = ?1 AND (missing_since IS NULL OR missing_since =` … ea8f40 |
| musaic-checks/src/inputs.rs | 155 | musaic-checks::inputs | select | track_fingerprints | range | - | - | `SELECT album_id, filename, fingerprint_impl, last_computed_at, acoustid_recording_mbid, ac` … 983788 |
| musaic-checks/src/inputs.rs | 163 | musaic-checks::inputs | select | album_blocked_mb_release_groups | range | - | - | `SELECT album_id, release_group_mbid FROM album_blocked_mb_release_groups ORDER BY album_id` … 647a52 |
| musaic-checks/src/inputs.rs | 177 | musaic-checks::inputs | select | delegated_work | index | - | K-work | `SELECT album_id, id, kind, state, result_id, legacy_job_id, created_at FROM delegated_work` … 8a9d53 |
| musaic-checks/src/inputs.rs | 184 | musaic-checks::inputs | select | research_history | index | - | K-history | `SELECT album_id, id, job_type, status, acted_on_at FROM research_history ORDER BY album_id, id` |
| musaic-checks/src/inputs.rs | 304 | musaic-checks::inputs | select | libraries | point | - | - | `SELECT 1 FROM libraries WHERE path = ?1` |
| musaic-checks/src/inputs.rs | 372 | musaic-checks::inputs | select | check_inputs | point | - | - | `SELECT digest, checked_at FROM check_inputs WHERE check_id = ?1 AND library_path = ?2 AND ` … 31d4e4 |
| musaic-checks/src/runner.rs | 68 | musaic-checks::runner | select | libraries | point | - | - | `SELECT 1 FROM libraries WHERE path = ?1` |
| musaic-checks/src/runner.rs | 77 | musaic-checks::runner | select | albums | index | - | K-albums | `SELECT id, path, dir_name, track_count, track_numbers_json, missing_since FROM albums WHER` … d170af |
| musaic-db/src/agent.rs | 47 | musaic-db::agent | select | agent_pairings | aggregate | G15 pairing limit | A1 | `SELECT COUNT(*) FROM agent_pairings WHERE revoked_at IS NULL` |
| musaic-db/src/agent.rs | 55 | musaic-db::agent | insert | agent_pairings | index | G15 pairing limit | K-agent | `INSERT INTO agent_pairings(id, name, scopes, secret_fingerprint, created_at) VALUES (?1, ?` … f68147 |
| musaic-db/src/agent.rs | 72 | musaic-db::agent | select | agent_pairings | range | - | - | `SELECT {PAIRING_COLS} FROM agent_pairings ORDER BY created_at, id` |
| musaic-db/src/agent.rs | 81 | musaic-db::agent | select | agent_pairings | point | - | - | `SELECT {PAIRING_COLS} FROM agent_pairings WHERE id = ?1` |
| musaic-db/src/agent.rs | 92 | musaic-db::agent | update | agent_pairings | range | - | - | `UPDATE agent_pairings SET revoked_at = ?2 WHERE id = ?1 AND revoked_at IS NULL` |
| musaic-db/src/agent.rs | 100 | musaic-db::agent | select | agent_pairings | aggregate | - | A1 | `SELECT COUNT(*) FROM agent_pairings WHERE revoked_at IS NULL` |
| musaic-db/src/agent.rs | 108 | musaic-db::agent | update | agent_pairings | point | - | - | `UPDATE agent_pairings SET last_used_at = ?2 WHERE id = ?1` |
| musaic-db/src/agent.rs | 120 | musaic-db::agent | select | agent_policies | range | - | - | `SELECT kind, decision FROM agent_policies WHERE pairing_id = ?1 ORDER BY kind` |
| musaic-db/src/agent.rs | 130 | musaic-db::agent | insert | agent_policies | point | - | - | `INSERT INTO agent_policies(pairing_id, kind, decision) VALUES (?1, ?2, ?3) ON CONFLICT(pai` … d20d1f |
| musaic-db/src/agent.rs | 177 | musaic-db::agent | insert | agent_proposals | point | - | - | `INSERT INTO agent_proposals({PROPOSAL_COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)` |
| musaic-db/src/agent.rs | 198 | musaic-db::agent | select | agent_proposals | point | - | - | `SELECT {PROPOSAL_COLS} FROM agent_proposals WHERE id = ?1` |
| musaic-db/src/agent.rs | 208 | musaic-db::agent | delete | agent_proposals | range | - | - | `DELETE FROM agent_proposals WHERE created_at < ?1` |
| musaic-db/src/agent.rs | 259 | musaic-db::agent | insert | agent_approvals | index | - | K-agent | `INSERT INTO agent_approvals({APPROVAL_COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'pending',NUL` … 17741e |
| musaic-db/src/agent.rs | 282 | musaic-db::agent | select | agent_approvals | point | - | - | `SELECT {APPROVAL_COLS} FROM agent_approvals WHERE id = ?1` |
| musaic-db/src/agent.rs | 292 | musaic-db::agent | select | agent_approvals | index | - | K-agent | `SELECT {APPROVAL_COLS} FROM agent_approvals WHERE (?1 IS NULL OR state = ?1) ORDER BY crea` … 6e1443 |
| musaic-db/src/agent.rs | 311 | musaic-db::agent | update | agent_approvals | index | - | K-agent | `UPDATE agent_approvals SET state = ?2, reason = ?3, decided_at = ?4 WHERE id = ?1 AND stat` … b05ef0 |
| musaic-db/src/agent.rs | 320 | musaic-db::agent | update | agent_approvals | point | - | - | `UPDATE agent_approvals SET operation_id = ?2 WHERE id = ?1` |
| musaic-db/src/agent.rs | 335 | musaic-db::agent | select | agent_approvals | index | - | K-agent | `SELECT id FROM agent_approvals WHERE state = 'pending' {filter} ORDER BY created_at, id` |
| musaic-db/src/agent.rs | 342 | musaic-db::agent | update | agent_approvals | index | - | K-agent | `UPDATE agent_approvals SET state = 'expired', reason = ?2, decided_at = ?3 WHERE id = ?1 A` … c1bcfa |
| musaic-db/src/agent.rs | 417 | musaic-db::agent | insert | agent_changes | index | - | K-agent | `INSERT INTO agent_changes({CHANGE_COLS}) VALUES (?1,?2,?3,?4,?5,?6,'recorded',?7,NULL,NULL,?8)` |
| musaic-db/src/agent.rs | 437 | musaic-db::agent | select | agent_changes | point | - | - | `SELECT {CHANGE_COLS} FROM agent_changes WHERE id = ?1` |
| musaic-db/src/agent.rs | 448 | musaic-db::agent | select | agent_changes | hard | - | H12 | `SELECT {CHANGE_COLS} FROM agent_changes WHERE proposal_id=?1 AND undoes IS NULL ORDER BY r` … 75dddb |
| musaic-db/src/agent.rs | 459 | musaic-db::agent | select | agent_changes | range | - | - | `SELECT {CHANGE_COLS} FROM agent_changes ORDER BY created_at, id` |
| musaic-db/src/agent.rs | 468 | musaic-db::agent | update | agent_changes | point | - | - | `UPDATE agent_changes SET outcome=?2 WHERE id=?1 AND state='recorded' AND outcome IS NOT ?2` |
| musaic-db/src/agent.rs | 479 | musaic-db::agent | update | agent_changes | point | - | - | `UPDATE agent_changes SET state = ?2, outcome = ?3 WHERE id = ?1 AND state = 'recorded'` |
| musaic-db/src/agent.rs | 493 | musaic-db::agent | select | agent_changes | hard | - | H12 | `SELECT {CHANGE_COLS} FROM agent_changes WHERE (?1 IS NULL OR pairing_id = ?1) ORDER BY cre` … c6daf4 |
| musaic-db/src/agent.rs | 503 | musaic-db::agent | update | agent_changes | point | - | - | `UPDATE agent_changes SET after = ?2 WHERE id = ?1 AND after IS NULL` |
| musaic-db/src/agent.rs | 512 | musaic-db::agent | update | agent_changes | point | - | - | `UPDATE agent_changes SET state = 'undone' WHERE id = ?1 AND state IN ('applied','partial')` |
| musaic-db/src/agent.rs | 523 | musaic-db::agent | select | agent_changes | range | - | - | `SELECT id FROM agent_changes WHERE created_at < ?1` |
| musaic-db/src/agent.rs | 527 | musaic-db::agent | delete | agent_changes | range | - | - | `DELETE FROM agent_changes WHERE created_at < ?1` |
| musaic-db/src/agent.rs | 552 | musaic-db::agent | insert | agent_activity | index | - | K-agent | `INSERT INTO agent_activity(pairing_id, at, tool, outcome) VALUES (?1, ?2, ?3, ?4)` |
| musaic-db/src/agent.rs | 556 | musaic-db::agent | delete | agent_activity | index | - | K-agent | `DELETE FROM agent_activity WHERE pairing_id = ?1 AND id NOT IN (SELECT id FROM agent_activ` … 30835d |
| musaic-db/src/agent.rs | 567 | musaic-db::agent | select | agent_activity | index | - | K-agent | `SELECT at, tool, outcome FROM agent_activity WHERE pairing_id = ?1 ORDER BY id DESC` |
| musaic-db/src/agent_hosts.rs | 30 | musaic-db::agent_hosts | select | agent_pairings | point | - | - | `SELECT EXISTS(SELECT 1 FROM agent_pairings WHERE id=?1 AND revoked_at IS NULL)` |
| musaic-db/src/agent_hosts.rs | 39 | musaic-db::agent_hosts | insert | agent_host_observations | point | - | - | `INSERT INTO agent_host_observations (pairing_id,client_name,client_version,profile,tasks,s` … 271cd1 |
| musaic-db/src/agent_hosts.rs | 61 | musaic-db::agent_hosts | select | agent_host_observations | point | - | - | `SELECT client_name,client_version,profile,tasks,skills,events,observed_at FROM agent_host_` … dd6ae5 |
| musaic-db/src/agent_hosts.rs | 84 | musaic-db::agent_hosts | delete | agent_host_observations | point | - | - | `DELETE FROM agent_host_observations WHERE pairing_id=?1` |
| musaic-db/src/agent_operations.rs | 67 | musaic-db::agent_operations | select | operations | point | - | - | `SELECT {COLS} FROM operations WHERE id=?1` |
| musaic-db/src/agent_operations.rs | 76 | musaic-db::agent_operations | select | operations, library_epoch | index | - | K-ops | `SELECT {COLS} FROM operations WHERE principal_id=?1 AND tool=?2 AND library_epoch=(SELECT ` … d0f0c1 |
| musaic-db/src/agent_operations.rs | 96 | musaic-db::agent_operations | insert | operations | index | - | K-ops | `INSERT INTO operations(id,principal_id,library_epoch,tool,idempotency_key,input_digest, co` … 4e45a7 |
| musaic-db/src/agent_operations.rs | 129 | musaic-db::agent_operations | update | operations | point | - | - | `UPDATE operations SET state='running', updated_at=?3 WHERE id=?1 AND library_epoch=?2 AND ` … e99f78 |
| musaic-db/src/agent_operations.rs | 155 | musaic-db::agent_operations | update | operations | point | - | - | `UPDATE operations SET counts=?3, result=COALESCE(?4,result), updated_at=?5 WHERE id=?1 AND` … 09996e |
| musaic-db/src/agent_operations.rs | 175 | musaic-db::agent_operations | update | operations, library_epoch | point | - | - | `UPDATE operations SET checkpoint=?2 WHERE id=?1 AND state='running' AND library_epoch=(SEL` … dd81e3 |
| musaic-db/src/agent_operations.rs | 193 | musaic-db::agent_operations | update | operations | point | - | - | `UPDATE operations SET state=?3, finished_at=?4, updated_at=?4, result=COALESCE(?5,result),` … 200866 |
| musaic-db/src/agent_operations.rs | 208 | musaic-db::agent_operations | update | mcp_tasks | index | - | K-ops | `UPDATE mcp_tasks SET expires_at=?2 WHERE operation_id=?1` |
| musaic-db/src/agent_operations.rs | 227 | musaic-db::agent_operations | update | operations | point | - | - | `UPDATE operations SET cancel_requested=1, updated_at=?3 WHERE id=?1 AND library_epoch=?2 A` … bd8400 |
| musaic-db/src/agent_operations.rs | 246 | musaic-db::agent_operations | select | operations, library_epoch | index | - | K-ops | `SELECT id, tool, checkpoint FROM operations WHERE state='running' AND library_epoch=(SELEC` … 6b2fa1 |
| musaic-db/src/agent_operations.rs | 277 | musaic-db::agent_operations | insert | mcp_tasks | index | - | K-ops | `INSERT INTO mcp_tasks(id,operation_id,principal_id,profile,created_at,expires_at) VALUES(?` … d47402 |
| musaic-db/src/agent_operations.rs | 300 | musaic-db::agent_operations | select | mcp_tasks | index | - | K-ops | `SELECT id,created_at,expires_at FROM mcp_tasks WHERE operation_id=?1` |
| musaic-db/src/agent_operations.rs | 314 | musaic-db::agent_operations | select | mcp_tasks | point | - | - | `SELECT id,created_at,expires_at,operation_id FROM mcp_tasks WHERE id=?1 AND principal_id=?` … e01032 |
| musaic-db/src/agent_operations.rs | 326 | musaic-db::agent_operations | delete | mcp_task_inputs, mcp_tasks | join | - | J1 | `DELETE FROM mcp_task_inputs WHERE task_id IN (SELECT id FROM mcp_tasks WHERE expires_at<=?` … c70ec2 |
| musaic-db/src/agent_operations.rs | 331 | musaic-db::agent_operations | update | mcp_tasks | index | - | K-ops | `UPDATE mcp_tasks SET expired=1 WHERE expires_at<=?1 AND expired=0` |
| musaic-db/src/agent_operations.rs | 339 | musaic-db::agent_operations | select | mcp_task_inputs | range | - | - | `SELECT input_key,request FROM mcp_task_inputs WHERE task_id=?1 AND response_digest IS NULL` |
| musaic-db/src/agent_operations.rs | 350 | musaic-db::agent_operations | update | mcp_task_inputs | point | - | - | `UPDATE mcp_task_inputs SET response_digest=?3 WHERE task_id=?1 AND input_key=?2 AND respon` … ea9bbd |
| musaic-db/src/agent_operations.rs | 366 | musaic-db::agent_operations | update | agent_proposals | range | - | - | `UPDATE agent_proposals SET expires_at=?1 WHERE expires_at>?1` |
| musaic-db/src/agent_operations.rs | 370 | musaic-db::agent_operations | update | agent_approvals | index | - | K-agent | `UPDATE agent_approvals SET state='expired', reason='the library changed', decided_at=?1 WH` … 25728f |
| musaic-db/src/agent_operations.rs | 375 | musaic-db::agent_operations | select | operations | index | - | K-ops | `SELECT id FROM operations WHERE library_epoch=?1 AND finished_at IS NULL` |
| musaic-db/src/agent_operations.rs | 397 | musaic-db::agent_operations | update | agent_approvals, operations | join | - | J1 | `UPDATE agent_approvals SET state='expired', reason='operation unavailable', decided_at=?1 ` … d495e6 |
| musaic-db/src/albums.rs | 129 | musaic-db::albums | insert | albums | index | G1 scan save | K-albums | `INSERT INTO albums (id, {cols}) VALUES (?1, {marks}) ON CONFLICT(id) DO UPDATE SET {updates}` |
| musaic-db/src/albums.rs | 215 | musaic-db::albums | insert | libraries | point | G1 scan save | - | `INSERT INTO libraries(path, scanned_at) VALUES (?1, ?2) ON CONFLICT(path) DO UPDATE SET sc` … 1647f4 |
| musaic-db/src/albums.rs | 232 | musaic-db::albums | select | albums | point | G1 scan save | - | `SELECT path, library_path, missing_since FROM albums WHERE id = ?1` |
| musaic-db/src/albums.rs | 264 | musaic-db::albums | select | albums | point | G1 scan save | - | `SELECT EXISTS(SELECT 1 FROM albums WHERE id = ?1)` |
| musaic-db/src/albums.rs | 277 | musaic-db::albums | select | albums | index | G1 scan save | K-albums | `SELECT id, missing_since IS NOT NULL FROM albums WHERE library_path = ?1 ORDER BY id` |
| musaic-db/src/albums.rs | 292 | musaic-db::albums | update | albums | point | G1 scan save | - | `UPDATE albums SET missing_since = NULL WHERE id = ?1` |
| musaic-db/src/albums.rs | 299 | musaic-db::albums | update | albums | point | G1 scan save | - | `UPDATE albums SET missing_since = ?1 WHERE id = ?2` |
| musaic-db/src/albums.rs | 321 | musaic-db::albums | insert | libraries | point | - | - | `INSERT INTO libraries(path, scanned_at) VALUES (?1, ?2) ON CONFLICT(path) DO NOTHING` |
| musaic-db/src/albums.rs | 331 | musaic-db::albums | select | libraries | range | - | - | `SELECT path FROM libraries ORDER BY path` |
| musaic-db/src/albums.rs | 346 | musaic-db::albums | update | libraries | point | - | - | `UPDATE libraries SET scanned_at = '' WHERE path = ?1` |
| musaic-db/src/albums.rs | 350 | musaic-db::albums | update | albums | index | - | K-albums | `UPDATE albums SET dir_mtime = 0 WHERE library_path = ?1` |
| musaic-db/src/albums.rs | 362 | musaic-db::albums | delete | albums | hard | G8 remove album | H11 | `DELETE FROM albums WHERE id = ?1` |
| musaic-db/src/albums.rs | 368 | musaic-db::albums | update | albums | point | - | - | `UPDATE albums SET missing_since = ?1 WHERE id = ?2 AND missing_since IS NULL` |
| musaic-db/src/albums.rs | 376 | musaic-db::albums | update | albums | point | - | - | `UPDATE albums SET missing_since = NULL WHERE id = ?1 AND missing_since IS NOT NULL` |
| musaic-db/src/albums.rs | 389 | musaic-db::albums | select | albums | point | - | - | `SELECT missing_since FROM albums WHERE id = ?1` |
| musaic-db/src/albums.rs | 451 | musaic-db::albums | update | albums | point | - | - | `UPDATE albums SET mb_last_checked_at = ?1 WHERE id = ?2 AND mb_release_group_mbid IS NULL` |
| musaic-db/src/albums.rs | 460 | musaic-db::albums | update | albums | point | - | - | `UPDATE albums SET metadata_ai_acted_on_at = ?1 WHERE id = ?2` |
| musaic-db/src/backup.rs | 63 | musaic-db::backup | select | albums | aggregate | - | A1 | `SELECT COUNT(*) FROM albums` |
| musaic-db/src/backup.rs | 66 | musaic-db::backup | select | albums | aggregate | - | A1 | `SELECT COUNT(*) FROM albums WHERE mb_release_group_mbid IS NOT NULL` |
| musaic-db/src/backup.rs | 70 | musaic-db::backup | select | track_fingerprints | aggregate | - | A1 | `SELECT COUNT(*) FROM track_fingerprints` |
| musaic-db/src/backup.rs | 72 | musaic-db::backup | select | track_tags | aggregate | - | A1 | `SELECT COUNT(*) FROM track_tags` |
| musaic-db/src/backup.rs | 73 | musaic-db::backup | select | tag_vocabulary | aggregate | - | A1 | `SELECT COUNT(*) FROM tag_vocabulary` |
| musaic-db/src/backup.rs | 80 | musaic-db::backup | select | delegated_work, research_history | aggregate | - | A1 | `SELECT (SELECT COUNT(*) FROM delegated_work) + (SELECT COUNT(*) FROM research_history WHER` … 1ba9b1 |
| musaic-db/src/backup.rs | 82 | musaic-db::backup | select | ai_jobs | aggregate | - | A1 | `SELECT COUNT(*) FROM ai_jobs` |
| musaic-db/src/backup.rs | 87 | musaic-db::backup | select | check_findings | aggregate | - | A1 | `SELECT COUNT(*) FROM check_findings WHERE resolved_at IS NULL AND ignored_at IS NULL` |
| musaic-db/src/backup.rs | 275 | musaic-db::backup | vacuum | - | hard | - | H15 | `VACUUM INTO '{}'` |
| musaic-db/src/backup.rs | 330 | musaic-db::backup | select | sqlite_master | range | - | - | `SELECT name FROM sqlite_master WHERE type='table'` |
| musaic-db/src/backup.rs | 344 | musaic-db::backup | select | schema_version | point | - | - | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/backup.rs | 628 | musaic-db::backup | pragma | - | point | - | - | `PRAGMA journal_mode` |
| musaic-db/src/backup.rs | 630 | musaic-db::backup | pragma | - | point | - | - | `PRAGMA wal_checkpoint(TRUNCATE)` |
| musaic-db/src/backup.rs | 750 | musaic-db::backup | select | schema_version | point | - | - | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/check_inputs.rs | 28 | musaic-db::check_inputs | select | check_inputs | range | - | - | `SELECT check_id, album_id, digest, checked_at FROM check_inputs WHERE library_path = ?1 OR` … ed6431 |
| musaic-db/src/check_inputs.rs | 58 | musaic-db::check_inputs | insert | check_inputs | point | - | - | `INSERT INTO check_inputs(check_id, library_path, album_id, digest, checked_at) VALUES (?1,` … 92a85e |
| musaic-db/src/check_inputs.rs | 80 | musaic-db::check_inputs | delete | check_inputs | range | - | - | `DELETE FROM check_inputs WHERE check_id = ?1` |
| musaic-db/src/check_inputs.rs | 87 | musaic-db::check_inputs | delete | check_inputs, albums | join | - | J1 | `DELETE FROM check_inputs WHERE album_id <> '' AND NOT EXISTS (SELECT 1 FROM albums a WHERE` … 7217c4 |
| musaic-db/src/delegated_work.rs | 124 | musaic-db::delegated_work | select | library_epoch | point | - | - | `SELECT epoch FROM library_epoch WHERE singleton=1` |
| musaic-db/src/delegated_work.rs | 132 | musaic-db::delegated_work | select | - | point | - | - | `SELECT lower(hex(randomblob(4)) \|\| '-' \|\| hex(randomblob(2)) \|\| '-4' \|\| substr(hex` … 4ab216 |
| musaic-db/src/delegated_work.rs | 141 | musaic-db::delegated_work | insert | library_epoch | point | - | - | `INSERT INTO library_epoch(singleton, epoch) VALUES (1, ?1)` |
| musaic-db/src/delegated_work.rs | 145 | musaic-db::delegated_work | select | ai_jobs | range | - | - | `SELECT * FROM ai_jobs ORDER BY created_at, id` |
| musaic-db/src/delegated_work.rs | 181 | musaic-db::delegated_work | select | - | hard | - | H13 | `SELECT COALESCE(CAST(unixepoch(?1, 'subsec') * 1000 AS INTEGER),0), COALESCE(CAST(unixepoc` … 11eda2 |
| musaic-db/src/delegated_work.rs | 198 | musaic-db::delegated_work | insert | delegated_work | index | - | K-work | `INSERT INTO delegated_work (id,group_id,kind,album_id,library_epoch,base_revision,state,in` … 45c47a |
| musaic-db/src/delegated_work.rs | 211 | musaic-db::delegated_work | select | delegated_work | point | - | - | `SELECT * FROM delegated_work WHERE id=?1` |
| musaic-db/src/delegated_work.rs | 222 | musaic-db::delegated_work | select | delegated_work, library_epoch | index | - | K-work | `SELECT * FROM delegated_work WHERE library_epoch = (SELECT epoch FROM library_epoch WHERE ` … 88b33b |
| musaic-db/src/delegated_work.rs | 247 | musaic-db::delegated_work | select | work_attempts | index | - | K-work | `SELECT started_at, work_id FROM work_attempts WHERE principal_id=?1 ORDER BY started_at DE` … e521cd |
| musaic-db/src/delegated_work.rs | 269 | musaic-db::delegated_work | select | delegated_work, agent_pairings, work_attempts, library_epoch | hard | - | H5 | `SELECT w.*, p.name AS holder_name, a.last_heartbeat_at AS heartbeat FROM delegated_work w ` … 92c9ca |
| musaic-db/src/delegated_work.rs | 291 | musaic-db::delegated_work | select | delegated_work | range | - | - | `SELECT * FROM delegated_work ORDER BY created_at DESC, id` |
| musaic-db/src/delegated_work.rs | 321 | musaic-db::delegated_work | select | delegated_work, library_epoch | index | - | K-work | `SELECT album_id, group_id, kind, state, CASE state WHEN 'queued' THEN 'queued' WHEN 'await` … 8c8133 |
| musaic-db/src/delegated_work.rs | 347 | musaic-db::delegated_work | select | delegated_work, library_epoch, albums | hard | - | H6 | `SELECT w.* FROM delegated_work AS w WHERE w.library_epoch=(SELECT epoch FROM library_epoch` … c182b9 |
| musaic-db/src/delegated_work.rs | 364 | musaic-db::delegated_work | select | work_results | point | - | - | `SELECT id, work_id, input_digest, digest, result_json, validation, created_at FROM work_re` … 530599 |
| musaic-db/src/delegated_work.rs | 387 | musaic-db::delegated_work | select | work_group_aliases | point | - | - | `SELECT group_id FROM work_group_aliases WHERE old_group_id=?1` |
| musaic-db/src/delegated_work.rs | 452 | musaic-db::delegated_work | insert | work_batches | point | - | - | `INSERT OR IGNORE INTO work_batches(id,library_epoch,check_id,started_at) VALUES (?1,?2,?3,?4)` |
| musaic-db/src/delegated_work.rs | 457 | musaic-db::delegated_work | select | work_batches | point | - | - | `SELECT library_epoch FROM work_batches WHERE id=?1` |
| musaic-db/src/delegated_work.rs | 466 | musaic-db::delegated_work | select | delegated_work | index | G7 one unresolved | K-work | `SELECT * FROM delegated_work WHERE library_epoch=?1 AND album_id=?2 AND kind=?3 AND state ` … 872abe |
| musaic-db/src/delegated_work.rs | 495 | musaic-db::delegated_work | update | delegated_work | index | - | K-work | `UPDATE delegated_work SET group_id=?2 WHERE id=?1` |
| musaic-db/src/delegated_work.rs | 500 | musaic-db::delegated_work | select | delegated_work | index | - | K-work | `SELECT EXISTS(SELECT 1 FROM delegated_work WHERE group_id=?1)` |
| musaic-db/src/delegated_work.rs | 506 | musaic-db::delegated_work | update | work_group_aliases | range | - | - | `UPDATE work_group_aliases SET group_id=?2 WHERE group_id=?1` |
| musaic-db/src/delegated_work.rs | 510 | musaic-db::delegated_work | insert | work_group_aliases | point | - | - | `INSERT INTO work_group_aliases(old_group_id,group_id) VALUES (?1,?2)` |
| musaic-db/src/delegated_work.rs | 518 | musaic-db::delegated_work | insert | delegated_work | index | G7 one unresolved | K-work | `INSERT INTO delegated_work (id,group_id,kind,album_id,library_epoch,base_revision,state,in` … 1253a7 |
| musaic-db/src/delegated_work.rs | 553 | musaic-db::delegated_work | update | delegated_work, library_epoch | index | G7 one unresolved | K-work | `UPDATE OR IGNORE delegated_work SET base_revision=?2, input_json=?3, input_digest=?4, upda` … efb6fc |
| musaic-db/src/delegated_work.rs | 569 | musaic-db::delegated_work | select | delegated_work, library_epoch | index | - | K-work | `SELECT * FROM delegated_work WHERE album_id=?1 AND state='queued' AND library_epoch=(SELEC` … 24ad9c |
| musaic-db/src/delegated_work.rs | 593 | musaic-db::delegated_work | update | delegated_work, library_epoch | index | G7 one unresolved | K-work | `UPDATE OR IGNORE delegated_work SET base_revision=?2, input_json=?3, input_digest=?4, upda` … b0b263 |
| musaic-db/src/delegated_work.rs | 625 | musaic-db::delegated_work | insert | delegation_audit | point | G4 change+audit+outbox+event | - | `INSERT INTO delegation_audit(library_epoch,work_id,operation_id,transition,recorded_at) VA` … 5a8655 |
| musaic-db/src/delegated_work.rs | 631 | musaic-db::delegated_work | insert | delegation_outbox | point | G4 change+audit+outbox+event | - | `INSERT INTO delegation_outbox(sequence,library_epoch,work_id,operation_id) VALUES (?1,?2,?3,?4)` |
| musaic-db/src/delegated_work.rs | 661 | musaic-db::delegated_work | select | delegation_outbox, library_epoch | range | - | - | `SELECT sequence,library_epoch,work_id,operation_id FROM delegation_outbox WHERE library_ep` … 126afe |
| musaic-db/src/delegated_work.rs | 678 | musaic-db::delegated_work | delete | delegation_outbox | range | - | - | `DELETE FROM delegation_outbox WHERE library_epoch=?1 AND sequence<=?2` |
| musaic-db/src/delegated_work.rs | 737 | musaic-db::delegated_work | select | work_replays, library_epoch | point | G5 claim/lease/replay | - | `SELECT request_digest,response_json FROM work_replays WHERE library_epoch=(SELECT epoch FR` … 512431 |
| musaic-db/src/delegated_work.rs | 770 | musaic-db::delegated_work | insert | work_replays, library_epoch | point | G5 claim/lease/replay | - | `INSERT INTO work_replays(library_epoch,principal_id,operation,replay_key,request_digest,re` … e5e9cd |
| musaic-db/src/delegated_work.rs | 831 | musaic-db::delegated_work | update | delegated_work | index | G5 claim/lease/replay | K-work | `UPDATE delegated_work SET state='claimed', revision=revision+1, updated_at=?2, principal_i` … 27aba2 |
| musaic-db/src/delegated_work.rs | 844 | musaic-db::delegated_work | insert | work_attempts | point | G5 claim/lease/replay | - | `INSERT INTO work_attempts(work_id,generation,principal_id,lease_token_hash,started_at,expi` … da444d |
| musaic-db/src/delegated_work.rs | 936 | musaic-db::delegated_work | select | delegated_work | index | G5 claim/lease/replay | K-work | `SELECT * FROM delegated_work WHERE library_epoch=?1 AND state='queued' AND base_revision<>` … 13fbfc |
| musaic-db/src/delegated_work.rs | 971 | musaic-db::delegated_work | update | delegated_work | index | G5 claim/lease/replay | K-work | `UPDATE delegated_work SET state='claimed', revision=revision+1, updated_at=?2, principal_i` … d662b3 |
| musaic-db/src/delegated_work.rs | 987 | musaic-db::delegated_work | insert | work_attempts | point | G5 claim/lease/replay | - | `INSERT INTO work_attempts(work_id,generation,principal_id,lease_token_hash,started_at,expi` … da444d |
| musaic-db/src/delegated_work.rs | 1044 | musaic-db::delegated_work | update | delegated_work | index | G5 claim/lease/replay | K-work | `UPDATE delegated_work SET lease_expires_at=?2,updated_at=?3,revision=revision+1 WHERE id=?1` |
| musaic-db/src/delegated_work.rs | 1048 | musaic-db::delegated_work | update | work_attempts | point | G5 claim/lease/replay | - | `UPDATE work_attempts SET expires_at=?3,last_heartbeat_at=?4 WHERE work_id=?1 AND generation=?2` |
| musaic-db/src/delegated_work.rs | 1070 | musaic-db::delegated_work | select | work_attempts | point | G5 claim/lease/replay | - | `SELECT terminal_reason FROM work_attempts WHERE work_id=?1 AND generation=?2 AND principal` … c2facc |
| musaic-db/src/delegated_work.rs | 1144 | musaic-db::delegated_work | update | work_attempts | point | G5 claim/lease/replay | - | `UPDATE work_attempts SET progress_sequence=?3,stage=?4,completed=?5,total=?6,message=?7, l` … c917b6 |
| musaic-db/src/delegated_work.rs | 1162 | musaic-db::delegated_work | update | delegated_work | index | G6 revision/epoch | K-work | `UPDATE delegated_work SET state='running',revision=revision+1,updated_at=?2 WHERE id=?1 RETURNING *` |
| musaic-db/src/delegated_work.rs | 1226 | musaic-db::delegated_work | update | delegated_work | index | G6 revision/epoch | K-work | `UPDATE delegated_work SET state='awaiting_review',revision=revision+1,updated_at=?2, lease` … fb7258 |
| musaic-db/src/delegated_work.rs | 1264 | musaic-db::delegated_work | insert | work_results | point | G6 revision/epoch | - | `INSERT INTO work_results(id,work_id,input_digest,digest,result_json,validation,created_at)` … bbe649 |
| musaic-db/src/delegated_work.rs | 1297 | musaic-db::delegated_work | update | delegated_work | index | G6 revision/epoch | K-work | `UPDATE delegated_work SET state='awaiting_review',result_id=?2, revision=revision+1,update` … be31b3 |
| musaic-db/src/delegated_work.rs | 1335 | musaic-db::delegated_work | update | delegated_work | point | G6 revision/epoch | - | `UPDATE delegated_work SET result_id=?2,revision=revision+1,updated_at=?3,last_error=NULL W` … 9fada3 |
| musaic-db/src/delegated_work.rs | 1354 | musaic-db::delegated_work | update | work_attempts | point | G5 claim/lease/replay | - | `UPDATE work_attempts SET finished_at=?3,terminal_reason=?4 WHERE work_id=?1 AND generation` … eaf386 |
| musaic-db/src/delegated_work.rs | 1372 | musaic-db::delegated_work | update | delegated_work | index | - | K-work | `UPDATE delegated_work SET state=?2,revision=revision+1,updated_at=?3,available_at=?4, prin` … c85965 |
| musaic-db/src/delegated_work.rs | 1440 | musaic-db::delegated_work | select | delegated_work | index | G5 claim/lease/replay | K-work | `SELECT * FROM delegated_work WHERE lease_expires_at <= ?1 AND (?2 IS NULL OR id=?2)` |
| musaic-db/src/delegated_work.rs | 1552 | musaic-db::delegated_work | select | work_batches, delegated_work | join | - | J1 | `SELECT b.id, b.library_epoch, b.check_id, b.started_at, b.finished_at FROM work_batches b ` … cf4291 |
| musaic-db/src/delegated_work.rs | 1571 | musaic-db::delegated_work | select | delegated_work | aggregate | - | A1 | `SELECT state, count(*) FROM delegated_work WHERE batch_id=?1 GROUP BY state ORDER BY state` |
| musaic-db/src/delegated_work.rs | 1596 | musaic-db::delegated_work | select | delegated_work, agent_pairings, work_attempts | hard | - | H5 | `SELECT w.*, p.name AS holder_name, a.last_heartbeat_at AS heartbeat FROM delegated_work w ` … 3b6841 |
| musaic-db/src/delegated_work.rs | 1621 | musaic-db::delegated_work | update | work_batches | point | - | - | `UPDATE work_batches SET finished_at=?2 WHERE id=?1 AND finished_at IS NULL` |
| musaic-db/src/delegated_work.rs | 1636 | musaic-db::delegated_work | select | delegated_work | index | - | K-work | `SELECT * FROM delegated_work WHERE batch_id=?1 AND state IN ('queued','claimed','running')` … 7df164 |
| musaic-db/src/delegated_work.rs | 1651 | musaic-db::delegated_work | delete | work_batches, delegated_work | join | - | J1 | `DELETE FROM work_batches WHERE NOT EXISTS (SELECT 1 FROM delegated_work w WHERE w.batch_id` … 5b0399 |
| musaic-db/src/delegated_work.rs | 1687 | musaic-db::delegated_work | update | work_results | point | G6 revision/epoch | - | `UPDATE work_results SET validation=?3 WHERE id=?1 AND digest=?2 AND validation<>?3` |
| musaic-db/src/delegated_work.rs | 1705 | musaic-db::delegated_work | update | delegated_work | point | G6 revision/epoch | - | `UPDATE delegated_work SET revision=revision+1,updated_at=?2 WHERE id=?1 RETURNING *` |
| musaic-db/src/delegated_work.rs | 1745 | musaic-db::delegated_work | update | delegated_work | point | G6 revision/epoch | - | `UPDATE delegated_work SET review_reserved=1,revision=revision+1,updated_at=?2 WHERE id=?1 ` … 34ec33 |
| musaic-db/src/delegated_work.rs | 1792 | musaic-db::delegated_work | update | delegated_work | index | G6 revision/epoch | K-work | `UPDATE delegated_work SET review_reserved=0,state=?2,revision=revision+1,updated_at=?3, la` … f17400 |
| musaic-db/src/delegated_work.rs | 1832 | musaic-db::delegated_work | update | delegated_work | index | G6 revision/epoch | K-work | `UPDATE delegated_work SET state='discarded',revision=revision+1,updated_at=?2 WHERE id=?1 ` … c24d0e |
| musaic-db/src/delegated_work.rs | 1862 | musaic-db::delegated_work | update | delegated_work | join | G7 one unresolved | J1 | `UPDATE delegated_work AS candidate SET state='queued',revision=revision+1, updated_at=?2,a` … 00a8b6 |
| musaic-db/src/delegated_work.rs | 1881 | musaic-db::delegated_work | select | delegated_work | range | - | - | `SELECT * FROM delegated_work WHERE review_reserved=1` |
| musaic-db/src/delegated_work.rs | 1897 | musaic-db::delegated_work | update | delegated_work | index | G6 revision/epoch | K-work | `UPDATE delegated_work SET state=?2,review_reserved=0,revision=revision+1, updated_at=?3,la` … 95963b |
| musaic-db/src/delegated_work.rs | 1925 | musaic-db::delegated_work | select | delegated_work, library_epoch | aggregate | - | A1 | `SELECT COUNT(*) FROM delegated_work WHERE lease_expires_at>?1 AND library_epoch=(SELECT ep` … 41b57c |
| musaic-db/src/delegated_work.rs | 1940 | musaic-db::delegated_work | select | delegated_work | index | G8 remove album | K-work | `SELECT * FROM delegated_work WHERE library_epoch=?1 AND state IN {UNRESOLVED} AND (?2 IS N` … f771f0 |
| musaic-db/src/delegated_work.rs | 1949 | musaic-db::delegated_work | update | delegated_work | index | - | K-work | `UPDATE delegated_work SET state='cancelled', review_reserved=0,revision=revision+1, update` … b95d5e |
| musaic-db/src/delegated_work.rs | 1972 | musaic-db::delegated_work | update | library_epoch | point | G12 epoch rotation | - | `UPDATE library_epoch SET epoch=?1,root=?2,root_bound=1 WHERE singleton=1` |
| musaic-db/src/delegated_work.rs | 1978 | musaic-db::delegated_work | delete | delegation_outbox | range | G12 epoch rotation | - | `DELETE FROM delegation_outbox WHERE library_epoch<>?1` |
| musaic-db/src/delegated_work.rs | 1998 | musaic-db::delegated_work | select | library_epoch | point | - | - | `SELECT root FROM library_epoch WHERE singleton=1` |
| musaic-db/src/delegated_work.rs | 2010 | musaic-db::delegated_work | select | library_epoch | point | - | - | `SELECT root_bound, root FROM library_epoch WHERE singleton=1` |
| musaic-db/src/delegated_work.rs | 2028 | musaic-db::delegated_work | update | library_epoch | point | - | - | `UPDATE library_epoch SET root=?1,root_bound=1 WHERE singleton=1` |
| musaic-db/src/delegated_work.sql | 1 | musaic-db::delegated_work | create | library_epoch | point | - | M | `CREATE TABLE library_epoch ( singleton INTEGER PRIMARY KEY CHECK (singleton = 1), epoch TE` … e870e2 |
| musaic-db/src/delegated_work.sql | 8 | musaic-db::delegated_work | create | delegated_work | point | - | M | `CREATE TABLE delegated_work ( id TEXT PRIMARY KEY, schema_version INTEGER NOT NULL DEFAULT` … 403db2 |
| musaic-db/src/delegated_work.sql | 42 | musaic-db::delegated_work | create | delegated_work | index | G7 one unresolved | M | `CREATE UNIQUE INDEX delegated_work_unresolved ON delegated_work(library_epoch, album_id, k` … d2dabe |
| musaic-db/src/delegated_work.sql | 45 | musaic-db::delegated_work | create | delegated_work | index | - | M | `CREATE INDEX delegated_work_eligible ON delegated_work(library_epoch, state, available_at, id)` |
| musaic-db/src/delegated_work.sql | 46 | musaic-db::delegated_work | create | delegated_work | index | - | M | `CREATE INDEX delegated_work_groups ON delegated_work(group_id, id)` |
| musaic-db/src/delegated_work.sql | 47 | musaic-db::delegated_work | create | delegated_work | index | - | M | `CREATE INDEX delegated_work_leases ON delegated_work(lease_expires_at) WHERE lease_expires` … 6943d0 |
| musaic-db/src/delegated_work.sql | 49 | musaic-db::delegated_work | create | work_group_aliases | point | - | M | `CREATE TABLE work_group_aliases ( old_group_id TEXT PRIMARY KEY, group_id TEXT NOT NULL CH` … b279ed |
| musaic-db/src/delegated_work.sql | 54 | musaic-db::delegated_work | create | work_attempts | point | - | M | `CREATE TABLE work_attempts ( work_id TEXT NOT NULL REFERENCES delegated_work(id), generati` … ae49e2 |
| musaic-db/src/delegated_work.sql | 74 | musaic-db::delegated_work | create | work_results | point | - | M | `CREATE TABLE work_results ( id TEXT PRIMARY KEY, work_id TEXT NOT NULL REFERENCES delegate` … faba38 |
| musaic-db/src/delegated_work.sql | 84 | musaic-db::delegated_work | create | work_replays | point | - | M | `CREATE TABLE work_replays ( library_epoch TEXT NOT NULL, principal_id TEXT NOT NULL, opera` … d24b23 |
| musaic-db/src/delegated_work.sql | 94 | musaic-db::delegated_work | create | delegation_audit | point | - | M | `CREATE TABLE delegation_audit ( sequence INTEGER PRIMARY KEY, library_epoch TEXT NOT NULL,` … 06b05d |
| musaic-db/src/delegated_work.sql | 103 | musaic-db::delegated_work | create | delegation_outbox | point | - | M | `CREATE TABLE delegation_outbox ( sequence INTEGER PRIMARY KEY REFERENCES delegation_audit(` … a56098 |
| musaic-db/src/delegation_events.rs | 41 | musaic-db::delegation_events | select | delegated_work | point | G4 change+audit+outbox+event | - | `SELECT kind,state,revision,batch_id FROM delegated_work WHERE id=?1` |
| musaic-db/src/delegation_events.rs | 51 | musaic-db::delegation_events | select | delegation_events | index | G4 change+audit+outbox+event | K-events | `SELECT state FROM delegation_events WHERE work_id=?1 ORDER BY sequence DESC LIMIT 1` |
| musaic-db/src/delegation_events.rs | 65 | musaic-db::delegation_events | insert | delegation_events | index | G4 change+audit+outbox+event | K-events | `INSERT INTO delegation_events (sequence,library_epoch,work_id,event_type,kind,state,revisi` … ab08fe |
| musaic-db/src/delegation_events.rs | 83 | musaic-db::delegation_events | select | delegation_audit | range | G9 one-snapshot read | - | `SELECT sequence FROM delegation_audit WHERE library_epoch=?1 ORDER BY sequence DESC LIMIT 1` |
| musaic-db/src/delegation_events.rs | 95 | musaic-db::delegation_events | select | delegation_event_state | aggregate | G9 one-snapshot read | A1 | `SELECT pruned_through FROM delegation_event_state WHERE singleton=1` |
| musaic-db/src/delegation_events.rs | 111 | musaic-db::delegation_events | select | delegation_events | index | G9 one-snapshot read | K-events | `SELECT COALESCE(MAX(sequence),0) FROM delegation_events WHERE library_epoch=?1 AND committed_at<?2` |
| musaic-db/src/delegation_events.rs | 129 | musaic-db::delegation_events | select | delegation_events | index | G9 one-snapshot read | K-events | `SELECT sequence,library_epoch,work_id,event_type,kind,state,revision,committed_at,batch_id` … 8805d9 |
| musaic-db/src/delegation_events.rs | 170 | musaic-db::delegation_events | select | delegation_events | aggregate | G11 event prune | A1 | `SELECT MAX(sequence) FROM delegation_events WHERE committed_at<?1` |
| musaic-db/src/delegation_events.rs | 178 | musaic-db::delegation_events | delete | delegation_events | index | G11 event prune | K-events | `DELETE FROM delegation_events WHERE committed_at<?1` |
| musaic-db/src/delegation_events.rs | 188 | musaic-db::delegation_events | update | delegation_event_state | point | G11 event prune | - | `UPDATE delegation_event_state SET pruned_through=MAX(pruned_through,?1) WHERE singleton=1` |
| musaic-db/src/delegation_events.rs | 197 | musaic-db::delegation_events | select | delegation_events | aggregate | G12 epoch rotation | A1 | `SELECT MAX(sequence) FROM delegation_events WHERE library_epoch<>?1` |
| musaic-db/src/delegation_events.rs | 203 | musaic-db::delegation_events | delete | delegation_events | range | G12 epoch rotation | - | `DELETE FROM delegation_events WHERE library_epoch<>?1` |
| musaic-db/src/delegation_events.sql | 1 | musaic-db::delegation_events | create | delegation_events | point | - | M | `CREATE TABLE delegation_events ( sequence INTEGER PRIMARY KEY, library_epoch TEXT NOT NULL` … 9a86ce |
| musaic-db/src/delegation_events.sql | 11 | musaic-db::delegation_events | create | delegation_events | index | - | M | `CREATE INDEX delegation_events_epoch ON delegation_events(library_epoch, sequence)` |
| musaic-db/src/delegation_events.sql | 12 | musaic-db::delegation_events | create | delegation_events | index | - | M | `CREATE INDEX delegation_events_age ON delegation_events(committed_at)` |
| musaic-db/src/delegation_events.sql | 13 | musaic-db::delegation_events | create | delegation_events | index | - | M | `CREATE INDEX delegation_events_work ON delegation_events(work_id, sequence)` |
| musaic-db/src/delegation_events.sql | 15 | musaic-db::delegation_events | create | delegation_event_state | point | - | M | `CREATE TABLE delegation_event_state ( singleton INTEGER PRIMARY KEY CHECK (singleton = 1),` … bd1334 |
| musaic-db/src/delegation_events.sql | 19 | musaic-db::delegation_events | insert | delegation_event_state | point | - | M | `INSERT INTO delegation_event_state(singleton, pruned_through) VALUES (1, 0)` |
| musaic-db/src/delegation_events.sql | 21 | musaic-db::delegation_events | create | agent_host_observations | point | - | M | `CREATE TABLE agent_host_observations ( pairing_id TEXT PRIMARY KEY REFERENCES agent_pairin` … 3f876f |
| musaic-db/src/delegation_events.sql | 32 | musaic-db::delegation_events | alter | work_attempts | point | - | M | `ALTER TABLE work_attempts ADD COLUMN last_heartbeat_at INTEGER` |
| musaic-db/src/findings.rs | 93 | musaic-db::findings | insert | check_runs | index | - | K-findings | `INSERT INTO check_runs (check_id, started_at, status, library_path, scope, issue_count) VA` … ff7850 |
| musaic-db/src/findings.rs | 108 | musaic-db::findings | update | check_runs | point | - | - | `UPDATE check_runs SET status='completed', completed_at=?1, issue_count=?2, duration_ms=?3 ` … 4d7272 |
| musaic-db/src/findings.rs | 126 | musaic-db::findings | update | check_runs | point | - | - | `UPDATE check_runs SET status='failed', completed_at=?1, error=?2, issue_count=?3, duration` … ac39fa |
| musaic-db/src/findings.rs | 136 | musaic-db::findings | select | check_runs | point | - | - | `SELECT {RUN_COLS} FROM check_runs WHERE id=?1` |
| musaic-db/src/findings.rs | 146 | musaic-db::findings | select | check_runs | hard | - | H8 | `SELECT {} FROM check_runs cr INNER JOIN (SELECT check_id, MAX(id) AS max_id FROM check_run` … 27ce22 |
| musaic-db/src/findings.rs | 163 | musaic-db::findings | select | check_runs | hard | - | H8 | `SELECT {RUN_COLS} FROM check_runs WHERE id IN (SELECT MAX(id) FROM check_runs WHERE status` … bcf433 |
| musaic-db/src/findings.rs | 173 | musaic-db::findings | select | check_runs | index | - | K-findings | `SELECT {RUN_COLS} FROM check_runs WHERE check_id=?1 ORDER BY id DESC LIMIT ?2` |
| musaic-db/src/findings.rs | 221 | musaic-db::findings | select | check_findings | index | G10 finding upsert/ignore | K-findings | `SELECT id FROM check_findings WHERE check_id=?1 AND album_id IS ?2 AND summary=?3` |
| musaic-db/src/findings.rs | 229 | musaic-db::findings | update | check_findings | index | G10 finding upsert/ignore | K-findings | `UPDATE check_findings SET last_seen_at=?1, severity=?2, detail_json=?3, resolved_at=NULL WHERE id=?4` |
| musaic-db/src/findings.rs | 237 | musaic-db::findings | insert | check_findings | index | G10 finding upsert/ignore | K-findings | `INSERT INTO check_findings (check_id, album_id, severity, summary, detail_json, first_seen` … f22c4a |
| musaic-db/src/findings.rs | 272 | musaic-db::findings | select | check_findings | point | G10 finding upsert/ignore | - | `SELECT album_id, severity FROM check_findings WHERE id=?1 AND ignored_at IS NULL` |
| musaic-db/src/findings.rs | 281 | musaic-db::findings | select | check_findings | index | G10 finding upsert/ignore | K-findings | `SELECT id, ignored_at, ignored_reason, severity FROM check_findings WHERE check_id=?1 AND ` … cc030e |
| musaic-db/src/findings.rs | 306 | musaic-db::findings | update | check_findings | index | G10 finding upsert/ignore | K-findings | `UPDATE check_findings SET ignored_at=?1, ignored_reason=?2 WHERE id=?3` |
| musaic-db/src/findings.rs | 311 | musaic-db::findings | update | check_findings | index | G10 finding upsert/ignore | K-findings | `UPDATE check_findings SET resolved_at=?1 WHERE id=?2` |
| musaic-db/src/findings.rs | 339 | musaic-db::findings | update | check_findings, albums | hard | - | H7 | `UPDATE check_findings SET resolved_at=? WHERE check_id=? AND resolved_at IS NULL AND ignor` … be5f4f |
| musaic-db/src/findings.rs | 382 | musaic-db::findings | update | check_findings, albums | hard | - | H7 | `UPDATE check_findings SET resolved_at=? WHERE check_id=? AND resolved_at IS NULL AND ignor` … cc3149 |
| musaic-db/src/findings.rs | 414 | musaic-db::findings | select | check_findings | point | - | - | `SELECT {FINDING_COLS} FROM check_findings WHERE id=?1` |
| musaic-db/src/findings.rs | 451 | musaic-db::findings | select | check_findings | index | - | K-findings | `SELECT {FINDING_COLS} FROM check_findings` |
| musaic-db/src/findings.rs | 466 | musaic-db::findings | select | check_findings | aggregate | - | A1 | `SELECT check_id, COUNT(*) AS n FROM check_findings WHERE resolved_at IS NULL AND ignored_a` … 25ce45 |
| musaic-db/src/findings.rs | 485 | musaic-db::findings | update | check_findings | index | - | K-findings | `UPDATE check_findings SET ignored_at=?1, ignored_reason=?2 WHERE id=?3` |
| musaic-db/src/findings.rs | 493 | musaic-db::findings | update | check_findings | index | - | K-findings | `UPDATE check_findings SET ignored_at=NULL, ignored_reason=NULL WHERE id=?1` |
| musaic-db/src/findings.rs | 501 | musaic-db::findings | select | check_findings | range | - | - | `SELECT {FINDING_COLS} FROM check_findings ORDER BY id` |
| musaic-db/src/findings.rs | 509 | musaic-db::findings | select | check_runs | range | - | - | `SELECT {RUN_COLS} FROM check_runs ORDER BY id` |
| musaic-db/src/findings.rs | 524 | musaic-db::findings | select | check_findings | index | - | K-findings | `SELECT id FROM check_findings WHERE check_id = ? AND resolved_at IS NULL AND album_id IN ({})` |
| musaic-db/src/fingerprints_ext.rs | 59 | musaic-db::fingerprints_ext | select | track_fingerprints | range | - | - | `SELECT filename, fingerprint, duration_s, acoustid_recording_mbid, acoustid_score, last_co` … ac9031 |
| musaic-db/src/fingerprints_ext.rs | 89 | musaic-db::fingerprints_ext | insert | track_fingerprints | index | - | K-track | `INSERT INTO track_fingerprints (album_id, filename, fingerprint, duration_s, acoustid_reco` … 1303f8 |
| musaic-db/src/fingerprints_ext.rs | 129 | musaic-db::fingerprints_ext | select | (dynamic) | range | - | - | `SELECT filename FROM {table} WHERE album_id = ?1` |
| musaic-db/src/fingerprints_ext.rs | 134 | musaic-db::fingerprints_ext | delete | (dynamic) | point | - | - | `DELETE FROM {table} WHERE album_id = ?1 AND filename = ?2` |
| musaic-db/src/fingerprints_ext.rs | 160 | musaic-db::fingerprints_ext | select | fingerprint_rejects | range | - | - | `SELECT filename, file_signature, fingerprint_impl, rejected_at FROM fingerprint_rejects WH` … 35298f |
| musaic-db/src/fingerprints_ext.rs | 177 | musaic-db::fingerprints_ext | insert | fingerprint_rejects | point | - | - | `INSERT INTO fingerprint_rejects (album_id, filename, file_signature, fingerprint_impl, rej` … 7bb7b2 |
| musaic-db/src/fingerprints_ext.rs | 202 | musaic-db::fingerprints_ext | delete | track_fingerprints | point | - | - | `DELETE FROM track_fingerprints WHERE album_id = ?1 AND filename = ?2` |
| musaic-db/src/fingerprints_ext.rs | 212 | musaic-db::fingerprints_ext | delete | fingerprint_rejects | point | - | - | `DELETE FROM fingerprint_rejects WHERE album_id = ?1 AND filename = ?2` |
| musaic-db/src/fingerprints_ext.rs | 241 | musaic-db::fingerprints_ext | select | albums, track_fingerprints | hard | - | H2 | `SELECT a.id, a.path, a.track_count, COALESCE(fp.fp_count, 0) AS fp_count FROM albums a LEF` … 1f888e |
| musaic-db/src/lib.rs | 117 | musaic-db | pragma | - | point | - | - | `pragma_update(None, "foreign_keys", "ON")?` |
| musaic-db/src/lib.rs | 118 | musaic-db | pragma | - | point | - | - | `pragma_update(None, "synchronous", "FULL")?` |
| musaic-db/src/lib.rs | 168 | musaic-db | pragma | - | point | - | - | `PRAGMA journal_mode` |
| musaic-db/src/lib.rs | 173 | musaic-db | pragma | - | point | - | - | `PRAGMA wal_checkpoint(TRUNCATE)` |
| musaic-db/src/lib.rs | 241 | musaic-db | pragma | - | point | - | - | `pragma_update(None, "journal_mode", "WAL")?` |
| musaic-db/src/lib.rs | 242 | musaic-db | pragma | - | point | - | - | `pragma_update(None, "synchronous", "NORMAL")?` |
| musaic-db/src/lib.rs | 308 | musaic-db | select | albums | range | - | - | `SELECT id, path FROM albums ORDER BY id` |
| musaic-db/src/lib.rs | 317 | musaic-db | select | sqlite_master | point | - | - | `SELECT COUNT(*) FROM sqlite_master` |
| musaic-db/src/lib.rs | 323 | musaic-db | select | sqlite_master | point | - | - | `SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_version')` |
| musaic-db/src/lib.rs | 330 | musaic-db | select | schema_version | point | - | - | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/mb_anchor.rs | 30 | musaic-db::mb_anchor | select | albums | point | - | - | `SELECT mb_release_group_mbid, mb_release_mbid, mb_match_score, mb_last_checked_at FROM alb` … 51020a |
| musaic-db/src/mb_anchor.rs | 64 | musaic-db::mb_anchor | update | albums | point | - | - | `UPDATE albums SET mb_release_group_mbid = ?1, mb_release_mbid = ?2, mb_match_score = ?3, m` … e05f97 |
| musaic-db/src/mb_anchor.rs | 86 | musaic-db::mb_anchor | update | albums, album_blocked_mb_release_groups | join | - | J1 | `UPDATE albums SET mb_release_group_mbid = ?1, mb_release_mbid = ?2, mb_match_score = ?3, m` … 755ecf |
| musaic-db/src/mb_anchor.rs | 105 | musaic-db::mb_anchor | update | albums | point | - | - | `UPDATE albums SET mb_release_group_mbid = NULL, mb_release_mbid = NULL, mb_match_score = N` … 722973 |
| musaic-db/src/mb_anchor.rs | 122 | musaic-db::mb_anchor | insert | album_blocked_mb_release_groups | point | - | - | `INSERT OR IGNORE INTO album_blocked_mb_release_groups (album_id, release_group_mbid, block` … e5e342 |
| musaic-db/src/mb_anchor.rs | 134 | musaic-db::mb_anchor | select | album_blocked_mb_release_groups | range | - | - | `SELECT release_group_mbid FROM album_blocked_mb_release_groups WHERE album_id = ?1` |
| musaic-db/src/mb_anchor.rs | 151 | musaic-db::mb_anchor | select | track_fingerprints | range | - | - | `SELECT filename, acoustid_recording_mbid, acoustid_score FROM track_fingerprints WHERE alb` … 8d9923 |
| musaic-db/src/merge.rs | 219 | musaic-db::merge | select | albums | point | G2 merge | - | `SELECT library_path, missing_since, mb_release_group_mbid, mb_release_mbid, mb_match_score` … ccf2c6 |
| musaic-db/src/merge.rs | 496 | musaic-db::merge | select | check_findings, delegated_work, research_history, check_inputs, agent_proposals, agent_changes | aggregate | G2 merge | A1 | `SELECT (SELECT COUNT(*) FROM check_findings WHERE album_id = ?1 AND resolved_at IS NULL) +` … 54ef33 |
| musaic-db/src/merge.rs | 537 | musaic-db::merge | select | (dynamic) | aggregate | G2 merge | A1 | `SELECT COUNT(*) FROM {table} WHERE album_id = ?1` |
| musaic-db/src/merge.rs | 582 | musaic-db::merge | select | album_blocked_mb_release_groups | point | G2 merge | - | `SELECT EXISTS(SELECT 1 FROM album_blocked_mb_release_groups WHERE album_id = ?1 AND releas` … 2de8b0 |
| musaic-db/src/merge.rs | 631 | musaic-db::merge | insert | album_blocked_mb_release_groups | range | G2 merge | - | `INSERT OR IGNORE INTO album_blocked_mb_release_groups (album_id, release_group_mbid, block` … 6c3f85 |
| musaic-db/src/merge.rs | 640 | musaic-db::merge | update | check_findings | index | G2 merge | K-findings | `UPDATE check_findings SET resolved_at = ? WHERE album_id IN ({in_from}) AND resolved_at IS NULL` |
| musaic-db/src/merge.rs | 654 | musaic-db::merge | delete | check_inputs | range | G2 merge | - | `DELETE FROM check_inputs WHERE album_id IN (?,{in_from})` |
| musaic-db/src/merge.rs | 658 | musaic-db::merge | update | albums | point | G2 merge | - | `UPDATE albums SET mb_release_group_mbid = ?1, mb_release_mbid = ?2, mb_match_score = ?3, m` … dd5b9a |
| musaic-db/src/merge.rs | 664 | musaic-db::merge | delete | albums | hard | G2 merge | H11 | `DELETE FROM albums WHERE id IN ({in_from})` |
| musaic-db/src/migrate.rs | 71 | musaic-db::migrate | alter | track_fingerprints | point | - | M | `ALTER TABLE track_fingerprints ADD COLUMN acoustid_lookup_state TEXT` |
| musaic-db/src/migrate.rs | 72 | musaic-db::migrate | alter | track_fingerprints | point | - | M | `ALTER TABLE track_fingerprints ADD COLUMN acoustid_lookup_failures INTEGER NOT NULL DEFAULT 0` |
| musaic-db/src/migrate.rs | 73 | musaic-db::migrate | alter | track_fingerprints | point | - | M | `ALTER TABLE track_fingerprints ADD COLUMN acoustid_retry_after TEXT` |
| musaic-db/src/migrate.rs | 77 | musaic-db::migrate | update | track_fingerprints | point | - | M | `UPDATE track_fingerprints SET acoustid_lookup_state = 'done' WHERE acoustid_recording_mbid` … dcfac5 |
| musaic-db/src/migrate.rs | 84 | musaic-db::migrate | create | fingerprint_rejects, CASCADE | point | - | M | `CREATE TABLE fingerprint_rejects ( album_id TEXT NOT NULL, filename TEXT NOT NULL, file_si` … cff9b6 |
| musaic-db/src/migrate.rs | 103 | musaic-db::migrate | create | check_inputs | point | - | M | `CREATE TABLE check_inputs ( check_id TEXT NOT NULL, library_path TEXT NOT NULL, album_id T` … d5730a |
| musaic-db/src/migrate.rs | 113 | musaic-db::migrate | create | track_fingerprints | index | - | M | `CREATE INDEX idx_track_fingerprints_inputs ON track_fingerprints( album_id, filename, fing` … 243b8d |
| musaic-db/src/migrate.rs | 126 | musaic-db::migrate | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN track_discs_json TEXT` |
| musaic-db/src/migrate.rs | 129 | musaic-db::migrate | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN tag_disc_total INTEGER` |
| musaic-db/src/migrate.rs | 138 | musaic-db::migrate | create | agent_pairings | point | - | M | `CREATE TABLE agent_pairings ( id TEXT PRIMARY KEY, name TEXT NOT NULL, scopes TEXT NOT NUL` … ec9df8 |
| musaic-db/src/migrate.rs | 148 | musaic-db::migrate | create | agent_policies | point | - | M | `CREATE TABLE agent_policies ( pairing_id TEXT NOT NULL REFERENCES agent_pairings(id), kind` … 26e7be |
| musaic-db/src/migrate.rs | 155 | musaic-db::migrate | create | agent_proposals | point | - | M | `CREATE TABLE agent_proposals ( id TEXT PRIMARY KEY, pairing_id TEXT NOT NULL REFERENCES ag` … 7f965c |
| musaic-db/src/migrate.rs | 167 | musaic-db::migrate | create | agent_approvals | point | - | M | `CREATE TABLE agent_approvals ( id TEXT PRIMARY KEY, pairing_id TEXT NOT NULL REFERENCES ag` … 0e78cd |
| musaic-db/src/migrate.rs | 185 | musaic-db::migrate | create | agent_approvals | index | - | M | `CREATE INDEX idx_agent_approvals_state ON agent_approvals(state)` |
| musaic-db/src/migrate.rs | 191 | musaic-db::migrate | create | agent_changes | point | - | M | `CREATE TABLE agent_changes ( id TEXT PRIMARY KEY, pairing_id TEXT NOT NULL REFERENCES agen` … 0fefa4 |
| musaic-db/src/migrate.rs | 206 | musaic-db::migrate | create | agent_activity | point | - | M | `CREATE TABLE agent_activity ( id INTEGER PRIMARY KEY, pairing_id TEXT NOT NULL, at TEXT NO` … 7e4cbd |
| musaic-db/src/migrate.rs | 213 | musaic-db::migrate | create | agent_activity | index | - | M | `CREATE INDEX idx_agent_activity_pairing ON agent_activity(pairing_id, id)` |
| musaic-db/src/migrate.rs | 244 | musaic-db::migrate | pragma | - | point | - | M | `pragma_update(None, "journal_mode", "DELETE")?` |
| musaic-db/src/migrate.rs | 257 | musaic-db::migrate | pragma | - | point | - | M | `pragma_update(None, "journal_mode", "WAL")?` |
| musaic-db/src/migrate.rs | 258 | musaic-db::migrate | pragma | - | point | - | M | `pragma_update(None, "synchronous", "NORMAL")?` |
| musaic-db/src/migrate.rs | 264 | musaic-db::migrate | insert | schema_version | point | - | M | `INSERT INTO schema_version(version) VALUES (?1)` |
| musaic-db/src/migrate.rs | 286 | musaic-db::migrate | select | schema_version | point | - | M | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/migrate.rs | 327 | musaic-db::migrate | select | schema_version | point | G13 migration step | M | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/migrate.rs | 332 | musaic-db::migrate | alter | track_fingerprints | point | G13 migration step | M | `ALTER TABLE track_fingerprints ADD COLUMN fingerprint_impl TEXT NOT NULL DEFAULT '{FINGERP` … a84507 |
| musaic-db/src/migrate.rs | 334 | musaic-db::migrate | update | schema_version | point | G13 migration step | M | `UPDATE schema_version SET version = 17` |
| musaic-db/src/migrate.rs | 344 | musaic-db::migrate | select | schema_version | point | G13 migration step | M | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/migrate.rs | 351 | musaic-db::migrate | update | schema_version | point | G13 migration step | M | `UPDATE schema_version SET version = 18` |
| musaic-db/src/migrate.rs | 360 | musaic-db::migrate | select | schema_version | point | G13 migration step | M | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/migrate.rs | 367 | musaic-db::migrate | update | schema_version | point | G13 migration step | M | `UPDATE schema_version SET version = 19` |
| musaic-db/src/migrate.rs | 376 | musaic-db::migrate | select | schema_version | point | G13 migration step | M | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/migrate.rs | 383 | musaic-db::migrate | update | schema_version | point | G13 migration step | M | `UPDATE schema_version SET version = 20` |
| musaic-db/src/migrate.rs | 392 | musaic-db::migrate | select | schema_version | point | G13 migration step | M | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/migrate.rs | 399 | musaic-db::migrate | update | schema_version | point | G13 migration step | M | `UPDATE schema_version SET version = 21` |
| musaic-db/src/migrate.rs | 407 | musaic-db::migrate | select | schema_version | point | G13 migration step | M | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/migrate.rs | 414 | musaic-db::migrate | alter | agent_changes | point | G13 migration step | M | `ALTER TABLE agent_changes RENAME TO previous_agent_changes` |
| musaic-db/src/migrate.rs | 415 | musaic-db::migrate | create | agent_changes | point | G13 migration step | M | `CREATE TABLE agent_changes ( id TEXT PRIMARY KEY, pairing_id TEXT REFERENCES agent_pairing` … 821a9e |
| musaic-db/src/migrate.rs | 428 | musaic-db::migrate | insert | agent_changes, previous_agent_changes | hard | G13 migration step | H12 | `INSERT INTO agent_changes SELECT * FROM previous_agent_changes ORDER BY rowid` |
| musaic-db/src/migrate.rs | 429 | musaic-db::migrate | drop | previous_agent_changes | point | G13 migration step | M | `DROP TABLE previous_agent_changes` |
| musaic-db/src/migrate.rs | 430 | musaic-db::migrate | create | agent_changes | index | G13 migration step | M | `CREATE INDEX agent_changes_proposal ON agent_changes(proposal_id)` |
| musaic-db/src/migrate.rs | 435 | musaic-db::migrate | update | schema_version | point | G13 migration step | M | `UPDATE schema_version SET version = 22` |
| musaic-db/src/migrate.rs | 443 | musaic-db::migrate | select | schema_version | point | G13 migration step | M | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/migrate.rs | 451 | musaic-db::migrate | update | schema_version | point | G13 migration step | M | `UPDATE schema_version SET version = 23` |
| musaic-db/src/migrate.rs | 480 | musaic-db::migrate | select | schema_version | point | G13 migration step | M | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/migrate.rs | 486 | musaic-db::migrate | select | sqlite_master | point | G13 migration step | M | `SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='ai_jobs')` |
| musaic-db/src/migrate.rs | 492 | musaic-db::migrate | insert | research_history, ai_jobs | join | G13 migration step | M | `INSERT OR IGNORE INTO research_history (id, album_id, album_path, album_title, job_type, h` … 83e22e |
| musaic-db/src/migrate.rs | 505 | musaic-db::migrate | select | ai_jobs, delegated_work | point | G13 migration step | M | `SELECT * FROM ai_jobs j WHERE NOT EXISTS (SELECT 1 FROM delegated_work w WHERE w.legacy_jo` … a296cc |
| musaic-db/src/migrate.rs | 520 | musaic-db::migrate | delete | settings | point | G13 migration step | M | `DELETE FROM settings WHERE key = ?1` |
| musaic-db/src/migrate.rs | 523 | musaic-db::migrate | drop | - | point | G13 migration step | M | `DROP INDEX IF EXISTS idx_ai_jobs_status` |
| musaic-db/src/migrate.rs | 524 | musaic-db::migrate | drop | - | point | G13 migration step | M | `DROP INDEX IF EXISTS idx_ai_jobs_album` |
| musaic-db/src/migrate.rs | 525 | musaic-db::migrate | drop | - | point | G13 migration step | M | `DROP INDEX IF EXISTS idx_ai_jobs_created` |
| musaic-db/src/migrate.rs | 526 | musaic-db::migrate | drop | ai_jobs | point | G13 migration step | M | `DROP TABLE IF EXISTS ai_jobs` |
| musaic-db/src/migrate.rs | 529 | musaic-db::migrate | update | schema_version | point | G13 migration step | M | `UPDATE schema_version SET version = 24` |
| musaic-db/src/operation_schema.sql | 1 | musaic-db::operation_schema | create | operations | point | - | M | `CREATE TABLE operations ( id TEXT PRIMARY KEY, principal_id TEXT NOT NULL REFERENCES agent` … 80d3f4 |
| musaic-db/src/operation_schema.sql | 27 | musaic-db::operation_schema | create | operations | index | - | M | `CREATE INDEX operations_active ON operations (library_epoch, state) WHERE finished_at IS NULL` |
| musaic-db/src/operation_schema.sql | 30 | musaic-db::operation_schema | create | mcp_tasks | point | - | M | `CREATE TABLE mcp_tasks ( id TEXT PRIMARY KEY, operation_id TEXT NOT NULL UNIQUE REFERENCES` … b182e0 |
| musaic-db/src/operation_schema.sql | 41 | musaic-db::operation_schema | create | mcp_tasks | index | - | M | `CREATE INDEX mcp_tasks_retention ON mcp_tasks (expires_at) WHERE expires_at IS NOT NULL AN` … 317801 |
| musaic-db/src/operation_schema.sql | 44 | musaic-db::operation_schema | create | mcp_task_inputs | point | - | M | `CREATE TABLE mcp_task_inputs ( task_id TEXT NOT NULL REFERENCES mcp_tasks(id), input_key T` … 6633a1 |
| musaic-db/src/python_chain.rs | 67 | musaic-db::python_chain | select | schema_version | point | G13 migration step | M | `SELECT version FROM schema_version LIMIT 1` |
| musaic-db/src/python_chain.rs | 92 | musaic-db::python_chain | update | schema_version | point | G13 migration step | M | `UPDATE schema_version SET version = ?1` |
| musaic-db/src/renames.rs | 90 | musaic-db::renames | pragma | - | hard | G3 re-key | H10 | `PRAGMA defer_foreign_keys = ON` |
| musaic-db/src/renames.rs | 92 | musaic-db::renames | update | albums | hard | G1 scan save; G3 re-key | H10 | `UPDATE albums SET id = ?1, path = ?2, dir_name = ?3 WHERE id = ?4` |
| musaic-db/src/renames.rs | 97 | musaic-db::renames | update | (dynamic) | range | G1 scan save; G3 re-key | - | `UPDATE {table} SET album_id = ?1 WHERE album_id = ?2` |
| musaic-db/src/renames.rs | 135 | musaic-db::renames | update | agent_proposals | range | G3 re-key | - | `UPDATE agent_proposals SET album_id = ?1, expires_at = min(expires_at, created_at) WHERE a` … ebbe2d |
| musaic-db/src/renames.rs | 140 | musaic-db::renames | update | agent_changes | hard | G3 re-key | H9 | `UPDATE agent_changes SET album_id = CASE WHEN album_id = ?2 THEN ?1 ELSE album_id END, aft` … 8a2ac6 |
| musaic-db/src/renames.rs | 161 | musaic-db::renames | update | delegated_work | index | G1 scan save; G3 re-key | K-work | `UPDATE delegated_work SET album_id = ?1 WHERE album_id = ?2 AND legacy_job_id IS NULL` |
| musaic-db/src/renames.rs | 165 | musaic-db::renames | update | delegated_work | index | G1 scan save; G3 re-key | K-work | `UPDATE delegated_work SET album_id = ?1 WHERE album_id = ?2` |
| musaic-db/src/renames.rs | 169 | musaic-db::renames | update | research_history | index | G1 scan save; G3 re-key | K-history | `UPDATE research_history SET album_id = ?1 WHERE album_id = ?2` |
| musaic-db/src/renames.rs | 195 | musaic-db::renames | select | albums | index | G1 scan save; G3 re-key | K-albums | `SELECT EXISTS(SELECT 1 FROM albums WHERE id = ?1 OR path = ?2)` |
| musaic-db/src/renames.rs | 204 | musaic-db::renames | select | (dynamic) | range | G3 re-key | - | `SELECT EXISTS(SELECT 1 FROM {table} WHERE album_id = ?1)` |
| musaic-db/src/renames.rs | 231 | musaic-db::renames | insert | track_tags | range | G2 merge | - | `INSERT OR IGNORE INTO track_tags (album_id, filename, tag, created_at) SELECT album_id, ?1` … f046da |
| musaic-db/src/renames.rs | 237 | musaic-db::renames | delete | track_tags | range | G2 merge | - | `DELETE FROM track_tags WHERE album_id = ?1 AND filename = ?2` |
| musaic-db/src/renames.rs | 328 | musaic-db::renames | insert | track_tags | range | G2 merge | - | `INSERT OR IGNORE INTO track_tags (album_id, filename, tag, created_at) SELECT :ia, :in, ta` … 7b75b7 |
| musaic-db/src/renames.rs | 334 | musaic-db::renames | delete | track_tags | range | G2 merge | - | `DELETE FROM track_tags WHERE album_id = :fa AND filename = :fn` |
| musaic-db/src/renames.rs | 340 | musaic-db::renames | delete | (dynamic) | join | G2 merge | J1 | `DELETE FROM {table} WHERE album_id = :ia AND filename = :in AND EXISTS (SELECT 1 FROM {tab` … 1a9b26 |
| musaic-db/src/renames.rs | 347 | musaic-db::renames | update | (dynamic) | range | G2 merge | - | `UPDATE {table} SET album_id = :ia, filename = :in WHERE album_id = :fa AND filename = :fn` |
| musaic-db/src/renames.rs | 371 | musaic-db::renames | select | track_tags | range | G2 merge | - | `SELECT filename, tag FROM track_tags WHERE album_id = ?1 ORDER BY filename, tag` |
| musaic-db/src/renames.rs | 404 | musaic-db::renames | select | albums | point | - | - | `SELECT id, path, dir_name, album_artist, artist, dir_artist, title, year, is_compilation, ` … 45c01d |
| musaic-db/src/renames.rs | 442 | musaic-db::renames | select | albums | point | - | - | `SELECT path, library_path, missing_since FROM albums WHERE id = ?1` |
| musaic-db/src/renames.rs | 458 | musaic-db::renames | select | albums | point | - | - | `SELECT path FROM albums WHERE id = ?1` |
| musaic-db/src/research_history.rs | 108 | musaic-db::research_history | select | research_history | point | - | - | `SELECT * FROM research_history WHERE id = ?1` |
| musaic-db/src/research_history.rs | 139 | musaic-db::research_history | select | research_history | json | - | N1 | `SELECT * FROM research_history WHERE {predicate} AND (?1 IS NULL OR status IN (SELECT valu` … fb89c1 |
| musaic-db/src/research_history.rs | 151 | musaic-db::research_history | delete | research_history | point | - | - | `DELETE FROM research_history WHERE id = ?1` |
| musaic-db/src/research_history.rs | 164 | musaic-db::research_history | delete | research_history | json | - | N1 | `DELETE FROM research_history WHERE {HISTORY_ONLY} AND status IN (SELECT value FROM json_each(?1))` |
| musaic-db/src/research_history.rs | 175 | musaic-db::research_history | update | research_history | index | - | K-history | `UPDATE research_history SET album_id = ?1 WHERE album_id = ?2` |
| musaic-db/src/research_history.rs | 188 | musaic-db::research_history | insert | research_history | point | - | - | `INSERT OR IGNORE INTO research_history (id, album_id, album_path, album_title, job_type, h` … b786a2 |
| musaic-db/src/research_history.rs | 213 | musaic-db::research_history | select | delegated_work | index | - | K-work | `SELECT EXISTS(SELECT 1 FROM delegated_work WHERE legacy_job_id = ?1)` |
| musaic-db/src/research_jobs.rs | 18 | musaic-db::research_jobs | select | delegated_work | index | - | K-work | `SELECT * FROM delegated_work WHERE group_id=?1 OR legacy_job_id=?2 ORDER BY created_at,id` |
| musaic-db/src/research_jobs.rs | 31 | musaic-db::research_jobs | with | delegated_work, groups | hard | - | H3 | `WITH groups AS ( SELECT group_id, {STATUS} AS group_status, max(created_at) AS newest FROM` … b0dd8d |
| musaic-db/src/research_jobs.rs | 47 | musaic-db::research_jobs | select | delegated_work, library_epoch | index | - | K-work | `SELECT group_id FROM delegated_work WHERE album_id=?1 AND library_epoch=(SELECT epoch FROM` … 757d53 |
| musaic-db/src/research_jobs.rs | 55 | musaic-db::research_jobs | with | delegated_work, library_epoch, jobs | hard | - | H3 | `WITH jobs(status) AS ( SELECT {STATUS} FROM delegated_work WHERE library_epoch=(SELECT epo` … 63cc40 |
| musaic-db/src/research_jobs.rs | 89 | musaic-db::research_jobs | select | delegated_work, research_history | aggregate | - | A1 | `SELECT (SELECT count(*) FROM delegated_work WHERE state IN {states}) + (SELECT count(*) FR` … 3c3e6a |
| musaic-db/src/research_jobs.rs | 116 | musaic-db::research_jobs | delete | research_history | join | - | J1 | `DELETE FROM research_history WHERE {} AND {history}` |
| musaic-db/src/research_jobs.rs | 123 | musaic-db::research_jobs | select | delegated_work | range | - | - | `SELECT id, legacy_job_id FROM delegated_work WHERE state IN {states} ORDER BY id` |
| musaic-db/src/research_jobs.rs | 180 | musaic-db::research_jobs | delete | work_attempts | range | - | - | `DELETE FROM work_attempts WHERE work_id=?1` |
| musaic-db/src/research_jobs.rs | 181 | musaic-db::research_jobs | delete | work_results | range | - | - | `DELETE FROM work_results WHERE work_id=?1` |
| musaic-db/src/research_jobs.rs | 186 | musaic-db::research_jobs | delete | work_replays | hard | - | H4 | `DELETE FROM work_replays WHERE coalesce(json_extract(response_json,'$.work_id'), json_extr` … 672a30 |
| musaic-db/src/research_jobs.rs | 194 | musaic-db::research_jobs | delete | delegated_work | index | - | K-work | `DELETE FROM delegated_work WHERE id=?1` |
| musaic-db/src/research_jobs.rs | 200 | musaic-db::research_jobs | delete | research_history | join | - | J1 | `DELETE FROM research_history WHERE id=?1 AND {}` |
| musaic-db/src/research_jobs.rs | 208 | musaic-db::research_jobs | delete | work_group_aliases, delegated_work | join | - | J1 | `DELETE FROM work_group_aliases WHERE group_id NOT IN (SELECT group_id FROM delegated_work)` |
| musaic-db/src/research_v24.sql | 1 | musaic-db::research_v24 | create | research_history | point | - | M | `CREATE TABLE IF NOT EXISTS research_history ( id TEXT PRIMARY KEY, album_id TEXT NOT NULL,` … d18e74 |
| musaic-db/src/research_v24.sql | 19 | musaic-db::research_v24 | create | research_history | index | - | M | `CREATE INDEX IF NOT EXISTS research_history_album ON research_history(album_id)` |
| musaic-db/src/research_v24.sql | 20 | musaic-db::research_v24 | create | research_history | index | - | M | `CREATE INDEX IF NOT EXISTS research_history_created ON research_history(created_at, id)` |
| musaic-db/src/research_v24.sql | 22 | musaic-db::research_v24 | create | work_batches | point | - | M | `CREATE TABLE IF NOT EXISTS work_batches ( id TEXT PRIMARY KEY, library_epoch TEXT NOT NULL` … b16a1e |
| musaic-db/src/research_v24.sql | 29 | musaic-db::research_v24 | create | work_batches | index | - | M | `CREATE INDEX IF NOT EXISTS work_batches_epoch ON work_batches(library_epoch, started_at)` |
| musaic-db/src/research_v24.sql | 31 | musaic-db::research_v24 | alter | delegated_work | point | - | M | `ALTER TABLE delegated_work ADD COLUMN batch_id TEXT REFERENCES work_batches(id)` |
| musaic-db/src/research_v24.sql | 32 | musaic-db::research_v24 | create | delegated_work | index | - | M | `CREATE INDEX IF NOT EXISTS delegated_work_batch ON delegated_work(batch_id, state, id) WHE` … 0ba176 |
| musaic-db/src/research_v24.sql | 35 | musaic-db::research_v24 | alter | delegation_events | point | - | M | `ALTER TABLE delegation_events ADD COLUMN batch_id TEXT` |
| musaic-db/src/research_v24.sql | 37 | musaic-db::research_v24 | create | work_replays_v24 | point | G13 migration step | M | `CREATE TABLE work_replays_v24 ( library_epoch TEXT NOT NULL, principal_id TEXT NOT NULL, o` … 20d9b8 |
| musaic-db/src/research_v24.sql | 46 | musaic-db::research_v24 | insert | work_replays_v24, work_replays | range | G13 migration step | M | `INSERT INTO work_replays_v24 SELECT * FROM work_replays` |
| musaic-db/src/research_v24.sql | 47 | musaic-db::research_v24 | drop | work_replays | point | G13 migration step | M | `DROP TABLE work_replays` |
| musaic-db/src/research_v24.sql | 48 | musaic-db::research_v24 | alter | work_replays_v24 | point | G13 migration step | M | `ALTER TABLE work_replays_v24 RENAME TO work_replays` |
| musaic-db/src/review.rs | 70 | musaic-db::review | select | sqlite_schema | point | G9 one-snapshot read | - | `SELECT COUNT(*) FROM sqlite_schema` |
| musaic-db/src/review.rs | 88 | musaic-db::review | select | albums | index | G9 one-snapshot read | K-albums | `SELECT id, dir_name, title, artist, album_artist, dir_artist, album_artist_sort, artist_so` … 70bc19 |
| musaic-db/src/review.rs | 122 | musaic-db::review | select | delegated_work, albums, work_results | join | G9 one-snapshot read | J1 | `SELECT w.id, w.group_id, w.album_id, w.kind, w.state, json_extract(r.result_json, '$.outco` … ebfd40 |
| musaic-db/src/review.rs | 146 | musaic-db::review | select | agent_approvals, agent_proposals | join | G9 one-snapshot read | J1 | `SELECT a.id, a.action, p.album_id, a.expires_at FROM agent_approvals a LEFT JOIN agent_pro` … 7184a0 |
| musaic-db/src/schema_migrations.rs | 11 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN dir_artist TEXT` |
| musaic-db/src/schema_migrations.rs | 12 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN dir_album TEXT` |
| musaic-db/src/schema_migrations.rs | 13 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN is_compilation INTEGER NOT NULL DEFAULT 0` |
| musaic-db/src/schema_migrations.rs | 14 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN disc_number INTEGER` |
| musaic-db/src/schema_migrations.rs | 15 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN disc_total INTEGER` |
| musaic-db/src/schema_migrations.rs | 21 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN sample_rate INTEGER` |
| musaic-db/src/schema_migrations.rs | 22 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN bits_per_sample INTEGER` |
| musaic-db/src/schema_migrations.rs | 23 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN channels INTEGER` |
| musaic-db/src/schema_migrations.rs | 30 | musaic-db::schema_migrations | create | ai_jobs | point | - | M | `CREATE TABLE IF NOT EXISTS ai_jobs ( id TEXT PRIMARY KEY, album_id TEXT NOT NULL, album_pa` … c23725 |
| musaic-db/src/schema_migrations.rs | 47 | musaic-db::schema_migrations | create | ai_jobs | index | - | M | `CREATE INDEX IF NOT EXISTS idx_ai_jobs_status ON ai_jobs(status)` |
| musaic-db/src/schema_migrations.rs | 48 | musaic-db::schema_migrations | create | ai_jobs | index | - | M | `CREATE INDEX IF NOT EXISTS idx_ai_jobs_album ON ai_jobs(album_id)` |
| musaic-db/src/schema_migrations.rs | 49 | musaic-db::schema_migrations | create | ai_jobs | index | - | M | `CREATE INDEX IF NOT EXISTS idx_ai_jobs_created ON ai_jobs(created_at)` |
| musaic-db/src/schema_migrations.rs | 55 | musaic-db::schema_migrations | create | settings | point | - | M | `CREATE TABLE IF NOT EXISTS settings ( key TEXT PRIMARY KEY, value TEXT NOT NULL )` |
| musaic-db/src/schema_migrations.rs | 65 | musaic-db::schema_migrations | create | check_runs | point | - | M | `CREATE TABLE IF NOT EXISTS check_runs ( id INTEGER PRIMARY KEY AUTOINCREMENT, check_id TEX` … 3d5f9d |
| musaic-db/src/schema_migrations.rs | 78 | musaic-db::schema_migrations | create | check_runs | index | - | M | `CREATE INDEX IF NOT EXISTS idx_check_runs_check ON check_runs(check_id, started_at DESC)` |
| musaic-db/src/schema_migrations.rs | 80 | musaic-db::schema_migrations | create | check_findings | point | - | M | `CREATE TABLE IF NOT EXISTS check_findings ( id INTEGER PRIMARY KEY AUTOINCREMENT, check_id` … 373da3 |
| musaic-db/src/schema_migrations.rs | 95 | musaic-db::schema_migrations | create | check_findings | index | - | M | `CREATE INDEX IF NOT EXISTS idx_findings_check ON check_findings(check_id, resolved_at, ignored_at)` |
| musaic-db/src/schema_migrations.rs | 96 | musaic-db::schema_migrations | create | check_findings | index | - | M | `CREATE INDEX IF NOT EXISTS idx_findings_album ON check_findings(album_id)` |
| musaic-db/src/schema_migrations.rs | 97 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN track_numbers_json TEXT` |
| musaic-db/src/schema_migrations.rs | 103 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN mb_release_group_mbid TEXT` |
| musaic-db/src/schema_migrations.rs | 104 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN mb_release_mbid TEXT` |
| musaic-db/src/schema_migrations.rs | 105 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN mb_match_score INTEGER` |
| musaic-db/src/schema_migrations.rs | 106 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN mb_last_checked_at TEXT` |
| musaic-db/src/schema_migrations.rs | 108 | musaic-db::schema_migrations | create | track_fingerprints | point | - | M | `CREATE TABLE IF NOT EXISTS track_fingerprints ( album_id TEXT NOT NULL, filename TEXT NOT ` … 10bcb2 |
| musaic-db/src/schema_migrations.rs | 120 | musaic-db::schema_migrations | create | track_fingerprints | index | - | M | `CREATE INDEX IF NOT EXISTS idx_track_fingerprints_recording ON track_fingerprints(acoustid` … 979b0c |
| musaic-db/src/schema_migrations.rs | 126 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN album_artist_sort TEXT` |
| musaic-db/src/schema_migrations.rs | 127 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN artist_sort TEXT` |
| musaic-db/src/schema_migrations.rs | 128 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN album_sort TEXT` |
| musaic-db/src/schema_migrations.rs | 135 | musaic-db::schema_migrations | create | track_tags | point | - | M | `CREATE TABLE IF NOT EXISTS track_tags ( album_id TEXT NOT NULL, filename TEXT NOT NULL, ta` … a8599a |
| musaic-db/src/schema_migrations.rs | 144 | musaic-db::schema_migrations | create | track_tags | index | - | M | `CREATE INDEX IF NOT EXISTS idx_track_tags_tag ON track_tags(tag)` |
| musaic-db/src/schema_migrations.rs | 151 | musaic-db::schema_migrations | create | tag_vocabulary | hard | - | H14 | `CREATE TABLE IF NOT EXISTS tag_vocabulary ( tag TEXT PRIMARY KEY COLLATE NOCASE, descripti` … 7b47d8 |
| musaic-db/src/schema_migrations.rs | 159 | musaic-db::schema_migrations | create | tag_vocabulary | index | - | M | `CREATE INDEX IF NOT EXISTS idx_tag_vocabulary_sort ON tag_vocabulary(sort_order, tag)` |
| musaic-db/src/schema_migrations.rs | 164 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN track_artists_json TEXT` |
| musaic-db/src/schema_migrations.rs | 168 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN metadata_ai_acted_on_at TEXT` |
| musaic-db/src/schema_migrations.rs | 173 | musaic-db::schema_migrations | create | album_blocked_mb_release_groups | point | - | M | `CREATE TABLE IF NOT EXISTS album_blocked_mb_release_groups ( album_id TEXT NOT NULL, relea` … fecf9d |
| musaic-db/src/schema_migrations.rs | 185 | musaic-db::schema_migrations | update | check_findings | hard | - | H13 | `UPDATE check_findings SET resolved_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE resolv` … 6b7349 |
| musaic-db/src/schema_migrations.rs | 197 | musaic-db::schema_migrations | alter | albums | point | - | M | `ALTER TABLE albums ADD COLUMN missing_since TEXT` |
| musaic-db/src/schema_migrations.rs | 201 | musaic-db::schema_migrations | alter | ai_jobs | point | - | M | `ALTER TABLE ai_jobs ADD COLUMN attach_cover INTEGER NOT NULL DEFAULT 1` |
| musaic-db/src/schema_v16.rs | 8 | musaic-db::schema_v16 | create | schema_version | point | - | M | `CREATE TABLE IF NOT EXISTS schema_version ( version INTEGER PRIMARY KEY )` |
| musaic-db/src/schema_v16.rs | 13 | musaic-db::schema_v16 | create | libraries | point | - | M | `CREATE TABLE IF NOT EXISTS libraries ( path TEXT PRIMARY KEY, scanned_at TEXT NOT NULL DEFAULT '' )` |
| musaic-db/src/schema_v16.rs | 19 | musaic-db::schema_v16 | create | albums | point | - | M | `CREATE TABLE IF NOT EXISTS albums ( id TEXT PRIMARY KEY, library_path TEXT NOT NULL, path ` … 3855e8 |
| musaic-db/src/schema_v16.rs | 90 | musaic-db::schema_v16 | create | albums | index | - | M | `CREATE INDEX IF NOT EXISTS idx_albums_library ON albums(library_path)` |
| musaic-db/src/schema_v16.rs | 92 | musaic-db::schema_v16 | create | ai_jobs | point | - | M | `CREATE TABLE IF NOT EXISTS ai_jobs ( id TEXT PRIMARY KEY, album_id TEXT NOT NULL, album_pa` … 12b0aa |
| musaic-db/src/schema_v16.rs | 115 | musaic-db::schema_v16 | create | ai_jobs | index | - | M | `CREATE INDEX IF NOT EXISTS idx_ai_jobs_status ON ai_jobs(status)` |
| musaic-db/src/schema_v16.rs | 116 | musaic-db::schema_v16 | create | ai_jobs | index | - | M | `CREATE INDEX IF NOT EXISTS idx_ai_jobs_album ON ai_jobs(album_id)` |
| musaic-db/src/schema_v16.rs | 117 | musaic-db::schema_v16 | create | ai_jobs | index | - | M | `CREATE INDEX IF NOT EXISTS idx_ai_jobs_created ON ai_jobs(created_at)` |
| musaic-db/src/schema_v16.rs | 119 | musaic-db::schema_v16 | create | settings | point | - | M | `CREATE TABLE IF NOT EXISTS settings ( key TEXT PRIMARY KEY, value TEXT NOT NULL )` |
| musaic-db/src/schema_v16.rs | 125 | musaic-db::schema_v16 | create | check_runs | point | - | M | `CREATE TABLE IF NOT EXISTS check_runs ( id INTEGER PRIMARY KEY AUTOINCREMENT, check_id TEX` … 3d5f9d |
| musaic-db/src/schema_v16.rs | 138 | musaic-db::schema_v16 | create | check_runs | index | - | M | `CREATE INDEX IF NOT EXISTS idx_check_runs_check ON check_runs(check_id, started_at DESC)` |
| musaic-db/src/schema_v16.rs | 140 | musaic-db::schema_v16 | create | check_findings | point | - | M | `CREATE TABLE IF NOT EXISTS check_findings ( id INTEGER PRIMARY KEY AUTOINCREMENT, check_id` … 373da3 |
| musaic-db/src/schema_v16.rs | 155 | musaic-db::schema_v16 | create | check_findings | index | - | M | `CREATE INDEX IF NOT EXISTS idx_findings_check ON check_findings(check_id, resolved_at, ignored_at)` |
| musaic-db/src/schema_v16.rs | 156 | musaic-db::schema_v16 | create | check_findings | index | - | M | `CREATE INDEX IF NOT EXISTS idx_findings_album ON check_findings(album_id)` |
| musaic-db/src/schema_v16.rs | 158 | musaic-db::schema_v16 | create | track_fingerprints | point | - | M | `CREATE TABLE IF NOT EXISTS track_fingerprints ( album_id TEXT NOT NULL, filename TEXT NOT ` … 10bcb2 |
| musaic-db/src/schema_v16.rs | 170 | musaic-db::schema_v16 | create | track_fingerprints | index | - | M | `CREATE INDEX IF NOT EXISTS idx_track_fingerprints_recording ON track_fingerprints(acoustid` … 979b0c |
| musaic-db/src/schema_v16.rs | 172 | musaic-db::schema_v16 | create | track_tags | point | - | M | `CREATE TABLE IF NOT EXISTS track_tags ( album_id TEXT NOT NULL, filename TEXT NOT NULL, ta` … a8599a |
| musaic-db/src/schema_v16.rs | 181 | musaic-db::schema_v16 | create | track_tags | index | - | M | `CREATE INDEX IF NOT EXISTS idx_track_tags_tag ON track_tags(tag)` |
| musaic-db/src/schema_v16.rs | 183 | musaic-db::schema_v16 | create | tag_vocabulary | hard | - | H14 | `CREATE TABLE IF NOT EXISTS tag_vocabulary ( tag TEXT PRIMARY KEY COLLATE NOCASE, descripti` … 7b47d8 |
| musaic-db/src/schema_v16.rs | 191 | musaic-db::schema_v16 | create | tag_vocabulary | index | - | M | `CREATE INDEX IF NOT EXISTS idx_tag_vocabulary_sort ON tag_vocabulary(sort_order, tag)` |
| musaic-db/src/schema_v16.rs | 193 | musaic-db::schema_v16 | create | album_blocked_mb_release_groups | point | - | M | `CREATE TABLE IF NOT EXISTS album_blocked_mb_release_groups ( album_id TEXT NOT NULL, relea` … fecf9d |
| musaic-db/src/settings.rs | 44 | musaic-db::settings | select | settings | point | - | - | `SELECT value FROM settings WHERE key = ?1` |
| musaic-db/src/settings.rs | 52 | musaic-db::settings | insert | settings | point | - | - | `INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ex` … 1afecc |
| musaic-db/src/settings.rs | 61 | musaic-db::settings | delete | settings | point | - | - | `DELETE FROM settings WHERE key = ?1` |
| musaic-db/src/track_tags.rs | 82 | musaic-db::track_tags | insert | track_tags | index | - | K-track | `INSERT OR IGNORE INTO track_tags (album_id, filename, tag, created_at) VALUES (?1, ?2, ?3, ?4)` |
| musaic-db/src/track_tags.rs | 102 | musaic-db::track_tags | delete | track_tags | index | - | K-track | `DELETE FROM track_tags WHERE album_id = ?1 AND filename = ?2 AND tag = ?3` |
| musaic-db/src/track_tags.rs | 129 | musaic-db::track_tags | select | track_tags | aggregate | - | A1 | `SELECT tag, COUNT(DISTINCT filename) AS n FROM track_tags WHERE album_id = ?1 GROUP BY tag` … e44c49 |
| musaic-db/src/track_tags.rs | 144 | musaic-db::track_tags | select | track_tags | index | - | K-track | `SELECT album_id, filename FROM track_tags WHERE tag = ?1 ORDER BY album_id, filename` |
| musaic-db/src/track_tags.rs | 153 | musaic-db::track_tags | select | track_tags | aggregate | - | A1 | `SELECT tag, COUNT(*) AS n FROM track_tags GROUP BY tag ORDER BY n DESC, tag ASC` |
| musaic-db/src/track_tags.rs | 176 | musaic-db::track_tags | insert | track_tags | index | - | K-track | `INSERT OR IGNORE INTO track_tags (album_id, filename, tag, created_at) VALUES (?1, ?2, ?3, ?4)` |
| musaic-db/src/track_tags.rs | 192 | musaic-db::track_tags | delete | track_tags | index | - | K-track | `DELETE FROM track_tags WHERE album_id = ?1 AND tag = ?2` |
| musaic-db/src/track_tags.rs | 209 | musaic-db::track_tags | delete | track_tags | index | G17 sidecar import / tag replace | K-track | `DELETE FROM track_tags WHERE album_id = ?1` |
| musaic-db/src/track_tags.rs | 220 | musaic-db::track_tags | insert | track_tags | index | G17 sidecar import / tag replace | K-track | `INSERT OR IGNORE INTO track_tags (album_id, filename, tag, created_at) VALUES (?1, ?2, ?3, ?4)` |
| musaic-db/src/track_tags.rs | 244 | musaic-db::track_tags | select | track_tags | aggregate | - | A1 | `SELECT tag, COUNT(*) AS n FROM track_tags GROUP BY tag` |
| musaic-db/src/track_tags.rs | 253 | musaic-db::track_tags | select | tag_vocabulary | index | - | K-vocab | `SELECT tag, description, color, sort_order, created_at FROM tag_vocabulary ORDER BY sort_o` … 5a8c6a |
| musaic-db/src/track_tags.rs | 282 | musaic-db::track_tags | select | tag_vocabulary | range | - | - | `SELECT tag FROM tag_vocabulary ORDER BY tag COLLATE BINARY` |
| musaic-db/src/track_tags.rs | 361 | musaic-db::track_tags | select | tag_vocabulary | aggregate | - | A1 | `SELECT COALESCE(MAX(sort_order), -1) + 1 AS n FROM tag_vocabulary` |
| musaic-db/src/track_tags.rs | 367 | musaic-db::track_tags | insert | tag_vocabulary | hard | - | H14 | `INSERT OR IGNORE INTO tag_vocabulary (tag, description, color, sort_order, created_at) VAL` … 725e6b |
| musaic-db/src/track_tags.rs | 416 | musaic-db::track_tags | update | tag_vocabulary | point | G16 vocabulary change | - | `UPDATE tag_vocabulary SET {} WHERE tag = ? COLLATE BINARY` |
| musaic-db/src/track_tags.rs | 456 | musaic-db::track_tags | select | track_tags | range | G16 vocabulary change | - | `SELECT album_id, filename, tag, created_at FROM track_tags` |
| musaic-db/src/track_tags.rs | 483 | musaic-db::track_tags | insert | track_tags | index | G16 vocabulary change | K-track | `INSERT OR IGNORE INTO track_tags (album_id, filename, tag, created_at) VALUES (?1, ?2, ?3, ?4)` |
| musaic-db/src/track_tags.rs | 487 | musaic-db::track_tags | delete | track_tags | index | G16 vocabulary change | K-track | `DELETE FROM track_tags WHERE album_id = ?1 AND filename = ?2 AND tag = ?3` |
| musaic-db/src/track_tags.rs | 574 | musaic-db::track_tags | update | tag_vocabulary | point | G16 vocabulary change | - | `UPDATE tag_vocabulary SET tag = ?1 WHERE tag = ?2 COLLATE BINARY` |
| musaic-db/src/track_tags.rs | 624 | musaic-db::track_tags | delete | track_tags | index | G16 vocabulary change | K-track | `DELETE FROM track_tags WHERE album_id = ?1 AND filename = ?2 AND tag = ?3` |
| musaic-db/src/track_tags.rs | 636 | musaic-db::track_tags | delete | tag_vocabulary | point | G16 vocabulary change | - | `DELETE FROM tag_vocabulary WHERE tag = ?1 COLLATE BINARY` |
| musaic-db/src/track_tags.rs | 726 | musaic-db::track_tags | delete | tag_vocabulary | point | G16 vocabulary change | - | `DELETE FROM tag_vocabulary WHERE tag = ?1 COLLATE BINARY` |
| musaic-db/src/track_tags.rs | 761 | musaic-db::track_tags | select | albums | point | - | - | `SELECT id, path, missing_since FROM albums WHERE id IN ({placeholders})` |
| musaic-db/src/track_tags.rs | 772 | musaic-db::track_tags | select | track_tags | point | - | - | `SELECT EXISTS(SELECT 1 FROM track_tags WHERE album_id = ?1 AND filename = ?2)` |
| musaic-fsops/src/multi_disc.rs | 71 | musaic-fsops::multi_disc | select | albums | index | - | K-albums | `SELECT id, path, dir_name, dir_artist, dir_album, is_compilation, disc_number, disc_total,` … 465d65 |
| musaic-fsops/src/multi_disc.rs | 1720 | musaic-fsops::multi_disc | select | albums | point | - | - | `SELECT library_path FROM albums WHERE id = ?1` |
| musaic-fsops/src/multi_disc.rs | 1912 | musaic-fsops::multi_disc | select | albums | point | - | - | `SELECT mb_release_group_mbid FROM albums WHERE id = ?1` |
| musaic-fsops/src/multi_disc.rs | 1939 | musaic-fsops::multi_disc | select | album_blocked_mb_release_groups | point | - | - | `SELECT EXISTS(SELECT 1 FROM album_blocked_mb_release_groups WHERE album_id = ?1 AND releas` … 2de8b0 |
| musaic-fsops/src/multi_disc.rs | 1968 | musaic-fsops::multi_disc | select | (dynamic) | range | - | - | `SELECT DISTINCT filename FROM {table} WHERE album_id = ?1` |
| musaic-fsops/src/multi_disc.rs | 2104 | musaic-fsops::multi_disc | select | albums | point | - | - | `SELECT library_path FROM albums WHERE id = ?1` |
| musaic-secrets/src/migrate.rs | 254 | musaic-secrets::migrate | pragma | - | point | - | - | `PRAGMA journal_mode` |
| musaic-secrets/src/migrate.rs | 258 | musaic-secrets::migrate | pragma | - | point | - | - | `PRAGMA busy_timeout` |
| musaic-secrets/src/migrate.rs | 260 | musaic-secrets::migrate | pragma | - | point | - | - | `PRAGMA wal_checkpoint(TRUNCATE)` |
| musaic-secrets/src/migrate.rs | 297 | musaic-secrets::migrate | pragma | - | point | - | - | `PRAGMA secure_delete` |
| musaic-secrets/src/migrate.rs | 298 | musaic-secrets::migrate | pragma | - | point | - | - | `PRAGMA secure_delete = ON` |
| musaic-secrets/src/migrate.rs | 305 | musaic-secrets::migrate | vacuum | - | hard | - | H16 | `VACUUM` |
| musaic-secrets/src/migrate.rs | 306 | musaic-secrets::migrate | begin | - | point | G14 secret scrub | - | `BEGIN IMMEDIATE` |
| musaic-secrets/src/migrate.rs | 308 | musaic-secrets::migrate | delete | settings | point | G14 secret scrub | - | `DELETE FROM settings WHERE key = ?1` |
| musaic-secrets/src/migrate.rs | 315 | musaic-secrets::migrate | commit | - | point | G14 secret scrub | - | `COMMIT` |
| musaic-secrets/src/migrate.rs | 317 | musaic-secrets::migrate | rollback | - | point | G14 secret scrub | - | `ROLLBACK` |
| musaic-secrets/src/migrate.rs | 325 | musaic-secrets::migrate | pragma | - | hard | - | H16 | `pragma_update(None, "secure_delete", previous)?` |
| musaic-secrets/src/migrate.rs | 370 | musaic-secrets::migrate | pragma | - | hard | - | H16 | `PRAGMA journal_mode = DELETE` |
| musaic-secrets/src/migrate.rs | 372 | musaic-secrets::migrate | select | sqlite_master | aggregate | - | A1 | `SELECT COUNT(*) FROM sqlite_master` |
| musaic-secrets/src/migrate.rs | 447 | musaic-secrets::migrate | pragma | - | hard | - | H17 | `PRAGMA integrity_check` |
| musaic-secrets/src/migrate.rs | 483 | musaic-secrets::migrate | select | schema_version | point | - | - | `SELECT version FROM schema_version LIMIT 1` |
| musaic-secrets/src/migrate.rs | 783 | musaic-secrets::migrate | pragma | - | point | - | - | `PRAGMA journal_mode = DELETE` |
| musaic-secrets/src/migrate.rs | 823 | musaic-secrets::migrate | pragma | - | point | - | - | `PRAGMA integrity_check` |
| musaic-services/src/albums.rs | 374 | musaic-services::albums | select | albums | index | - | K-albums | `SELECT {} FROM albums {filter}` |
| musaic-services/src/albums.rs | 388 | musaic-services::albums | select | libraries | point | - | - | `SELECT EXISTS(SELECT 1 FROM libraries WHERE path = ?1)` |
| musaic-services/src/check_fixes.rs | 503 | musaic-services::check_fixes | select | albums | point | - | - | `SELECT path, title, dir_name FROM albums WHERE id = ?1` |
| musaic-services/src/check_fixes.rs | 690 | musaic-services::check_fixes | select | albums | index | - | K-albums | `SELECT id, dir_name, title, artist, album_artist, year, genre, album_artist_sort, artist_s` … 1365b3 |
| musaic-services/src/check_fixes.rs | 857 | musaic-services::check_fixes | select | track_fingerprints | range | - | - | `SELECT EXISTS(SELECT 1 FROM track_fingerprints WHERE album_id = ?1)` |
| musaic-services/src/check_fixes.rs | 1396 | musaic-services::check_fixes | select | check_findings | aggregate | - | A1 | `SELECT COALESCE(MAX(id), 0) FROM check_findings` |
| musaic-services/src/check_fixes.rs | 1422 | musaic-services::check_fixes | select | check_findings | index | - | K-findings | `SELECT EXISTS(SELECT 1 FROM check_findings WHERE check_id = ?1 AND album_id = ?2 AND id > ` … 2aa79b |
| musaic-services/src/check_fixes.rs | 1690 | musaic-services::check_fixes | select | albums | point | - | - | `SELECT path FROM albums WHERE id = ?1` |
| musaic-services/src/library_ops.rs | 89 | musaic-services::library_ops | select | libraries | point | - | - | `SELECT scanned_at FROM libraries WHERE path = ?1` |
| musaic-services/src/multi_disc_gather.rs | 566 | musaic-services::multi_disc_gather | insert | track_tags | index | - | K-track | `INSERT OR IGNORE INTO track_tags (album_id, filename, tag, created_at) VALUES (?1, ?2, ?3, ?4)` |
| musaic-services/src/multi_disc_gather.rs | 1290 | musaic-services::multi_disc_gather | select | albums | point | - | - | `SELECT 1 FROM albums WHERE id = ?1` |
| musaic-services/src/scan.rs | 1191 | musaic-services::scan | select | albums | hard | - | H12 | `SELECT rowid FROM albums WHERE id = ?1` |
| musaic-services/src/sidecar_import.rs | 110 | musaic-services::sidecar_import | delete | track_tags | index | G17 sidecar import / tag replace | K-track | `DELETE FROM track_tags WHERE album_id = ?1` |
| musaic-services/src/sidecar_import.rs | 121 | musaic-services::sidecar_import | insert | track_tags | index | G17 sidecar import / tag replace | K-track | `INSERT OR IGNORE INTO track_tags (album_id, filename, tag, created_at) VALUES (?1, ?2, ?3, ?4)` |
| musaic-services/src/sidecar_import.rs | 152 | musaic-services::sidecar_import | select | track_tags | range | - | - | `SELECT EXISTS(SELECT 1 FROM track_tags WHERE album_id = ?1)` |
| musaic-services/src/sources.rs | 209 | musaic-services::sources | select | albums | point | - | - | `SELECT library_path FROM albums WHERE id = ?1` |
| musaic-services/src/startup.rs | 359 | musaic-services::startup | select | sqlite_master | point | - | - | `SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_version')` |
| musaic-services/src/startup.rs | 367 | musaic-services::startup | select | schema_version | point | - | - | `SELECT version FROM schema_version LIMIT 1` |
| musaic-services/src/startup.rs | 401 | musaic-services::startup | pragma | - | hard | - | H16 | `pragma_update(None, "secure_delete", "ON") .map_err(\|e\| e.to_string())?` |
| musaic-services/src/startup.rs | 404 | musaic-services::startup | delete | settings | point | - | - | `DELETE FROM settings WHERE key = ?1` |
| musaic-services/src/startup.rs | 407 | musaic-services::startup | vacuum | - | hard | - | H16 | `VACUUM` |
<!-- statements:end -->
