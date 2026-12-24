//! Approving a preview and reading what became of it (spec 014). `approve`
//! is the one operation here that writes: it derives the changes again,
//! compares them with what was approved, records the save and starts it. The
//! save runs on its own thread to its end whatever the caller does, holding
//! the work guard and the album's slot.

use musaic_events::Event;
use musaic_services::album_save::{self, ApproveRequest, Begun, SaveEnv};
use musaic_services::album_save_reconcile;
use musaic_services::album_save_record::{Dismissal, SaveRecord, SaveState, same_root};
pub use musaic_services::change_plan::Approval;
use musaic_services::editions::StagedArt;
use musaic_services::gate::{AlbumSlot, WorkGuard, WorkKind};
use musaic_services::library_ops;
use musaic_services::production::NetCovers;
use musaic_services::settings_patch::CleanupMode;

use super::editions::{PreviewRequest, kinds_of};
use super::error::{OpError, Subject};
use crate::App;
use musaic_services::error::Details;

/// An approval: exactly what the preview was asked, and what it answered.
#[derive(Debug, Clone)]
pub struct Approve {
    /// Made when Approve is activated; a repeat of it is the same save.
    pub request_key: String,
    pub preview: PreviewRequest,
    pub approval: Approval,
}

/// A save as it is now.
#[derive(Debug, Clone)]
pub struct SaveView {
    pub record: SaveRecord,
    /// It was made in another library than the one configured now.
    pub other_library: bool,
}

#[derive(Debug, Clone)]
pub struct Approved {
    pub save: SaveView,
    /// The request key was already used: nothing was started.
    pub repeated: bool,
}

/// Saves, newest first.
#[derive(Debug, Clone)]
pub struct SaveList {
    pub saves: Vec<SaveView>,
    /// Grows with every change; an older answer has a lower one.
    pub revision: u64,
}

/// The `album_saves` operations.
pub struct AlbumSaves<'a> {
    pub(super) app: &'a App,
}

/// The writer's place for one album, or why there is none: an unfinished save
/// is named, else another writer is running.
pub(crate) fn album_slot(app: &App, album_id: &str) -> Result<AlbumSlot, OpError> {
    app.gate()
        .album_slot(&[album_id])
        .ok_or_else(|| OpError::conflict(Details::AlbumBusy { unfinished: None }))
}

