# Research and decisions: Add missing covers only with verified recovery

Anchors are to `main` at `c29ea42`; paths are under `rust/crates/` unless they start with
`frontend/`.

## D1. The standing consent prepares; an approval writes

**Decision**: the rule's consent permits finding, downloading, verifying and preparing. No
file is written without an approval of a list shown in this process.
**Why**: constitution principle I: "Files and tags change only on an explicit user action
(or an approved fix)". Specs 014 (FR-042), 016 and 020 each state that nothing is written
automatically. The planning prompt says to ship the Assisted form when standing consent is
not enough, and never to weaken the constitution.
**Alternative**: unattended writes under a standing consent. Needs an amendment to principle
I; recorded as a follow-up question for the collector, not built.

## D2. A second rule beside the first, not a mode

**Decision**: rule id `add-missing-front-cover`, version 1, with its own consent file
`<config dir>/cover-rule.json`. Available in Assisted and Intelligent, not Manual.
`musaic-services/src/automation_consent.rs` (one rule, one file: `:17`, `:46`) becomes
generic over the file name and rule reference; spec 020's file and behaviour are unchanged.
**Why**: the prompt asks for a separate opt-in; the existing consent holds exactly one rule.

## D3. History in the existing run tables, with a rule column (v31)

**Decision**: `automation_runs` gains `rule` (default the release rule); uniqueness becomes
one run per scan and rule; the CHECK lists gain the cover outcomes and reasons. `owed`
(`musaic-db/src/automation_runs.rs:232`) and `open_run_now` (`:269`) filter by rule. The
decision rows carry outcome and reason only; the write record lives outside the database
(D10).
**Why**: one history, one retention rule, one place Activity reads; the survey found both
queries rule-blind and `scan_id` UNIQUE.
**Alternative**: separate tables. More code for the same shape.

## D4. Evidence: the release's own front image, in full, decoded and converted

**Decision**: fetch `release/<id>/front` in full (`musaic-net/src/caa.rs:306`), verify with
`musaic-tags/src/cover.rs:48` `verify_image`, convert to JPEG with a strict variant that
returns an error (today's `normalize_to_jpeg` returns the input on failure). Keep the
converted bytes under `<config dir>/cover-images/<sha256>.jpg`, written durably and read
back; a list member names the digest. At the turn the kept bytes are read and their digest
compared; the image is not downloaded again. An image no list or record names is removed.
**Why**: today "verified" is a HEAD on the release group's front
(`musaic-resolve/src/find_release.rs:790`), and held art is a 500 px preview in memory. The
prompt requires a verified front image and "exact content" at write time.
**Stale image**: "stale" means the kept bytes no longer match the digest in the list, or the
list is older than the consent or library it was made for. The source is not re-asked at
the turn; a new list re-downloads.

## D5. Recovery: the bytes before the audio, per track

**Decision**: for each track store, before any write, the file's bytes from offset 0 to the
first audio frame, the whole-file SHA-256 and length, and the offset. A restore writes those
bytes followed by the current file's audio frames into a temporary file, syncs, verifies the
whole-file digest equals the recorded one, and renames. If a track's layout cannot be split
this way with certainty, the album does not qualify.
**Why**: `flac.rs:484-488` re-renders padding, so removing the picture need not give the
original bytes; the prompt asks for prior hashes to match. The leading bytes are small
(tags and padding), so recovery storage is modest and its size is known before the write.
**Verification before use**: the stored bytes are read back and hashed; the record carries
its own digest.

## D6. Add-only writes

**Decision**: a new primitive in `musaic-tags`: add one front picture to a file only if it
has no picture block, else refuse; and write `cover.jpg` only by creating it (fail if a file
of that name, in any spelling by same-file listing, exists). The cover-rule run uses only
these. `write_exact` (`apply.rs:1132`, clears all pictures) and `write_cover_file`
(replaces) are not used.
**Why**: the state check alone protects today; an add-only primitive makes "never replace"
hold even in a race.

## D7. Checks at the turn and at each file

**Decision**: at an album's turn, under the work gate and the album slot: consent (under the
consent lock, as `automation/run.rs:419` does), Present, not held, chosen release still the
listed one, every track's content digest (`approval.rs:76` fingerprint plus whole-file
length) equal to the list's, no picture in any track, no cover-like file, writability,
capacity, kept image digest. Immediately before each file's write: same-file identity and
the content fingerprint again (`album_save.rs:785` does this for saves).
**Why**: FR-016, FR-017; the survey's `unchanged` and `confirm` are the models.

## D8. Writability

