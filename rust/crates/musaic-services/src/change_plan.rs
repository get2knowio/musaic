//! What choosing an edition would change (spec 013): read-only. [`derive`]
//! gathers one album's facts from the database and its folder, and folds them
//! with the chosen edition into a [`ChangePlan`]. Nothing is written or
//! fetched, and no plan is kept: each request derives again (rule 2).
//!
//! The plan describes what [`apply_album_changes`](crate::apply) does with the
//! same values: album tags go to every FLAC, a new track number also renames a
//! file with a numeric prefix, a new cover is embedded in every file and
//! written as `cover.jpg`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use musaic_commands::auth::hex_encode;
use musaic_fsops::plan::{TargetFile, Templates, derive_plan, render_targets};
use musaic_resolve::compare::{Art, Edition, Reading, compare};
use musaic_resolve::{AlbumResolution, FieldFact};
use musaic_scan::flacmeta::{self, FlacMeta};
use musaic_tags::apply::proposed_filename_with;
use musaic_tags::is_cover_sidecar_name;
use musaic_tags::sidecar::COMPETING_COVER_FILES;
use rusqlite::Connection;
use sha2::{Digest, Sha256};

use crate::album_save_record::{Held, Outcome, SaveRecord, SourceRef, Step, StepGroup};
use crate::albums::AlbumRow;
use crate::apply::Numbering;
use crate::approval::{Parts, files_digest, process_id};
use crate::editions::{StagedArt, disk_tracks};
use crate::error::{OpError, Subject};
use crate::sources::cached_album;

const TAGS_SIDECAR: &str = musaic_fsops::sidecar::SIDECAR_FILENAME;
const COVER_SIDECAR: &str = "cover.jpg";

/// A kind of change a request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Match,
    Tags,
    Cover,
    Files,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Match, Kind::Tags, Kind::Cover, Kind::Files];

    pub fn code(self) -> &'static str {
        match self {
            Kind::Match => "match",
            Kind::Tags => "tags",
            Kind::Cover => "cover",
            Kind::Files => "files",
        }
    }

    pub fn from_code(code: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.code() == code)
    }
}

/// What one row of a plan changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Match,
    Tag,
    Cover,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Verified,
    Conflict,
    Excluded,
}

/// Why a row is a conflict or left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    RenameCollision(String),
    ValueDisagrees,
    /// Two sources propose different values; neither is chosen.
    SourcesDisagree,
    ArtUnavailable(String),
    NotRequested(String),
    FolderRenameSeparate,
    ExtraFileUntouched,
    NoArtwork,
    ResearchProposalWaiting,
    AlbumMissing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectKind {
    Tags,
    Rename,
    EmbedArt,
    WriteSidecar,
    RemoveSidecar,
    TagsSidecar,
}

/// One file or sidecar a change touches, by its name in the album's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effect {
    pub what: EffectKind,
    pub before: String,
    pub after: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Edition,
    StoredMatch,
    Files,
    Collector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Certainty {
    Verified,
    Likely,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Overwrite,
    Rename,
    Replacement,
}

/// One file's own old value of an album tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileValue {
    pub file: String,
    pub old: Option<String>,
}

/// The image a cover change would write. Dimensions only for a staged one: a
/// held edition's image is a thumbnail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCover {
    pub reference: String,
    pub mime: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// The art there now, and the new one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverState {
    pub embedded: bool,
    pub sidecars: Vec<String>,
    pub new: Option<NewCover>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub id: String,
    pub kind: ChangeKind,
    pub group: Group,
    pub reason: Option<Reason>,
    pub file: Option<String>,
    pub field: Option<String>,
    pub old: Option<String>,
    pub new: Option<String>,
    pub files: Vec<FileValue>,
    pub cover: Option<CoverState>,
    pub source: Source,
    pub certainty: Certainty,
    pub marks: Vec<Mark>,
    pub effects: Vec<Effect>,
    pub requires: Vec<String>,
    /// Why effects that look separate cannot be split.
    pub inseparable: Option<&'static str>,
    pub ticked: bool,
}

/// A change left out because what it needs is unticked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub id: String,
    pub needed: String,
    pub kind: ChangeKind,
    pub field: Option<String>,
    pub file: Option<String>,
}

/// What an approval of a preview is bound by: one lower-case hex SHA-256 per
/// part of the state read (spec 014, data-model.md).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Approval {
    pub library: String,
    pub files: String,
    pub settings: String,
    pub evidence: String,
    pub selection: String,
}

impl Approval {
    fn parts(&self) -> [(&'static str, &str); 5] {
        [
            ("library", &self.library),
            ("files", &self.files),
            ("settings", &self.settings),
            ("evidence", &self.evidence),
            ("selection", &self.selection),
        ]
    }

    /// The names of the parts that are not as in `other`.
    pub fn differing(&self, other: &Approval) -> Vec<&'static str> {
        self.parts()
            .iter()
            .zip(other.parts())
            .filter(|(a, b)| a.1 != b.1)
            .map(|(a, _)| a.0)
            .collect()
    }
}

/// How much of each kind the selected changes affect: the match, the music
/// files whose tags or picture are written, the files renamed, and the files
/// beside the music written or removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Effects {
    pub catalog: usize,
    pub tags: usize,
    pub names: usize,
    pub beside: usize,
}

/// Why a preview cannot be approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    AlbumMissing,
    SaveUnfinished,
    Stale,
    NothingSelected,
}

impl Blocked {
    pub fn code(self) -> &'static str {
        match self {
            Blocked::AlbumMissing => "album_missing",
            Blocked::SaveUnfinished => "save_unfinished",
            Blocked::Stale => "stale",
            Blocked::NothingSelected => "nothing_selected",
        }
    }
}

/// One album's plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangePlan {
    pub album_id: String,
    pub release_id: String,
    pub missing: bool,
    /// The album folder's name.
    pub folder: String,
    pub kinds: Vec<Kind>,
    /// A digest of the state read; ticks are not part of it.
    pub derived_from: String,
    pub changes: Vec<Change>,
    pub removed: Vec<Removed>,
    /// Absent exactly when `blocked` says why.
    pub approval: Option<Approval>,
    pub effects: Effects,
    pub blocked: Option<Blocked>,
    /// The interrupted save that must be accounted for before this album is
    /// previewed for approval again (set by the host, which holds the records).
    pub unfinished_save: Option<String>,
    /// The names `approval.files` is over: every file a selected change
    /// touches, and the folder's cover files.
    pub touched: BTreeSet<String>,
}

/// The sources of values besides an edition (spec 014, D8). One request may
/// name several; a value two of them propose alike is one change, and two
/// values for one field of one file are a conflict.
#[derive(Debug, Clone, Copy, Default)]
pub struct Others<'a> {
    /// The corrections of the stored match, as the resolver holds them.
    pub stored: Option<&'a AlbumResolution>,
    /// The staged image as the cover, with no edition behind it.
    pub supplied_cover: bool,
    /// Track file names from the naming template.
    pub file_names: bool,
    /// The collector's mark on the stored release, with no edition looked up
    /// (the match-only change of a batch).
    pub confirm_match: bool,
}

impl Others<'_> {
    pub fn is_empty(&self) -> bool {
        self.stored.is_none() && !self.supplied_cover && !self.file_names && !self.confirm_match
    }
}

const STORED: &str = "stored_match";
const SUPPLIED: &str = "supplied_cover";
const NAMES: &str = "file_names";
const CONFIRM: &str = "stored_confirm";