impl AlbumSaves<'_> {
    fn view(&self, record: SaveRecord) -> SaveView {
        let other_library = !same_root(&record.library.root, self.app.library_dir().as_deref());
        SaveView {
            record,
            other_library,
        }
    }

    /// Save what the preview showed. Refusals, none of which writes
    /// anything: `InvalidInput` (a key, nothing selected, a selection that
    /// does not hold together), `Busy` (a restore), `Conflict` (the album has
    /// a writer or an unfinished save; it is Missing; the key names other
    /// content; something changed since the preview).
    pub fn approve(&self, album_id: &str, request: &Approve) -> Result<Approved, OpError> {
        if !album_save::valid_key(&request.request_key) {
            return Err(OpError::InvalidInput {
                field: "request_key".into(),
                message: "A request key of 8 to 128 characters is needed.".into(),
            });
        }
        let preview = &request.preview;
        let kinds = kinds_of(preview)?;
        if !preview.ticked.is_empty() && !preview.unticked.is_empty() {
            return Err(OpError::InvalidInput {
                field: "ticked".into(),
                message: "name the ticked changes or the unticked ones, not both".into(),
            });
        }
        preview.check_sources()?;
        let library = library_ops::configured_library(self.app.library_dir())?;
        // Read before the database gate is taken. Not held any more: said
        // below, after a repeat of an accepted request is answered.
        let stored = if preview.stored_match {
            self.app.ops().library().stored_resolution(album_id)
        } else {
            Ok(None)
        };
        let store = &self.app.0.saves;
        // Held until the record exists, so two requests at once make one
        // save.
        let _approving = store.approving();

        let held = self.app.0.editions.snapshot(album_id).unwrap_or_default();
        let staged: Option<StagedArt> = preview
            .staged_art
            .as_ref()
            .and_then(|token| self.app.0.editions.staged(album_id, token));
        let db = self.app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
        let mut conn = musaic_db::open_connection(self.app.db_path())?;
        let manual = CleanupMode::read(&conn)? == CleanupMode::Manual;
        let blocked = musaic_db::mb_anchor::get_blocked_mb_release_groups(&conn, album_id)?;
        let asked = ApproveRequest {
            album_id: album_id.to_string(),
            request_key: request.request_key.clone(),
            release_id: preview.release_id.clone(),
            stored: stored
                .as_ref()
                .ok()
                .and_then(Clone::clone)
                .map(std::sync::Arc::new),
            supplied_cover: preview.supplied_cover,
            file_names: preview.file_names,
            editions: held
                .editions
                .into_iter()
                .filter(|e| !blocked.contains(&e.group_id))
                .collect(),
            held_revision: held.revision,
            unticked: preview.unticked.iter().cloned().collect(),
            only: preview
                .selects_only(manual)
                .then(|| preview.ticked.iter().cloned().collect()),
            kinds,
            // A staged image no longer held leaves a preview that cannot be
            // the one approved.
            staged,
            asked: as_asked(preview),
            approval: request.approval.clone(),
            mode: if manual { "manual" } else { "assisted" }.into(),
            save: preview.save.clone(),
        };
        if let Some(record) = album_save::repeated(store, &asked)? {
            return Ok(Approved {
                save: self.view(record),
                repeated: true,
            });
        }
        stored?;
        if preview.stored_match && asked.stored.is_none() {
            return Err(OpError::conflict(Details::Stale {
                changed: vec!["evidence".into()],
            }));
        }
        let guard = self.app.gate().begin(WorkKind::AlbumSave)?;
        if let Some(open) = store.open_save(album_id)
            && open.state == SaveState::Unfinished
        {
            return Err(OpError::conflict(Details::AlbumBusy {
                unfinished: Some(open.save_id),
            }));
        }
        let slot = album_slot(self.app, album_id)?;

        let now = || self.app.now_iso();
        let covers = NetCovers {
            transport: self.app.0.transport.clone(),
        };
        let scan = || self.app.scan().is_running();
        let mut env = SaveEnv {
            conn: &mut conn,
            bus: self.app.bus(),
            library_dir: Some(&library),
            now: &now,
            track_order: self.app.0.track_order,
            store,
            covers: &covers,
            scan_running: &scan,
            stop_at: None,
            before_write: None,
        };
        match album_save::begin(&mut env, &asked)? {
            Begun::Existing(record) => Ok(Approved {
                save: self.view(*record),
                repeated: true,
            }),
            Begun::New(prepared) => {
                let record = prepared.record.clone();
                drop(db);
                start(self.app.clone(), prepared, library, guard, slot)?;
                Ok(Approved {
                    save: self.view(record),
                    repeated: false,
                })
            }
        }
    }

    /// Account for an interrupted save from the files (spec 014, D6). A save
    /// that has ended is answered as it is. `NotFound`; `Busy` (a restore);
    /// `Conflict` (the album has a writer; the save is of another library).
    /// A folder that cannot be read leaves the save unfinished.
    pub fn reconcile(&self, save_id: &str) -> Result<SaveView, OpError> {
        let view = self.get(save_id)?;
        if !view.record.state.open() {
            return Ok(view);
        }
        let guard = self.app.gate().begin(WorkKind::AlbumSave)?;
        let slot = album_slot(self.app, &view.record.album.id)?;
        let record = reconcile_held(self.app, save_id, (guard, slot))?;
        Ok(self.view(record))
    }

    /// Mark an ended save as seen. `NotFound`; `Conflict` for a running or
    /// unfinished one.
    pub fn dismiss(&self, save_id: &str) -> Result<SaveView, OpError> {
        let done = self.app.0.saves.dismiss(save_id, &self.app.now_iso());
        let record = done.map_err(|why| match why {
            Dismissal::Unknown => not_found(save_id),
            Dismissal::Open => OpError::Conflict {
                message: "This save has not ended yet, so it cannot be dismissed.".into(),
                details: None,
            },
            Dismissal::NotWritten => OpError::internal("the save record could not be written"),
        })?;
        self.app.bus().publish(&Event::AlbumSaveChanged {
            save_id: record.save_id.clone(),
            album_id: record.album.id.clone(),
        });
        Ok(self.view(record))
    }

    /// The album's running or unfinished save.
    pub fn current(&self, album_id: &str) -> Result<Option<SaveView>, OpError> {
        Ok(self.app.0.saves.open_save(album_id).map(|r| self.view(r)))
    }

    /// Every save kept, newest first; one album's when named.
    pub fn list(&self, album_id: Option<&str>) -> Result<SaveList, OpError> {
        let (records, revision) = self.app.0.saves.list(album_id);
        Ok(SaveList {
            saves: records
                .into_iter()
                .filter(|r| !r.expired(&self.app.now_iso()))
                .map(|r| self.view(r))
                .collect(),
            revision,
        })
    }

    pub fn get(&self, save_id: &str) -> Result<SaveView, OpError> {
        self.app
            .0
            .saves
            .get(save_id)
            .map(|r| self.view(r))
            .ok_or_else(|| not_found(save_id))
    }
}

