# Decide with evidence whether the catalog moves to another store, and move it only if it earns it

**Feature Branch**: `012-redb-catalog-store`
**Created**: 2026-12-23
**Status**: Draft
**Input**: Prompt 19 · Evaluate redb as the catalog store and migrate if it earns it

## Overview

Musaic keeps a collector's catalog in one SQLite file: albums and whether each is present,
findings, fingerprints, tags, anchors, decisions, research requests and their history,
settings and pairings. redb is an embedded key-value store written in Rust. It might make
the app simpler to build and faster for the few things the app does all the time, and it
would certainly take away things SQL gives for free.

This feature answers the question with measurements, in three parts.

1. **Evaluation.** A written decision, kept with this specification, that compares the two
   stores on Musaic's real workload and on a generated 10,000-album collection, lists every
   kind of question the app asks its store and how each would be answered without SQL, and
   says what would be lost and gained.
2. **A stop.** The decision and its costs are presented to the owner. "Stay on SQLite" is a
   valid outcome and closes the feature with the evaluation as its deliverable.
3. **Migration, only after an explicit go-ahead.** The app moves an existing catalog into
   the new store once, verifiably, keeping the old file, restarting cleanly after an
   interruption and staying on the old store if the move fails.

A collector must never lose a library, an anchor, a decision or a pending request to a
storage change. Nothing a collector sees or an assistant calls changes: no operation, event
or wire format differs.

## Clarifications

### Session 2026-12-23

- Q: What decides the recommendation? → A: Stated before measuring. The other store is
  recommended only if it loses nothing a collector relies on, is no slower than SQLite by
  more than 10% on any measured workload, is better by at least 20% on start-up or on the
  scan's save or on build time and binary size together, and the work to keep its indexes
  by hand is judged smaller than what it saves. Otherwise the recommendation is to stay.
- Q: How much of the app does the evaluation's prototype cover? → A: Only the workloads
  measured: opening, the scan's snapshot save, the Review read, one delegated-work change
  with its audit and outbox, the event history, and the start-up copy. It is not a second
  working store and is not merged into the app.
- Q: After a migration, can a collector go back? → A: Yes, to the moment of migration: the
  old file is kept untouched and the previous release opens it. Changes made after the
  migration are not written back to the old file; the evaluation says so as a cost.
- Q: Where do the measurements run? → A: On one machine, the same for both stores, named in
  the evidence. Differences between operating systems are checked for correctness in part
  3, not measured in part 1.
- Q: Does the evaluation's branch reach `main`? → A: Its documents, its measurement script
  and its inventory do. The prototype's code does not, unless the go-ahead is given; the
  app never ships with two stores.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The owner gets a decision they can check (Priority: P1)

The owner asks whether changing the store is worth it and receives one document: what was
measured, on what, the numbers for both stores, what would be lost, what would be gained,
and a recommendation that follows from rules stated before the measuring.

**Why this priority**: This is the deliverable in every outcome. If the answer is "stay",
it is the whole feature.

**Independent Test**: Follow the documented procedure on a clean checkout: generate the
collection, run the measurement, read the summary. Every number in the decision document
is reproduced within the stated spread, and the recommendation is the one the stated rules
give for those numbers.

**Acceptance Scenarios**:

1. **Given** a generated 10,000-album collection, **When** the measurement runs, **Then**
   it reports start-up time, write and read times, file size, memory, binary size and build
   time for both stores, from the same machine and the same data, with the raw samples kept.
2. **Given** the inventory of questions the app asks its store, **When** a reader picks any
   stored query, **Then** it appears in the inventory with how it would be answered in the
   other store and whether it is easy, needs an index kept by hand, or is hard.
3. **Given** the decision document, **When** the owner reads it, **Then** it names what SQL
   gives today that would be gone, including inspection and repair with a standard tool and
   a file the earlier Python app shared.
4. **Given** the rules for the recommendation, **When** the numbers do not meet them,
   **Then** the recommendation is to stay, and the feature ends there.

### User Story 2 - Nothing moves without the owner's word (Priority: P1)

After the evaluation the work stops. No migration code is written into the app, and no
catalog is converted, until the owner says to go ahead.

**Why this priority**: A storage change is the riskiest change this app can make. The stop
is what keeps an evaluation from becoming a migration by momentum.

