//! The `research` group (spec 015): asking the collector's assistants about
//! everything the app could not settle, without applying anything.
//!
//! [`Research::preview`] classifies the albums of a scope from one consistent
//! read and keeps the list of questions for a while under an id. It writes
//! nothing, asks nothing of the network and takes no work guard.
//!
//! The `after_scan_*` operations (spec 019) read, give and withdraw the
//! collector's consent to have new albums researched after a scan.
//! [`Research::confirm`] classifies again, queues at most what the preview
//! listed, one transaction per request, and resolves nothing.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use musaic_core::album_fields::{display_artist, sort_key};
use musaic_db::delegated_work::{self as db, BatchOrigin, Inserted};
use musaic_db::research_scope::{self, ScopeAlbum};
use musaic_events::{EventKind, Subscriber, Topic};
use musaic_services::library_ops::configured_library;
use musaic_services::research_classify::{
    Classified, Equivalence, Question, QuestionKind, Reason, classify_by,
};
pub use musaic_services::research_consent::PausedReason;
use musaic_services::research_consent::{State as ConsentState, Stored};

use super::Listening;
use super::error::{Details, NoLibraryKind, OpError};
use super::record::HeldBatch;
use super::review::{Filter, matching_albums};
use crate::App;
use crate::agent::Assistant;
use crate::desktop_research::{Ask, AskError, BatchRef};
use crate::research_after_scan as after_scan;

/// The longest hint, in characters.
pub const HINT_LIMIT: usize = 1000;
/// How long a preview can be confirmed, ms. It is kept, to be compared with,
/// until newer ones push it out.
const KEPT_FOR: i64 = 15 * 60 * 1000;
/// How many previews are kept.
const KEPT: usize = 8;
/// The rows of a window when none is asked for, and the most.
const ROWS: usize = 100;
const MOST_ROWS: usize = 500;
/// The albums named under each exclusion reason.
const SAMPLE: usize = 5;
/// The albums named on each side of a comparison.
const NAMED: usize = 100;
/// What an assistant that claims a request is given.
const SHARED: &[&str] = &[
    "album_title",
    "artist",
    "track_titles",
    "file_names",
    "hint",
];

/// Which albums to ask about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// The whole library.
    All,
    /// The albums Review lists under a filter.
    Matching(Filter),
    Selected(Vec<String>),
    Album(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRequest {
    pub scope: Scope,
    pub offset: usize,
    /// `None`: a hundred.
    pub limit: Option<usize>,
    /// An earlier preview's id, to say what changed since it.
    pub compare_with: Option<String>,
    /// Albums the caller holds rows of, wherever they now are in the list.
    /// Read only with `compare_with`.
    pub rows_of: Vec<String>,
    /// Limit a matching or selected scope to the new albums of this scan.
    pub scan: Option<String>,
}

/// Albums on one side of a comparison: how many, and the first of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    pub count: u64,
    pub names: Vec<String>,
    /// All of them, so a window can drop what it held for them.
    pub ids: Vec<String>,
}

/// What changed between an earlier preview and this one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// `false` when the earlier preview is no longer held.
    pub comparable: bool,
    pub no_longer_listed: Listed,
    pub newly_listed: Listed,
    /// Old album id to present one, for albums renamed since.
    pub renamed: Vec<(String, String)>,
    /// The present rows of the albums in `rows_of` that are still listed.
    pub rows: Vec<PreviewRow>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QuestionCounts {
    pub identification: u64,
    pub metadata: u64,
    pub artwork: u64,
}