/// The parts of a request that its digests do not hold, as they were sent.
fn as_asked(p: &PreviewRequest) -> Vec<String> {
    let set = |of: &[String]| {
        let sorted: std::collections::BTreeSet<&String> = of.iter().collect();
        format!("{sorted:?}")
    };
    vec![
        format!("{} {} {}", p.stored_match, p.supplied_cover, p.file_names),
        set(&p.ticked),
        set(&p.unticked),
        format!("{:?}", p.kinds),
        format!("{:?}", p.staged_art),
    ]
}

/// The save has stopped without an account of what it did.
fn unaccounted(app: &App, save_id: &str) {
    let Some(mut record) = app.0.saves.get(save_id) else {
        return;
    };
    record.state = SaveState::Unfinished;
    app.0.saves.note(&record);
    app.bus().publish(&Event::AlbumSaveChanged {
        save_id: record.save_id,
        album_id: record.album.id,
    });
}

fn not_found(save_id: &str) -> OpError {
    OpError::NotFound {
        what: Subject::Save,
        id: save_id.to_string(),
        message: "Save not found".into(),
        details: None,
    }
}

/// Before an album is removed: account for its unfinished save while its files
/// may still say what happened. Its id, when they could not.
pub(super) fn before_removal(app: &App, album_id: &str) -> Option<String> {
    let open = app.0.saves.open_save(album_id)?;
    match reconcile_with(app, &open.save_id) {
        Ok(record) if !record.state.open() => None,
        _ => Some(open.save_id),
    }
}

/// The album is out of the library: its unfinished save ends, so that its
/// folder, should it come back, is not left out of every scan.
pub(super) fn after_removal(app: &App, save_id: &str) {
    if let Err(e) = app.0.saves.give_up(save_id, &app.now_iso()) {
        app.0.log.warn(
            "musaic.album_saves",
            &format!("The save of a removed album could not be ended: {e}"),
        );
    }
    if let Some(record) = app.0.saves.get(save_id) {
        app.bus().publish(&Event::AlbumSaveChanged {
            save_id: record.save_id,
            album_id: record.album.id,
        });
    }
}

/// Reconcile `save_id` under the work guard and the album's slot.
fn reconcile_held(
    app: &App,
    save_id: &str,
    _held: (WorkGuard, AlbumSlot),
) -> Result<SaveRecord, OpError> {
    reconcile_with(app, save_id)
}