**Independent Test**: After part 1, the app built from the main line still opens, creates
and migrates catalogs exactly as before, and its dependency list holds one store.

**Acceptance Scenarios**:

1. **Given** the evaluation is finished, **When** no go-ahead has been given, **Then** the
   app is unchanged and the open work is a question to the owner.
2. **Given** the owner answers "stay", **When** the feature is closed, **Then** the
   evaluation, the inventory and the measurement procedure remain and nothing else changes.

### User Story 3 - An existing catalog moves once and completely (Priority: P2, after the go-ahead)

A collector installs the release that uses the new store and starts it. The app backs up
the old catalog, moves everything in it, checks the result against the original, and opens
as usual. The collector sees their library as it was.

**Why this priority**: It is the feature's second half and exists only if part 1
recommends it and the owner agrees.

**Independent Test**: Migrate each fixture catalog and a generated 10,000-album catalog.
For every kind of record, compare the content before and after. Nothing is missing, added
or changed, and album ids are the same.

**Acceptance Scenarios**:

1. **Given** a catalog from any release the app can open today, including one from the
   earlier Python app, **When** the app starts, **Then** it is backed up, brought up to the
   current shape and moved, and every record is present and equal afterwards.
2. **Given** a migrated catalog, **When** the collector uses the app, **Then** every
   operation, event and answer is what it was before.
3. **Given** the old file, **When** the migration has finished, **Then** it is still there,
   unchanged, and the previous release opens it.

### User Story 4 - An interrupted or failed move loses nothing (Priority: P2, after the go-ahead)

The power fails, or the disk fills, in the middle of the move. On the next start the app
either finishes the move from the beginning or keeps running on the old catalog and says
so. It never runs on a half-moved catalog, and never has two catalogs that both claim to be
current.

**Why this priority**: This is the promise in the overview. It ranks with story 3 because
a migration without it must not ship.

**Independent Test**: Stop the process at several points during the move and start it
again. Each time the app ends on exactly one complete catalog, equal to the original.

**Acceptance Scenarios**:

1. **Given** a move stopped part-way, **When** the app starts again, **Then** the partial
   result is discarded and the move runs again from the old file.
2. **Given** a move that cannot finish (no space, unreadable record, failed check),
   **When** the app starts, **Then** it runs on the old catalog, tells the collector the
   move did not happen and why, and changes nothing in the old file.
3. **Given** a finished move, **When** the app starts again, **Then** it does not move
   again and does not read the old file as current.

### Edge Cases

- The old catalog is from the earlier Python app and has never been opened by this app.
- The catalog is empty, or holds 10,000 albums with research requests in every state.
- A research request is claimed or running at the moment of the move.
- A multi-disc conversion is unfinished and its record names albums in the catalog.
- The disk has room for the catalog but not for the catalog, its backup and the new store.
- The collector restores a backup made before the migration.
- The collector copies a migrated catalog to a machine running the previous release.
- Two starts of the app race during the move.
- The config directory is read-only.

## Requirements *(mandatory)*

### Functional Requirements

**Evaluation**

- **FR-001**: The evaluation MUST state, before any measurement, the rules by which the
  numbers decide the recommendation.
- **FR-002**: The evaluation MUST measure both stores on the same machine and the same
  generated 10,000-album collection, for: opening the catalog, the scan's snapshot save,
  the Review read and the findings lists, one research-request change written with its
  audit entry and outbox event, reading and trimming the retained event history, and the
  copy made at start-up.
- **FR-003**: It MUST report start-up time, write and read times, file size, memory in
  use, the size of the built app and the time to build it, with the number of runs, the
  median and the spread, and keep the raw samples.
- **FR-004**: It MUST list every kind of question the app asks its store, grouped by where
  it lives, with how each would be answered without SQL, and MUST name the hard cases.
- **FR-005**: It MUST list every guarantee that today rests on a transaction (the scan's
  save as the commit point, the merge of album rows, the move of rows on a rename or an
  adoption, a change with its audit entry and outbox event, revision checks on decisions)
  and show how each would hold.
- **FR-006**: It MUST state what would be lost (questions asked on the spot, joins, indexes
  and ordering done by the store, inspection and repair with a standard tool, the file
  shared with the earlier Python app, going back after later changes) and what would be
  gained, each with its evidence.
