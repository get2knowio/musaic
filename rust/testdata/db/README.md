# Database fixtures

`v16-synthetic-offline.db` is the SQLite database the Python app wrote during
the offline API capture of the synthetic 13-album library (the run whose
files are in `captures/api-offline/`),
copied with SQLite's backup API into a single file. Schema v16. It holds 13
albums, 42 fingerprints, the findings from that run and one settings row (the
dummy AcoustID key the offline capture uses). Album paths are absolute paths
on the machine that recorded it, with that machine's root rewritten to the
neutral `/var/tmp/musaic-testdata/synthetic-roots` (same length, so the file
is otherwise byte-identical); they are data, not locations to open. Album ids
still hash the recorded paths, so a test that checks path-to-id pairs needs
the unmodified file (private test data).

Rust tests copy it to a temp dir before opening it. Never open it read-write
in place.

`v20-jobs.db`, `v22-jobs.db` and `v23-jobs.db` are synthetic databases as the
builds that wrote schemas v20, v22 and v23 left them: nine albums under a
made-up library path and ten old research jobs in every status (queued,
running, completed, failed, applied, discarded, one unsupported status) and
every type (`metadata`, `cover`, `metadata+cover`, `lyrics`), one whose album
row is gone and one whose stored result is not JSON, plus three retired
provider settings rows. They were made from `v16-empty.db` by the ignored
generator `crates/musaic-db/tests/make_job_fixtures.rs`
(`cargo test -p musaic-db --test make_job_fixtures -- --ignored`); for v22
and v23 the jobs went in before the v21 -> v22 step, so that step linked
them. They are frozen on purpose: tests copy them to a temp dir before
opening them.

`v24-library.db` is a synthetic database at schema v24: five albums under a
made-up library path (one matched to a release, one to a release group only,
one unmatched with a queued research request, one with a blocked match, one
Missing with a match) and two open findings. Made from `v16-empty.db` by the
ignored generator `make_v24_library_fixture` in
`crates/musaic-db/tests/make_job_fixtures.rs` while the build's schema was
v24. Frozen: the v25 upgrade, backup and restore tests copy it.

`v25-research.db` is a synthetic database at schema v25: nine albums under the
made-up library path (one with an approved match, one matched to a release
group only, one Missing), an ignored finding, research requests in every state,
a finished and an unfinished Fix all batch with their items, and an active and
a revoked pairing. Made from `v16-empty.db` by the ignored generator
`make_v25_research_fixture`. Frozen: the v26 upgrade, backup and restore tests
copy it.

`v26-pairings.db` is a synthetic database at schema v26: eight albums under the
made-up library path, three pairings (both research rights; only
`library.read`; revoked), a research request in every state with its attempts and
a result, and one batch of each origin. Made from `v16-empty.db` by the ignored
generator `make_v26_pairings_fixture`. Frozen: the v27 upgrade tests copy it.

`v27-scans.db` is a synthetic database at schema v27: four albums under the
made-up library path (one Missing), an open finding, a completed and a failed
check run and a queued research request. Made from `v16-empty.db` by the ignored
generator `make_v27_scans_fixture` in
`crates/musaic-db/tests/make_job_fixtures.rs` while the build's schema was v27.
Frozen: the v28 upgrade tests copy it.

`v28-research.db` is a synthetic database at schema v28: nine albums under the
made-up library path (one Missing), two scan records (one a first scan, one
listing two new albums and a Missing one), a finished Fix all and Research all
batch, a research request in each of the eight states (some without an
`attempt_digest`) and one pairing. Made from `v16-empty.db` by the ignored
generator `make_v28_dispatch_fixture` in
`crates/musaic-db/tests/make_job_fixtures.rs` while the build's schema was v28.
Frozen: the v29 upgrade tests copy it, and nothing may regenerate it now that the schema is
past v28.

`v29-matches.db` is a synthetic database at schema v29: eight albums under the
made-up library path in each state a match can be in (none, a release group
only, a looked-up release, a chosen release with and without a last-checked
time, a chosen mark with no release, a blocked group, a Missing album with a
chosen release), two scan records (one with an owed dispatch), a research
request in each of the eight states and one pairing. Made from `v16-empty.db`
by the ignored generator `make_v29_automation_fixture` in
`crates/musaic-db/tests/make_job_fixtures.rs` while the build's schema was v29.
Frozen: the v30 upgrade tests copy it, and nothing may regenerate it now that
the schema is past v29.

`v30-rules.db` is a synthetic database at schema v30: six albums under the
made-up library path (no match; a chosen release confirmed by the collector, by
the release rule and with no recorded confirmer; an undecided one; a Missing
one), four scan records with their dispatches, a run of the release rule in
each state each kind of run takes, a decision of every outcome, a research
request in each of the eight states and one pairing. Made from `v16-empty.db`
by the ignored generator `make_v30_cover_fixture` in
`crates/musaic-db/tests/make_job_fixtures.rs` while the build's schema was v30.
Frozen: the v31 upgrade tests copy it, and nothing may regenerate it now that
the schema is past v30.

`v31-dispatches.db` is a synthetic database at schema v31: two albums under the
made-up library path and ten scan records, each with its `scan_dispatches` row:
owed in every way v31 could wait (for nothing named, `checks_incomplete`,
`looking_up`, `lookups_incomplete` with a recorded lookup failure), done with
every count filled in, and skipped for each reason; also the batch of the
finished one, and a run of the release rule and of the cover rule for the same
scan. Made from `v16-empty.db` by the ignored generator
`make_v31_dispatches_fixture` in `crates/musaic-db/tests/make_job_fixtures.rs`
while the build's schema was v31. Frozen: the v32 upgrade tests copy it, and
nothing may regenerate it now that the schema is past v31.