/// The caller holds the work guard and the album's slot.
fn reconcile_with(app: &App, save_id: &str) -> Result<SaveRecord, OpError> {
    let library = app.library_dir();
    let _db = app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
    let mut conn = musaic_db::open_connection(app.db_path())?;
    let now = || app.now_iso();
    let covers = NetCovers {
        transport: app.0.transport.clone(),
    };
    let scan = || app.scan().is_running();
    let mut env = SaveEnv {
        conn: &mut conn,
        bus: app.bus(),
        library_dir: library.as_deref(),
        now: &now,
        track_order: app.0.track_order,
        store: &app.0.saves,
        covers: &covers,
        scan_running: &scan,
        stop_at: None,
        before_write: None,
    };
    album_save_reconcile::reconcile(&mut env, save_id)
}

/// At startup: account for the current library's unfinished saves (N25). The
/// guard and each album's slot are taken now, before anything can be asked of
/// the app, and the reading happens on a thread so the window is not held up.
pub(crate) fn reconcile_at_start(app: &App) {
    let root = app.library_dir();
    let held: Vec<(String, (WorkGuard, AlbumSlot))> = app
        .0
        .saves
        .list(None)
        .0
        .into_iter()
        .filter(|r| r.state.open() && same_root(&r.library.root, root.as_deref()))
        .filter_map(|r| {
            let guard = app.gate().begin(WorkKind::AlbumSave).ok()?;
            let slot = app.gate().album_slot(&[&r.album.id])?;
            Some((r.save_id, (guard, slot)))
        })
        .collect();
    if held.is_empty() {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("album-save-reconcile".into())
        .spawn(move || {
            for (save_id, held) in held {
                if let Err(e) = reconcile_held(&app, &save_id, held) {
                    app.0.log.warn(
                        "musaic.album_saves",
                        &format!("An interrupted save could not be accounted for: {e}"),
                    );
                }
            }
        });
    if let Err(e) = spawned {
        musaic_log::warning(
            "musaic.album_saves",
            &format!("Interrupted saves were not accounted for: {e}"),
        );
    }
}

/// Run a recorded save on its own thread, under the guard and the slot.
fn start(
    app: App,
    prepared: Box<album_save::Prepared>,
    library: String,
    guard: WorkGuard,
    slot: AlbumSlot,
) -> Result<(), OpError> {
    let save_id = prepared.record.save_id.clone();
    let failed_id = save_id.clone();
    let host = app.clone();
    let spawned = std::thread::Builder::new()
        .name("album-save".into())
        .spawn(move || {
            let _held = (guard, slot);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _db = app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
                let mut conn = match musaic_db::open_connection(app.db_path()) {
                    Ok(conn) => conn,
                    Err(e) => return Err(e.to_string()),
                };
                let now = || app.now_iso();
                let covers = NetCovers {
                    transport: app.0.transport.clone(),
                };
                let scan = || app.scan().is_running();
                let mut env = SaveEnv {
                    conn: &mut conn,
                    bus: app.bus(),
                    library_dir: Some(&library),
                    now: &now,
                    track_order: app.0.track_order,
                    store: &app.0.saves,
                    covers: &covers,
                    scan_running: &scan,
                    stop_at: app.0.save_stop_at,
                    before_write: None,
                };
                let mut ended = album_save::run(&mut env, prepared);
                // Stopped by the test seam: no longer running.
                if app.0.save_stop_at.is_some() && ended.state == SaveState::Running {
                    ended.state = SaveState::Unfinished;
                    app.0.saves.note(&ended);
                }
                Ok(())
            }));
            let why = match result {
                Ok(Ok(())) => return,
                Ok(Err(e)) => e,
                Err(_) => "the save stopped unexpectedly".to_string(),
            };
            app.0.log.warn("musaic.album_saves", &why);
            // Not running any more: to be reconciled from the files.
            unaccounted(&app, &failed_id);
        });
    // No thread, so nothing was written: the record says it is unfinished,
    // and reconciling it finds every file as it was.
    spawned.map(|_| ()).map_err(|e| {
        unaccounted(&host, &save_id);
        OpError::internal(e)
    })
}