- **FR-007**: It MUST report what the candidate store itself relies on that the project
  forbids in its own code, and its licence, maintenance state and file-format stability.
- **FR-008**: The measurement MUST be repeatable from a documented procedure using only
  generated data, an isolated configuration and no network.
- **FR-009**: Any prototype MUST stay behind the store's existing boundary and MUST NOT
  reach the main line as a second store.

**The stop**

- **FR-010**: After the evaluation, work MUST stop until the owner gives an explicit
  go-ahead or closes the feature. No requirement below applies before the go-ahead.

**Migration (after the go-ahead)**

- **FR-011**: The app MUST open an existing catalog from every release it opens today,
  back it up, and move every kind of record into the new store once: albums and presence,
  findings, check inputs, fingerprints, tags, backups and snapshots, research requests
  with batches, audit, outbox and event history, research history, settings and pairings.
- **FR-012**: After the move the app MUST verify that every kind of record is complete and
  equal to the original before it treats the new store as current.
- **FR-013**: Album ids MUST be unchanged.
- **FR-014**: The old file MUST be kept unchanged, and the previous release MUST open it.
- **FR-015**: An interrupted move MUST leave the old catalog current; the next start MUST
  discard the partial result and move again.
- **FR-016**: A move that fails MUST leave the app running on the old catalog and MUST
  tell the collector that it did not happen and why.
- **FR-017**: At no time may two catalogs both be current, and two starts of the app MUST
  NOT both move.
- **FR-018**: Every guarantee listed under FR-005 MUST hold on the new store, each shown
  by a test that fails without it.
- **FR-019**: The rest of the app MUST remain unaware of which store is used; no
  operation, event, wire format or tool contract changes.
- **FR-020**: The app MUST remain the catalog's only owner; the command-line client MUST
  still link no storage.
- **FR-021**: The app MUST ship with one store.
- **FR-022**: Backups, the copy made at start-up, restore, and the handling of catalogs
  from older releases MUST keep working, and MUST say what a backup made before the
  migration means when restored after it.
- **FR-023**: Test catalogs and recorded results change only as a stated, deliberate
  change in the same work.
- **FR-024**: What could not be verified (a platform, a size, a failure that could not be
  provoked) MUST be reported as unverified.

### Key Entities

- **Catalog**: everything the app stores about a collection; today one file.
- **Store**: the engine that holds the catalog.
- **Workload**: one of the measured things the app does with its store.
- **Query inventory**: every kind of question the app asks its store, with its answer in
  the other store and its difficulty.
- **Decision**: the document with rules, numbers, losses, gains and recommendation.
- **Migration record**: what tells the app, on any start, which catalog is current and
  whether a move is unfinished.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: The decision document gives a number for every workload and every measure
  named in FR-002 and FR-003, for both stores, or says why one could not be measured.
- **SC-002**: Repeating the documented procedure on the same machine reproduces each
  median within 15%.
- **SC-003**: Every stored query in the app's storage component appears in the inventory;
  a count of both agrees.
- **SC-004**: The recommendation is the one the pre-stated rules give for the numbers.
- **SC-005**: Before a go-ahead, the app on the main line is unchanged in behaviour and
  holds one store.
- **SC-006** (after the go-ahead): For each fixture catalog and a generated 10,000-album
  catalog, the comparison of every kind of record before and after reports zero
  differences.
- **SC-007** (after the go-ahead): Stopping the move at no fewer than five different
  points and restarting ends, every time, on one complete catalog equal to the original.
- **SC-008** (after the go-ahead): The whole test suite passes on the new store on
  Windows, macOS and Linux.
- **SC-009** (after the go-ahead): The previous release opens the kept file of a migrated
  catalog.

## Assumptions

- No other work changes the catalog's shape while this runs.
- The generated 10,000-album collection used for the Library measurement is the collection
  measured here, with findings and research requests generated on top of it.
- Measurements are taken on Linux in the development container; they compare the two
  stores with each other and are not promises about a collector's machine.
- The candidate is redb. If it fails a rule outright (for example it cannot give a needed
  guarantee), the evaluation says so and does not go looking for a third store.
- A collector does not move a migrated catalog back to an older release and expect later
  changes to follow.
