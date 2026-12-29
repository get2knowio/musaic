//! An approved save (spec 014): derive the changes again and compare them with
//! what was approved, record what will be done, then write exactly that,
//! reading each write back.
//!
//! [`begin`] writes nothing but the record; [`run`] carries it out. The host
//! holds the work guard and the album's slot across both (`gate`). Order:
//! record, fetch the cover, each file's one write, the renames, the files
//! beside the music, the match, then the catalog row and the events. A step
//! whose prerequisite did not succeed is skipped, and nothing is rolled back:
//! the record says what happened to each change.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use musaic_commands::auth::random_hex;
use musaic_events::{Bus, Event as BusEvent};
use musaic_fsops::rename::{move_in_place, temp_names};
use musaic_net::{CoverArtClient, CoverError, CoverImage};
use musaic_resolve::AlbumResolution;
use musaic_resolve::compare::Edition;
use musaic_scan::TrackOrder;
use musaic_tags::apply::write_exact;
use musaic_tags::{FlacFile, Picture, build_picture, normalize_to_jpeg, write_cover_file};
use rusqlite::Connection;

use crate::album_save_names::{
    Landed, land, put_back_blocked, spare_name, spare_warning, sync_dir, sync_file, take_spare,
};
use crate::album_save_record::{
    AlbumLabel, Held, Library, Outcome, Reason, RenamePair, RenamePass, Renames, SaveRecord,
    SaveState, SaveStore, SourceRef, Step, Unticked, VERSION,
};
use crate::album_write::{CoverFrom, Op, PlannedStep, Refused, WriteList, write_list};
use crate::approval::{Parts, add_file, content_fingerprint, files_digest, flac_fingerprint};
use crate::change_plan::{
    Approval, Blocked, ChangeKind, ChangePlan, Group, Kind, Others, PlanRequest, SaveRequest,
    derive, derive_save, library_digest, release_of,
};
use crate::editions::StagedArt;
use crate::error::{Details, OpError, Subject};
use crate::gate::AlbumSlot;

const LOG: &str = "musaic.album_saves";
const COVER_FILE: &str = "cover.jpg";
const JPEG_QUALITY: u8 = 95;
/// The new picture, among the bytes kept with a record.
const KEPT_COVER: &str = "cover.jpg";

/// Where the full-size cover of a release comes from.
pub trait FullCovers {
    fn full_front(&self, release_id: &str) -> Result<CoverImage, CoverError>;
}

impl FullCovers for crate::production::NetCovers {
    fn full_front(&self, release_id: &str) -> Result<CoverImage, CoverError> {
        CoverArtClient::new(Arc::clone(&self.transport)).full_front(release_id)
    }
}

/// A test's stop, leaving the record as a process that died there would.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopAt {
    BeforeFirstWrite,
    /// After the first file is written, before its outcomes are recorded.
    AfterWriteBeforeRecord,
    AfterFirstFile,
    AfterCoverFile,
    /// In the pass to temporary names, after this many moves.
    InFirstPass(usize),
    BetweenPasses,
    /// In the pass to the final names, after this many moves.
    InSecondPass(usize),
    BeforeMatch,
    BeforeRefresh,
}

pub struct SaveEnv<'a> {
    pub conn: &'a mut Connection,
    pub bus: &'a Bus,
    pub library_dir: Option<&'a str>,
    pub now: &'a dyn Fn() -> String,
    pub track_order: TrackOrder,
    pub store: &'a SaveStore,
    pub covers: &'a dyn FullCovers,
    /// Whether a scan is reading the library now.
    pub scan_running: &'a dyn Fn() -> bool,
    /// Test seam: stop here.
    pub stop_at: Option<StopAt>,
    /// Test seam: called with a file's name just before its state is
    /// confirmed and it is written.
    pub before_write: Option<&'a dyn Fn(&str)>,
}

/// An approval as it was asked: what the preview was asked, and its digests.
#[derive(Debug, Clone)]
pub struct ApproveRequest {
    pub album_id: String,
    pub request_key: String,
    /// Empty when no edition is a source.
    pub release_id: String,
    pub editions: Vec<Edition>,
    /// The other sources ([`Others`]).
    pub stored: Option<Arc<AlbumResolution>>,
    pub supplied_cover: bool,
    pub file_names: bool,
    /// [`Others::confirm_match`].
    pub confirm_match: bool,
    pub held_revision: u64,
    pub unticked: BTreeSet<String>,
    /// Manual mode's ticks ([`PlanRequest::only`]).
    pub only: Option<BTreeSet<String>>,
    pub kinds: Vec<Kind>,
    pub staged: Option<StagedArt>,
    /// The rest of what was asked, as it was sent: the sources, the ticks, the
    /// kinds, the staged image. For telling a repeat from another request, so
    /// nothing that the save itself or time changes belongs here.
    pub asked: Vec<String>,
    pub approval: Approval,
    pub mode: String,
    /// The earlier save whose outstanding changes these are, in place of an
    /// edition (N4).
    pub save: Option<String>,
    /// The batch whose member this is (spec 016).
    pub batch_id: Option<String>,
}

impl ApproveRequest {
    fn digest(&self) -> String {
        let a = &self.approval;
        let mut parts = Parts::default();
        for p in [
            &a.library,
            &a.files,
            &a.settings,
            &a.evidence,
            &a.selection,
            &self.release_id,
        ] {
            parts.add(p);
        }
        for part in &self.asked {
            parts.add(part);
        }
        if let Some(save) = &self.save {
            parts.add(save);
        }
        parts.hex()
    }

