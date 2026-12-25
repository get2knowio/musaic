//! Edition comparison and the change preview (spec 013). Nothing here writes a
//! file, a row or a key, publishes an event or takes the work guard: an
//! operation of this group that needed the guard would be a mistake. The one
//! thing a preview does first is account for an interrupted save of its album
//! (spec 014), which is `album_saves.reconcile` and takes what that takes. What an
//! explicit lookup saw is held in memory only. A preview carries the approval
//! it would be saved under (spec 014); saving it is `album_saves.approve`.

use musaic_net::preview::{PreviewError, check_public_url, fetch_preview};
use musaic_resolve::compare::{Art, Compared, Comparison, DiskTrack, Edition, Reason, compare};
use musaic_services::album_save;
use musaic_services::album_save_record::SaveState;
use musaic_services::albums::AlbumRow;
use musaic_services::apply::MAX_COVER_UPLOAD_BYTES;
use musaic_services::change_plan::{
    Blocked, ChangePlan, Kind, Others, PlanRequest, SaveRequest, derive, derive_save,
};
use musaic_services::editions::{LookupRequest, Truncated, disk_tracks, look_up};
use musaic_services::error::Details;
use musaic_services::library_ops;
use musaic_services::settings_patch::CleanupMode;
use musaic_services::sources::cached_album;
use rusqlite::Connection;

use super::apply::{ALBUM_NOT_FOUND, CoverPreview};
use super::error::{OpError, Service, Subject};
use crate::App;

/// Whether the album's folder is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Present,
    Missing,
}

/// The match the database holds for an album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMatch {
    pub group_id: String,
    pub release_id: Option<String>,
}

/// The album beside every held edition.
#[derive(Debug, Clone)]
pub struct HeldView {
    pub album_id: String,
    pub presence: Presence,
    /// Empty for a Missing album: its files cannot be read.
    pub files: Vec<DiskTrack>,
    pub stored_match: Option<StoredMatch>,
    /// The held edition the stored match names: the one Musaic compares the
    /// album with, never one known to be the collector's.
    pub compared_with: Option<String>,
    /// Always `None`: nothing records that a stored release is the
    /// collector's.
    pub owned_by_stored_match: Option<String>,
    pub multi_disc: bool,
    pub research_waiting: bool,
    pub editions: Vec<Edition>,
    /// One per edition, in the same order.
    pub comparisons: Vec<Comparison>,
    pub indistinguishable: Vec<Vec<String>>,
    /// `0` with nothing held.
    pub revision: u64,
    pub looked_up_at: Option<String>,
    pub truncated: Option<Truncated>,
}

/// The collector's own image.
#[derive(Debug, Clone)]
pub enum CoverSource {
    Bytes(Vec<u8>),
    Url(String),
}

/// A staged image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedCover {
    pub token: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
}

/// Which changes a preview is asked for.
#[derive(Debug, Clone, Default)]
pub struct PreviewRequest {
    /// The edition the values come from; empty when they come from the other
    /// sources alone.
    pub release_id: String,
    /// The corrections of the stored match, as they are held.
    pub stored_match: bool,
    /// The staged image as the cover, with no edition behind it.
    pub supplied_cover: bool,
    /// Track file names from the naming template.
    pub file_names: bool,
    /// Change ids the collector unticked; unknown ones are ignored.
    pub unticked: Vec<String>,
    /// Change ids the collector ticked, which only Manual reads; unknown ones
    /// are ignored.
    pub ticked: Vec<String>,
    /// `match`, `tags`, `cover`, `files`; `None` for all of them.
    pub kinds: Option<Vec<String>>,
    /// The token of a staged image to use as the cover.
    pub staged_art: Option<String>,
    /// The `derived_from` of the preview on screen: when the state is no
    /// longer that, the answer cannot be approved.
    pub derived_from: Option<String>,
    /// In place of an edition: the outstanding changes of this save (N4).
    pub save: Option<String>,
}

/// The kinds a request names.
pub(super) fn kinds_of(request: &PreviewRequest) -> Result<Vec<Kind>, OpError> {
    match &request.kinds {
        None => Ok(Kind::ALL.to_vec()),
        Some(codes) => codes
            .iter()
            .map(|c| {
                Kind::from_code(c)
                    .ok_or_else(|| invalid("kinds", format!("{c} is not a kind of change")))
            })
            .collect(),
    }
}

impl PreviewRequest {
    /// Whether a source other than an edition or an earlier save is named.
    pub(super) fn other_sources(&self) -> bool {
        self.stored_match || self.supplied_cover || self.file_names
    }

