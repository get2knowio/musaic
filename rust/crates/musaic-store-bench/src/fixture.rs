//! The generated catalog: everything is written by `musaic-db`'s own
//! functions, with a fixed clock and seed, so two generations hold the same
//! records (but for the library epoch, which is random in every catalog).
//! The numbers are chosen, not observed in any collection.

use std::path::Path;

use musaic_core::{Album, TrackArtist};
use musaic_db::agent::{self, ApprovalRow, PairingRow, ProposalRow};
use musaic_db::delegated_work::{
    self as queue, Claim, Completion, Lease, NewBatch, NewWork, Progress,
};
use musaic_db::fingerprints_ext::{FingerprintRecord, upsert_track_fingerprint};
use musaic_db::{albums, delegation_events, findings, open_connection, settings, track_tags};
use rusqlite::Connection;

use crate::stores::Input;
use crate::{Result, text};

/// The registered checks, in display order (a test compares with the registry).
pub const CHECKS: [&str; 8] = [
    "unidentified-album",
    "tags-out-of-sync",
    "track-gaps",
    "inconsistent-artist-sort",
    "no-cover-art",
    "duplicate-tracks",
    "multi-disc-layout",
    "filename-mismatch",
];

/// The fixed clock: 2027-01-15T08:00:00Z.
pub const NOW_MS: i64 = 1_800_000_000_000;
pub const NOW_ISO: &str = "2027-01-15T08:00:00Z";
pub const SCANNED_AT: &str = "2027-01-15T07:00:00Z";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
pub const PRINCIPAL: &str = "pairing-bench";
const FINGERPRINT_CHARS: usize = 2400;

/// How much of each record to make, from the number of albums.
#[derive(Debug, Clone, Copy)]
pub struct Params {
    pub missing: usize,
    pub open: usize,
    pub ignored: usize,
    pub resolved: usize,
    pub requests: usize,
    pub events: usize,
    pub fingerprints: usize,
    pub tags: usize,
    pub approvals: usize,
}

impl Params {
    /// For 10,000 albums: 100 Missing, 12,000 open, 2,000 ignored and 5,000
    /// resolved findings, 3,000 requests, 20,000 event rows, 12 fingerprints
    /// and 2 tags an album.
    pub fn for_albums(n: usize) -> Self {
        Self {
            missing: n / 100,
            open: n * 12 / 10,
            ignored: n / 5,
            resolved: n / 2,
            requests: n * 3 / 10,
            events: n * 2,
            fingerprints: 12,
            tags: 2,
            approvals: (n / 200).max(3),
        }
    }
}

/// What a measurement needs to know about a generated catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// Albums marked Missing by the generation.
    pub missing: Vec<String>,
    /// Requests left queued, in a fixed order.
    pub queued: Vec<String>,
    pub principal: String,
    /// The check whose findings `findings_list` asks for.
    pub check_id: String,
    pub epoch: String,
}

impl Input {
    /// What the workloads run with. The scan's save gets the scanned albums
    /// less those already Missing and less as many again, so that rows are
    /// refreshed and that many go Missing.
    pub fn from_facts(library: &str, scanned: &[Album], facts: &Facts) -> Self {
        let present: Vec<&Album> = scanned
            .iter()
            .filter(|a| !facts.missing.contains(&a.id))
            .collect();
        let keep = present.len().saturating_sub(facts.missing.len().max(1));
        Self {
            library: library.to_owned(),
            albums: present[..keep].iter().map(|&a| a.clone()).collect(),
            check_id: facts.check_id.clone(),
            queued: facts.queued.clone(),
            principal: facts.principal.clone(),
            epoch: facts.epoch.clone(),
            now_ms: NOW_MS,
            now_iso: NOW_ISO.to_owned(),
        }
    }
}

pub fn library_epoch(path: &Path) -> Result<String> {
    let conn = open_connection(path).map_err(text)?;
    queue::epoch(&conn).map_err(text)
}

/// Xorshift: the same seed gives the same catalog.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn text(&mut self, len: usize) -> String {
        const SET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::with_capacity(len);
        while out.len() < len {
            let mut bits = self.next();
            for _ in 0..10.min(len - out.len()) {
                out.push(char::from(SET[(bits & 63) as usize]));
                bits >>= 6;
            }
        }
        out
    }
}