    fn others(&self) -> Others<'_> {
        Others {
            stored: self.stored.as_deref(),
            supplied_cover: self.supplied_cover,
            file_names: self.file_names,
            confirm_match: self.confirm_match,
        }
    }

    pub(crate) fn plan_request(&self) -> PlanRequest<'_> {
        PlanRequest {
            album_id: &self.album_id,
            release_id: &self.release_id,
            others: self.others(),
            editions: &self.editions,
            unticked: &self.unticked,
            only: self.only.as_ref(),
            kinds: &self.kinds,
            staged: self.staged.as_ref(),
            held_revision: self.held_revision,
        }
    }
}

/// A recorded save that has written nothing yet.
#[derive(Debug)]
pub struct Prepared {
    pub record: SaveRecord,
    list: WriteList,
    dir: PathBuf,
    /// Each touched file as it was when the approval was compared.
    states: BTreeMap<String, String>,
    staged: Option<StagedArt>,
    /// The album-wide fields, for `AlbumTagsChanged`.
    album_fields: Vec<String>,
}

#[derive(Debug)]
pub enum Begun {
    /// The request key was already used for exactly this: its save.
    Existing(Box<SaveRecord>),
    New(Box<Prepared>),
}

/// The request key: made by the page when Approve is activated.
pub fn valid_key(key: &str) -> bool {
    (8..=128).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn invalid(field: &str, message: &str) -> OpError {
    OpError::InvalidInput {
        field: field.into(),
        message: message.into(),
    }
}

fn stale(changed: &[&str]) -> OpError {
    OpError::conflict(Details::Stale {
        changed: changed.iter().map(|s| s.to_string()).collect(),
    })
}

/// What a repeat of a request answers: its save, or that the key is taken.
pub fn repeated(
    store: &SaveStore,
    request: &ApproveRequest,
) -> Result<Option<SaveRecord>, OpError> {
    match store.by_key(&request.request_key) {
        None => Ok(None),
        Some(r) if r.album.id == request.album_id && r.request_digest == request.digest() => {
            Ok(Some(r))
        }
        Some(_) => Err(OpError::conflict(Details::KeyReused)),
    }
}

/// Compare the approval with the present and record what will be written.
/// The caller holds [`SaveStore::approving`], the work guard and the album's
/// slot. Writes the record and the bytes it keeps, and nothing else.
pub fn begin(env: &mut SaveEnv<'_>, request: &ApproveRequest) -> Result<Begun, OpError> {
    if !valid_key(&request.request_key) {
        return Err(invalid(
            "request_key",
            "A request key of 8 to 128 characters is needed.",
        ));
    }
    if let Some(record) = repeated(env.store, request)? {
        return Ok(Begun::Existing(Box::new(record)));
    }
    let album_id = request.album_id.as_str();
    if let Some(open) = env.store.open_save(album_id) {
        return Err(OpError::conflict(Details::AlbumBusy {
            unfinished: Some(open.save_id),
        }));
    }
    let lib = env
        .library_dir
        .filter(|l| !l.is_empty())
        .ok_or_else(|| OpError::NoLibrary {
            kind: crate::error::NoLibraryKind::NotConfigured,
            message: "No library folder is configured.".into(),
        })?;
    if musaic_db::albums::missing_since(env.conn, album_id)?.is_some_and(|s| !s.is_empty()) {
        return Err(OpError::conflict(Details::AlbumMissing));
    }
    // The plan as it derives now, and the work its match belongs to.
    let (plan, group_id, staged, sources) = match &request.save {
        None if request.release_id.is_empty() && !request.others().is_empty() => {
            let plan = derive(env.conn, lib, &[request.plan_request()])?.remove(0);
            // Confirming the stored match keeps its release and work.
            let mut sources = Vec::new();
            let mut group = String::new();
            if request.confirm_match
                && let Some(anchor) = musaic_db::mb_anchor::get_album_mb_anchor(env.conn, album_id)?
            {
                sources.extend(
                    anchor
                        .release_mbid
                        .map(|release_id| SourceRef::Edition { release_id }),
                );
                sources.push(SourceRef::StoredMatch);
                group = anchor.release_group_mbid;
            }
            sources.extend(other_sources(request));
            (plan, group, request.staged.clone(), sources)
        }
        None => {
            let chosen = request
                .editions
                .iter()
                .find(|e| e.release_id == request.release_id)
                // What was previewed is no longer held: after a switch of
                // library or a restore, say that too.
                .ok_or_else(|| {
                    let same = library_digest(env.conn, album_id)
                        .is_ok_and(|d| d == request.approval.library);
                    stale(if same {
                        &["evidence"]
                    } else {
                        &["library", "evidence"]
                    })
                })?;
            let plan = derive(env.conn, lib, &[request.plan_request()])?.remove(0);
            let mut sources = vec![SourceRef::Edition {
                release_id: request.release_id.clone(),
            }];
            sources.extend(other_sources(request));
            (
                plan,
                chosen.group_id.clone(),
                request.staged.clone(),
                sources,
            )
        }
        Some(save_id) => {
            let earlier = env
                .store
                .get(save_id)
                .filter(|r| r.album.id == album_id && !r.state.open())
                .ok_or_else(|| stale(&["evidence"]))?;
            let kept = kept_cover(env.store, save_id);
            let plan = derive_save(
                env.conn,
                lib,
                &SaveRequest {
                    record: &earlier,
                    album_id,
                    unticked: &request.unticked,
                    only: request.only.as_ref(),
                    kept_cover: kept.as_ref(),
                },
            )?;
            let group = earlier
                .steps
                .iter()
                .find_map(|s| match &s.intended {
                    Held::Match(Some((group, _, _))) => Some(group.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let mut sources = vec![SourceRef::Save {
                save_id: save_id.clone(),
            }];
            sources.extend(release_of(&earlier).map(|r| SourceRef::Edition {
                release_id: r.to_string(),
            }));
            (plan, group, kept, sources)
        }
    };
    let approval = match (&plan.approval, plan.blocked) {
        (Some(a), _) => a,
        (None, Some(Blocked::AlbumMissing)) => {
            return Err(OpError::conflict(Details::AlbumMissing));
        }
        _ => return Err(invalid("selection", "Nothing is selected.")),
    };
    let changed = request.approval.differing(approval);
    if !changed.is_empty() {
        return Err(stale(&changed));
    }
    // A change named as selected that could not be.
    if let Some(only) = &request.only
        && only
            .iter()
            .any(|id| !plan.changes.iter().any(|c| &c.id == id && c.ticked))
    {
        return Err(invalid(
            "ticked",
            "A selected change needs one that is not selected.",
        ));
    }
    let list = write_list(&plan, &group_id).map_err(|e| match e {
        Refused::NothingSelected => invalid("selection", "Nothing is selected."),
        Refused::Inconsistent => invalid(
            "ticked",
            "A selected change needs one that is not selected.",
        ),
    })?;

    let row = musaic_db::renames::rename_plan_row(env.conn, album_id)?.ok_or_else(|| {
        OpError::NotFound {
            what: Subject::Album,
            id: album_id.to_string(),
            message: "Album not found".into(),
            details: None,
        }
    })?;
    let album = crate::sources::cached_album(env.conn, Some(lib), album_id)?.ok_or_else(|| {
        OpError::NotFound {
            what: Subject::Album,
            id: album_id.to_string(),
            message: "Album not found".into(),
            details: None,
        }
    })?;
    let dir = PathBuf::from(&album.album.path);

    // Each file's state now, then the digest over them once more: what the
    // states hold is what was compared.
    let mut states = BTreeMap::new();
    for name in &plan.touched {
        states.insert(
            name.clone(),
            state_of(&dir, name).map_err(|_| stale(&["files"]))?,
        );
    }
    if files_digest(&dir, &plan.touched).map_err(|_| stale(&["files"]))? != request.approval.files {
        return Err(stale(&["files"]));
    }

    let save_id = format!("s_{}", random_hex(12));
    let mut steps = Vec::new();
    for s in &list.steps {
        steps.push(recorded(env.conn, &dir, album_id, s).map_err(|_| stale(&["files"]))?);
    }
    let record = SaveRecord {
        version: VERSION,
        save_id: save_id.clone(),
        request_key: request.request_key.clone(),
        request_digest: request.digest(),
        library: Library {
            epoch: musaic_db::delegated_work::epoch(env.conn)?,
            root: musaic_scan::py_resolve(Path::new(lib))
                .to_string_lossy()
                .into_owned(),
        },
        album: AlbumLabel {
            id: album_id.to_string(),
            path: album.album.path.clone(),
            title: row
                .title
                .clone()
                .unwrap_or_else(|| album.album.dir_name.clone()),
            artist: row.album_artist.clone().unwrap_or_default(),
        },
        mode: request.mode.clone(),
        approved_at: (env.now)(),
        sources,
        unticked: unticked(&plan),
        steps,
        rename: None,
        state: SaveState::Running,
        dismissed_at: None,
        warnings: Vec::new(),
        finished_at: None,
        batch_id: request.batch_id.clone(),
    };
    let album_fields = plan
        .changes
        .iter()
        .filter(|c| c.ticked && c.kind == ChangeKind::Tag && c.file.is_none())
        .filter_map(|c| c.field.clone())
        .collect();

    keep_replaced(env.store, &save_id, &dir, &list)
        .and_then(|()| {
            // The collector's own image is held in memory only: a stop before
            // the cover is written must not lose it.
            match supplied(&list, staged.as_ref()) {
                Some(image) => env.store.keep(&save_id, KEPT_COVER, &supplied_bytes(image)),
                None => Ok(()),
            }
        })
        .and_then(|()| env.store.save(&record))
        .map_err(|e| OpError::Internal {
            message: format!("The save could not be recorded, so nothing was written: {e}"),
        })?;
    // Registered first, so a scan that starts from now on leaves the album
    // alone (N21).
    if (env.scan_running)() {
        env.store.remove(&save_id);
        return Err(OpError::Conflict {
            message: "A library scan is running. Try again when it finishes.".into(),
            details: Some(Details::AlbumBusy { unfinished: None }),
        });
    }
    Ok(Begun::New(Box::new(Prepared {
        record,
        list,
        dir,
        states,
        staged,
        album_fields,
    })))
}

/// The sources of an approval besides an edition, for its record.
fn other_sources(request: &ApproveRequest) -> Vec<SourceRef> {
    [
        request.stored.is_some().then_some(SourceRef::StoredMatch),
        request.supplied_cover.then_some(SourceRef::SuppliedCover),
        request.file_names.then_some(SourceRef::FileNames),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The staged image `list` writes, when its cover is one.
fn supplied<'a>(list: &WriteList, staged: Option<&'a StagedArt>) -> Option<&'a StagedArt> {
    match &list.cover {
        Some(CoverFrom::Supplied { token }) => staged.filter(|s| &s.token == token),
        _ => None,
    }
}

/// A supplied JPEG is saved as supplied, any other image as a JPEG.
fn supplied_bytes(image: &StagedArt) -> Vec<u8> {
    if image.mime == "image/jpeg" {
        image.bytes.to_vec()
    } else {
        normalize_to_jpeg(&image.bytes, JPEG_QUALITY)
    }
}

/// The picture an earlier save fetched and kept, to save again as it is.
pub fn kept_cover(store: &SaveStore, save_id: &str) -> Option<StagedArt> {
    let bytes = std::fs::read(store.files_dir(save_id).join(KEPT_COVER)).ok()?;
    Some(StagedArt {
        token: format!("save-{save_id}"),
        bytes: bytes.into(),
        mime: "image/jpeg".into(),
        width: 0,
        height: 0,
    })
}

/// The changes offered and declined (N3).
fn unticked(plan: &ChangePlan) -> Vec<Unticked> {
    plan.changes
        .iter()
        .filter(|c| !c.ticked && c.group == Group::Verified)
        .map(|c| Unticked {
            kind: match c.kind {
                ChangeKind::Match => "match",
                ChangeKind::Tag => "tag",
                ChangeKind::Cover => "cover",
                ChangeKind::File => "file",
            }
            .into(),
            file: c.file.clone(),
            field: c.field.clone(),
        })
        .collect()
}

fn state_of(dir: &Path, name: &str) -> io::Result<String> {
    let mut parts = Parts::default();
    add_file(&mut parts, dir, name)?;
    Ok(parts.hex())
}

pub(crate) fn flac(path: &Path) -> io::Result<FlacFile> {
    FlacFile::open(path)
}

pub(crate) fn values(audio: &FlacFile, key: &str) -> Vec<String> {
    audio
        .tags()
        .map(|t| t.values(key).map(str::to_string).collect())
        .unwrap_or_default()
}

pub(crate) fn pictures_digest(pictures: &[&Picture]) -> Option<String> {
    if pictures.is_empty() {
        return None;
    }
    let mut parts = Parts::default();
    for p in pictures {
        for n in [p.kind, p.width, p.height, p.depth, p.colors] {
            parts.add(n.to_be_bytes());
        }
        parts.add(&p.mime).add(&p.desc).add(&p.data);
    }
    Some(parts.hex())
}

/// The fingerprint of a file beside the music; `None` when there is none.
pub(crate) fn file_digest(path: &Path) -> io::Result<Option<String>> {
    match content_fingerprint(path) {
        Ok(d) => Ok(Some(d)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(crate) fn anchor(conn: &Connection, album_id: &str) -> Result<Held, musaic_db::Error> {
    Ok(Held::Match(
        musaic_db::mb_anchor::get_album_mb_anchor(conn, album_id)?
            .map(|a| (a.release_group_mbid, a.release_mbid, a.chosen)),
    ))
}

/// The record's step: what is there now, and what it is to hold.
fn recorded(conn: &Connection, dir: &Path, album_id: &str, s: &PlannedStep) -> io::Result<Step> {
    let path = s.file.as_deref().map(|f| dir.join(f));
    let beside = || match &path {
        Some(p) => file_digest(p),
        None => Ok(None),
    };
    let (before, intended) = match &s.op {
        Op::Tag { key, value, .. } => (
            Held::Values(match &path {
                Some(p) => values(&flac(p)?, key),
                None => Vec::new(),
            }),
            Held::Values(vec![value.clone()]),
        ),
        Op::Picture => (
            Held::Digest(match &path {
                Some(p) => pictures_digest(&flac(p)?.pictures()),
                None => None,
            }),
            Held::Unknown,
        ),
        Op::Rename { to } => (
            Held::Name(s.file.clone().unwrap_or_default()),
            Held::Name(to.clone()),
        ),
        Op::CoverFile => (Held::Digest(beside()?), Held::Unknown),
        Op::RemoveCoverFile => (Held::Digest(beside()?), Held::Digest(None)),
        Op::TagsSidecar => (Held::Digest(beside()?), Held::Unknown),
        Op::Match {
            group_id,
            release_id,
        } => (
            anchor(conn, album_id).map_err(|e| io::Error::other(e.to_string()))?,
            Held::Match(Some((group_id.clone(), Some(release_id.clone()), true))),
        ),
    };
    Ok(Step {
        id: s.id.clone(),
        change_ids: s.change_ids.clone(),
        group: s.group,
        file: s.file.clone(),
        field: s.field.clone(),
        key: match &s.op {
            Op::Tag { key, .. } => Some((*key).to_string()),
            _ => None,
        },
        album_wide: s.album_wide,
        old: s.old.clone(),
        new: s.new.clone(),
        before,
        intended,
        write: s.write.clone(),
        requires: s.requires.clone(),
        outcome: None,
        reason: None,
        at: None,
    })
}

/// Keep the pictures and cover files the save will replace or remove (N5).
fn keep_replaced(store: &SaveStore, save_id: &str, dir: &Path, list: &WriteList) -> io::Result<()> {
    for s in &list.steps {
        let Some(file) = &s.file else { continue };
        match s.op {
            Op::Picture => {
                for p in flac(&dir.join(file))?.pictures() {
                    let mut name = Parts::default();
                    name.add(&p.data);
                    store.keep(save_id, &format!("picture-{}", name.hex()), &p.data)?;
                }
            }
            Op::CoverFile | Op::RemoveCoverFile => match std::fs::read(dir.join(file)) {
                Ok(bytes) => store.keep(save_id, &format!("replaced-{file}"), &bytes)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            },
            _ => {}
        }
    }
    Ok(())
}

fn io_reason(e: &io::Error) -> Reason {
    match e.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Reason::NotWritable,
        io::ErrorKind::NotFound => Reason::FileGone,
        _ => Reason::Io,
    }
}

fn rename_reason(e: &io::Error) -> Reason {
    match e.kind() {
        io::ErrorKind::AlreadyExists => Reason::NameTaken,
        _ => io_reason(e),
    }
}

/// Note in the record the spare name `pair`'s file is about to get.
pub(crate) fn name_spare(record: &mut SaveRecord, pair: &RenamePair, name: Option<&str>) {
    for p in record.rename.iter_mut().flat_map(|r| &mut r.pairs) {
        if p.from == pair.from {
            p.spare = name.map(str::to_string);
        }
    }
}

fn cover_reason(e: &CoverError) -> Reason {
    match e {
        CoverError::Refused(_) => Reason::CoverNotPublic,
        CoverError::TooLarge(_) => Reason::CoverTooLarge,
        CoverError::Transport(t) if t.is_offline() => Reason::Offline,
        _ => Reason::CoverFetchFailed,
    }
}

/// The run stopped short of an end: a test's stop, or a record that could no
/// longer be written. The save stays to be reconciled.
struct Stopped;

struct Run<'e, 'a> {
    env: &'e mut SaveEnv<'a>,
    p: Prepared,
    /// Names after our renames, by the name before.
    renamed: BTreeMap<String, String>,
    wrote_files: bool,
    /// The new picture, once fetched.
    cover: Option<(Vec<u8>, Picture)>,
}

impl Run<'_, '_> {
    fn move_rows(&mut self, from: &str, to: &str) {
        move_rows(self.env.conn, &self.p.record.album.id, from, to);
    }

    fn stop(&self, at: StopAt) -> Result<(), Stopped> {
        if self.env.stop_at == Some(at) {
            return Err(Stopped);
        }
        Ok(())
    }

    fn record(&mut self) -> Result<(), Stopped> {
        if let Err(e) = self.env.store.save(&self.p.record) {
            musaic_log::error(
                LOG,
                &format!("Could not write the save record; the save stops here: {e}"),
            );
            return Err(Stopped);
        }
        self.publish_changed();
        Ok(())
    }

    fn publish_changed(&self) {
        self.env.bus.publish(&BusEvent::AlbumSaveChanged {
            save_id: self.p.record.save_id.clone(),
            album_id: self.p.record.album.id.clone(),
        });
    }

    fn set(&mut self, id: &str, outcome: Outcome, reason: Option<Reason>) {
        let now = (self.env.now)();
        if let Some(s) = self.p.record.steps.iter_mut().find(|s| s.id == id) {
            s.outcome = Some(outcome);
            s.reason = reason;
            s.at = Some(now);
        }
    }

    fn outcome(&self, id: &str) -> Option<Outcome> {
        self.p
            .record
            .steps
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.outcome)
    }

    fn step(&self, id: &str) -> Option<&Step> {
        self.p.record.steps.iter().find(|s| s.id == id)
    }

    fn intend(&mut self, id: &str, intended: Held) {
        if let Some(s) = self.p.record.steps.iter_mut().find(|s| s.id == id) {
            s.intended = intended;
        }
    }

    /// Whether every step this one needs succeeded.
    fn ready(&self, s: &PlannedStep) -> bool {
        s.requires
            .iter()
            .all(|r| self.outcome(r) == Some(Outcome::Confirmed))
    }

    /// Whether `name` is still as it was compared.
    fn unchanged(&self, name: &str) -> Option<Reason> {
        if let Some(hook) = self.env.before_write {
            hook(name);
        }
        if std::fs::symlink_metadata(self.p.dir.join(name)).is_err() && name != COVER_FILE {
            return Some(Reason::FileGone);
        }
        match state_of(&self.p.dir, name) {
            Ok(state) if self.p.states.get(name) == Some(&state) => None,
            Ok(_) => Some(Reason::FileChanged),
            Err(e) => Some(io_reason(&e)),
        }
    }

    /// The full-size or supplied image, ready to embed.
    fn fetch(&self, from: &CoverFrom) -> Result<Vec<u8>, Reason> {
        match from {
            CoverFrom::Edition { release_id } => {
                let image = self
                    .env
                    .covers
                    .full_front(release_id)
                    .map_err(|e| cover_reason(&e))?;
                Ok(normalize_to_jpeg(&image.bytes, JPEG_QUALITY))
            }
            CoverFrom::Supplied { .. } => supplied(&self.p.list, self.p.staged.as_ref())
                .map(supplied_bytes)
                .ok_or(Reason::CoverFetchFailed),
        }
    }

    fn cover(&mut self) -> Result<(), Stopped> {
        let Some(from) = self.p.list.cover.clone() else {
            return Ok(());
        };
        let fetched = self.fetch(&from).and_then(|bytes| {
            self.env
                .store
                .keep(&self.p.record.save_id, KEPT_COVER, &bytes)
                .map_err(|e| io_reason(&e))?;
            Ok(bytes)
        });
        let steps = self.p.list.steps.clone();
        let of_cover = steps
            .iter()
            .filter(|s| matches!(s.op, Op::Picture | Op::CoverFile | Op::RemoveCoverFile));
        match fetched {
            Ok(bytes) => {
                let picture = build_picture(bytes.clone(), "image/jpeg");
                let mut parts = Parts::default();
                parts.add(&bytes);
                let file = parts.hex();
                for s in of_cover {
                    match s.op {
                        Op::Picture => {
                            self.intend(&s.id, Held::Digest(pictures_digest(&[&picture])))
                        }
                        Op::CoverFile => self.intend(&s.id, Held::Digest(Some(file.clone()))),
                        _ => {}
                    }
                }
                self.cover = Some((bytes, picture));
            }
            Err(reason) => {
                // Nothing that needs the image is attempted.
                for s in of_cover {
                    let outcome = if matches!(s.op, Op::CoverFile) {
                        Outcome::Failed
                    } else {
                        Outcome::Skipped
                    };
                    self.set(&s.id, outcome, Some(reason));
                }
            }
        }
        self.record()
    }

    /// One file's write: its tags and picture together, then read back.
    fn write_file(&mut self, file: &str, ids: &[String]) -> Result<(), Stopped> {
        let steps: Vec<PlannedStep> = self
            .p
            .list
            .steps
            .iter()
            .filter(|s| ids.contains(&s.id) && self.outcome(&s.id).is_none())
            .cloned()
            .collect();
        if steps.is_empty() {
            return Ok(());
        }
        let path = self.p.dir.join(file);
        if let Some(reason) = self.unchanged(file) {
            for s in &steps {
                self.set(&s.id, Outcome::Failed, Some(reason));
            }
            return self.record();
        }
        let tags: Vec<(&str, &str)> = steps
            .iter()
            .filter_map(|s| match &s.op {
                Op::Tag { key, value, .. } => Some((*key, value.as_str())),
                _ => None,
            })
            .collect();
        let picture = steps
            .iter()
            .any(|s| matches!(s.op, Op::Picture))
            .then(|| self.cover.as_ref().map(|(_, p)| p))
            .flatten();
        let written = write_exact(&path, &tags, picture);
        self.wrote_files = true;
        if let Ok(warnings) = &written {
            let named = warnings.iter().map(|w| format!("{file}: {w}"));
            self.p.record.warnings.extend(named);
        }
        self.stop(StopAt::AfterWriteBeforeRecord)?;
        let failure = written
            .and_then(|_| sync_file(&path))
            .err()
            .map(|e| io_reason(&e));
        match flac(&path) {
            Ok(audio) => {
                for s in &steps {
                    let Some(recorded) = self.step(&s.id) else {
                        continue;
                    };
                    let now = match &s.op {
                        Op::Tag { key, .. } => Held::Values(values(&audio, key)),
                        _ => Held::Digest(pictures_digest(&audio.pictures())),
                    };
                    let (outcome, reason) = if now == recorded.intended {
                        (Outcome::Confirmed, None)
                    } else if now == recorded.before {
                        (Outcome::Failed, Some(failure.unwrap_or(Reason::Io)))
                    } else {
                        (Outcome::Unverified, failure)
                    };
                    self.set(&s.id, outcome, reason);
                }
            }
            Err(e) => {
                for s in &steps {
                    self.set(
                        &s.id,
                        Outcome::Unverified,
                        Some(failure.unwrap_or(io_reason(&e))),
                    );
                }
            }
        }
        // The state this save left it in, for the rename.
        if let Ok(state) = state_of(&self.p.dir, file) {
            self.p.states.insert(file.to_string(), state);
        }
        self.record()
    }

    fn files(&mut self) -> Result<(), Stopped> {
        let mut writes: Vec<(String, Vec<String>)> = Vec::new();
        for s in &self.p.list.steps {
            let Some(file) = &s.write else { continue };
            match writes.iter_mut().find(|(f, _)| f == file) {
                Some((_, ids)) => ids.push(s.id.clone()),
                None => writes.push((file.clone(), vec![s.id.clone()])),
            }
        }
        for (i, (file, ids)) in writes.iter().enumerate() {
            self.write_file(file, ids)?;
            if i == 0 {
                self.stop(StopAt::AfterFirstFile)?;
            }
        }
        Ok(())
    }

    /// The renames, in two passes through temporary names that are recorded
    /// before anything moves (N20).
    fn renames(&mut self) -> Result<(), Stopped> {
        let mut moving: Vec<(String, String, String)> = Vec::new();
        let mut any = false;
        for s in self.p.list.steps.clone() {
            let (Op::Rename { to }, Some(from)) = (&s.op, &s.file) else {
                continue;
            };
            any = true;
            if self.ready(&s) {
                moving.push((s.id.clone(), from.clone(), to.clone()));
            } else {
                self.set(&s.id, Outcome::Skipped, None);
            }
        }
        if !any {
            return Ok(());
        }
        let froms: Vec<String> = moving.iter().map(|(_, f, _)| f.clone()).collect();
        let temps = match temp_names(&self.p.dir, &froms) {
            Ok(t) => t,
            Err(e) => {
                for (id, _, _) in &moving {
                    self.set(id, Outcome::Failed, Some(io_reason(&e)));
                }
                return self.record();
            }
        };
        let pairs: Vec<RenamePair> = moving
            .iter()
            .zip(temps)
            .map(|((_, from, to), temp)| RenamePair {
                from: from.clone(),
                temp,
                to: to.clone(),
                content: flac_fingerprint(&self.p.dir.join(from)).ok(),
                spare: None,
            })
            .collect();
        self.p.record.rename = Some(Renames {
            pass: RenamePass::ToTemp,
            pairs: pairs.clone(),
        });
        self.record()?;

        let dir = self.p.dir.clone();
        let mut waiting: Vec<RenamePair> = Vec::new();
        let ids: BTreeMap<String, String> = moving
            .iter()
            .map(|(id, from, _)| (from.clone(), id.clone()))
            .collect();
        for (i, ((id, _, _), pair)) in moving.iter().zip(&pairs).enumerate() {
            self.stop(StopAt::InFirstPass(i))?;
            if let Some(reason) = self.unchanged(&pair.from) {
                self.set(id, Outcome::Failed, Some(reason));
                continue;
            }
            match move_in_place(&dir.join(&pair.from), &dir.join(&pair.temp)) {
                Ok(()) => {
                    // Its rows wait under the temporary name too: in a swap
                    // another file takes this one's name first.
                    self.move_rows(&pair.from, &pair.temp);
                    waiting.push(pair.clone());
                }
                Err(e) => self.set(id, Outcome::Failed, Some(io_reason(&e))),
            }
        }
        sync_dir(&dir);
        self.stop(StopAt::BetweenPasses)?;
        if let Some(r) = &mut self.p.record.rename {
            r.pass = RenamePass::ToFinal;
        }
        self.record()?;
        for pair in put_back_blocked(&dir, &mut waiting) {
            self.move_rows(&pair.temp, &pair.from);
            self.set(&ids[&pair.from], Outcome::Failed, Some(Reason::NameTaken));
        }
        self.record()?;
        for (i, pair) in waiting.iter().enumerate() {
            self.stop(StopAt::InSecondPass(i))?;
            if let Some(hook) = self.env.before_write {
                hook(&pair.temp);
            }
            let id = &ids[&pair.from];
            match land(&dir, pair) {
                Landed::New => {
                    self.wrote_files = true;
                    let listed = listed(&dir, &pair.to);
                    self.move_rows(&pair.temp, &listed);
                    self.renamed.insert(pair.from.clone(), listed.clone());
                    self.intend(id, Held::Name(listed));
                    self.set(id, Outcome::Confirmed, None);
                }
                Landed::Back(e) => {
                    self.move_rows(&pair.temp, &pair.from);
                    self.set(id, Outcome::Failed, Some(rename_reason(&e)));
                }
                Landed::Neither(e) => self.spare(id, pair, &e)?,
            }
            sync_dir(&dir);
            self.record()?;
        }
        self.record()
    }

    /// A track that can have neither of its names gets a visible one of its
    /// own. One that cannot even be moved there has no outcome yet: the save
    /// stays unfinished, and is tried again.
    fn spare(&mut self, id: &str, pair: &RenamePair, e: &io::Error) -> Result<(), Stopped> {
        let dir = self.p.dir.clone();
        let Some(name) = spare_name(&dir, &pair.from) else {
            return Ok(());
        };
        name_spare(&mut self.p.record, pair, Some(&name));
        self.record()?;
        match take_spare(&dir, pair, &name) {
            Ok(()) => {
                self.wrote_files = true;
                self.move_rows(&pair.temp, &name);
                self.renamed.insert(pair.from.clone(), name.clone());
                self.p.record.warnings.push(spare_warning(pair, &name));
                self.set(id, Outcome::Unverified, Some(rename_reason(e)));
            }
            Err(e) => {
                musaic_log::error(
                    LOG,
                    &format!("A file is left under its temporary name: {e}"),
                );
                name_spare(&mut self.p.record, pair, None);
            }
        }
        Ok(())
    }

    fn beside(&mut self) -> Result<(), Stopped> {
        for s in self.p.list.steps.clone() {
            if self.outcome(&s.id).is_some() {
                continue;
            }
            let dir = self.p.dir.clone();
            match s.op {
                Op::CoverFile => {
                    let (outcome, reason) = match self.unchanged(COVER_FILE) {
                        Some(reason) => (Outcome::Failed, Some(reason)),
                        None => self.write_cover(&s.id),
                    };
                    self.set(&s.id, outcome, reason);
                    self.record()?;
                    self.stop(StopAt::AfterCoverFile)?;
                }
                Op::RemoveCoverFile => {
                    let Some(name) = &s.file else { continue };
                    let (outcome, reason) = if !self.ready(&s) {
                        (Outcome::Skipped, None)
                    } else if same_file::is_same_file(dir.join(name), dir.join(COVER_FILE))
                        .unwrap_or(false)
                    {
                        // Under this name the new cover itself.
                        (Outcome::Confirmed, None)
                    } else if let Some(reason) = self.unchanged(name) {
                        (Outcome::Failed, Some(reason))
                    } else {
                        match std::fs::remove_file(dir.join(name)) {
                            Ok(()) => (Outcome::Confirmed, None),
                            Err(e) => (Outcome::Failed, Some(io_reason(&e))),
                        }
                    };
                    self.set(&s.id, outcome, reason);
                    self.record()?;
                }
                Op::TagsSidecar => {
                    // As it was when the approval was compared, or left.
                    let now = match &s.file {
                        Some(name) => file_digest(&dir.join(name)).map(Held::Digest).ok(),
                        None => None,
                    };
                    let same = now.is_some() && now.as_ref() == self.step(&s.id).map(|r| &r.before);
                    let (outcome, reason) = if self.renamed.is_empty() {
                        (Outcome::Skipped, None)
                    } else if !same {
                        (Outcome::Failed, Some(Reason::FileChanged))
                    } else {
                        match musaic_fsops::sidecar::resync_after_renames(
                            self.env.conn,
                            &self.p.record.album.id,
                            &dir,
                        ) {
                            Ok(None | Some(true)) => (Outcome::Confirmed, None),
                            _ => (Outcome::Failed, Some(Reason::Io)),
                        }
                    };
                    if let Some(name) = &s.file
                        && let Ok(digest) = file_digest(&dir.join(name))
                    {
                        self.intend(&s.id, Held::Digest(digest));
                    }
                    self.set(&s.id, outcome, reason);
                    self.record()?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn write_cover(&mut self, id: &str) -> (Outcome, Option<Reason>) {
        let Some((bytes, _)) = &self.cover else {
            return (Outcome::Skipped, None);
        };
        let written = write_cover_file(&self.p.dir, bytes);
        self.wrote_files = true;
        let failure = written.err().map(|e| io_reason(&e));
        let now = match file_digest(&self.p.dir.join(COVER_FILE)) {
            Ok(d) => Held::Digest(d),
            Err(e) => return (Outcome::Unverified, Some(io_reason(&e))),
        };
        match self.step(id) {
            Some(s) if s.intended == now => (Outcome::Confirmed, None),
            Some(s) if s.before == now => (Outcome::Failed, Some(failure.unwrap_or(Reason::Io))),
            _ => (Outcome::Unverified, failure),
        }
    }

    fn matched(&mut self) -> Result<(), Stopped> {
        self.stop(StopAt::BeforeMatch)?;
        for s in self.p.list.steps.clone() {
            let Op::Match {
                group_id,
                release_id,
            } = &s.op
            else {
                continue;
            };
            let album_id = self.p.record.album.id.clone();
            let written = musaic_db::mb_anchor::set_chosen_mb_anchor(
                self.env.conn,
                &album_id,
                group_id,
                release_id,
                &(self.env.now)(),
            );
            let now = anchor(self.env.conn, &album_id);
            let held = self.step(&s.id).map(|r| r.intended.clone());
            let (outcome, reason) = match (written, now) {
                (Ok(true), Ok(now)) if Some(&now) == held.as_ref() => (Outcome::Confirmed, None),
                _ => (Outcome::Failed, Some(Reason::Io)),
            };
            self.set(&s.id, outcome, reason);
            self.record()?;
        }
        Ok(())
    }

    /// The catalog row as the folder now is, and the events the apply
    /// pipeline publishes for the same writes.
    fn refresh(&mut self) -> Result<(), Stopped> {
        self.stop(StopAt::BeforeRefresh)?;
        let album_id = self.p.record.album.id.clone();
        let confirmed = |ops: fn(&Op) -> bool| {
            self.p
                .list
                .steps
                .iter()
                .any(|s| ops(&s.op) && self.outcome(&s.id) == Some(Outcome::Confirmed))
        };
        let art = confirmed(|o| matches!(o, Op::Picture | Op::CoverFile | Op::RemoveCoverFile));
        let matched = confirmed(|o| matches!(o, Op::Match { .. }));
        let group = self.p.record.sources.first().cloned();
        if self.wrote_files {
            if let Err(e) = refresh_row(self.env, &album_id, &self.p.dir) {
                musaic_log::error(
                    LOG,
                    &format!("Could not refresh the album after a save: {e}"),
                );
            }
            self.env.bus.publish(&BusEvent::AlbumTagsChanged {
                album_id: album_id.clone(),
                fields: self.p.album_fields.clone(),
            });
            if art {
                self.env.bus.publish(&BusEvent::AlbumCoverChanged {
                    album_id: album_id.clone(),
                });
            }
        }
        // Only a match that was written (N14).
        if matched && group.is_some() {
            self.env.bus.publish(&BusEvent::AlbumMbAnchorSet {
                album_id,
                source: "save".into(),
            });
        }
        Ok(())
    }

    fn all(&mut self) -> Result<(), Stopped> {
        self.stop(StopAt::BeforeFirstWrite)?;
        self.cover()?;
        self.files()?;
        self.renames()?;
        self.beside()?;
        self.matched()?;
        self.refresh()
    }
}

/// The name the folder lists for the file now at `dir/name`.
pub(crate) fn listed(dir: &Path, name: &str) -> String {
    let names: Vec<OsString> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    let handle = same_file::Handle::from_path(dir.join(name)).ok();
    musaic_scan::listed_spelling(dir, name, &names, handle.as_ref())
        .map_or_else(|| name.to_string(), |n| n.to_string_lossy().into_owned())
}

/// [`refresh_album_row`] for the save in hand.
pub(crate) fn refresh_row(
    env: &mut SaveEnv<'_>,
    album_id: &str,
    dir: &Path,
) -> Result<(), OpError> {
    let now = (env.now)();
    refresh_album_row(
        env.conn,
        env.library_dir,
        env.track_order,
        &now,
        album_id,
        dir,
    )
}

/// Scan the album's folder again and store what it holds. A folder that cannot
/// be read now leaves the row as it is: only a scan says an album is Missing.
pub(crate) fn refresh_album_row(
    conn: &mut Connection,
    library_dir: Option<&str>,
    track_order: TrackOrder,
    now: &str,
    album_id: &str,
    dir: &Path,
) -> Result<(), OpError> {
    let Some(fresh) = musaic_scan::scan_album(dir, track_order) else {
        musaic_log::warning(
            LOG,
            &format!("Album {album_id} could not be read again after a save"),
        );
        return Ok(());
    };
    if let Some(lib) = library_dir.filter(|l| !l.is_empty()) {
        let lib = musaic_scan::py_resolve(Path::new(lib))
            .to_string_lossy()
            .into_owned();
        musaic_db::albums::upsert_album(conn, &lib, now, &fresh)?;
    }
    Ok(())
}

/// Carry out a prepared save and return its record. `slot`, the album's place,
/// is given back as the end becomes visible ([`SaveStore::end`]); it is still
/// there after a test's stop or a panic.
pub fn run(
    env: &mut SaveEnv<'_>,
    prepared: Box<Prepared>,
    slot: &mut Option<AlbumSlot>,
) -> SaveRecord {
    let mut run = Run {
        env,
        p: *prepared,
        renamed: BTreeMap::new(),
        wrote_files: false,
        cover: None,
    };
    if run.all().is_err() {
        // A test's stop leaves the record as the dead process would have.
        if run.env.stop_at.is_none() {
            run.p.record.state = SaveState::Unfinished;
            run.env.store.end(&run.p.record, slot);
            run.publish_changed();
        }
        return run.p.record;
    }
    run.p.record.state = run.p.record.summed();
    run.p.record.finished_at = (!run.p.record.state.open()).then(|| (run.env.now)());
    if let Err(e) = run.env.store.write(&run.p.record) {
        musaic_log::error(
            LOG,
            &format!("Could not write the record of a save that ended: {e}"),
        );
    }
    run.env.store.end(&run.p.record, slot);
    run.publish_changed();
    run.p.record
}

/// Every per-file row of `from` follows its file to `to`.
pub(crate) fn move_rows(conn: &mut Connection, album_id: &str, from: &str, to: &str) {
    if let Err(e) = musaic_db::renames::rename_track_files(conn, album_id, from, to) {
        musaic_log::error(LOG, &format!("Could not move a track's rows: {e}"));
    }
}