    /// Whether the ticked changes named are the whole selection: always in
    /// Manual; else when the sources offer changes that start unticked.
    pub(super) fn selects_only(&self, manual: bool) -> bool {
        manual || ((self.save.is_some() || self.other_sources()) && !self.ticked.is_empty())
    }

    /// Refused when no source is named, or a supplied cover without one.
    pub(super) fn check_sources(&self) -> Result<(), OpError> {
        if self.release_id.is_empty() && self.save.is_none() && !self.other_sources() {
            return Err(invalid("sources", "Name where the values come from."));
        }
        if self.supplied_cover && self.staged_art.is_none() {
            return Err(invalid("staged_art", "Supply the image first."));
        }
        Ok(())
    }
}

/// The `editions` operations.
pub struct Editions<'a> {
    pub(super) app: &'a App,
}

/// The database facts of one album, read together.
struct Facts {
    row: AlbumRow,
    missing: bool,
    stored_match: Option<StoredMatch>,
    blocked: std::collections::BTreeSet<String>,
    research_waiting: bool,
}

fn not_found(id: &str) -> OpError {
    OpError::NotFound {
        details: None,
        what: Subject::Album,
        id: id.to_string(),
        message: ALBUM_NOT_FOUND.into(),
    }
}

fn no_art(id: &str) -> OpError {
    OpError::NotFound {
        details: None,
        what: Subject::Cover,
        id: id.to_string(),
        message: "That image is not held".into(),
    }
}

fn invalid(field: &str, message: impl Into<String>) -> OpError {
    OpError::InvalidInput {
        field: field.into(),
        message: message.into(),
    }
}