/// Album rows that no scan made, for tests: no file, no audio.
pub fn invented_albums(library: &str, count: usize) -> Vec<Album> {
    (0..count)
        .map(|i| {
            let artist = format!("Artist {:03}", i % 37);
            let dir_name = format!("{artist} - Album {i:05} [FLAC]");
            let track = TrackArtist {
                filename: "01 - Track.flac".into(),
                artist: artist.clone(),
                artist_sort: format!("{:03}, Artist", i % 37),
            };
            Album {
                id: format!("{i:016x}"),
                path: format!("{library}/{dir_name}"),
                sample_track: format!("{library}/{dir_name}/01 - Track.flac"),
                dir_name,
                title: Some(format!("Album {i:05}")),
                artist: Some(artist.clone()),
                album_artist: Some(artist.clone()),
                year: Some("1999".into()),
                genre: (i % 3 == 0).then(|| "Jazz".into()),
                track_count: 1,
                total_seconds: 241.5,
                has_embedded_cover: i % 2 == 0,
                cover_file: (i % 5 == 0).then(|| "cover.jpg".into()),
                dir_mtime: 1_700_000_000.25,
                dir_artist: Some(artist),
                dir_album: Some(format!("Album {i:05}")),
                is_compilation: false,
                disc_number: None,
                disc_total: None,
                sample_rate: Some(44100),
                bits_per_sample: Some(16),
                channels: Some(2),
                track_numbers: vec![Some(1)],
                album_artist_sort: None,
                artist_sort: Some(format!("{:03}, Artist", i % 37)),
                album_sort: None,
                track_artists: vec![track],
                track_discs: Some(vec![None]),
                tag_disc_total: None,
            }
        })
        .collect()
}

/// A minute of the day before the fixed clock, with ties on purpose.
fn iso(i: usize) -> String {
    format!("2027-01-14T{:02}:{:02}:00Z", (i / 60) % 24, i % 60)
}

/// The state each request ends in, by its place in ten.
const ENDS: [&str; 10] = [
    "queued",
    "queued",
    "queued",
    "claimed",
    "running",
    "awaiting_review",
    "applied",
    "discarded",
    "failed",
    "cancelled",
];

/// How many event rows a request leaves on the way to `end`.
fn events_of(end: &str) -> usize {
    match end {
        "queued" => 1,
        "claimed" | "cancelled" => 2,
        "running" | "awaiting_review" | "failed" => 3,
        _ => 4,
    }
}

/// The clock of the request history: the first half of the event rows is
/// older than the seven days they are kept.
struct Clock {
    events: usize,
    half: usize,
    ticks: i64,
}

impl Clock {
    fn era(&self) -> i64 {
        NOW_MS
            - if self.events < self.half {
                10 * DAY_MS
            } else {
                DAY_MS
            }
    }

    fn tick(&mut self, era: i64, events: usize) -> i64 {
        self.ticks += 1;
        self.events += events;
        era + self.ticks
    }
}

fn refused<T>(result: queue::QueueResult<T>) -> Result<T> {
    result
        .map_err(text)?
        .map_err(|refusal| format!("the generator was refused: {refusal:?}"))
}

