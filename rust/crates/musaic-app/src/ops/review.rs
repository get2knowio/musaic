//! The `review` group: what needs the user, one row per album (spec 011).
//!
//! [`Review::snapshot`] reads findings, research requests, permission requests
//! and each check's last run in one read transaction and folds them into the
//! rows and counts the Review page, the navigation and the scan sentence all
//! show, so they cannot disagree. It is read-only: no work guard (a restore
//! does not refuse it), no event, no file touched.
//!
//! An album is a row when it has an open finding of its own or a request that
//! failed or awaits review. Waiting requests never make one; they are listed on
//! the row of an album that is there for another reason. A finding about
//! several albums is a row of its own (a group) and is in none of theirs.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use musaic_checks::Registry;
pub use musaic_checks::offline::NotChecked;
use musaic_core::album_fields::{display_artist, sort_key};
use musaic_db::findings::RunRow;
use musaic_db::review::{AlbumRow, Parts, RequestRow};

use super::error::OpError;
use crate::App;

/// What Review shows, taken from one state of the data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewSnapshot {
    /// Rises with every snapshot the running app takes, in the order the data
    /// was read; it restarts with the app.
    pub revision: u64,
    /// Most urgent first, then by artist and title.
    pub albums: Vec<AlbumDecision>,
    pub groups: Vec<GroupDecision>,
    /// Pending, unexpired permission requests, oldest first.
    pub requests: Vec<PermissionRequest>,
    pub counts: Counts,
    /// The parts that could not be read: `findings`, `requests`, `approvals`,
    /// `runs`. Empty when the snapshot is whole.
    pub incomplete: Vec<&'static str>,
    /// Checks whose last run did not complete on this library, in display order;
    /// one that never ran here because it needs the network is in
    /// `needs_network` alone.
    pub checks_failed: Vec<String>,
    /// Checks that ask MusicBrainz and, the app being offline, have not looked
    /// at some Present albums as they are now; empty online. Not findings:
    /// nothing in `counts` includes them.
    pub needs_network: Vec<NotChecked>,
    /// Research is queued or running.
    pub working: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    /// Rows: album rows and group rows.
    pub albums: u64,
    /// Permission requests.
    pub requests: u64,
    /// Findings per check (not albums), in the checks' display order.
    pub by_check: Vec<(String, u64)>,
    /// Albums with a result awaiting review.
    pub suggestions: u64,
    /// Albums with a failed request.
    pub failures: u64,
    /// Albums with nothing but work in progress.
    pub waiting: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumDecision {
    pub album_id: String,
    pub title: String,
    pub artist: String,
    /// The folder is gone: nothing that touches it is offered.
    pub missing: bool,
    /// The urgency of the row's first item, lower first: what the page merges
    /// album and group rows by.
    pub rank: u8,
    pub next: Next,
    /// In the order of urgency; waiting requests last.
    pub items: Vec<Item>,
    /// Requests queued, claimed or running.
    pub in_progress: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Next {
    pub kind: NextKind,
    /// The finding id, the request's work id, or for [`NextKind::OpenAlbum`]
    /// the album id.
    pub target: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextKind {
    FailedRequest,
    Question,
    Suggestion,
    Finding,
    OpenAlbum,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Finding {
        id: i64,
        check_id: String,
        severity: String,
        summary: String,
    },
    Request {
        /// The work id.
        id: String,
        /// What the research routes answer to.
        group_id: String,
        kind: String,
        state: String,
        asks_question: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupDecision {
    pub finding_id: i64,
    pub check_id: String,
    pub severity: String,
    pub summary: String,
    pub rank: u8,
    /// Member albums the library has, for labels only.
    pub members: Vec<Member>,
    pub anchor_album_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub album_id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionRequest {
    pub id: String,
    pub title: String,
    pub album_id: Option<String>,
    pub expires_at: String,
}

/// The Review page's filter (its "assistant requests" lists no album).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub kind: FilterKind,
    /// For [`FilterKind::Check`].
    pub check: Option<String>,
    /// Only the rows about this album.
    pub album: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FilterKind {
    #[default]
    All,
    Check,
    Suggestions,
    Failed,
}

/// The albums of the rows `filter` lists, each once, in the page's order: the
/// album rows and the member albums of the group rows.
///
/// `new` limits them to the new albums of one scan: a group row is then listed
/// when a member is new, and only its new members count.
pub fn matching_albums(
    snapshot: &ReviewSnapshot,
    filter: &Filter,
    new: Option<&BTreeSet<String>>,
) -> Vec<String> {
    let wanted = |item: &Item| match (filter.kind, item) {
        (FilterKind::All, _) => true,
        (FilterKind::Check, Item::Finding { check_id, .. }) => {
            Some(check_id) == filter.check.as_ref()
        }
        (FilterKind::Suggestions, Item::Request { state, .. }) => state == "awaiting_review",
        (FilterKind::Failed, Item::Request { state, .. }) => state == "failed",
        _ => false,
    };
    let about = filter.album.as_deref();
    let within = |id: &str| new.is_none_or(|n| n.contains(id));
    let albums = snapshot
        .albums
        .iter()
        .filter(|a| {
            within(&a.album_id)
                && about.is_none_or(|id| a.album_id == id)
                && a.items.iter().any(wanted)
        })
        .map(|a| (a.rank, vec![a.album_id.clone()]));
    let groups = snapshot
        .groups
        .iter()
        .filter(|g| {
            about.is_none_or(|id| {
                g.anchor_album_id.as_deref() == Some(id)
                    || g.members.iter().any(|m| m.album_id == id)
            }) && match filter.kind {
                FilterKind::All => true,
                FilterKind::Check => Some(&g.check_id) == filter.check.as_ref(),
                FilterKind::Suggestions | FilterKind::Failed => false,
            }
        })
        .map(|g| {
            let members = g
                .members
                .iter()
                .filter(|m| within(&m.album_id))
                .map(|m| m.album_id.clone())
                .collect();
            (g.rank, members)
        });
    let mut rows: Vec<(u8, Vec<String>)> = albums.chain(groups).collect();
    rows.sort_by_key(|(rank, _)| *rank);
    let mut seen = BTreeSet::new();
    rows.into_iter()
        .flat_map(|(_, ids)| ids)
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

/// The `review` operations.
pub struct Review<'a> {
    pub(super) app: &'a App,
}

impl Review<'_> {
    pub fn snapshot(&self) -> Result<ReviewSnapshot, OpError> {
        let conn = musaic_db::open_connection(self.app.db_path())?;
        let library = self.app.library_dir().unwrap_or_default();
        // The number and the database snapshot are taken together: two
        // overlapping reads must not get them in different orders.
        let (tx, revision) = {
            let mut last = self
                .app
                .0
                .review_revision
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let tx = musaic_db::review::begin(&conn)?;
            *last += 1;
            (tx, *last)
        };
        let parts = musaic_db::review::read(&tx, &library, &self.app.now_iso());
        let registry = &self.app.0.checks_env.registry;
        let needs_network = if self.app.0.checks_online {
            Ok(Vec::new())
        } else {
            musaic_checks::offline::not_checked(&tx, registry, &library)
        };
        Ok(fold(parts, needs_network, registry, &library, revision))
    }
}

// The urgency of an item, most urgent first.
const FAILED: u8 = 0;
const QUESTION: u8 = 1;
const SUGGESTION: u8 = 2;
const ERROR: u8 = 3;
const WARN: u8 = 4;
const INFO: u8 = 5;
const WAITING: u8 = 6;

fn severity_rank(severity: &str) -> u8 {
    match severity {
        "error" => ERROR,
        "warn" => WARN,
        _ => INFO,
    }
}

fn request_rank(row: &RequestRow) -> u8 {
    match row.state.as_str() {
        "failed" => FAILED,
        "awaiting_review" if row.outcome.as_deref() == Some("needs_input") => QUESTION,
        "awaiting_review" => SUGGESTION,
        _ => WAITING,
    }
}

fn title_of(a: &AlbumRow) -> String {
    a.title
        .clone()
        .filter(|t| !t.is_empty())
        .or_else(|| a.dir_name.clone())
        .unwrap_or_default()
}

fn artist_of(a: &AlbumRow) -> String {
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

fn label_of(a: &AlbumRow) -> String {
    let (artist, title) = (artist_of(a), title_of(a));
    if artist.is_empty() {
        title
    } else {
        format!("{artist} - {title}")
    }
}

/// The sort position of an item: urgency, then the order within it (the
/// checks' order and age for findings, age for requests).
type Position = (u8, usize, i64, String);

#[derive(Default)]
struct Building {
    items: Vec<(Position, Item)>,
    in_progress: u32,
}

/// Parts to snapshot. A function of the data alone: the same parts in any
/// order give the same answer.
fn fold(
    parts: Parts,
    needs_network: musaic_db::Result<Vec<NotChecked>>,
    registry: &Registry,
    library: &str,
    revision: u64,
) -> ReviewSnapshot {
    let order: HashMap<&str, usize> = registry
        .iter()
        .enumerate()
        .map(|(i, c)| (c.meta().id, i))
        .collect();
    let check_order = |id: &str| order.get(id).copied().unwrap_or(order.len());
    let mut incomplete = Vec::new();

    let albums = parts.albums.ok();
    let findings = parts.findings.ok();
    let requests = parts.requests.ok();
    // Without the albums nothing about one can be shown.
    if findings.is_none() || albums.is_none() {
        incomplete.push("findings");
    }
    if requests.is_none() || albums.is_none() {
        incomplete.push("requests");
    }
    let by_id: HashMap<&str, &AlbumRow> = albums
        .iter()
        .flatten()
        .map(|a| (a.id.as_str(), a))
        .collect();

    let mut rows: BTreeMap<String, Building> = BTreeMap::new();
    let mut groups = Vec::new();
    let mut by_check: BTreeMap<(usize, String), u64> = BTreeMap::new();
    for f in findings.into_iter().flatten().filter(|_| albums.is_some()) {
        let members = match f.album_id {
            None => Some(Vec::new()),
            Some(_) => registry
                .get(&f.check_id)
                .and_then(|c| c.group_members(f.detail_json.as_deref())),
        };
        let anchor = f
            .album_id
            .as_deref()
            .filter(|id| by_id.contains_key(id))
            .map(str::to_string);
        let at = check_order(&f.check_id);
        match members {
            None => {
                let Some(album) = anchor else { continue };
                *by_check.entry((at, f.check_id.clone())).or_default() += 1;
                rows.entry(album).or_default().items.push((
                    (severity_rank(&f.severity), at, f.id, String::new()),
                    Item::Finding {
                        id: f.id,
                        check_id: f.check_id,
                        severity: f.severity,
                        summary: f.summary,
                    },
                ));
            }
            Some(ids) => {
                let members: Vec<Member> = ids
                    .iter()
                    .filter_map(|id| by_id.get(id.as_str()))
                    .map(|a| Member {
                        album_id: a.id.clone(),
                        label: label_of(a),
                    })
                    .collect();
                if f.album_id.is_some() && anchor.is_none() && members.is_empty() {
                    continue;
                }
                *by_check.entry((at, f.check_id.clone())).or_default() += 1;
                groups.push(GroupDecision {
                    rank: severity_rank(&f.severity),
                    finding_id: f.id,
                    check_id: f.check_id,
                    severity: f.severity,
                    summary: f.summary,
                    members,
                    anchor_album_id: anchor,
                });
            }
        }
    }
    groups.sort_by(|a, b| {
        (a.rank, check_order(&a.check_id), &a.summary, a.finding_id).cmp(&(
            b.rank,
            check_order(&b.check_id),
            &b.summary,
            b.finding_id,
        ))
    });

    let mut working = false;
    for r in requests.into_iter().flatten() {
        let rank = request_rank(&r);
        let row = rows.entry(r.album_id.clone()).or_default();
        if rank == WAITING {
            working = true;
            row.in_progress += 1;
        }
        row.items.push((
            (rank, 0, r.created_at, r.work_id.clone()),
            Item::Request {
                id: r.work_id,
                group_id: r.group_id,
                kind: r.kind,
                asks_question: rank == QUESTION,
                state: r.state,
            },
        ));
    }

    let mut counts = Counts::default();
    let mut decided: Vec<((u8, String, String, String), AlbumDecision)> = Vec::new();
    let mut with_suggestion = BTreeSet::new();
    let mut with_failure = BTreeSet::new();
    for (album_id, mut row) in rows {
        // Every row was opened for an album in `by_id`.
        let Some(album) = by_id.get(album_id.as_str()) else {
            continue;
        };
        row.items.sort_by(|a, b| a.0.cmp(&b.0));
        let rank = row.items.first().map_or(WAITING, |(p, _)| p.0);
        if rank == WAITING {
            counts.waiting += 1;
            continue;
        }
        for (p, _) in &row.items {
            match p.0 {
                FAILED => with_failure.insert(album_id.clone()),
                QUESTION | SUGGESTION => with_suggestion.insert(album_id.clone()),
                _ => false,
            };
        }
        let next = if album.missing {
            Next {
                kind: NextKind::OpenAlbum,
                target: album_id.clone(),
            }
        } else {
            let (kind, target) = match &row.items[0] {
                (p, Item::Request { id, .. }) => (
                    match p.0 {
                        FAILED => NextKind::FailedRequest,
                        QUESTION => NextKind::Question,
                        _ => NextKind::Suggestion,
                    },
                    id.clone(),
                ),
                (_, Item::Finding { id, .. }) => (NextKind::Finding, id.to_string()),
            };
            Next { kind, target }
        };
        let key = sort_key(
            album.album_artist_sort.as_deref(),
            album.artist_sort.as_deref(),
            album.album_artist.as_deref(),
            album.artist.as_deref(),
        );
        let title = title_of(album);
        decided.push((
            (rank, key, title.to_lowercase(), album_id.clone()),
            AlbumDecision {
                album_id,
                artist: artist_of(album),
                title,
                missing: album.missing,
                rank,
                next,
                items: row.items.into_iter().map(|(_, i)| i).collect(),
                in_progress: row.in_progress,
            },
        ));
    }
    decided.sort_by(|a, b| a.0.cmp(&b.0));
    let albums_out: Vec<AlbumDecision> = decided.into_iter().map(|(_, a)| a).collect();

    let requests_out: Vec<PermissionRequest> = match parts.approvals {
        Ok(cards) => cards
            .into_iter()
            .map(|c| {
                let title = c
                    .album_id
                    .as_deref()
                    .and_then(|id| by_id.get(id))
                    .map(|a| label_of(a))
                    .unwrap_or_else(|| c.action.replace('_', " "));
                PermissionRequest {
                    id: c.id,
                    title,
                    album_id: c.album_id,
                    expires_at: c.expires_at,
                }
            })
            .collect(),
        Err(_) => {
            incomplete.push("approvals");
            Vec::new()
        }
    };

    if parts.runs.is_err() || needs_network.is_err() {
        incomplete.push("runs");
    }
    let needs_network = needs_network.unwrap_or_default();
    let runs = parts.runs.ok();
    let checks_failed = registry
        .iter()
        .map(|c| c.meta().id)
        .filter(|id| {
            let Some(runs) = &runs else { return false };
            let here = |r: &&RunRow| r.check_id == *id && r.library_path == library;
            match runs.iter().find(here) {
                Some(run) => run.status != "completed",
                // Never run here for want of a network: that is said instead.
                None => !needs_network.iter().any(|n| n.check_id == *id),
            }
        })
        .map(str::to_string)
        .collect();

    counts.albums = (albums_out.len() + groups.len()) as u64;
    counts.requests = requests_out.len() as u64;
    counts.suggestions = with_suggestion.len() as u64;
    counts.failures = with_failure.len() as u64;
    counts.by_check = by_check.into_iter().map(|((_, id), n)| (id, n)).collect();
    ReviewSnapshot {
        revision,
        albums: albums_out,
        groups,
        requests: requests_out,
        counts,
        incomplete,
        checks_failed,
        needs_network,
        working,
    }
}

#[cfg(test)]
mod tests {
    use musaic_db::findings::FindingRow;

    use super::*;

    fn album(id: &str, artist: &str) -> AlbumRow {
        AlbumRow {
            id: id.into(),
            title: Some(format!("T {id}")),
            artist: Some(artist.into()),
            ..AlbumRow::default()
        }
    }

    fn finding(id: i64, check: &str, album: &str, severity: &str) -> FindingRow {
        FindingRow {
            id,
            check_id: check.into(),
            album_id: Some(album.into()),
            severity: severity.into(),
            summary: format!("s{id}"),
            detail_json: None,
            first_seen_at: String::new(),
            last_seen_at: String::new(),
            resolved_at: None,
            ignored_at: None,
            ignored_reason: None,
        }
    }

    fn request(id: &str, album: &str, state: &str, outcome: Option<&str>) -> RequestRow {
        RequestRow {
            work_id: id.into(),
            group_id: id.into(),
            album_id: album.into(),
            kind: "cover.research".into(),
            state: state.into(),
            outcome: outcome.map(str::to_string),
            created_at: 0,
        }
    }

    fn parts(reversed: bool) -> Parts {
        let mut albums = vec![album("b", "Beta"), album("a", "alpha"), album("c", "Gamma")];
        let mut findings = vec![
            finding(1, "no-cover-art", "a", "info"),
            finding(2, "tags-out-of-sync", "a", "warn"),
            finding(3, "filename-mismatch", "a", "warn"),
            finding(4, "duplicate-tracks", "a", "error"),
            finding(5, "tags-out-of-sync", "b", "warn"),
            finding(6, "tags-out-of-sync", "c", "warn"),
        ];
        let mut requests = vec![
            request("w3", "c", "queued", None),
            request("w2", "c", "awaiting_review", Some("proposal")),
            request("w1", "c", "awaiting_review", Some("needs_input")),
        ];
        if reversed {
            albums.reverse();
            findings.reverse();
            requests.reverse();
        }
        Parts {
            albums: Ok(albums),
            findings: Ok(findings),
            requests: Ok(requests),
            approvals: Ok(Vec::new()),
            runs: Ok(Vec::new()),
        }
    }

    fn item_ids(a: &AlbumDecision) -> Vec<String> {
        a.items
            .iter()
            .map(|i| match i {
                Item::Finding { id, .. } => id.to_string(),
                Item::Request { id, .. } => id.clone(),
            })
            .collect()
    }

    #[test]
    fn the_order_is_urgency_then_the_checks_order() {
        let s = fold(
            parts(false),
            Ok(Vec::new()),
            &Registry::default(),
            "/lib",
            1,
        );
        let order: Vec<_> = s.albums.iter().map(|a| a.album_id.as_str()).collect();
        // A question, then an error, then a warning.
        assert_eq!(order, ["c", "a", "b"]);
        // Error, then warnings in the checks' order, then info.
        assert_eq!(item_ids(&s.albums[1]), ["4", "2", "3", "1"]);
        // Question, suggestion, finding, then what only waits.
        assert_eq!(item_ids(&s.albums[0]), ["w1", "w2", "6", "w3"]);
        assert_eq!(s.albums[0].next.kind, NextKind::Question);
    }

    #[test]
    fn the_input_order_does_not_matter() {
        let registry = Registry::default();
        assert_eq!(
            fold(parts(false), Ok(Vec::new()), &registry, "/lib", 1),
            fold(parts(true), Ok(Vec::new()), &registry, "/lib", 1)
        );
    }
}