impl QuestionCounts {
    pub fn total(&self) -> u64 {
        self.identification + self.metadata + self.artwork
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRow {
    pub album_id: String,
    pub title: String,
    pub artist: String,
    pub questions: Vec<Question>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExclusionGroup {
    pub reason: Reason,
    pub albums: u64,
    /// The first few of them: id and title.
    pub sample: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotConfirmable {
    NoAssistant,
    NothingEligible,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub preview_id: String,
    /// Albums with a question.
    pub albums: u64,
    /// Every question listed, those already requested included.
    pub questions: QuestionCounts,
    pub already_requested: u64,
    /// A window of the albums with a question.
    pub rows: Vec<PreviewRow>,
    pub exclusions: Vec<ExclusionGroup>,
    pub shared: &'static [&'static str],
    pub assistants: Vec<Assistant>,
    pub not_confirmable: Option<NotConfirmable>,
    pub hint_limit: usize,
    /// Only when the request named an earlier preview.
    pub changes: Option<Changes>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmRequest {
    pub preview_id: String,
    /// Albums the collector took out of the preview.
    pub removed: Vec<String>,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumReason {
    pub album_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfirmResult {
    /// `None` when nothing was queued.
    pub batch_id: Option<String>,
    pub queued: u64,
    pub already_requested: u64,
    pub settled: u64,
    pub blocked: u64,
    pub failed: u64,
    pub blocked_albums: Vec<AlbumReason>,
    pub failed_albums: Vec<AlbumReason>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmEvent {
    Start {
        /// The batch the run would make; `None` when nothing is left to ask.
        batch_id: Option<String>,
        total: u64,
    },
    Progress {
        done: u64,
        total: u64,
    },
    Done(ConfirmResult),
}

/// A preview that can still be confirmed.
struct Kept {
    id: String,
    library: String,
    epoch: String,
    /// In the order shown.
    questions: Vec<(String, QuestionKind)>,
    /// The albums listed: id and name, in the order shown.
    names: Vec<(String, String)>,
    /// The assistants that may take work.
    assistants: BTreeSet<String>,
    /// Old album id to present one, for albums renamed since.
    renamed: HashMap<String, String>,
    made_at: i64,
    /// The scan the preview was limited to.
    scan: Option<String>,
}

/// The kept previews, oldest first.
#[derive(Default)]
pub(crate) struct Previews(VecDeque<Kept>);

impl Previews {
    /// The albums an earlier preview listed, under their present ids.
    fn earlier(&self, id: &str) -> Option<Earlier> {
        self.0.iter().find(|k| k.id == id).map(|k| Earlier {
            names: k.names.clone(),
            renamed: k.renamed.clone(),
        })
    }

    fn keep(&mut self, kept: Kept) {
        self.0.retain(|k| k.id != kept.id);
        self.0.push_back(kept);
        while self.0.len() > KEPT {
            self.0.pop_front();
        }
    }

    fn renamed(&mut self, old: &str, new: &str) {
        for kept in &mut self.0 {
            for (album, _) in &mut kept.questions {
                if album == old {
                    new.clone_into(album);
                }
            }
            for (album, _) in &mut kept.names {
                if album == old {
                    new.clone_into(album);
                }
            }
            for to in kept.renamed.values_mut() {
                if to == old {
                    new.clone_into(to);
                }
            }
            kept.renamed.insert(old.to_owned(), new.to_owned());
        }
    }
}

/// What is compared of an earlier preview.
struct Earlier {
    names: Vec<(String, String)>,
    renamed: HashMap<String, String>,
}

/// The albums of `of` that `other` has not.
fn only_in(of: &[(String, String)], other: &[(String, String)]) -> Listed {
    let other: BTreeSet<&str> = other.iter().map(|(id, _)| id.as_str()).collect();
    let mut listed = Listed::default();
    for (id, name) in of.iter().filter(|(id, _)| !other.contains(id.as_str())) {
        listed.count += 1;
        listed.ids.push(id.clone());
        if listed.names.len() < NAMED {
            listed.names.push(name.clone());
        }
    }
    listed
}

/// What changed from `earlier` to the albums listed now.
fn changes(earlier: Option<Earlier>, now: &[(String, String)]) -> Changes {
    let Some(earlier) = earlier else {
        return Changes::default();
    };
    let then: BTreeSet<&str> = earlier.names.iter().map(|(id, _)| id.as_str()).collect();
    let mut renamed: Vec<(String, String)> = earlier
        .renamed
        .iter()
        .filter(|(from, to)| from != to && then.contains(to.as_str()))
        .map(|(from, to)| (from.clone(), to.clone()))
        .collect();
    renamed.sort();
    Changes {
        comparable: true,
        no_longer_listed: only_in(&earlier.names, now),
        newly_listed: only_in(now, &earlier.names),
        renamed,
        rows: Vec::new(),
    }
}

fn previews(app: &App) -> std::sync::MutexGuard<'_, Previews> {
    app.0
        .research_previews
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Moves the kept album ids with their albums (rule 1: the rename publishes).
pub(crate) fn subscribe_renames(app: &App) {
    let app_ref = std::sync::Arc::downgrade(&app.0);
    app.bus().register(
        Topic::Kind(EventKind::AlbumRenamed),
        Subscriber::from_fn(move |event| {
            if let musaic_events::Event::AlbumRenamed {
                old_album_id,
                new_album_id,
                ..
            } = event
                && let Some(inner) = app_ref.upgrade()
            {
                previews(&App(inner)).renamed(old_album_id, new_album_id);
            }
            Ok(())
        })
        .name("move_research_previews")
        .priority(250),
    );
}

/// The `research` operations.
pub struct Research<'a> {
    pub(super) app: &'a App,
}

/// Whether new albums are researched after a scan (spec 019).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterScanState {
    Off,
    On,
    /// Agreed to once; something it was agreed for has changed since.
    Paused,
}

impl AfterScanState {
    pub fn as_str(self) -> &'static str {
        match self {
            AfterScanState::Off => "off",
            AfterScanState::On => "on",
            AfterScanState::Paused => "paused",
        }
    }
}

/// The preference and what the collector needs to decide about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AfterScanStatus {
    pub state: AfterScanState,
    pub paused_reason: Option<PausedReason>,
    pub consented_at: Option<String>,
    /// The assistants that may take research now: id and name.
    pub assistants: Vec<(String, String)>,
    /// What agreeing has to send back, so the set agreed to is the one shown.
    pub assistants_fingerprint: String,
    /// There is an assistant and a library folder.
    pub can_enable: bool,
    /// The library's first scan is still to come, and finds every album new.
    pub never_scanned: bool,
    /// There is a consent file and it cannot be read.
    pub unreadable: bool,
}

/// The albums left out for one reason, while they are counted.
#[derive(Default)]
struct Excluded<'a> {
    albums: BTreeSet<&'a str>,
    sample: Vec<(String, String)>,
}

/// What one read says about the albums in question, in the order shown.
pub(crate) struct Read {
    pub(crate) epoch: String,
    pub(crate) albums: Vec<(ScopeAlbum, Classified)>,
}

/// The albums of `ids` (or all) classified from one consistent read: what the
/// preview, the confirmation and the research after a scan each ask from.
pub(crate) fn read(
    app: &App,
    conn: &rusqlite::Connection,
    library: &str,
    ids: Option<&[String]>,
    by: Equivalence,
) -> Result<Read, OpError> {
    let ids = ids.map(|ids| crate::agent::to_json_text(&ids));
    let held = crate::app::held(
        &musaic_services::multi_disc_convert::log_dir(app.config_dir()),
        &app.0.saves,
        &app.0.cover_store,
        Some(library),
    );
    let tx = musaic_db::review::begin(conn)?;
    let epoch = db::epoch(&tx)?;
    let scope = research_scope::read(&tx, library, ids.as_deref())?;
    let classified: Vec<Classified> = musaic_services::research_classify::facts_of(&scope, &held)
        .iter()
        .map(|facts| classify_by(facts, by))
        .collect();
    Ok(Read {
        epoch,
        albums: scope.albums.into_iter().zip(classified).collect(),
    })
}

fn may_take_work(assistants: &[Assistant]) -> BTreeSet<String> {
    assistants
        .iter()
        .filter(|a| a.may_take_work)
        .map(|a| a.pairing_id.clone())
        .collect()
}

fn title_of(a: &ScopeAlbum) -> String {
    a.title
        .clone()
        .filter(|t| !t.is_empty())
        .or_else(|| a.dir_name.clone())
        .unwrap_or_default()
}

fn artist_of(a: &ScopeAlbum) -> String {
    if a.is_compilation {
        return "Various Artists".to_string();
    }
    display_artist(
        a.album_artist.as_deref(),
        a.artist.as_deref(),
        a.dir_artist.as_deref(),
        true,
    )
}

impl Research<'_> {
    /// Whether new albums are researched after a scan. Writes nothing: a
    /// pause it reports may not be written yet.
    pub fn after_scan_status(&self) -> Result<AfterScanStatus, OpError> {
        let library = self.app.library_dir().filter(|l| !l.is_empty());
        let held = after_scan::effective(self.app, library.as_deref())?;
        let never_scanned = match &library {
            Some(library) => {
                let conn = musaic_db::open_connection(self.app.db_path())?;
                let resolved = musaic_scan::py_resolve(std::path::Path::new(library))
                    .to_string_lossy()
                    .into_owned();
                musaic_db::scan_commits::is_first_scan(&conn, &resolved)?
            }
            None => true,
        };
        let (state, paused_reason, consented_at) = match &held.stored {
            Stored::Consent(c) => match held.lapsed.or(c.paused_reason) {
                None if c.state == ConsentState::On => {
                    (AfterScanState::On, None, Some(c.consented_at.clone()))
                }
                reason => (AfterScanState::Paused, reason, Some(c.consented_at.clone())),
            },
            Stored::Off | Stored::Unreadable => (AfterScanState::Off, None, None),
        };
        Ok(AfterScanStatus {
            state,
            paused_reason,
            consented_at,
            assistants_fingerprint: after_scan::fingerprint(&held.eligible),
            can_enable: !held.eligible.is_empty() && configured_library(library).is_ok(),
            never_scanned,
            unreadable: held.stored == Stored::Unreadable,
            assistants: held
                .eligible
                .into_iter()
                .map(|a| (a.pairing_id, a.name))
                .collect(),
        })
    }

    /// Agree to it, for the assistants whose fingerprint the collector was
    /// shown. Queues nothing: it applies to scans saved from now on. Already
    /// on for the same library and assistants, it keeps the consent it has.
    pub fn after_scan_enable(
        &self,
        assistants_fingerprint: &str,
    ) -> Result<AfterScanStatus, OpError> {
        let _guard = self.app.gate().begin_work()?;
        let library = configured_library(self.app.library_dir())?;
        let held = after_scan::effective(self.app, Some(&library))?;
        if held.eligible.is_empty() {
            return Err(OpError::Conflict {
                message: "No assistant may take research work".into(),
                details: Some(Details::NoAssistant),
            });
        }
        if after_scan::fingerprint(&held.eligible) != assistants_fingerprint {
            return Err(OpError::Conflict {
                message: "The assistants that may take research have changed".into(),
                details: Some(Details::AssistantsChanged),
            });
        }
        if after_scan::agree(self.app, &library, &held.eligible)? {
            after_scan::publish_change(self.app);
        }
        self.after_scan_status()
    }

    /// Turn it off: no later scan sends anything. Requests already queued
    /// stay.
    pub fn after_scan_disable(&self) -> Result<AfterScanStatus, OpError> {
        let _guard = self.app.gate().begin_work()?;
        if after_scan::withdraw(self.app)? {
            after_scan::publish_change(self.app);
        }
        self.after_scan_status()
    }

    /// Cancel the requests made after a scan (of `scan_id`, or of any) that
    /// still wait to be picked up; returns how many. Ones an assistant holds
    /// or has answered, and every other request, are left.
    pub fn after_scan_cancel_waiting(&self, scan_id: Option<&str>) -> Result<usize, OpError> {
        let _guard = self.app.gate().begin_work()?;
        let conn = musaic_db::open_connection(self.app.db_path())?;
        let cancelled = db::cancel_waiting_after_scan(
            &conn,
            scan_id,
            crate::agent::delegation::now_ms(self.app),
        )?;
        crate::agent::delegation::publish_pending(self.app, &conn);
        Ok(cancelled)
    }

    /// With `compare_with`, the answer also says what changed since that
    /// preview, and a chosen album that has gone since is not refused.
    ///
    /// Refusals: `NoLibrary`; `InvalidInput` for an album the library has not,
    /// or one outside the scan asked for, or a scope that takes no scan;
    /// `Gone` (`scan_gone`) for an unknown scan.
    pub fn preview(&self, request: &PreviewRequest) -> Result<Preview, OpError> {
        let app = self.app;
        let library =
            app.library_dir()
                .filter(|l| !l.is_empty())
                .ok_or_else(|| OpError::NoLibrary {
                    kind: NoLibraryKind::NotConfigured,
                    message: "No library configured".into(),
                })?;
        let conn = musaic_db::open_connection(app.db_path())?;
        // Read before this preview is kept: it may have the same id.
        let comparing = request
            .compare_with
            .as_deref()
            .map(|id| previews(app).earlier(id));
        let new = match &request.scan {
            Some(scan) => {
                if !matches!(request.scope, Scope::Matching(_) | Scope::Selected(_)) {
                    return Err(OpError::InvalidInput {
                        field: "scan".into(),
                        message: "Only matching or selected albums can be limited to a scan."
                            .into(),
                    });
                }
                Some(app.ops().scan().new_album_set(&conn, scan)?)
            }
            None => None,
        };
        let ids = match &request.scope {
            Scope::All => None,
            Scope::Matching(filter) => Some(matching_albums(
                &app.ops().review().snapshot()?,
                filter,
                new.as_ref(),
            )),
            Scope::Selected(ids) => Some(ids.clone()),
            Scope::Album(id) => Some(vec![id.clone()]),
        };
        // A chosen album that was renamed since is asked by its present id.
        let ids = match &comparing {
            Some(Some(earlier)) => ids.map(|ids| {
                ids.into_iter()
                    .map(|id| earlier.renamed.get(&id).cloned().unwrap_or(id))
                    .collect()
            }),
            _ => ids,
        };
        // An album outside the scan is refused; one that left it since an
        // earlier preview is only no longer listed.
        let ids = match (ids, &new, &request.scope) {
            (Some(ids), Some(new), Scope::Selected(_)) => {
                if comparing.is_none() && ids.iter().any(|id| !new.contains(id)) {
                    return Err(OpError::InvalidInput {
                        field: "scope".into(),
                        message: "Those albums are not all new in that scan.".into(),
                    });
                }
                Some(ids.into_iter().filter(|id| new.contains(id)).collect())
            }
            (ids, ..) => ids,
        };
        let mut read = read(app, &conn, &library, ids.as_deref(), Equivalence::Facts)?;
        if comparing.is_none() && matches!(request.scope, Scope::Selected(_) | Scope::Album(_)) {
            let known: BTreeSet<&str> = read.albums.iter().map(|(a, _)| a.id.as_str()).collect();
            if let Some(unknown) = ids.iter().flatten().find(|id| !known.contains(id.as_str())) {
                return Err(OpError::InvalidInput {
                    field: "scope".into(),
                    message: format!("The library has no album {unknown}."),
                });
            }
        }
        read.albums.sort_by_cached_key(|(a, _)| {
            (
                sort_key(
                    a.album_artist_sort.as_deref(),
                    a.artist_sort.as_deref(),
                    a.album_artist.as_deref(),
                    a.artist.as_deref(),
                ),
                title_of(a).to_lowercase(),
                a.id.clone(),
            )
        });

        let wanted: BTreeSet<&str> = match &comparing {
            Some(earlier) => request
                .rows_of
                .iter()
                .map(|id| {
                    earlier
                        .as_ref()
                        .and_then(|e| e.renamed.get(id))
                        .map_or(id.as_str(), String::as_str)
                })
                .collect(),
            None => BTreeSet::new(),
        };
        let mut held_rows = Vec::new();
        let assistants = crate::agent::assistants(app, &conn)?;
        let may = may_take_work(&assistants);
        let mut counts = QuestionCounts::default();
        let mut already_requested = 0;
        let mut albums = 0;
        let mut rows = Vec::new();
        let mut questions = Vec::new();
        let mut names = Vec::new();
        let limit = request.limit.unwrap_or(ROWS).min(MOST_ROWS);
        let mut excluded: BTreeMap<Reason, Excluded> = BTreeMap::new();
        for (album, classified) in &read.albums {
            for q in &classified.questions {
                match q.kind {
                    QuestionKind::Identification => counts.identification += 1,
                    QuestionKind::Metadata => counts.metadata += 1,
                    QuestionKind::Artwork => counts.artwork += 1,
                }
                already_requested += u64::from(q.already_requested);
                questions.push((q.album_id.clone(), q.kind));
            }
            if !classified.questions.is_empty() {
                let row = || PreviewRow {
                    album_id: album.id.clone(),
                    title: title_of(album),
                    artist: artist_of(album),
                    questions: classified.questions.clone(),
                };
                if albums >= request.offset && rows.len() < limit {
                    rows.push(row());
                }
                if wanted.contains(album.id.as_str()) {
                    held_rows.push(row());
                }
                albums += 1;
                let (artist, title) = (artist_of(album), title_of(album));
                let name = if artist.is_empty() {
                    title
                } else {
                    format!("{artist} - {title}")
                };
                names.push((album.id.clone(), name));
            }
            for e in &classified.excluded {
                let group = excluded.entry(e.reason).or_default();
                if group.albums.insert(&album.id) && group.sample.len() < SAMPLE {
                    group.sample.push((album.id.clone(), title_of(album)));
                }
            }
        }
        let exclusions = excluded
            .into_iter()
            .map(|(reason, group)| ExclusionGroup {
                reason,
                albums: group.albums.len() as u64,
                sample: group.sample,
            })
            .collect();

        let mut identity = read.epoch.clone();
        if let Some(scan) = &request.scan {
            identity.push_str(&format!("\n{scan}"));
        }
        for (album, kind) in &questions {
            identity.push_str(&format!("\n{album} {}", kind.as_str()));
        }
        identity.push('\n');
        for id in &may {
            identity.push_str(&format!("\n{id}"));
        }
        let preview_id = crate::research::digest(&identity)[..32].to_owned();
        let now = crate::agent::delegation::now_ms(app);
        drop(wanted);
        let changed = comparing.map(|earlier| Changes {
            rows: held_rows,
            ..changes(earlier, &names)
        });
        let mut kept = previews(app);
        kept.keep(Kept {
            id: preview_id.clone(),
            library,
            epoch: read.epoch.clone(),
            questions,
            names,
            assistants: may.clone(),
            renamed: HashMap::new(),
            made_at: now,
            scan: request.scan.clone(),
        });
        drop(kept);

        let not_confirmable = if may.is_empty() {
            Some(NotConfirmable::NoAssistant)
        } else if counts.total() == already_requested {
            Some(NotConfirmable::NothingEligible)
        } else {
            None
        };
        Ok(Preview {
            preview_id,
            albums: albums as u64,
            questions: counts,
            already_requested,
            rows,
            exclusions,
            shared: SHARED,
            assistants,
            not_confirmable,
            hint_limit: HINT_LIMIT,
            changes: changed,
        })
    }

    /// Queues what is still to ask of the preview's questions, streaming to
    /// `sink`; `None` when the sink went away (what was queued stays, and
    /// confirming again completes it).
    ///
    /// Refusals, before any event and with nothing queued: `Busy`; `Gone` for
    /// an unknown or expired preview, or (`scan_gone`) when the scan it was
    /// limited to is no longer held; `Conflict` when the library or the
    /// assistants that may take work changed; `InvalidInput` for a hint that
    /// is too long.
    pub fn confirm(
        &self,
        request: &ConfirmRequest,
        sink: &mut dyn FnMut(ConfirmEvent) -> Listening,
    ) -> Result<Option<ConfirmResult>, OpError> {
        let app = self.app;
        let _guard = app.gate().begin_work()?;
        let conn = musaic_db::open_connection(app.db_path())?;
        let now = crate::agent::delegation::now_ms(app);
        let (library, epoch, listed, assistants, renamed, scan) = {
            let kept = previews(app);
            let kept = kept
                .0
                .iter()
                .find(|k| k.id == request.preview_id && now - k.made_at < KEPT_FOR)
                .ok_or_else(|| OpError::Gone {
                    message: "That preview is no longer held.".into(),
                    code: None,
                })?;
            (
                kept.library.clone(),
                kept.epoch.clone(),
                kept.questions.clone(),
                kept.assistants.clone(),
                kept.renamed.clone(),
                kept.scan.clone(),
            )
        };
        if app.library_dir().as_deref() != Some(library.as_str()) || db::epoch(&conn)? != epoch {
            return Err(OpError::conflict(Details::LibraryChanged));
        }
        let present = may_take_work(&crate::agent::assistants(app, &conn)?);
        if present.is_empty() || present != assistants {
            return Err(OpError::conflict(Details::AssistantsChanged));
        }
        // The record may have been removed since the preview.
        if let Some(scan) = &scan {
            app.ops().scan().new_album_set(&conn, scan)?;
        }
        let hint = request.hint.as_deref().unwrap_or("");
        if hint.chars().count() > HINT_LIMIT {
            return Err(OpError::InvalidInput {
                field: "hint".into(),
                message: format!("Use a hint of at most {HINT_LIMIT} characters."),
            });
        }

        let removed: BTreeSet<&str> = request
            .removed
            .iter()
            .map(|id| renamed.get(id).unwrap_or(id).as_str())
            .collect();
        let listed: Vec<(String, QuestionKind)> = listed
            .into_iter()
            .filter(|(album, _)| !removed.contains(album.as_str()))
            .collect();
        let ids: BTreeSet<String> = listed.iter().map(|(a, _)| a.clone()).collect();
        let ids: Vec<String> = ids.into_iter().collect();
        let read = read(app, &conn, &library, Some(&ids), Equivalence::Facts)?;
        let present_facts: HashMap<&str, &Classified> = read
            .albums
            .iter()
            .map(|(a, c)| (a.id.as_str(), c))
            .collect();

        let batch = BatchRef {
            id: crate::agent::delegation::uuid(),
            origin: BatchOrigin::ResearchAll,
            check_id: None,
            scan_id: None,
            started_at: now,
        };
        let _held = HeldBatch::new(app, &batch.id);
        let total = listed.len() as u64;
        let any_to_ask = listed.iter().any(|(album, kind)| {
            present_facts.get(album.as_str()).is_some_and(|c| {
                c.questions
                    .iter()
                    .any(|q| q.kind == *kind && !q.already_requested)
            })
        });
        let mut listening = sink(ConfirmEvent::Start {
            batch_id: any_to_ask.then(|| batch.id.clone()),
            total,
        }) == Listening::Yes;

        let mut result = ConfirmResult::default();
        // Why no more requests are made, once something says so.
        let mut stopped: Option<&'static str> = None;
        for (done, (album, kind)) in (1..).zip(&listed) {
            if !listening {
                break;
            }
            let question = present_facts
                .get(album.as_str())
                .and_then(|c| c.questions.iter().find(|q| q.kind == *kind));
            let unresolved = || {
                db::unresolved_for_albums(&conn, &[album.as_str()])
                    .map(|u| u.iter().any(|u| u.kind == kind.request_kind()))
            };
            match question {
                Some(q) if !q.already_requested => {
                    if stopped.is_none()
                        && may_take_work(&crate::agent::assistants(app, &conn)?) != assistants
                    {
                        stopped = Some("assistants_changed");
                    }
                    if let Some(reason) = stopped {
                        result.block(album, reason);
                    } else {
                        let ask = Ask {
                            album_id: album,
                            kind: kind.request_kind(),
                            hint,
                            batch: &batch,
                            epoch: &epoch,
                        };
                        match crate::desktop_research::enqueue_only(app, &conn, &ask) {
                            Ok(Inserted::Queued) => {
                                result.queued += 1;
                                if result
                                    .queued
                                    .is_multiple_of(crate::agent::delegation::PUBLISH_PAGE as u64)
                                {
                                    crate::agent::delegation::publish_pending(app, &conn);
                                }
                            }
                            Ok(Inserted::AlreadyRequested) => result.already_requested += 1,
                            Ok(Inserted::OtherEpoch) => {
                                stopped = Some("library_changed");
                                result.block(album, "library_changed");
                            }
                            Err(AskError::Missing) => result.block(album, Reason::Missing.as_str()),
                            Err(AskError::Failed(e)) => {
                                result.failed += 1;
                                result.failed_albums.push(AlbumReason {
                                    album_id: album.clone(),
                                    reason: failure(album, &e),
                                });
                            }
                        }
                    }
                }
                Some(_) => result.already_requested += 1,
                None if unresolved()? => result.already_requested += 1,
                None => {
                    let why = match present_facts.get(album.as_str()) {
                        // No longer in the library.
                        None => Some(Reason::Missing),
                        Some(c) => c
                            .excluded
                            .iter()
                            .find(|e| e.kind.is_none_or(|k| k == *kind))
                            .map(|e| e.reason),
                    };
                    match why {
                        None | Some(Reason::Settled | Reason::AwaitingApproval) => {
                            result.settled += 1;
                        }
                        Some(reason) => result.block(album, reason.as_str()),
                    }
                }
            }
            listening = sink(ConfirmEvent::Progress { done, total }) == Listening::Yes;
        }
        // What the run made is committed: tell the listeners, also when it
        // stopped part-way.
        crate::agent::delegation::publish_pending(app, &conn);
        result.batch_id = (result.queued > 0).then(|| batch.id.clone());
        if !listening {
            return Ok(None);
        }
        if stopped.is_none() {
            db::finish_batch(&conn, &batch.id, crate::agent::delegation::now_ms(app))?;
        }
        // The answer is complete whether or not anyone reads it.
        let _ = sink(ConfirmEvent::Done(result.clone()));
        Ok(Some(result))
    }
}

impl ConfirmResult {
    fn block(&mut self, album_id: &str, reason: &str) {
        self.blocked += 1;
        self.blocked_albums.push(AlbumReason {
            album_id: album_id.to_owned(),
            reason: reason.to_owned(),
        });
    }
}

/// What the collector is told about a request that could not be made. An
/// internal cause can name a path: it goes to the log only.
fn failure(album_id: &str, e: &OpError) -> String {
    if let OpError::Internal { message } = e {
        musaic_log::error(
            "musaic.research",
            &format!("asking about {album_id} failed: {message}"),
        );
        return "Something went wrong; the log says what.".to_string();
    }
    e.message().to_owned()
}