fn requests(
    conn: &Connection,
    present: &[&Album],
    p: &Params,
    random: &mut Random,
) -> Result<Vec<String>> {
    let base: usize = (0..p.requests).map(|i| events_of(ENDS[i % 10])).sum();
    let waiting = (0..p.requests).filter(|i| ENDS[i % 10] == "queued").count();
    let cycles = p.events.saturating_sub(base) / 2;
    let mut clock = Clock {
        events: 0,
        half: p.events / 2,
        ticks: 0,
    };
    let mut queued = Vec::new();
    for i in 0..p.requests {
        let end = ENDS[i % 10];
        let id = format!("w-{i:06}");
        let album = present[(i * 3) % present.len()];
        let kind = ["metadata.identify", "metadata.correct", "cover.research"][(i / 10) % 3];
        let digest = format!("input-{i:06}");
        let input = format!(
            "{{\"album\":\"{}\",\"hint\":\"{}\"}}",
            album.id,
            random.text(900)
        );
        let group = format!("g-{i:06}");
        let item = NewWork {
            id: &id,
            group_id: &group,
            kind,
            album_id: &album.id,
            base_revision: "revision-1",
            input_json: &input,
            input_digest: &digest,
            max_attempts: 50,
        };
        let era = clock.era();
        let now = clock.tick(era, 1);
        match i % 20 {
            0 | 6 => {
                let batch = NewBatch {
                    id: if i % 20 == 0 { "batch-a" } else { "batch-b" },
                    origin: queue::BatchOrigin::FixAll,
                    check_id: Some(CHECKS[0]),
                    scan_id: None,
                    started_at: NOW_MS - 11 * DAY_MS,
                };
                queue::enqueue_batched(conn, &[item], &batch, now).map_err(text)?;
            }
            _ => {
                queue::enqueue(conn, &[item], now).map_err(text)?;
            }
        }
        let claim = |key: &str, now: i64| {
            refused(queue::claim(
                conn,
                Claim {
                    work_id: &id,
                    principal_id: PRINCIPAL,
                    idempotency_key: key,
                    request_digest: "generated",
                    lease_token_hash: "generated-token",
                    now,
                },
            ))
        };
        let lease = |generation: i64, now: i64| Lease {
            work_id: &id,
            principal_id: PRINCIPAL,
            claim_generation: generation,
            lease_token_hash: "generated-token",
            now,
        };
        if end == "queued" {
            let nth = queued.len();
            // Claimed and released: the history a long-lived request leaves.
            for c in 0..cycles / waiting + usize::from(nth < cycles % waiting) {
                let era = clock.era();
                let now = clock.tick(era, 1);
                let held = claim(&format!("{id}-{c}"), now)?;
                let now = clock.tick(era, 1);
                refused(queue::release(
                    conn,
                    lease(held.claim_generation, now),
                    "generated",
                ))?;
            }
            queued.push(id.clone());
            continue;
        }
        if end == "cancelled" {
            let now = clock.tick(era, 1);
            refused(queue::cancel_from_desktop(conn, &id, 1, now))?;
            continue;
        }
        let now = clock.tick(era, 1);
        let held = claim(&id, now)?;
        let generation = held.claim_generation;
        if end == "claimed" {
            continue;
        }
        if end == "failed" {
            let now = clock.tick(era, 1);
            refused(queue::fail(
                conn,
                lease(generation, now),
                "not_found",
                "nothing matched",
                false,
            ))?;
            continue;
        }
        if end == "running" {
            // `running` is reached by a progress report.
            let now = clock.tick(era, 1);
            refused(queue::progress(
                conn,
                lease(generation, now),
                Progress {
                    sequence: 1,
                    stage: "searching",
                    completed: Some(1),
                    total: Some(3),
                    message: Some("looking it up"),
                },
            ))?;
            continue;
        }
        let result = format!("r-{i:06}");
        let result_digest = format!("result-{i:06}");
        let body = format!(
            "{{\"outcome\":\"match\",\"note\":\"{}\"}}",
            random.text(500)
        );
        let now = clock.tick(era, 1);
        let done = refused(queue::complete(
            conn,
            lease(generation, now),
            Completion {
                key: &id,
                request_digest: "generated",
                input_digest: &digest,
                id: &result,
                digest: &result_digest,
                result_json: &body,
                validation: "verified",
            },
        ))?;
        if end == "applied" {
            let now = clock.tick(era, 0);
            let held = refused(queue::reserve_review(
                conn,
                &id,
                &result_digest,
                done.revision,
                now,
            ))?;
            let now = clock.tick(era, 1);
            refused(queue::finish_review(
                conn,
                &id,
                held.revision,
                "applied",
                now,
            ))?;
        } else if end == "discarded" {
            let now = clock.tick(era, 1);
            refused(queue::discard(
                conn,
                &id,
                Some(&result_digest),
                done.revision,
                now,
            ))?;
        }
    }
    Ok(queued)
}

fn check_findings(conn: &Connection, library: &str, present: &[&Album], p: &Params) -> Result<()> {
    let upsert = |i: usize, album: Option<&str>, kind: &str| -> Result<i64> {
        let check = CHECKS[i % CHECKS.len()];
        let severity = ["info", "warn", "error"][i % 3];
        let summary = format!("{kind} issue {i}");
        let detail = format!("{{\"files\":[\"01 - Track.flac\"],\"n\":{i}}}");
        findings::upsert_finding(
            conn,
            check,
            album,
            severity,
            &summary,
            Some(&detail),
            &iso(i),
        )
        .map_err(text)
    };
    let album = |i: usize| present[(i / CHECKS.len()) % present.len()].id.as_str();
    for i in 0..p.resolved {
        upsert(i, Some(album(i)), "resolved")?;
    }
    for check in CHECKS {
        findings::resolve_unseen(conn, check, &[], None, NOW_ISO).map_err(text)?;
    }
    for i in 0..p.ignored {
        let id = upsert(i, Some(album(i)), "ignored")?;
        findings::ignore_finding(conn, id, Some("kept as it is"), NOW_ISO).map_err(text)?;
    }
    // One finding of each check is about the library, not an album.
    for i in 0..p.open {
        upsert(i, (i >= CHECKS.len()).then(|| album(i)), "open")?;
    }
    for (c, check) in CHECKS.iter().enumerate() {
        for n in 0..3 {
            let started = iso(c * 10 + n);
            let run = findings::insert_run(conn, check, &started, library, "all").map_err(text)?;
            findings::complete_run(conn, run, &started, 5, 12).map_err(text)?;
        }
    }
    let run = findings::insert_run(conn, CHECKS[1], NOW_ISO, library, "all").map_err(text)?;
    findings::fail_run(conn, run, NOW_ISO, "interrupted", 0, 3).map_err(text)?;
    Ok(())
}