/// What one album's plan is asked for.
#[derive(Debug, Clone, Copy)]
pub struct PlanRequest<'a> {
    pub album_id: &'a str,
    /// The chosen edition; empty when the values come from `others` alone.
    pub release_id: &'a str,
    pub others: Others<'a>,
    /// Every held edition: a reading is relative to the others.
    pub editions: &'a [Edition],
    pub unticked: &'a BTreeSet<String>,
    /// Manual mode: nothing is ticked but these, and `unticked` is not read.
    pub only: Option<&'a BTreeSet<String>>,
    pub kinds: &'a [Kind],
    pub staged: Option<&'a StagedArt>,
    pub held_revision: u64,
}

impl PlanRequest<'_> {
    /// Whether the request selects this change (not looking at what it needs).
    fn selects(&self, id: &str) -> bool {
        match self.only {
            Some(only) => only.contains(id),
            None => !self.unticked.contains(id),
        }
    }
}

/// The read-only facts of an album folder an edit is validated against.
pub(crate) fn read_metas(dir: &Path, names: &[String]) -> Vec<(String, FlacMeta)> {
    names
        .iter()
        .filter_map(|name| Some((name.clone(), flacmeta::read(&dir.join(name)).ok()?)))
        .collect()
}

/// One entry of the album folder.
#[derive(Debug, Clone)]
struct Entry {
    name: String,
    is_file: bool,
    len: u64,
    mtime: u128,
}

