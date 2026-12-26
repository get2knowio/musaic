# Implementation Plan: Add missing covers only with verified recovery

**Branch**: `021-missing-cover-rule` | **Spec**: [spec.md](spec.md) | **Date**: 2026-12-26

## Summary

A second rule beside spec 020's, with its own consent file. The standing consent lets the
app find albums with a confirmed release and no art, download and verify the release's front
image and prepare a list; it never writes a library file. An approval of a shown list starts
a run that, one album at a time, stores and verifies recovery information, re-checks
everything, embeds the image in each track and writes `cover.jpg` through an add-only write,
and records each outcome outside the database. A written album can be restored: each track
is rebuilt byte for byte from the recovery record where its content is still what the run
left. Schema v31 lets the run history hold a second rule.

## Technical context

Rust 1.99 workspace (`rust/`), React + TanStack Query UI (`frontend/`), SQLite schema
v30 → v31. One possible new dependency, for reading free space (D9): only if the standard
library and the crates already in the lock file cannot do it without `unsafe` in this
workspace. Image downloads use `musaic-net`'s public-HTTPS path; tests use the stub and
replay transports and generated music. Decisions D1–D15 are in [research.md](research.md);
records and tables in [data-model.md](data-model.md); operations and wire shapes in
[contracts/cover-rule.md](contracts/cover-rule.md); the acceptance walk in
[quickstart.md](quickstart.md).

## Constitution check

| Principle / rule | How it holds |
|---|---|
| I. The library is the user's | The standing consent writes no file (D1). Every write follows an approval of a shown list, bound to its digest and to the process, like a reviewed batch. Existing art is never replaced: the write is add-only and re-checked per file (D6, D7). Recovery is captured and verified first (D5). Missing and held albums are skipped. |
| II. Local-first, secure | No new listener. Images only through `check_public_url`. Recovery records hold file bytes and stay in the config dir; no route returns a filesystem path beyond what settings return. No assistant tool reaches the rule. |
| III. One operations surface, events for fan-out | New group `ops::cover_rule`; routes parse, call, render; rows in `docs/operations.md`. Writes publish `AlbumCoverChanged` / `AlbumTagsChanged` under `in_bulk_run`, one `BulkBatchCompleted` per run; `CoverRuleChanged` is a report with no rerun subscriber. |
| IV. Findings and previews re-derive | The list is derived from the files at preparation and every member is derived again at its turn; stored detail is never the source of a write. |
| V. Event-driven UI | `["cover-rule"]` and `["cover-runs"]` refresh on events only. The list awaiting approval is outside the invalidation map. |
| VI. Tests first, generated data | Each slice starts with failing tests on generated FLACs and invented catalog answers. |
| Rule 3 (same-file) | Track identity at the write and at restore is by same-file; hard-linked tracks are left out. |
| Rule 6 | Preparing runs after the snapshot save as separate work; a scan stays observational. |

No violation to justify. Spec 020's statements that the automation "writes no file" and
"changes no artwork" stay true of its rule; this rule's own wording says what it writes and
when.

## Slices (each leaves the workspace green)

1. **Storage and plumbing** — v31 migration and fixture `v30-*.db`: a `rule` on
   `automation_runs`, one run per scan and rule, outcomes and reasons for covers; `owed` and
   the open-list queries filter by rule; spec 020's behaviour unchanged (its tests pass
   untouched). `CoverRuleChanged` event.
2. **Consent** — the consent module made generic over a rule and file name;
   `<config dir>/cover-rule.json`; operations status, preview, activate, pause, resume,
   deactivate; lapses; routes and inventory rows.
3. **Evidence and eligibility** — the release-level front image: fetch in full, decode,
   convert (a failed conversion is an error on this path); held under the config dir by
   digest. The eligibility read over the files (every track, every picture type, every
   cover-like file, writability, same-file, capacity).
4. **Recovery and the add-only write** — the recovery record (leading bytes per track,
   durable, read back); the add-only picture write and sidecar write that refuse when art
   exists; the byte-for-byte rebuild; free-space reads.
5. **Lists and runs** — prepare after a scan (owed in the snapshot save, prepared on the
   after-scan thread after the release rule's run) and on request; approve by digest and
   subset; the run with per-turn re-checks, pause, lapse, crash points and reconciliation;
   the record under `<config dir>/cover-runs/`.
6. **Restore and discard** — restore of verified effects only; discard of recovery
   information; history.
7. **UI** — Settings (the rule, its preview, state), the list dialog, Activity runs,
   restore and discard, the scan sentence, announcements.
8. **Docs and verification** — `CLAUDE.md`, `docs/operations.md`, `docs/desktop.md` (data
   locations), `CHANGELOG.md`, `rust/testdata/db/README.md`,
   `scripts/mac-checks/98-spec-021-missing-cover-rule.sh`, the real-app pass, the
   10,000-album timing, `evidence/checks.md`, follow-up issues.

## Risks

- The before-audio bytes of a FLAC with large padding or an odd block layout: the rebuild
  must be exact for every layout the reader accepts, or the album does not qualify (D5).
- Free space is a moment's reading; the write can still fail for lack of space. That ends as
  a partly done album, reconciled like any crash.
- A run and the release rule's run share one thread; a long cover run must yield between
  albums so an owed release run is not starved.
