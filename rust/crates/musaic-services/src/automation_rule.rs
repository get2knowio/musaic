//! The automation rule (spec 020): what it is, what agreeing to it covers, and
//! which albums it may not look at.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use musaic_core::album_fields::display_artist;
use musaic_db::automation_runs::{AlbumFacts, DecisionRow, Outcome};
use musaic_db::release_confirmations::{EvaluatedFacts, evaluated_facts};
use musaic_net::Transport;
use musaic_resolve::compare::{DiskTrack, Edition};
use musaic_resolve::resolver::is_mbid;
use musaic_resolve::unique_fit::{FitAlbum, Verdict, judge};
use musaic_scan::flacmeta;
use rusqlite::Connection;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::approval::{Parts, files_digest};
use crate::automation_consent::RuleRef;
use crate::automation_listing::{ListingRequest, list};
use crate::editions::disk_track;
use crate::error::OpError;
use crate::scan::HeldAlbums;
use crate::sources::file_name;

pub const RULE_ID: &str = "confirm-unique-release";
/// Raised with any change to what the rule does: consent given to another
/// version lapses.
pub const RULE_VERSION: u32 = 1;
pub const RULE_NAME: &str = "Confirm a uniquely evidenced release";

/// When it runs, as keys the UI words.
pub const TIMING: [&str; 2] = ["after_scan", "run_now"];
/// What it changes.
pub const EFFECTS: [&str; 1] = ["confirms_match_in_catalog"];
/// What it never does.
pub const NEVER: [&str; 5] = [
    "writes_music_files",
    "writes_artwork",
    "renames_or_moves",
    "replaces_a_choice",
    "uses_an_assistant",
];
/// Who is asked.
pub const LOOKUPS: [&str; 1] = ["musicbrainz"];
/// What stops it.
pub const STOPS: [&str; 5] = [
    "pause",
    "mode_change",
    "library_change",
    "restore",
    "rule_change",
];

/// The rule as consent binds it: its id, version and a digest of what was
/// shown about it.
pub fn rule_ref() -> RuleRef {
    let mut text = format!("{RULE_ID}\n{RULE_VERSION}\n{RULE_NAME}\n");
    for list in [&TIMING[..], &EFFECTS, &NEVER, &LOOKUPS, &STOPS] {
        text.push_str(&list.join(","));
        text.push('\n');
    }
    RuleRef {
        id: RULE_ID.to_owned(),
        version: RULE_VERSION,
        digest: hex(&Sha256::digest(text.as_bytes())),
    }
}

/// The rule's name as runs and confirmations store it.
pub fn stored_rule_id() -> String {
    format!("{RULE_ID}@{RULE_VERSION}")
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Why the rule may not look at an album. An album with several reasons has
/// the first of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Exclusion {
    CollectorChoice,
    EarlierConfirmation,
    Rejected,
    PriorDecision,
    OpenRequest,
    AwaitingApproval,
    Missing,
    Held,
}

impl Exclusion {
    /// The reason as decisions store it.
    pub fn code(self) -> &'static str {
        match self {
            Self::CollectorChoice => "collector_choice",
            Self::EarlierConfirmation => "earlier_confirmation",
            Self::Rejected => "rejected",
            Self::PriorDecision => "prior_decision",
            Self::OpenRequest => "open_request",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Missing => "missing",
            Self::Held => "held",
        }
    }
}

fn exclusion(facts: &AlbumFacts, held: &HeldAlbums) -> Option<Exclusion> {
    let is_held =
        held.ids.contains(&facts.id) || facts.path.as_ref().is_some_and(|p| held.paths.contains(p));
    [
        (facts.collector_choice, Exclusion::CollectorChoice),
        (facts.rule_confirmation, Exclusion::EarlierConfirmation),
        (facts.rejected, Exclusion::Rejected),
        (facts.prior_decision, Exclusion::PriorDecision),
        (facts.open_request, Exclusion::OpenRequest),
        (facts.awaiting_approval, Exclusion::AwaitingApproval),
        (facts.missing, Exclusion::Missing),
        (is_held, Exclusion::Held),
    ]
    .into_iter()
    .find_map(|(holds, why)| holds.then_some(why))
}

/// Every album of `library_path` (or `album` alone) with why it is excluded,
/// if it is. Reads the database only; no lookup.
pub fn exclusions(
    conn: &Connection,
    library_path: &str,
    album: Option<&str>,
    held: &HeldAlbums,
    now_iso: &str,
) -> musaic_db::Result<BTreeMap<String, Option<Exclusion>>> {
    Ok(
        musaic_db::automation_runs::album_facts(conn, library_path, album, now_iso)?
            .into_iter()
            .map(|facts| {
                let why = exclusion(&facts, held);
                (facts.id, why)
            })
            .collect(),
    )
}