fn listing(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let meta = std::fs::metadata(e.path()).ok();
        out.push(Entry {
            name: e.file_name().to_string_lossy().into_owned(),
            is_file: meta.as_ref().is_some_and(|m| m.is_file()),
            len: meta.as_ref().map_or(0, |m| m.len()),
            mtime: meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos()),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

struct Facts {
    row: AlbumRow,
    missing: bool,
    stored: Option<(String, Option<String>)>,
    /// The stored match is the collector's choice already.
    stored_chosen: bool,
    research_waiting: bool,
    my_tags: bool,
    templates: Templates,
    dir: PathBuf,
    entries: Vec<Entry>,
}

fn facts(conn: &Connection, library_dir: &str, album_id: &str) -> Result<Facts, OpError> {
    let row =
        cached_album(conn, Some(library_dir), album_id)?.ok_or_else(|| OpError::NotFound {
            details: None,
            what: Subject::Album,
            id: album_id.to_string(),
            message: "Album not found".into(),
        })?;
    let missing = musaic_db::albums::missing_since(conn, album_id)?.is_some_and(|s| !s.is_empty());
    let stored = musaic_db::mb_anchor::get_album_mb_anchor(conn, album_id)?;
    let stored_chosen = stored.as_ref().is_some_and(|a| a.chosen);
    let stored = stored.map(|a| (a.release_group_mbid, a.release_mbid));
    let blocked = musaic_db::mb_anchor::get_blocked_mb_release_groups(conn, album_id)?;
    let research_waiting = musaic_db::delegated_work::unresolved_for_albums(conn, &[album_id])?
        .iter()
        .any(|w| w.state == "awaiting_review");
    let my_tags = !musaic_db::renames::album_track_tags(conn, album_id)?.is_empty();
    let templates = Templates::from_settings(conn)?;
    let dir = PathBuf::from(&row.album.path);
    let entries = match listing(&dir) {
        Ok(e) => e,
        Err(_) if missing => Vec::new(),
        Err(_) => return Err(unreadable()),
    };
    Ok(Facts {
        row,
        missing,
        stored: stored.filter(|(g, _)| !blocked.contains(g)),
        stored_chosen,
        research_waiting,
        my_tags,
        templates,
        dir,
        entries,
    })
}

fn unreadable() -> OpError {
    OpError::Conflict {
        message: "The album's files cannot be read now.".into(),
        details: None,
    }
}

fn digest(f: &Facts, held_revision: u64) -> String {
    let mut h = Sha256::new();
    let mut part = |p: &str| {
        h.update((p.len() as u64).to_be_bytes());
        h.update(p.as_bytes());
    };
    let mut row = f.row.json.clone();
    if let crate::json::Json::Obj(pairs) = &mut row {
        pairs.retain(|(k, _)| k != "scanned_at");
    }
    part(&row.dumps());
    part(&f.row.album.path);
    part(&format!(
        "{} {:?} {} {} {held_revision} {:?}",
        f.missing, f.stored, f.research_waiting, f.my_tags, f.templates
    ));
    for e in &f.entries {
        part(&e.name);
        part(&format!("{} {} {}", e.is_file, e.len, e.mtime));
    }
    hex_encode(&h.finalize())[..32].to_string()
}

/// What the selected changes affect.
fn effects_of(changes: &[Change]) -> Effects {
    let mut tags = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut beside = BTreeSet::new();
    let mut catalog = 0;
    for c in changes.iter().filter(|c| c.ticked) {
        catalog += usize::from(c.kind == ChangeKind::Match);
        for e in &c.effects {
            match e.what {
                EffectKind::Tags | EffectKind::EmbedArt => tags.insert(&e.before),
                EffectKind::Rename => names.insert(&e.before),
                EffectKind::WriteSidecar | EffectKind::RemoveSidecar | EffectKind::TagsSidecar => {
                    beside.insert(&e.before)
                }
            };
        }
    }
    Effects {
        catalog,
        tags: tags.len(),
        names: names.len(),
        beside: beside.len(),
    }
}

/// Every file a selected change touches, and the folder's cover files.
fn touched(f: &Facts, changes: &[Change]) -> BTreeSet<String> {
    let mut touched: BTreeSet<String> = f
        .entries
        .iter()
        .filter(|e| e.is_file && (e.name == COVER_SIDECAR || is_cover_sidecar_name(&e.name)))
        .map(|e| e.name.clone())
        .collect();
    for e in changes.iter().filter(|c| c.ticked).flat_map(|c| &c.effects) {
        touched.insert(e.before.clone());
    }
    touched
}

/// The five digests of the state `plan` was derived from (data-model.md).
/// The library part of an approval: the library's epoch (a switch or a restore
/// starts another) and the album.
pub(crate) fn library_digest(conn: &Connection, album_id: &str) -> Result<String, OpError> {
    let mut library = Parts::default();
    library
        .add(musaic_db::delegated_work::epoch(conn)?)
        .add(album_id);
    Ok(library.hex())
}

/// What the values of a plan came from, for its approval.
struct Evidence<'a> {
    album_id: &'a str,
    /// The release, or the save whose outstanding changes these are.
    source: &'a str,
    held_revision: u64,
    staged: Option<&'a StagedArt>,
    art: Option<&'a Art>,
}

fn approval(
    conn: &Connection,
    f: &Facts,
    from: &Evidence<'_>,
    plan: &ChangePlan,
) -> Result<Approval, OpError> {
    let selected: Vec<&Change> = {
        let mut v: Vec<&Change> = plan.changes.iter().filter(|c| c.ticked).collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    };

    let files = files_digest(&f.dir, &plan.touched).map_err(|_| unreadable())?;

    let mut settings = Parts::default();
    settings.add(format!("{:?}", f.templates)).add(format!(
        "{:?}",
        Numbering::for_album(conn, from.album_id, &f.dir)
    ));

    let mut evidence = Parts::default();
    evidence
        .add(process_id())
        .add(from.source)
        .add(from.held_revision.to_string())
        .add(format!("{:?}", f.stored));

    let mut selection = Parts::default();
    for c in &selected {
        selection.add(&c.id).add(format!(
            "{:?} {:?} {:?} {:?} {:?} {:?}",
            c.file, c.field, c.old, c.new, c.files, c.effects
        ));
        let Some(cover) = c.cover.as_ref().and_then(|c| c.new.as_ref()) else {
            continue;
        };
        selection.add(&cover.reference);
        // What was shown: the collector's image, or the edition's thumbnail.
        match (from.staged, from.art) {
            (Some(s), _) => selection.add(&s.bytes),
            (None, Some(Art::Held { bytes, .. })) => selection.add(bytes),
            (None, _) => &mut selection,
        };
    }

    Ok(Approval {
        library: library_digest(conn, from.album_id)?,
        files,
        settings: settings.hex(),
        evidence: evidence.hex(),
        selection: selection.hex(),
    })
}

/// `from` is the release, or the name of another source (N11).
pub(crate) fn change_id(album_id: &str, from: &str, kind: &str, file: &str, field: &str) -> String {
    let mut h = Sha256::new();
    for part in [album_id, from, kind, file, field] {
        h.update((part.len() as u64).to_be_bytes());
        h.update(part.as_bytes());
    }
    hex_encode(&h.finalize())[..16].to_string()
}

/// Whitespace runs collapsed and ends trimmed; case kept.
fn normal(v: &str) -> String {
    v.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether writing `new` over `old` would change anything a reader sees.
fn differs(field: &str, old: Option<&str>, new: &str) -> bool {
    let old = normal(old.unwrap_or(""));
    if field == "year" {
        return old.chars().take(4).collect::<String>() != new;
    }
    old != normal(new)
}

fn known(v: Option<&String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn row_of(
    request: &PlanRequest<'_>,
    kind: ChangeKind,
    file: Option<&str>,
    field: Option<&str>,
) -> Change {
    let code = match kind {
        ChangeKind::Match => "match",
        ChangeKind::Tag => "tag",
        ChangeKind::Cover => "cover",
        ChangeKind::File => "file",
    };
    Change {
        id: change_id(
            request.album_id,
            request.release_id,
            code,
            file.unwrap_or(""),
            field.unwrap_or(""),
        ),
        kind,
        group: Group::Verified,
        reason: None,
        file: file.map(str::to_string),
        field: field.map(str::to_string),
        old: None,
        new: None,
        files: Vec::new(),
        cover: None,
        source: Source::Edition,
        certainty: Certainty::Unknown,
        marks: Vec::new(),
        effects: Vec::new(),
        requires: Vec::new(),
        inseparable: None,
        ticked: true,
    }
}

/// A row whose values come from `from` rather than the chosen edition.
fn row_from(
    request: &PlanRequest<'_>,
    from: &str,
    kind: ChangeKind,
    file: Option<&str>,
    field: Option<&str>,
) -> Change {
    let request = PlanRequest {
        release_id: from,
        ..*request
    };
    row_of(&request, kind, file, field)
}

/// Make a row a conflict or left out: it writes nothing. A conflict still goes
/// with the change it needs; one left out needs nothing.
fn set_aside(c: &mut Change, group: Group, reason: Reason) {
    c.group = group;
    c.reason = Some(reason);
    c.ticked = false;
    c.effects.clear();
    if group == Group::Excluded {
        c.requires.clear();
    }
}

fn left_out(mut c: Change, reason: Reason) -> Change {
    set_aside(&mut c, Group::Excluded, reason);
    c
}

fn effect(what: EffectKind, before: &str, after: Option<&str>) -> Effect {
    Effect {
        what,
        before: before.to_string(),
        after: after.map(str::to_string),
    }
}

/// The album values an edition implies: the work's own, as the resolver
/// proposes them. No genre.
fn album_values(e: &Edition) -> Vec<(&'static str, String)> {
    let artist = known(e.group_artist.as_ref());
    let sort = known(e.group_artist_sort.as_ref())
        .filter(|s| artist.as_ref().is_none_or(|a| normal(a) != normal(s)));
    [
        ("title", known(e.group_title.as_ref())),
        ("album_artist", artist),
        ("album_artist_sort", sort),
        ("year", known(e.group_year.as_ref())),
    ]
    .into_iter()
    .filter_map(|(f, v)| Some((f, v?)))
    .collect()
}

fn vorbis(field: &str) -> &str {
    musaic_tags::apply::FIELD_TO_VORBIS
        .iter()
        .find(|(f, _)| *f == field)
        .map_or(field, |(_, v)| v)
}

/// The names the templates give the folder and its files with the album and
/// track values given.
fn rendered(
    f: &Facts,
    conn: &Connection,
    metas: &[(String, FlacMeta)],
    album: &BTreeMap<&str, String>,
    tracks: &BTreeMap<(String, &str), String>,
) -> Result<(BTreeMap<String, String>, String), OpError> {
    let same = || (BTreeMap::new(), f.row.album.dir_name.clone());
    let Some(mut row) = musaic_db::renames::rename_plan_row(conn, &f.row.album.id)? else {
        return Ok(same());
    };
    // As the scan after an apply would leave the row: the folder's own album
    // part wins over the tag.
    if f.row.album.dir_album.is_none()
        && let Some(v) = album.get("title")
    {
        row.title = Some(v.clone());
    }
    if let Some(v) = album.get("album_artist") {
        row.album_artist = Some(v.clone());
    }
    if let Some(v) = album.get("year") {
        row.year = Some(v.clone());
    }
    let multi_disc = flacmeta::set_spans_discs(row.disc_number, row.disc_total, || {
        let mut seen = flacmeta::DiscEvidence::default();
        for (_, m) in metas {
            seen.add(m);
        }
        seen
    });
    let targets: Vec<TargetFile> = metas
        .iter()
        .map(|(name, m)| {
            let value = |field: &'static str, key: &str| {
                tracks
                    .get(&(name.clone(), field))
                    .cloned()
                    .unwrap_or_else(|| m.values(key).next().unwrap_or("").to_string())
            };
            TargetFile {
                name: name.clone(),
                tracknumber: value("tracknumber", "tracknumber"),
                title: value("title", "title"),
                artist: value("artist", "artist"),
                albumartist: album
                    .get("album_artist")
                    .cloned()
                    .unwrap_or_else(|| m.values("albumartist").next().unwrap_or("").to_string()),
                disc: if multi_disc {
                    flacmeta::file_disc(m.values("discnumber"), m.values("tracknumber"))
                        .or(row.disc_number)
                } else {
                    None
                },
            }
        })
        .collect();
    let names: Vec<String> = metas.iter().map(|(n, _)| n.clone()).collect();
    // A template that cannot be rendered proposes no name.
    let Ok((renames, dir)) =
        render_targets(&f.templates, &row, &targets, &names, &f.row.album.dir_name)
    else {
        return Ok(same());
    };
    Ok((
        renames
            .into_iter()
            .map(|r| (r.filename, r.expected))
            .collect(),
        dir.map_or_else(|| f.row.album.dir_name.clone(), |d| d.new),
    ))
}

/// The changes the chosen edition implies, every one as if it were ticked;
/// only the names the templates would give follow the ticks.
struct Candidates {
    changes: Vec<Change>,
    /// Change id -> the rename it carries.
    renames: BTreeMap<String, (String, String)>,
    /// Offered, but ticked only when the collector ticks it (genre, N12).
    off: BTreeSet<String>,
}

fn candidates(
    conn: &Connection,
    f: &Facts,
    request: &PlanRequest<'_>,
    chosen: usize,
) -> Result<Candidates, OpError> {
    let edition = &request.editions[chosen];
    let files = disk_tracks(&f.row.album.path);
    let names: Vec<String> = files.iter().map(|d| d.file.clone()).collect();
    let metas = read_metas(&f.dir, &names);
    if names.is_empty() || metas.len() != names.len() {
        return Err(unreadable());
    }
    let comparison = compare(&files, request.editions)
        .editions
        .swap_remove(chosen);
    let by_name: BTreeMap<&str, &FlacMeta> = metas.iter().map(|(n, m)| (n.as_str(), m)).collect();
    let first = |name: &str, key: &str| -> Option<String> {
        by_name
            .get(name)
            .and_then(|m| m.values(key).next())
            .map(str::to_string)
    };
    // As shown: an overwrite drops every value of the key, not only the first.
    let shown = |name: &str, key: &str| -> Option<String> {
        let all: Vec<&str> = by_name.get(name)?.values(key).collect();
        (!all.is_empty()).then(|| all.join("; "))
    };
    let applies =
        |c: &Change| request.selects(&c.id) && c.requires.iter().all(|r| request.selects(r));
    let album_certainty = match comparison.reading {
        Reading::Complete => Certainty::Verified,
        Reading::IncompleteCopy => Certainty::Likely,
        _ => Certainty::Unknown,
    };
    let compared = f
        .stored
        .as_ref()
        .is_some_and(|(_, r)| r.as_deref() == Some(request.release_id));
    let source = if compared {
        Source::StoredMatch
    } else {
        Source::Edition
    };
    let mut changes = Vec::new();
    let mut renames = BTreeMap::new();

    // The match.
    let mut needs: Vec<String> = Vec::new();
    if !compared {
        let mut c = row_of(request, ChangeKind::Match, None, None);
        // The stored release, or the stored work when it is another one.
        c.old = f
            .stored
            .as_ref()
            .and_then(|(g, r)| r.clone().or((*g != edition.group_id).then(|| g.clone())));
        c.new = Some(request.release_id.to_string());
        c.certainty = album_certainty;
        if c.old.is_some() {
            c.marks.push(Mark::Overwrite);
        }
        needs.push(c.id.clone());
        changes.push(c);
    }

    // Album tags: written to every FLAC.
    let values: BTreeMap<&str, String> = album_values(edition).into_iter().collect();
    let mut album_new: BTreeMap<&str, String> = BTreeMap::new();
    for field in ["title", "album_artist", "album_artist_sort", "year"] {
        let Some(new) = values.get(field) else {
            continue;
        };
        let changed: Vec<FileValue> = names
            .iter()
            .filter_map(|name| {
                let old = first(name, vorbis(field));
                differs(field, old.as_deref(), new).then(|| FileValue {
                    file: name.clone(),
                    old: shown(name, vorbis(field)),
                })
            })
            .collect();
        if changed.is_empty() {
            continue;
        }
        let mut c = row_of(request, ChangeKind::Tag, None, Some(field));
        c.old = changed.iter().find_map(|v| v.old.clone());
        c.new = Some(new.clone());
        if changed.iter().any(|v| v.old.is_some()) {
            c.marks.push(Mark::Overwrite);
        }
        c.effects = changed
            .iter()
            .map(|v| effect(EffectKind::Tags, &v.file, None))
            .collect();
        c.files = changed;
        c.source = source;
        c.certainty = album_certainty;
        c.requires = needs.clone();
        if applies(&c) {
            album_new.insert(field, new.clone());
        }
        changes.push(c);
    }

    // Track tags, and the rename a new number brings.
    let numbering = Numbering::for_album(conn, request.album_id, &f.dir);
    let discs = edition.tracks.iter().map(|t| t.disc).max().unwrap_or(1);
    let mut track_new: BTreeMap<(String, &str), String> = BTreeMap::new();
    for disk in &files {
        let name = disk.file.as_str();
        let Some(pair) = comparison.paired.iter().find(|p| p.file == name) else {
            continue;
        };
        let Some(track) = edition.tracks.iter().find(|t| t.position == pair.position) else {
            continue;
        };
        let disagrees = pair.title_differs == Some(true) && pair.duration_off;
        let confirmed = pair.title_differs == Some(false)
            || (pair.duration_diff_ms.is_some() && !pair.duration_off);
        let certainty = match album_certainty {
            Certainty::Verified if !confirmed => Certainty::Likely,
            other => other,
        };
        let number_applies = discs <= 1 || disk.disc == Some(track.disc);
        let mut proposed: Vec<(&'static str, Option<String>, String)> = Vec::new();
        if number_applies && disk.number != Some(track.number) {
            proposed.push((
                "tracknumber",
                shown(name, "tracknumber"),
                track.number.to_string(),
            ));
        }
        for (field, value) in [
            ("title", known(track.title.as_ref())),
            ("artist", known(track.artist.as_ref())),
        ] {
            let Some(new) = value else { continue };
            let old = first(name, field);
            if differs(field, old.as_deref(), &new) {
                proposed.push((field, shown(name, field), new));
            }
        }
        for (field, old, new) in proposed {
            let mut c = row_of(request, ChangeKind::Tag, Some(name), Some(field));
            if old.is_some() {
                c.marks.push(Mark::Overwrite);
            }
            c.old = old;
            c.new = Some(new.clone());
            c.effects.push(effect(EffectKind::Tags, name, None));
            c.source = source;
            c.certainty = certainty;
            c.requires = needs.clone();
            if field == "tracknumber" {
                number_rename(
                    f,
                    &mut c,
                    by_name.get(name).copied(),
                    &numbering,
                    &mut renames,
                );
            }
            if disagrees {
                renames.remove(&c.id);
                set_aside(&mut c, Group::Conflict, Reason::ValueDisagrees);
            } else if applies(&c) {
                track_new.insert((name.to_string(), field), new);
            }
            changes.push(c);
        }
    }

    changes.extend(cover_change(
        f,
        request,
        Some(edition),
        &metas,
        &needs,
        source,
        album_certainty,
    ));

    // Left out, and why.
    for extra in &comparison.extra_on_disk {
        let mut c = row_of(request, ChangeKind::File, Some(extra), None);
        c.source = Source::Files;
        changes.push(left_out(c, Reason::ExtraFileUntouched));
    }
    if f.research_waiting {
        let c = row_of(request, ChangeKind::Tag, None, Some("research"));
        let mut c = left_out(c, Reason::ResearchProposalWaiting);
        c.field = None;
        changes.push(c);
    }

    // Names the templates would give with these values: Rename is separate.
    let (now_files, now_dir) = rendered(f, conn, &metas, &BTreeMap::new(), &BTreeMap::new())?;
    let (new_files, new_dir) = rendered(f, conn, &metas, &album_new, &track_new)?;
    let dir_name = &f.row.album.dir_name;
    if new_dir != *dir_name && new_dir != now_dir {
        let mut c = row_of(request, ChangeKind::File, None, Some("folder"));
        c.old = Some(dir_name.clone());
        c.new = Some(new_dir);
        changes.push(left_out(c, Reason::FolderRenameSeparate));
    }
    for name in &names {
        let expected = new_files.get(name).unwrap_or(name);
        if expected == name || Some(expected) == now_files.get(name) {
            continue;
        }
        // The rename a number brings is its own row already.
        if renames
            .values()
            .any(|(from, to)| from == name && to == expected)
        {
            continue;
        }
        let mut c = row_of(request, ChangeKind::File, Some(name), None);
        c.old = Some(name.clone());
        c.new = Some(expected.clone());
        changes.push(left_out(c, Reason::FolderRenameSeparate));
    }
    // Approving anything of the edition makes the match the collector's own,
    // also one a lookup stored first (FR-008): listed, because it is written.
    // The values do not need it, and by itself it is nothing to approve.
    if compared && !f.stored_chosen && changes.iter().any(|c| c.reason.is_none()) {
        let mut c = row_of(request, ChangeKind::Match, None, None);
        c.old = Some(request.release_id.to_string());
        c.new.clone_from(&c.old);
        c.certainty = album_certainty;
        changes.insert(0, c);
    }
    Ok(Candidates {
        changes,
        renames,
        off: BTreeSet::new(),
    })
}

/// The rename a new track number brings to a file with a numeric prefix.
fn number_rename(
    f: &Facts,
    c: &mut Change,
    meta: Option<&FlacMeta>,
    numbering: &Numbering,
    renames: &mut BTreeMap<String, (String, String)>,
) {
    let (Some(name), Some(new)) = (c.file.clone(), c.new.clone()) else {
        return;
    };
    let file_disc =
        meta.and_then(|m| flacmeta::file_disc(m.values("discnumber"), m.values("tracknumber")));
    let target = proposed_filename_with(&name, &new, file_disc, &|t, d| numbering.number(t, d));
    if let Some(target) = target.filter(|t| *t != name) {
        c.marks.push(Mark::Rename);
        c.effects
            .push(effect(EffectKind::Rename, &name, Some(&target)));
        if f.my_tags {
            c.effects
                .push(effect(EffectKind::TagsSidecar, TAGS_SIDECAR, None));
        }
        c.inseparable = Some("number_names_the_file");
        renames.insert(c.id.clone(), (name, target));
    }
}

/// The corrections of the stored match against the files' own tags. No match
/// change (it is stored already) and no cover (a cover is supplied).
fn stored_changes(
    conn: &Connection,
    f: &Facts,
    request: &PlanRequest<'_>,
    stored: &AlbumResolution,
    metas: &[(String, FlacMeta)],
    out: &mut Candidates,
) {
    let value = |fact: &Option<FieldFact>| {
        fact.as_ref()
            .filter(|v| !v.value.trim().is_empty())
            .map(|v| (v.value.trim().to_string(), v.confidence))
    };
    let certainty = |confidence: f64| {
        if confidence >= 0.9 {
            Certainty::Likely
        } else {
            Certainty::Unknown
        }
    };
    let shown = |m: &FlacMeta, key: &str| -> Option<String> {
        let all: Vec<&str> = m.values(key).collect();
        (!all.is_empty()).then(|| all.join("; "))
    };
    let album = [
        ("title", &stored.canonical_title),
        ("album_artist", &stored.canonical_album_artist),
        ("album_artist_sort", &stored.canonical_album_artist_sort),
        ("year", &stored.canonical_year),
        ("genre", &stored.canonical_genre),
    ];
    for (field, fact) in album {
        let Some((new, confidence)) = value(fact) else {
            continue;
        };
        let changed: Vec<FileValue> = metas
            .iter()
            .filter(|(_, m)| differs(field, m.values(vorbis(field)).next(), &new))
            .map(|(name, m)| FileValue {
                file: name.clone(),
                old: shown(m, vorbis(field)),
            })
            .collect();
        if changed.is_empty() {
            continue;
        }
        let mut c = row_from(request, STORED, ChangeKind::Tag, None, Some(field));
        c.old = changed.iter().find_map(|v| v.old.clone());
        c.new = Some(new);
        if c.old.is_some() {
            c.marks.push(Mark::Overwrite);
        }
        c.effects = changed
            .iter()
            .map(|v| effect(EffectKind::Tags, &v.file, None))
            .collect();
        c.files = changed;
        c.source = Source::StoredMatch;
        c.certainty = certainty(confidence);
        if field == "genre" {
            out.off.insert(c.id.clone());
        }
        out.changes.push(c);
    }
    let numbering = Numbering::for_album(conn, request.album_id, &f.dir);
    for track in &stored.tracks {
        let Some((name, meta)) = metas.iter().find(|(n, _)| *n == track.filename) else {
            continue;
        };
        for (field, fact) in [
            ("tracknumber", &track.canonical_tracknumber),
            ("title", &track.canonical_title),
            ("artist", &track.canonical_artist),
        ] {
            let Some((new, confidence)) = value(fact) else {
                continue;
            };
            if !differs(field, meta.values(field).next(), &new) {
                continue;
            }
            let mut c = row_from(request, STORED, ChangeKind::Tag, Some(name), Some(field));
            c.old = shown(meta, field);
            if c.old.is_some() {
                c.marks.push(Mark::Overwrite);
            }
            c.new = Some(new);
            c.effects.push(effect(EffectKind::Tags, name, None));
            c.source = Source::StoredMatch;
            c.certainty = certainty(confidence);
            if field == "tracknumber" {
                number_rename(f, &mut c, Some(meta), &numbering, &mut out.renames);
            }
            out.changes.push(c);
        }
    }
}

/// Track file names as the naming template gives them now. The folder's
/// rename stays separate.
fn name_changes(
    conn: &Connection,
    f: &Facts,
    request: &PlanRequest<'_>,
    out: &mut Candidates,
) -> Result<(), OpError> {
    let Some(derived) = derive_plan(conn, request.album_id)? else {
        return Ok(());
    };
    if derived.error.is_some() || derived.album_missing {
        return Err(OpError::Conflict {
            message: "The file names cannot be worked out from the naming template now.".into(),
            details: None,
        });
    }
    for r in derived.renames {
        let mut c = row_from(request, NAMES, ChangeKind::File, Some(&r.filename), None);
        // A new number renames the file already.
        if let Some((_, to)) = out.renames.values().find(|(from, _)| *from == r.filename) {
            if *to != r.expected {
                c.old = Some(r.filename.clone());
                c.new = Some(r.expected.clone());
                set_aside(&mut c, Group::Conflict, Reason::SourcesDisagree);
                out.changes.push(c);
            }
            continue;
        }
        c.old = Some(r.filename.clone());
        c.new = Some(r.expected.clone());
        c.source = Source::Files;
        c.certainty = Certainty::Verified;
        c.marks.push(Mark::Rename);
        c.effects
            .push(effect(EffectKind::Rename, &r.filename, Some(&r.expected)));
        if f.my_tags {
            c.effects
                .push(effect(EffectKind::TagsSidecar, TAGS_SIDECAR, None));
        }
        out.renames.insert(c.id.clone(), (r.filename, r.expected));
        merge(&mut out.changes, c);
    }
    Ok(())
}

/// Add one source's row to the others': the same value is the same change,
/// another value for the same field of the same file makes a conflict, and a
/// row that was only left out gives way.
fn merge(into: &mut Vec<Change>, c: Change) {
    let same = |e: &&mut Change| e.kind == c.kind && e.file == c.file && e.field == c.field;
    let Some(e) = into.iter_mut().find(same) else {
        into.push(c);
        return;
    };
    if c.group == Group::Excluded {
        return;
    }
    if e.group == Group::Excluded {
        *e = c;
    } else if e.new != c.new {
        set_aside(e, Group::Conflict, Reason::SourcesDisagree);
    }
}

/// The chosen edition's rows and every other source's, merged.
fn all_candidates(
    conn: &Connection,
    f: &Facts,
    request: &PlanRequest<'_>,
    chosen: Option<usize>,
) -> Result<Candidates, OpError> {
    let mut out = match chosen {
        Some(chosen) => candidates(conn, f, request, chosen)?,
        None => Candidates {
            changes: Vec::new(),
            renames: BTreeMap::new(),
            off: BTreeSet::new(),
        },
    };
    if request.others.confirm_match
        && !f.stored_chosen
        && let Some((_, Some(release))) = &f.stored
    {
        let mut c = row_of(request, ChangeKind::Match, None, None);
        c.id = change_id(request.album_id, CONFIRM, "match", "", "");
        c.source = Source::StoredMatch;
        c.certainty = Certainty::Likely;
        c.old = Some(release.clone());
        c.new.clone_from(&c.old);
        merge(&mut out.changes, c);
    }
    // Confirming alone writes no file, so none is read.
    let reads = Others {
        confirm_match: false,
        ..request.others
    };
    if reads.is_empty() {
        return Ok(out);
    }
    let names: Vec<String> = disk_tracks(&f.row.album.path)
        .into_iter()
        .map(|d| d.file)
        .collect();
    let metas = read_metas(&f.dir, &names);
    if names.is_empty() || metas.len() != names.len() {
        return Err(unreadable());
    }
    if let Some(stored) = request.others.stored {
        let mut more = Candidates {
            changes: Vec::new(),
            renames: BTreeMap::new(),
            off: BTreeSet::new(),
        };
        stored_changes(conn, f, request, stored, &metas, &mut more);
        for c in more.changes {
            merge(&mut out.changes, c);
        }
        out.renames.extend(more.renames);
        out.off.extend(more.off);
    }
    if request.others.supplied_cover
        && let Some(c) = cover_change(
            f,
            request,
            None,
            &metas,
            &[],
            Source::Collector,
            Certainty::Verified,
        )
    {
        let mut c = c;
        c.id = change_id(request.album_id, SUPPLIED, "cover", "", "");
        merge(&mut out.changes, c);
    }
    if request.others.file_names {
        name_changes(conn, f, request, &mut out)?;
    }
    Ok(out)
}

fn cover_change(
    f: &Facts,
    request: &PlanRequest<'_>,
    edition: Option<&Edition>,
    metas: &[(String, FlacMeta)],
    needs: &[String],
    source: Source,
    certainty: Certainty,
) -> Option<Change> {
    let is_sidecar =
        |e: &&Entry| e.is_file && (e.name == COVER_SIDECAR || is_cover_sidecar_name(&e.name));
    let embedded = metas.iter().any(|(_, m)| m.picture_count > 0);
    let sidecars: Vec<String> = f
        .entries
        .iter()
        .filter(is_sidecar)
        .map(|e| e.name.clone())
        .collect();
    let mut c = row_of(request, ChangeKind::Cover, None, None);
    let (new, refused) = match (request.staged, edition.map(|e| (e, &e.art))) {
        (Some(s), _) => {
            c.source = Source::Collector;
            c.certainty = Certainty::Verified;
            (
                Some(NewCover {
                    reference: s.token.clone(),
                    mime: s.mime.clone(),
                    width: Some(s.width),
                    height: Some(s.height),
                }),
                None,
            )
        }
        (None, None) => return None,
        (None, Some((edition, Art::Held { mime, .. }))) => {
            c.source = source;
            c.certainty = certainty;
            c.requires = needs.to_vec();
            (
                Some(NewCover {
                    reference: edition.release_id.clone(),
                    mime: mime.clone(),
                    width: None,
                    height: None,
                }),
                None,
            )
        }
        (None, Some((_, Art::None))) => (None, Some((Group::Excluded, Reason::NoArtwork))),
        (None, Some((_, Art::Unknown { reason }))) => {
            c.requires = needs.to_vec();
            let why = reason.clone().unwrap_or_else(|| "not_asked".into());
            (None, Some((Group::Conflict, Reason::ArtUnavailable(why))))
        }
    };
    let writes = new.is_some();
    c.cover = Some(CoverState {
        embedded,
        sidecars: sidecars.clone(),
        new,
    });
    if let Some((group, reason)) = refused {
        set_aside(&mut c, group, reason);
    }
    if writes {
        c.effects = metas
            .iter()
            .map(|(name, _)| effect(EffectKind::EmbedArt, name, None))
            .collect();
        c.effects
            .push(effect(EffectKind::WriteSidecar, COVER_SIDECAR, None));
        let target = f.dir.join(COVER_SIDECAR);
        for name in COMPETING_COVER_FILES {
            // As the apply does it: listed, a file, and not `cover.jpg` itself.
            if !sidecars.iter().any(|s| s == name)
                || same_file::is_same_file(f.dir.join(name), &target).unwrap_or(false)
            {
                continue;
            }
            c.effects
                .push(effect(EffectKind::RemoveSidecar, name, None));
        }
        if embedded || !sidecars.is_empty() {
            c.marks.push(Mark::Replacement);
        }
    }
    Some(c)
}

/// The kinds a row needs to have been asked for; the first is its own.
fn kinds_of(c: &Change) -> &'static [Kind] {
    let renames = c.effects.iter().any(|e| e.what == EffectKind::Rename);
    match (c.kind, &c.reason) {
        (ChangeKind::Match, _) => &[Kind::Match],
        (ChangeKind::Cover, _) => &[Kind::Cover],
        (ChangeKind::File, Some(Reason::ExtraFileUntouched)) => &[Kind::Tags],
        (ChangeKind::File, _) => &[Kind::Files],
        (ChangeKind::Tag, _) if renames => &[Kind::Tags, Kind::Files],
        (ChangeKind::Tag, _) => &[Kind::Tags],
    }
}

/// Turn the renames whose target is taken into conflicts, until none is left
/// whose target another file keeps. Names are compared as the folder lists
/// them; "the same file" is the filesystem's answer.
fn collisions(f: &Facts, changes: &mut [Change], renames: &BTreeMap<String, (String, String)>) {
    loop {
        let moving: Vec<(&str, &str, &str)> = changes
            .iter()
            .filter(|c| c.ticked)
            .filter_map(|c| {
                let (from, to) = renames.get(&c.id)?;
                Some((c.id.as_str(), from.as_str(), to.as_str()))
            })
            .collect();
        let mut taken: BTreeMap<String, String> = BTreeMap::new();
        for (id, from, to) in &moving {
            let shared = moving
                .iter()
                .any(|(other, _, t)| other != id && t.to_lowercase() == to.to_lowercase());
            let target = f.dir.join(to);
            // Taken, and not by this file or another one that is moving away.
            let stays = std::fs::symlink_metadata(&target).is_ok()
                && !std::iter::once(from)
                    .chain(moving.iter().map(|(_, source, _)| source))
                    .any(|s| same_file::is_same_file(f.dir.join(s), &target).unwrap_or(false));
            if shared || stays {
                taken.insert(id.to_string(), to.to_string());
            }
        }
        if taken.is_empty() {
            return;
        }
        for c in changes.iter_mut() {
            if let Some(to) = taken.get(&c.id) {
                set_aside(c, Group::Conflict, Reason::RenameCollision(to.clone()));
            }
        }
    }
}

/// What the values came from: the release, and what each other source held.
fn evidence_of(request: &PlanRequest<'_>) -> String {
    let mut out = request.release_id.to_string();
    if let Some(stored) = request.others.stored {
        let mut parts = Parts::default();
        parts.add(stored.to_dict().to_string());
        out.push_str(&format!("+{STORED}:{}", parts.hex()));
    }
    if request.others.supplied_cover {
        out.push_str(&format!("+{SUPPLIED}"));
    }
    if request.others.file_names {
        out.push_str(&format!("+{NAMES}"));
    }
    if request.others.confirm_match {
        out.push_str(&format!("+{CONFIRM}"));
    }
    out
}

fn plan_one(
    conn: &Connection,
    library_dir: &str,
    request: &PlanRequest<'_>,
) -> Result<ChangePlan, OpError> {
    let f = facts(conn, library_dir, request.album_id)?;
    let chosen = if request.release_id.is_empty() && !request.others.is_empty() {
        None
    } else {
        let at = request
            .editions
            .iter()
            .position(|e| e.release_id == request.release_id)
            .ok_or_else(|| OpError::Gone {
                message: "That edition is no longer held. Look up the editions again.".into(),
                code: None,
            })?;
        Some(at)
    };
    let mut plan = ChangePlan {
        album_id: request.album_id.to_string(),
        release_id: match &f.stored {
            Some((_, Some(release)))
                if request.release_id.is_empty() && request.others.confirm_match =>
            {
                release.clone()
            }
            _ => request.release_id.to_string(),
        },
        missing: f.missing,
        folder: f.row.album.dir_name.clone(),
        kinds: request.kinds.to_vec(),
        derived_from: digest(&f, request.held_revision),
        changes: Vec::new(),
        removed: Vec::new(),
        approval: None,
        effects: Effects::default(),
        blocked: None,
        unfinished_save: None,
        touched: BTreeSet::new(),
    };
    if f.missing {
        let c = row_of(request, ChangeKind::File, None, None);
        plan.changes.push(left_out(c, Reason::AlbumMissing));
        plan.blocked = Some(Blocked::AlbumMissing);
        return Ok(plan);
    }
    let Candidates {
        changes,
        renames,
        off,
    } = all_candidates(conn, &f, request, chosen)?;
    let ids: BTreeSet<String> = changes.iter().map(|c| c.id.clone()).collect();
    let match_id = changes
        .iter()
        .find(|c| c.kind == ChangeKind::Match)
        .map(|c| c.id.clone());
    for mut c in changes {
        let needed = kinds_of(&c);
        if !request.kinds.contains(&needed[0]) {
            continue;
        }
        let unasked = needed
            .iter()
            .find(|k| !request.kinds.contains(k))
            .copied()
            .or_else(|| {
                let needs_match = match_id.as_ref().is_some_and(|m| c.requires.contains(m));
                (needs_match && !request.kinds.contains(&Kind::Match)).then_some(Kind::Match)
            });
        if let Some(kind) = unasked {
            if c.group == Group::Verified {
                set_aside(
                    &mut c,
                    Group::Excluded,
                    Reason::NotRequested(kind.code().into()),
                );
            }
        } else if request.only.is_none()
            && let Some(needed) = c
                .requires
                .iter()
                .find(|r| ids.contains(*r) && request.unticked.contains(*r))
        {
            plan.removed.push(Removed {
                id: c.id,
                needed: needed.clone(),
                kind: c.kind,
                field: c.field,
                file: c.file,
            });
            continue;
        }
        // In Manual a change also needs what it needs to be named.
        if !request.selects(&c.id)
            || (request.only.is_none() && off.contains(&c.id))
            || (request.only.is_some()
                && c.requires
                    .iter()
                    .any(|r| ids.contains(r) && !request.selects(r)))
        {
            c.ticked = false;
        }
        plan.changes.push(c);
    }
    collisions(&f, &mut plan.changes, &renames);
    plan.effects = effects_of(&plan.changes);
    if plan.changes.iter().any(|c| c.ticked) {
        plan.touched = touched(&f, &plan.changes);
        let source = evidence_of(request);
        let from = Evidence {
            album_id: request.album_id,
            source: &source,
            held_revision: request.held_revision,
            staged: request.staged,
            art: chosen.map(|i| &request.editions[i].art),
        };
        plan.approval = Some(approval(conn, &f, &from, &plan)?);
    } else {
        plan.blocked = Some(Blocked::NothingSelected);
    }
    Ok(plan)
}

/// One plan per request, in order.
pub fn derive(
    conn: &Connection,
    library_dir: &str,
    requests: &[PlanRequest<'_>],
) -> Result<Vec<ChangePlan>, OpError> {
    requests
        .iter()
        .map(|r| plan_one(conn, library_dir, r))
        .collect()
}

/// What to derive the outstanding changes of an earlier save from (N4).
#[derive(Debug)]
pub struct SaveRequest<'a> {
    pub record: &'a SaveRecord,
    pub album_id: &'a str,
    pub unticked: &'a BTreeSet<String>,
    /// When given, nothing is ticked but these.
    pub only: Option<&'a BTreeSet<String>>,
    /// The new picture the save kept, when it got as far as fetching it.
    pub kept_cover: Option<&'a StagedArt>,
}

/// The release the save `record` was approved from.
pub fn release_of(record: &SaveRecord) -> Option<&str> {
    record.sources.iter().find_map(|s| match s {
        SourceRef::Edition { release_id } => Some(release_id.as_str()),
        _ => None,
    })
}

/// One change of the earlier save, with the steps of it that did not succeed.
struct Left<'a> {
    id: &'a str,
    steps: Vec<&'a Step>,
}

impl Left<'_> {
    fn unverified(&self) -> bool {
        self.steps
            .iter()
            .any(|s| s.outcome == Some(Outcome::Unverified))
    }
}