fn approvals(conn: &Connection, present: &[&Album], count: usize) -> Result<()> {
    for i in 0..count {
        let proposal = ProposalRow {
            id: format!("proposal-{i:04}"),
            pairing_id: PRINCIPAL.into(),
            album_id: present[i % present.len()].id.clone(),
            base_revision: "revision-1".into(),
            patch: "{}".into(),
            digest: format!("patch-{i}"),
            kinds: "[\"tags\"]".into(),
            diff: "{}".into(),
            created_at: iso(i),
            expires_at: "2027-01-16T08:00:00Z".into(),
        };
        agent::insert_proposal(conn, &proposal).map_err(text)?;
        agent::insert_approval(
            conn,
            &ApprovalRow {
                id: format!("approval-{i:04}"),
                pairing_id: PRINCIPAL.into(),
                action: "fix_apply".into(),
                proposal_id: Some(proposal.id),
                request: None,
                request_digest: format!("request-{i}"),
                album_revision: Some("revision-1".into()),
                kinds: "[\"tags\"]".into(),
                state: "pending".into(),
                reason: None,
                created_at: proposal.created_at,
                expires_at: proposal.expires_at,
                decided_at: None,
                operation_id: None,
            },
        )
        .map_err(text)?;
    }
    Ok(())
}

/// Fill a new catalog. `scanned` is saved as a scan would save it, then some
/// albums go Missing by a second save without them.
pub fn generate(
    conn: &mut Connection,
    library: &str,
    scanned: &[Album],
    p: &Params,
    seed: u64,
) -> Result<Facts> {
    let mut random = Random(seed.max(1));
    // Every call commits by itself; this connection alone does not wait for
    // the disk. Measured connections never turn this off.
    conn.pragma_update(None, "synchronous", "OFF")
        .map_err(text)?;
    albums::save_snapshot(conn, library, SCANNED_AT, NOW_ISO, scanned).map_err(text)?;
    let step = scanned.len() / p.missing.max(1);
    let missing: Vec<String> = (0..p.missing)
        .map(|i| scanned[i * step].id.clone())
        .collect();
    let present: Vec<&Album> = scanned
        .iter()
        .filter(|a| !missing.contains(&a.id))
        .collect();
    let kept: Vec<Album> = present.iter().map(|&a| a.clone()).collect();
    albums::save_snapshot(conn, library, SCANNED_AT, NOW_ISO, &kept).map_err(text)?;

    settings::set_raw(conn, "snapshot_retention_count", "10").map_err(text)?;
    // Stands for a key the keyring could not take yet: the start-up copy
    // must leave it out.
    settings::set_raw(conn, "acoustid_api_key", "not-a-key").map_err(text)?;
    let pairing = PairingRow {
        id: PRINCIPAL.into(),
        name: "Measurement".into(),
        scopes: "[\"read\"]".into(),
        secret_fingerprint: "0".repeat(64),
        created_at: iso(0),
        last_used_at: None,
        revoked_at: None,
        last_listened_at: None,
    };
    agent::insert_pairing(conn, &pairing, 10).map_err(text)?;
    check_findings(conn, library, &present, p)?;
    let queued = requests(conn, &present, p, &mut random)?;
    approvals(conn, &present, p.approvals)?;
    let epoch = queue::epoch(conn).map_err(text)?;
    // The app publishes its outbox as it goes: all but the newest are gone.
    let head = delegation_events::head(conn, &epoch).map_err(text)?;
    queue::ack_outbox(conn, &epoch, head - 100).map_err(text)?;

    for album in scanned {
        for track in 1..=p.fingerprints {
            let record = FingerprintRecord {
                filename: format!("{track:02} - Track.flac"),
                fingerprint: random.text(FINGERPRINT_CHARS),
                duration_s: 180.0 + track as f64,
                acoustid_recording_mbid: (track % 3 != 0)
                    .then(|| format!("{:032x}", random.next())),
                acoustid_score: (track % 3 != 0).then_some(0.93),
                last_computed_at: NOW_ISO.into(),
                fingerprint_impl: "chromaprint".into(),
                acoustid_lookup_state: Some("done".into()),
                acoustid_lookup_failures: 0,
                acoustid_retry_after: None,
            };
            upsert_track_fingerprint(conn, &album.id, &record).map_err(text)?;
        }
        for track in 1..=p.tags {
            let tag = ["favorite", "live", "remaster", "vinyl rip"][(random.next() % 4) as usize];
            let file = format!("{track:02} - Track.flac");
            track_tags::add_track_tag(conn, &album.id, &file, tag, NOW_ISO).map_err(text)?;
        }
    }
    Ok(Facts {
        missing,
        queued,
        principal: PRINCIPAL.into(),
        check_id: CHECKS[0].into(),
        epoch,
    })
}