**Decision**: a track is writable if it opens for writing without truncation and the folder
accepts creating and removing a uniquely named temporary file. Tests that run as root block
the write by other means (as `album_save.rs:385` does), since permission bits do not stop
root.

## D9. Capacity

**Decision**: required space is computed, not guessed: recovery = sum of leading bytes plus
a fixed margin, on the config dir's volume; library = largest track's size plus, per track,
the picture block, plus the sidecar, plus a margin. Free space is read through one function;
when it cannot be read the album does not qualify (`insufficient_recovery_capacity` /
`space_unknown`). Use `std` if it offers it on the pinned toolchain; otherwise an existing
lock-file crate; otherwise add a small, widely used crate. Musaic's own code stays free of
`unsafe`. A test seam sets the reading.

## D10. The write record outside the database

**Decision**: `<config dir>/cover-runs/<run id>.json` plus `<run id>/` holding each album's
recovery files. Written atomically (tmp, fsync, rename, directory fsync, as
`album_save_record.rs:329`). Per file states: `pending`, `recovery_kept`, `written`,
`read_back`; per album: `pending`, `left_out(reason)`, `written`, `partly_done`, `restored`,
`partly_restored`. A record marked running at start is shown as interrupted and never
continued.
**Why**: FR-019; saves and batches already keep their records there for the same reason.

## D11. Holding and scans

**Decision**: an album with a running or partly done cover write is held like an album with
an unfinished save (`musaic-app/src/app.rs:792`): scans save its row as it is, other writers
are refused. Reconciling (restore, or accept what is there and offer the rest again) ends
the hold; removing the album ends it.

## D12. After a scan

**Decision**: with the rule active the snapshot save writes an owed cover run for a scan
with new albums (as spec 020 does for its rule). On the after-scan thread, after the release
rule's run for that scan has finished, the cover rule prepares the list: one album per pass.
The prepared list waits in state `awaiting_approval`; nothing else happens. A list for a
scan is prepared once.
**Order**: release rule first, so an album it confirmed can qualify in the same scan's list.

## D13. Operations and routes

**Decision**: group `ops::cover_rule`: `status`, `preview`, `activate`, `pause`, `resume`,
`deactivate`, `lists` / `list`, `prepare`, `approve`, `cancel`, `stop`, `runs` / `run`,
`restore`, `discard_recovery`. Routes under `/api/cover-rule`. No agent tool.

## D14. Events and UI keys

**Decision**: `CoverRuleChanged(run_id)` (a report; family `cover-rule` on the relay);
`SettingsChanged(["cover_rule"])` on consent changes. UI keys `["cover-rule"]`,
`["cover-runs"]`; the list awaiting approval is fetched outside the invalidation map and an
approval refused as `list_changed` reads again and asks again.

## D15. What stays as it is

The no-cover check, its 24-hour refresh and Review rows; the single-album preview and save;
reviewed batches; Fix all. One known difference is left and filed as a follow-up: the
catalog's `has_embedded_cover` looks at the first track only (`musaic-scan/src/scan.rs:240`),
so Review may list an album as lacking a cover that the rule leaves out because a later
track carries a picture; the list names that reason.

## Amendments after the task list's check against the code (2026-12-26)

- **D3 replaced**: separate tables `cover_runs` and `cover_run_albums` (v31). The existing
  run tables would have to be rebuilt to change their CHECK lists, with a cascade over
  decisions, and a dozen queries would need a rule filter. Spec 020's tables are untouched.
- **D6 / D5 sharpened**: the add-only write never saves in place. It copies the file's
  blocks as raw bytes, adds the picture, writes a temporary file, syncs, records the new
  file's digest, then renames. The existing in-place save can leave a file that is neither
  before nor after a crash.
- **D8 changed**: the folder probe writes, so it runs only at an approved turn.
- **D9**: free space needs a new crate (candidate `fs4`); its licence and API are checked
  when it is added, and Musaic's own code stays free of `unsafe`.
- **D11**: the work gate gains a hook so albums named by an unfinished cover run are refused
  to other writers after a restart too.
- **D12 changed**: lists are prepared on the after-scan thread; an approved run has its own
  thread, so a scan's lookups cannot stall it and it cannot stall them.
- **Partly done albums**: the ways out are restore, or "keep as it is" (accept what is
  there, end the hold); the album can be listed again only once it has no art.
- **Contract**: two more routes (the list's image; keep as it is); an unknown run is 404.
- **D9 settled**: `fs4` 1.1 (`available_space`), MIT OR Apache-2.0, in `musaic-services`.
  `rustix::fs::statvfs`, already in the lock file, covers Unix only.