/// The changes of `record` that are not known to be saved, against the files
/// as they are now. What was saved and what was unticked is not among them; a
/// change that was left unverified starts unticked.
pub fn derive_save(
    conn: &Connection,
    library_dir: &str,
    request: &SaveRequest<'_>,
) -> Result<ChangePlan, OpError> {
    let record = request.record;
    let f = facts(conn, library_dir, request.album_id)?;
    let release = release_of(record).unwrap_or_default().to_string();
    let mut plan = ChangePlan {
        album_id: request.album_id.to_string(),
        release_id: release.clone(),
        missing: f.missing,
        folder: f.row.album.dir_name.clone(),
        kinds: Kind::ALL.to_vec(),
        derived_from: digest(&f, 0),
        changes: Vec::new(),
        removed: Vec::new(),
        approval: None,
        effects: Effects::default(),
        blocked: None,
        unfinished_save: None,
        touched: BTreeSet::new(),
    };
    if f.missing {
        plan.blocked = Some(Blocked::AlbumMissing);
        return Ok(plan);
    }
    let names: Vec<String> = disk_tracks(&f.row.album.path)
        .into_iter()
        .map(|d| d.file)
        .collect();
    let metas = read_metas(&f.dir, &names);
    if names.is_empty() || metas.len() != names.len() {
        return Err(unreadable());
    }
    // A file's name now, by the name it had when the save was made.
    let renamed: BTreeMap<&str, &str> = record
        .steps
        .iter()
        .filter(|s| s.group == StepGroup::Names && s.outcome == Some(Outcome::Confirmed))
        .filter_map(|s| match (&s.file, &s.intended) {
            (Some(from), Held::Name(to)) => Some((from.as_str(), to.as_str())),
            _ => None,
        })
        .collect();
    let now_named = |file: &str| -> String { (*renamed.get(file).unwrap_or(&file)).to_string() };
    let by_name: BTreeMap<&str, &FlacMeta> = metas.iter().map(|(n, m)| (n.as_str(), m)).collect();

    let mut left: Vec<Left<'_>> = Vec::new();
    for s in &record.steps {
        if s.outcome == Some(Outcome::Confirmed) {
            continue;
        }
        // The tags beside the music follow their renames.
        if matches!(s.group, StepGroup::Beside) && s.field.as_deref() != Some("cover") {
            continue;
        }
        let Some(id) = s.change_ids.first() else {
            continue;
        };
        match left.iter_mut().find(|l| l.id == id) {
            Some(l) => l.steps.push(s),
            None => left.push(Left { id, steps: vec![s] }),
        }
    }

    let mut needs: Vec<String> = Vec::new();
    let mut unverified: BTreeSet<String> = BTreeSet::new();
    let mut changes: Vec<Change> = Vec::new();
    let blank = |id: &str, kind: ChangeKind, file: Option<String>, field: Option<String>| Change {
        id: id.to_string(),
        kind,
        group: Group::Verified,
        reason: None,
        file,
        field,
        old: None,
        new: None,
        files: Vec::new(),
        cover: None,
        source: Source::Files,
        certainty: Certainty::Unknown,
        marks: Vec::new(),
        effects: Vec::new(),
        requires: Vec::new(),
        inseparable: None,
        ticked: true,
    };
    // The match first: the rest needs it.
    left.sort_by_key(|l| l.steps.iter().all(|s| s.group != StepGroup::Catalog));
    for l in &left {
        if l.unverified() {
            unverified.insert(l.id.to_string());
        }
        let first = l.steps[0];
        if first.group == StepGroup::Catalog {
            let current = f.stored.as_ref().and_then(|(_, r)| r.clone());
            if current.as_deref() != Some(release.as_str()) || !f.stored_chosen {
                let mut c = blank(l.id, ChangeKind::Match, None, None);
                c.old = current;
                c.new = Some(release.clone());
                needs.push(c.id.clone());
                changes.push(c);
            }
            continue;
        }
        if first.field.as_deref() == Some("cover") {
            if let Some(c) = cover_left(&f, request, l, &release, &now_named, &by_name, &blank) {
                changes.push(c);
            }
            continue;
        }
        let tag_steps: Vec<&&Step> = l
            .steps
            .iter()
            .filter(|s| s.group == StepGroup::Tags)
            .collect();
        let album_wide = tag_steps.iter().any(|s| s.album_wide);
        let file = l
            .steps
            .iter()
            .find_map(|s| s.file.as_deref())
            .map(now_named);
        let mut c = blank(
            l.id,
            ChangeKind::Tag,
            (!album_wide).then(|| file.clone()).flatten(),
            tag_steps.first().and_then(|s| s.field.clone()),
        );
        for s in &tag_steps {
            let (Some(name), Some(key), Some(new)) = (&s.file, &s.key, &s.new) else {
                continue;
            };
            let name = now_named(name);
            let Some(meta) = by_name.get(name.as_str()) else {
                continue;
            };
            let values: Vec<&str> = meta.values(key).collect();
            if values == [new.as_str()] {
                continue;
            }
            let shown = (!values.is_empty()).then(|| values.join("; "));
            if shown.is_some() {
                c.marks = vec![Mark::Overwrite];
            }
            c.old = c.old.take().or_else(|| shown.clone());
            c.new = Some(new.clone());
            c.effects.push(effect(EffectKind::Tags, &name, None));
            c.files.push(FileValue {
                file: name,
                old: shown,
            });
        }
        if !album_wide {
            c.files.clear();
        }
        for s in l.steps.iter().filter(|s| s.group == StepGroup::Names) {
            let (Some(from), Some(to)) = (&s.file, &s.new) else {
                continue;
            };
            let from = now_named(from);
            if !names.contains(&from) || from == *to {
                continue;
            }
            if c.effects.is_empty() {
                c = blank(l.id, ChangeKind::File, Some(from.clone()), None);
                c.old = Some(from.clone());
                c.new = Some(to.clone());
            }
            c.marks.push(Mark::Rename);
            c.effects.push(effect(EffectKind::Rename, &from, Some(to)));
            if f.my_tags {
                c.effects
                    .push(effect(EffectKind::TagsSidecar, TAGS_SIDECAR, None));
            }
        }
        if !c.effects.is_empty() {
            changes.push(c);
        }
    }

    for mut c in changes {
        if c.kind != ChangeKind::Match {
            c.requires = needs.clone();
        }
        c.ticked = match request.only {
            Some(only) => only.contains(&c.id),
            None => !request.unticked.contains(&c.id) && !unverified.contains(&c.id),
        };
        plan.changes.push(c);
    }
    let ticked: BTreeSet<String> = plan
        .changes
        .iter()
        .filter(|c| c.ticked)
        .map(|c| c.id.clone())
        .collect();
    for c in &mut plan.changes {
        if c.requires.iter().any(|r| !ticked.contains(r)) {
            c.ticked = false;
        }
    }
    plan.effects = effects_of(&plan.changes);
    if plan.changes.iter().any(|c| c.ticked) {
        plan.touched = touched(&f, &plan.changes);
        let source = format!("save:{}", record.save_id);
        let from = Evidence {
            album_id: request.album_id,
            source: &source,
            held_revision: 0,
            staged: request.kept_cover,
            art: None,
        };
        plan.approval = Some(approval(conn, &f, &from, &plan)?);
    } else {
        plan.blocked = Some(Blocked::NothingSelected);
    }
    Ok(plan)
}