/// Which album to evaluate.
pub struct Evaluate<'a> {
    pub library_path: &'a str,
    pub album_id: &'a str,
    /// The albums an unfinished save or conversion holds.
    pub held: &'a HeldAlbums,
    pub now_iso: &'a str,
}

/// The digests of what an answer was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Digests {
    /// Everything: the files and the database's part.
    pub inputs: String,
    /// What the database holds, compared inside the write's transaction.
    pub database: String,
    /// The files, compared again under the album's slot.
    pub files: String,
}

const UNREADABLE: &str = "unreadable";

impl Digests {
    /// Whether the album's folder and files could be looked at. When not,
    /// `files` says nothing about them, nor about a change.
    pub fn files_readable(&self) -> bool {
        self.files != UNREADABLE
    }
}

#[derive(Debug, Clone)]
pub struct Evaluation {
    pub outcome: Outcome,
    pub reason: Option<&'static str>,
    pub release_mbid: Option<String>,
    pub release_group_mbid: Option<String>,
    pub evidence: Option<String>,
    pub inputs: Option<Digests>,
}

/// The part of [`digests`] the database holds; `None` when there is no such
/// album. Reads no file, so the write can compare it in its transaction.
pub fn database_digest(conn: &Connection, album_id: &str) -> musaic_db::Result<Option<String>> {
    Ok(evaluated_facts(conn, album_id)?.map(|facts| database_part(&facts)))
}

fn database_part(facts: &EvaluatedFacts) -> String {
    let mut database = Parts::default();
    for value in [
        &facts.path,
        &facts.missing_since,
        &facts.release_group_mbid,
        &facts.release_mbid,
    ] {
        // Absent and empty are two states.
        database
            .add([u8::from(value.is_some())])
            .add(value.as_deref().unwrap_or_default());
    }
    database.add([u8::from(facts.chosen)]);
    for group in &facts.blocked {
        database.add(group);
    }
    database.hex()
}

/// The digests of the album as it is now, its files read from disk; `None`
/// when there is no such album.
pub fn digests(conn: &Connection, album_id: &str) -> Result<Option<Digests>, OpError> {
    let Some(facts) = evaluated_facts(conn, album_id)? else {
        return Ok(None);
    };
    let database = database_part(&facts);
    let files = facts
        .path
        .as_deref()
        .map(Path::new)
        .filter(|d| d.is_dir())
        .and_then(|dir| {
            let names = musaic_scan::list_flacs(dir)
                .iter()
                .map(|p| file_name(p))
                .collect();
            files_digest(dir, &names).ok()
        })
        .unwrap_or_else(|| UNREADABLE.to_owned());
    let mut inputs = Parts::default();
    inputs.add(&database).add(&files);
    Ok(Some(Digests {
        inputs: inputs.hex(),
        database,
        files,
    }))
}

/// The album as its own files describe it; `Err` is why the evidence is
/// incomplete. The folder's name and the database's row stand in for nothing.
fn read_album(paths: &[PathBuf]) -> Result<FitAlbum, &'static str> {
    let mut album = FitAlbum::default();
    let mut names: Option<(String, String)> = None;
    let mut discs = flacmeta::DiscEvidence::default();
    if paths.is_empty() {
        return Err("no_files");
    }
    for path in paths {
        let file = file_name(path);
        let Ok(meta) = flacmeta::read(path) else {
            album.unreadable += 1;
            album.files.push(DiskTrack {
                file,
                ..DiskTrack::default()
            });
            continue;
        };
        let tag = |key| meta.values(key).next();
        let artist = display_artist(tag("albumartist"), tag("artist"), None, false);
        let title = tag("album").unwrap_or_default().trim().to_owned();
        if artist.is_empty() || title.is_empty() {
            return Err("tags_missing");
        }
        let these = (artist, title);
        if names.as_ref().is_some_and(|n| *n != these) {
            return Err("tags_disagree");
        }
        names = Some(these);
        discs.add(&meta);
        album.files.push(disk_track(file, &meta));
    }
    (album.artist, album.title) = names.ok_or("unreadable_file")?;
    // The set's own releases are ruled out by their track count, which would
    // leave one that holds this disc alone looking like the only fit.
    if discs.lacks_discs() {
        return Err("disc_of_a_set");
    }
    Ok(album)
}

/// What a decision's evidence says, read back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Evidence {
    pub title: String,
    pub date: String,
    pub country: String,
    pub labels: Vec<String>,
    /// What agreed, as keys the UI words.
    pub agreed: Vec<String>,
    pub releases: usize,
    pub tracks: usize,
}