impl Editions<'_> {
    /// Run `read` on a connection held under the database gate, which is let
    /// go before this returns: never across a request.
    fn with_db<T>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, OpError>,
    ) -> Result<T, OpError> {
        let _gate = self.app.0.db_gate.read().unwrap_or_else(|e| e.into_inner());
        let conn = musaic_db::open_connection(self.app.db_path())?;
        read(&conn)
    }

    fn row(&self, conn: &Connection, id: &str) -> Result<AlbumRow, OpError> {
        let library = library_ops::configured_library(self.app.library_dir())?;
        cached_album(conn, Some(&library), id)?.ok_or_else(|| not_found(id))
    }

    fn facts(&self, conn: &Connection, id: &str) -> Result<Facts, OpError> {
        let row = self.row(conn, id)?;
        let missing = musaic_db::albums::missing_since(conn, id)?.is_some_and(|s| !s.is_empty());
        let stored_match =
            musaic_db::mb_anchor::get_album_mb_anchor(conn, id)?.map(|a| StoredMatch {
                group_id: a.release_group_mbid,
                release_id: a.release_mbid,
            });
        let blocked = musaic_db::mb_anchor::get_blocked_mb_release_groups(conn, id)?;
        let research_waiting = musaic_db::delegated_work::unresolved_for_albums(conn, &[id])?
            .iter()
            .any(|w| w.state == "awaiting_review");
        Ok(Facts {
            row,
            missing,
            stored_match,
            blocked,
            research_waiting,
        })
    }

    /// What is held for the album, compared with its files as they are now.
    /// Contacts nobody.
    pub fn held(&self, album_id: &str) -> Result<HeldView, OpError> {
        let facts = self.with_db(|conn| self.facts(conn, album_id))?;
        let files = if facts.missing {
            Vec::new()
        } else {
            disk_tracks(&facts.row.album.path)
        };
        let held = self.app.0.editions.snapshot(album_id).unwrap_or_default();
        let editions: Vec<Edition> = held
            .editions
            .into_iter()
            // "Wrong match" holds for what was held before it was said.
            .filter(|e| !facts.blocked.contains(&e.group_id))
            .collect();
        let Compared {
            editions: mut comparisons,
            indistinguishable,
        } = compare(&files, &editions);
        if facts.missing {
            for c in &mut comparisons {
                c.reasons = vec![Reason::AlbumMissing];
            }
        }
        let stored_match = facts
            .stored_match
            .filter(|m| !facts.blocked.contains(&m.group_id));
        let compared_with = stored_match
            .as_ref()
            .and_then(|m| m.release_id.clone())
            .filter(|r| editions.iter().any(|e| &e.release_id == r));
        let album = &facts.row.album;
        let multi_disc = album.disc_number.is_some()
            || album.disc_total.is_some_and(|t| t > 1)
            || editions.iter().any(|e| e.tracks.iter().any(|t| t.disc > 1));
        Ok(HeldView {
            album_id: album_id.to_string(),
            presence: if facts.missing {
                Presence::Missing
            } else {
                Presence::Present
            },
            files,
            stored_match,
            compared_with,
            owned_by_stored_match: None,
            multi_disc,
            research_waiting: facts.research_waiting,
            editions,
            comparisons,
            indistinguishable,
            revision: held.revision,
            looked_up_at: held.looked_up_at,
            truncated: held.truncated,
        })
    }

    /// Ask the catalog for the album's editions and hold what it shows. Stores
    /// no match and publishes nothing. `Unavailable` leaves the held set as it
    /// was; `Conflict` for a Missing album with no stored match to browse from.
    pub fn look_up(&self, album_id: &str, hint: &str) -> Result<HeldView, OpError> {
        let held = &self.app.0.editions;
        let generation = held.generation();
        let request = self.with_db(|conn| {
            let row = self.row(conn, album_id)?;
            let request = LookupRequest::read(conn, &row, hint)?;
            let missing =
                musaic_db::albums::missing_since(conn, album_id)?.is_some_and(|s| !s.is_empty());
            if missing && request.stored_group.is_none() {
                return Err(OpError::Conflict {
                    message: "The album's folder is not there and it has no stored match to \
                              look up editions from."
                        .into(),
                    details: None,
                });
            }
            Ok(request)
        })?;
        held.run(album_id, &request.hint, || {
            let found = look_up(&self.app.0.transport, &request)?;
            held.store(album_id, found, &self.app.now_iso(), generation);
            Ok(())
        })?;
        self.held(album_id)
    }

    /// What choosing a held edition would change. A read: it contacts nobody,
    /// writes nothing and publishes nothing.
    pub fn preview(&self, album_id: &str, request: &PreviewRequest) -> Result<ChangePlan, OpError> {
        let kinds = kinds_of(request)?;
        if !request.ticked.is_empty() && !request.unticked.is_empty() {
            return Err(invalid(
                "ticked",
                "name the ticked changes or the unticked ones, not both",
            ));
        }
        request.check_sources()?;
        let library = library_ops::configured_library(self.app.library_dir())?;
        // Opening an album accounts for its interrupted save first; one that
        // cannot be accounted for yet blocks the preview below.
        if let Some(cut) = self.unfinished_save(album_id)
            && let Err(e) = self.app.ops().album_saves().reconcile(&cut)
        {
            musaic_log::warning(
                "musaic.album_saves",
                &format!("An interrupted save could not be accounted for: {e}"),
            );
        }
        let held = self.app.0.editions.snapshot(album_id).unwrap_or_default();
        let staged =
            match &request.staged_art {
                None => None,
                Some(token) => {
                    Some(self.app.0.editions.staged(album_id, token).ok_or_else(|| {
                        OpError::Gone {
                            message: "That image is no longer held. Supply it again.".into(),
                            code: None,
                        }
                    })?)
                }
            };
        let stored = if request.stored_match {
            let held = self.app.ops().library().stored_resolution(album_id)?;
            Some(held.ok_or_else(|| OpError::conflict(Details::LookupNeeded))?)
        } else {
            None
        };
        let unticked: std::collections::BTreeSet<String> =
            request.unticked.iter().cloned().collect();
        let ticked: std::collections::BTreeSet<String> = request.ticked.iter().cloned().collect();
        self.with_db(|conn| {
            let manual = CleanupMode::read(conn)? == CleanupMode::Manual;
            let blocked = musaic_db::mb_anchor::get_blocked_mb_release_groups(conn, album_id)?;
            let editions: Vec<Edition> = held
                .editions
                .into_iter()
                .filter(|e| !blocked.contains(&e.group_id))
                .collect();
            let plan = PlanRequest {
                album_id,
                release_id: &request.release_id,
                others: Others {
                    stored: stored.as_ref(),
                    supplied_cover: request.supplied_cover,
                    file_names: request.file_names,
                    confirm_match: false,
                },
                editions: &editions,
                unticked: &unticked,
                only: request.selects_only(manual).then_some(&ticked),
                kinds: &kinds,
                staged: staged.as_ref(),
                held_revision: held.revision,
            };
            let mut plan = match &request.save {
                None => derive(conn, &library, &[plan])?.remove(0),
                Some(save_id) => {
                    let saves = &self.app.0.saves;
                    let earlier = saves
                        .get(save_id)
                        .filter(|r| r.album.id == album_id)
                        .ok_or_else(|| OpError::NotFound {
                            what: Subject::Save,
                            id: save_id.clone(),
                            message: "Save not found".into(),
                            details: None,
                        })?;
                    let kept = album_save::kept_cover(saves, save_id);
                    derive_save(
                        conn,
                        &library,
                        &SaveRequest {
                            record: &earlier,
                            album_id,
                            unticked: &unticked,
                            only: request.selects_only(manual).then_some(&ticked),
                            kept_cover: kept.as_ref(),
                        },
                    )?
                }
            };
            if let Some(save_id) = self.unfinished_save(album_id) {
                plan.unfinished_save = Some(save_id);
                plan.blocked = Some(Blocked::SaveUnfinished);
            } else if plan.blocked.is_none()
                && request
                    .derived_from
                    .as_ref()
                    .is_some_and(|d| *d != plan.derived_from)
            {
                plan.blocked = Some(Blocked::Stale);
            }
            if plan.blocked.is_some() {
                plan.approval = None;
            }
            Ok(plan)
        })
    }

    fn unfinished_save(&self, album_id: &str) -> Option<String> {
        self.app
            .0
            .saves
            .open_save(album_id)
            .filter(|r| r.state == SaveState::Unfinished)
            .map(|r| r.save_id)
    }

    /// A held edition's art, or a staged image, by release id or token. Never
    /// fetches.
    pub fn cover(&self, album_id: &str, reference: &str) -> Result<CoverPreview, OpError> {
        let held = &self.app.0.editions;
        if let Some(staged) = held.staged(album_id, reference) {
            return Ok(CoverPreview {
                bytes: staged.bytes.to_vec(),
                mime: staged.mime,
            });
        }
        held.snapshot(album_id)
            .and_then(|set| {
                set.editions
                    .into_iter()
                    .find(|e| e.release_id == reference)
                    .and_then(|e| match e.art {
                        Art::Held { bytes, mime } => Some(CoverPreview {
                            bytes: bytes.to_vec(),
                            mime,
                        }),
                        _ => None,
                    })
            })
            .ok_or_else(|| no_art(reference))
    }

    /// Hold the collector's own image for the open comparison. Nothing is
    /// written to the album.
    pub fn stage_cover(&self, album_id: &str, source: CoverSource) -> Result<StagedCover, OpError> {
        self.with_db(|conn| self.row(conn, album_id))?;
        let bytes = match source {
            CoverSource::Bytes(bytes) => bytes,
            CoverSource::Url(url) => self.fetch(&url)?,
        };
        if bytes.len() > MAX_COVER_UPLOAD_BYTES {
            return Err(OpError::TooLarge {
                limit: MAX_COVER_UPLOAD_BYTES as u64,
                message: format!(
                    "The image is larger than {} MB",
                    MAX_COVER_UPLOAD_BYTES / (1024 * 1024)
                ),
            });
        }
        let not_image = || invalid("cover", "That is not an image Musaic can read");
        let size = musaic_tags::cover::verify_image(&bytes).ok_or_else(not_image)?;
        let mime = image_type(&bytes).ok_or_else(not_image)?;
        let token = self.app.0.editions.stage(album_id, bytes, mime, size);
        Ok(StagedCover {
            token,
            mime: mime.to_string(),
            width: size.0,
            height: size.1,
        })
    }

    /// An image from a web address, under the rule every remote image obeys.
    fn fetch(&self, url: &str) -> Result<Vec<u8>, OpError> {
        check_public_url(url)
            .map_err(|why| invalid("url", format!("That address cannot be used: {why}")))?;
        fetch_preview(&self.app.0.transport, url)
            .map(|p| p.bytes)
            .map_err(|e| match e {
                PreviewError::Refused(why) => {
                    invalid("url", format!("That address cannot be used: {why}"))
                }
                PreviewError::ContentType(_) | PreviewError::NotAnImage(_) => {
                    invalid("url", "That address does not give an image")
                }
                PreviewError::TooLarge(limit) => OpError::TooLarge {
                    limit,
                    message: "The image at that address is too large".into(),
                },
                PreviewError::Transport(t) if t.is_offline() => OpError::Unavailable {
                    message: "Musaic cannot fetch that image now: it is offline.".into(),
                },
                other => OpError::Upstream {
                    service: Service::CoverArtArchive,
                    message: format!("The image could not be fetched: {other}"),
                },
            })
    }
}

/// The type of an image by its first bytes.
fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}