/// An empty change of a kind, ticked, from the files.
type Blank = dyn Fn(&str, ChangeKind, Option<String>, Option<String>) -> Change;

/// The cover change still to be made: the files without the new picture, the
/// file beside them, and the other cover files still there.
fn cover_left(
    f: &Facts,
    request: &SaveRequest<'_>,
    left: &Left<'_>,
    release: &str,
    now_named: &dyn Fn(&str) -> String,
    by_name: &BTreeMap<&str, &FlacMeta>,
    blank: &Blank,
) -> Option<Change> {
    let mut c = blank(left.id, ChangeKind::Cover, None, None);
    for s in &left.steps {
        let Some(file) = &s.file else { continue };
        match s.group {
            StepGroup::Tags => {
                let name = now_named(file);
                if by_name.contains_key(name.as_str()) {
                    c.effects.push(effect(EffectKind::EmbedArt, &name, None));
                }
            }
            StepGroup::Beside if file == COVER_SIDECAR => {
                c.effects.push(effect(EffectKind::WriteSidecar, file, None));
            }
            StepGroup::Beside if f.entries.iter().any(|e| &e.name == file) => {
                c.effects
                    .push(effect(EffectKind::RemoveSidecar, file, None));
            }
            _ => {}
        }
    }
    if c.effects.is_empty() {
        return None;
    }
    let new = match request.kept_cover {
        Some(s) => {
            c.source = Source::Collector;
            NewCover {
                reference: s.token.clone(),
                mime: s.mime.clone(),
                width: None,
                height: None,
            }
        }
        // No image kept and no release to ask: nothing to offer.
        None if release.is_empty() => return None,
        None => {
            c.source = Source::Edition;
            NewCover {
                reference: release.to_string(),
                mime: "image/jpeg".into(),
                width: None,
                height: None,
            }
        }
    };
    let sidecars: Vec<String> = f
        .entries
        .iter()
        .filter(|e| e.is_file && (e.name == COVER_SIDECAR || is_cover_sidecar_name(&e.name)))
        .map(|e| e.name.clone())
        .collect();
    let embedded = by_name.values().any(|m| m.picture_count > 0);
    if embedded || !sidecars.is_empty() {
        c.marks.push(Mark::Replacement);
    }
    c.cover = Some(CoverState {
        embedded,
        sidecars,
        new: Some(new),
    });
    Some(c)
}