/// `None` for text [`evaluate`] did not write.
pub fn read_evidence(text: &str) -> Option<Evidence> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let release = value.get("release")?;
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let list = |v: &serde_json::Value| {
        let items = v.as_array().map(Vec::as_slice).unwrap_or_default();
        items.iter().map(text).collect::<Vec<_>>()
    };
    let count = |v: &serde_json::Value| v.as_u64().unwrap_or(0) as usize;
    Some(Evidence {
        title: text(&release["title"]),
        date: text(&release["date"]),
        country: text(&release["country"]),
        labels: list(&release["labels"]),
        agreed: list(&value["agreed"]),
        releases: count(&value["compared"]["releases"]),
        tracks: count(&value["compared"]["tracks"]),
    })
}

/// The digest of an evaluated list: which albums, what would become of each,
/// and which release.
pub fn list_digest(rows: &[DecisionRow]) -> String {
    let mut rows: Vec<&DecisionRow> = rows.iter().collect();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    let mut parts = Parts::default();
    for row in rows {
        parts
            .add(&row.id)
            .add(row.album_id.as_deref().unwrap_or_default())
            .add(format!("{:?}", row.outcome))
            .add(row.release_mbid.as_deref().unwrap_or_default());
    }
    parts.hex()
}

/// Plain facts about the release that would be confirmed: what it is and what
/// agreed. No path.
fn evidence(release: &Edition, releases: usize, tracks: usize) -> String {
    json!({
        "release": {
            "title": release.title,
            "date": release.date,
            "country": release.country,
            "labels": release.labels,
        },
        "agreed": ["artist", "album_title", "track_count", "track_titles", "durations"],
        "compared": {"releases": releases, "tracks": tracks},
    })
    .to_string()
}

fn answer(outcome: Outcome, reason: Option<&'static str>, inputs: Option<Digests>) -> Evaluation {
    Evaluation {
        outcome,
        reason,
        release_mbid: None,
        release_group_mbid: None,
        evidence: None,
        inputs,
    }
}

/// What the rule would do with one album, and why. Writes nothing. An album
/// it may not look at is answered before any request.
pub fn evaluate<T: Transport + ?Sized>(
    conn: &Connection,
    transport: &T,
    request: &Evaluate<'_>,
) -> Result<Evaluation, OpError> {
    let album_id = request.album_id;
    let excluded = exclusions(
        conn,
        request.library_path,
        Some(album_id),
        request.held,
        request.now_iso,
    )?;
    match excluded.get(album_id) {
        None => return Ok(answer(Outcome::Gone, None, None)),
        Some(Some(why)) => return Ok(answer(Outcome::Excluded, Some(why.code()), None)),
        Some(None) => {}
    }
    // Before anything is read, so a change made meanwhile is seen later.
    let (Some(facts), Some(inputs)) = (evaluated_facts(conn, album_id)?, digests(conn, album_id)?)
    else {
        return Ok(answer(Outcome::Gone, None, None));
    };
    let readable = inputs.files_readable();
    let inputs = Some(inputs);
    let dir = facts.path.as_deref().map(Path::new);
    let Some(dir) = dir.filter(|d| readable && std::fs::read_dir(d).is_ok()) else {
        return Ok(answer(
            Outcome::CouldNotEvaluate,
            Some("folder_unreadable"),
            inputs,
        ));
    };
    let album = match read_album(&musaic_scan::list_flacs(dir)) {
        Ok(album) => album,
        Err(why) => return Ok(answer(Outcome::Incomplete, Some(why), inputs)),
    };
    let blocked = musaic_db::mb_anchor::get_blocked_mb_release_groups(conn, album_id)?;
    let listing = list(
        transport,
        &ListingRequest {
            artist: &album.artist,
            title: &album.title,
            observed_group: facts.release_group_mbid.as_deref().filter(|g| is_mbid(g)),
            blocked: &blocked,
        },
    );
    let listing = match listing {
        Ok(listing) => listing,
        Err(failed) => {
            let why = if failed.offline {
                "offline"
            } else {
                "lookup_failed"
            };
            return Ok(answer(Outcome::CouldNotEvaluate, Some(why), inputs));
        }
    };
    let verdict = judge(&album, &listing.releases);
    // Two that fit stay two, whatever was not read.
    if listing.cut_short && verdict != Verdict::NotUnique {
        return Ok(answer(Outcome::Incomplete, Some("list_cut_short"), inputs));
    }
    Ok(match verdict {
        Verdict::NotUnique => answer(Outcome::NotUnique, None, inputs),
        Verdict::Incomplete => answer(Outcome::Incomplete, Some("release_unclear"), inputs),
        Verdict::NoFit => answer(Outcome::NoFit, None, inputs),
        Verdict::Unique(id) => {
            let Some(release) = listing.releases.iter().find(|r| r.release_id == id) else {
                return Err(OpError::internal("the release that fits is not listed"));
            };
            Evaluation {
                release_group_mbid: Some(release.group_id.clone()),
                evidence: Some(evidence(release, listing.releases.len(), album.files.len())),
                release_mbid: Some(id.clone()),
                ..answer(Outcome::WouldConfirm, None, inputs)
            }
        }
    })
}
