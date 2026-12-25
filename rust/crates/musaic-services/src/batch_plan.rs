//! Which albums a batch may hold and for what (spec 016): read from the
//! catalog, the held editions and the albums' folders. Nothing is written,
//! fetched or published.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use musaic_core::album_fields::{display_artist, sort_key};
use musaic_db::delegated_work::unresolved_for_albums;
use musaic_db::mb_anchor::get_blocked_mb_release_groups;
use musaic_resolve::compare::{Art, Edition, compare};
use musaic_resolve::find_release::HIGH_CONFIDENCE_SCORE;
use musaic_scan::COVER_FILENAMES;
use musaic_scan::flacmeta;
use musaic_tags::sidecar::is_cover_sidecar_name;
use rusqlite::Connection;

use crate::approval::Parts;
use crate::editions::{HeldEditions, disk_tracks};
use crate::error::OpError;

/// What a batch change is.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum BatchKind {
    Match,
    Cover,
}

impl BatchKind {
    pub fn code(self) -> &'static str {
        match self {
            BatchKind::Match => "match",
            BatchKind::Cover => "cover",
        }
    }
}

/// Why an album asked for is not a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftOut {
    NothingEligible,
    Missing,
    UnfinishedSave,
    ProposalWaiting,
    ConversionUnfinished,
    SharedFolder,
    SkippedForNow,
}

impl LeftOut {
    pub fn code(self) -> &'static str {
        match self {
            LeftOut::NothingEligible => "nothing_eligible",
            LeftOut::Missing => "missing",
            LeftOut::UnfinishedSave => "unfinished_save",
            LeftOut::ProposalWaiting => "proposal_waiting",
            LeftOut::ConversionUnfinished => "conversion_unfinished",
            LeftOut::SharedFolder => "shared_folder",
            LeftOut::SkippedForNow => "skipped_for_now",
        }
    }
}

/// The stored match as it was when the batch was prepared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrozenAnchor {
    pub group_id: String,
    pub release_id: Option<String>,
    pub score: Option<i64>,
    pub chosen: bool,
    pub blocked: bool,
}

/// One music or cover file as it was: its name, size and modification time.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FileStat {
    pub name: String,
    pub len: u64,
    pub mtime: u128,
}

/// What a member is compared with at its turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frozen {
    pub anchor: Option<FrozenAnchor>,
    pub files: Vec<FileStat>,
}

/// The batch's own copy of the edition a cover comes from.
#[derive(Debug, Clone)]
pub struct FrozenCover {
    pub edition: Edition,
    pub revision: u64,
}

#[derive(Debug, Clone)]
pub struct Member {
    pub album_id: String,
    pub artist: String,
    pub title: String,
    pub sort_key: String,
    pub dir: PathBuf,
    /// Which folder `dir` was, as the filesystem answered it.
    pub(crate) folder: Option<FolderKey>,
    /// The FLACs in the folder.
    pub tracks: usize,
    /// Whether other editions of the stored release were looked up.
    pub editions_compared: bool,
    /// The stored release.
    pub release_id: String,
    /// Its title, when the release is among the held editions.
    pub release_title: Option<String>,
    /// In the order match, cover.
    pub changes: Vec<BatchKind>,
    pub cover: Option<Arc<FrozenCover>>,
    pub frozen: Frozen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub album_id: String,
    pub artist: String,
    pub title: String,
    pub reason: LeftOut,
}

#[derive(Debug, Clone, Default)]
pub struct BatchPlan {
    /// By artist, then title.
    pub members: Vec<Member>,
    pub left_out: Vec<Left>,
}

/// Over the included changes.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Totals {
    pub albums: usize,
    pub changes: usize,
    pub music_files: usize,
    pub cover_files: usize,
    pub digest: String,
}

/// A change's id in a batch.
pub fn change_id(album_id: &str, kind: BatchKind) -> String {
    format!("{album_id}:{}", kind.code())
}

pub struct PlanInput<'a> {
    pub conn: &'a Connection,
    pub library_dir: &'a str,
    /// The albums asked for; `None` for every album of the library.
    pub ids: Option<&'a [String]>,
    /// Rows the collector set aside for now.
    pub skipped: &'a BTreeSet<String>,
    pub held: &'a HeldEditions,
    /// Albums with a running or unfinished save.
    pub open_saves: &'a BTreeSet<String>,
    /// Albums of an unfinished multi-disc conversion.
    pub conversions: &'a BTreeSet<String>,
}

struct Row {
    id: String,
    path: PathBuf,
    artist: String,
    title: String,
    sort_key: String,
    missing: bool,
    anchor: Option<FrozenAnchor>,
}

fn rows(conn: &Connection, library_dir: &str) -> Result<Vec<Row>, OpError> {
    let library = musaic_scan::py_resolve(Path::new(library_dir))
        .to_string_lossy()
        .into_owned();
    let mut blocked: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut stmt = conn
        .prepare("SELECT album_id, release_group_mbid FROM album_blocked_mb_release_groups")
        .map_err(OpError::internal)?;
    for row in stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(OpError::internal)?
    {
        let (album, group) = row.map_err(OpError::internal)?;
        blocked.entry(album).or_default().insert(group);
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, path, dir_name, title, artist, album_artist, dir_artist, \
             album_artist_sort, artist_sort, missing_since IS NOT NULL, \
             mb_release_group_mbid, mb_release_mbid, mb_match_score, mb_anchor_chosen \
             FROM albums WHERE library_path = ?1",
        )
        .map_err(OpError::internal)?;
    stmt.query_map([library], |r| {
        let text = |i| r.get::<_, Option<String>>(i);
        let id: String = r.get(0)?;
        let (dir_name, title, artist, album_artist) = (text(2)?, text(3)?, text(4)?, text(5)?);
        let (dir_artist, album_artist_sort, artist_sort) = (text(6)?, text(7)?, text(8)?);
        let anchor = text(10)?
            .filter(|g| !g.is_empty())
            .map(|group_id| -> rusqlite::Result<FrozenAnchor> {
                Ok(FrozenAnchor {
                    blocked: blocked.get(&id).is_some_and(|b| b.contains(&group_id)),
                    group_id,
                    release_id: text(11)?.filter(|r| !r.is_empty()),
                    score: r.get(12)?,
                    chosen: r.get::<_, Option<bool>>(13)?.unwrap_or(false),
                })
            })
            .transpose()?;
        Ok(Row {
            path: PathBuf::from(r.get::<_, String>(1)?),
            artist: display_artist(
                album_artist.as_deref(),
                artist.as_deref(),
                dir_artist.as_deref(),
                true,
            ),
            sort_key: sort_key(
                album_artist_sort.as_deref(),
                artist_sort.as_deref(),
                album_artist.as_deref(),
                artist.as_deref(),
            ),
            title: title
                .filter(|t| !t.is_empty())
                .or(dir_name)
                .unwrap_or_default(),
            missing: r.get(9)?,
            anchor,
            id,
        })
    })
    .map_err(OpError::internal)?
    .collect::<rusqlite::Result<Vec<_>>>()
    .map_err(OpError::internal)
}

/// Which folder a path is, as the filesystem answers it: links followed, and
/// two spellings of one folder alike.
#[cfg(unix)]
pub(crate) type FolderKey = (u64, u64);

#[cfg(unix)]
fn folder_key(path: &Path) -> Option<FolderKey> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).ok()?;
    m.is_dir().then(|| (m.dev(), m.ino()))
}

/// Where the standard library names no file identity, the system's final path.
#[cfg(not(unix))]
pub(crate) type FolderKey = PathBuf;

#[cfg(not(unix))]
fn folder_key(path: &Path) -> Option<FolderKey> {
    std::fs::canonicalize(path).ok().filter(|p| p.is_dir())
}

/// Whether `dir` is still the folder `member` was prepared from. A link put in
/// its place can lead to files that read alike, inside another album's folder
/// (rule 3: the filesystem says which folder it is).
pub(crate) fn same_folder(member: &Member) -> bool {
    std::fs::canonicalize(&member.dir)
        .ok()
        .and_then(|real| folder_key(&real))
        == member.folder
}

/// The albums whose folder is another album's, or lies inside it or holds it.
fn shared_folders(rows: &[Row]) -> BTreeSet<String> {
    let mut owners: HashMap<FolderKey, Vec<&str>> = HashMap::new();
    let mut folders = Vec::new();
    for row in rows.iter().filter(|r| !r.missing) {
        let Ok(real) = std::fs::canonicalize(&row.path) else {
            continue;
        };
        let Some(key) = folder_key(&real) else {
            continue;
        };
        owners.entry(key).or_default().push(&row.id);
        folders.push((row.id.as_str(), real));
    }
    let mut shared: BTreeSet<String> = owners
        .values()
        .filter(|ids| ids.len() > 1)
        .flatten()
        .map(|id| id.to_string())
        .collect();
    let mut seen: HashMap<PathBuf, Option<FolderKey>> = HashMap::new();
    for (id, real) in folders {
        for above in real.ancestors().skip(1) {
            let key = seen
                .entry(above.to_path_buf())
                .or_insert_with(|| folder_key(above));
            if let Some(ids) = key.as_ref().and_then(|k| owners.get(k)) {
                shared.insert(id.to_string());
                shared.extend(ids.iter().map(|i| i.to_string()));
            }
        }
    }
    shared
}

fn is_cover_name(name: &str) -> bool {
    is_cover_sidecar_name(name) || COVER_FILENAMES.iter().any(|c| c.eq_ignore_ascii_case(name))
}

/// The albums of the library whose folders are shared, as they are now.
pub fn shared_albums(conn: &Connection, library_dir: &str) -> Result<BTreeSet<String>, OpError> {
    Ok(shared_folders(&rows(conn, library_dir)?))
}

/// The stored match of an album as it is now, in the form a batch freezes.
pub(crate) fn anchor_of(
    conn: &Connection,
    album_id: &str,
) -> Result<Option<FrozenAnchor>, OpError> {
    let Some(a) = musaic_db::mb_anchor::get_album_mb_anchor(conn, album_id)? else {
        return Ok(None);
    };
    let blocked = get_blocked_mb_release_groups(conn, album_id)?;
    Ok(Some(FrozenAnchor {
        blocked: blocked.contains(&a.release_group_mbid),
        group_id: a.release_group_mbid,
        release_id: a.release_mbid.filter(|r| !r.is_empty()),
        score: a.score,
        chosen: a.chosen,
    }))
}

/// The FLACs and cover files of a folder, by name, size and modification time.
pub fn file_stats(dir: &Path) -> std::io::Result<Vec<FileStat>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let flac = Path::new(&name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("flac"));
        if !flac && !is_cover_name(&name) {
            continue;
        }
        // Followed, so a linked file's own bytes are what is compared.
        let Ok(m) = std::fs::metadata(entry.path()) else {
            continue;
        };
        if !m.is_file() {
            continue;
        }
        let mtime = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        out.push(FileStat {
            name,
            len: m.len(),
            mtime,
        });
    }
    out.sort();
    Ok(out)
}

enum Verdict {
    Member(Box<Member>),
    Not(LeftOut),
}

fn judge(input: &PlanInput<'_>, row: &Row) -> Result<Verdict, OpError> {
    use Verdict::Not;
    let Some(anchor) = row.anchor.as_ref().filter(|a| !a.blocked) else {
        return Ok(Not(LeftOut::NothingEligible));
    };
    let Some(release_id) = anchor.release_id.clone() else {
        return Ok(Not(LeftOut::NothingEligible));
    };
    let high = anchor
        .score
        .is_some_and(|s| s as f64 >= HIGH_CONFIDENCE_SCORE as f64);
    let mut offer_match = high && !anchor.chosen;
    // A cover needs a match that is the collector's or about to be.
    if !offer_match && !anchor.chosen {
        return Ok(Not(LeftOut::NothingEligible));
    }
    let held = input.held.snapshot(&row.id);
    let editions: Vec<_> = match &held {
        Some(h) => {
            let blocked =
                get_blocked_mb_release_groups(input.conn, &row.id).map_err(OpError::internal)?;
            h.editions
                .iter()
                .filter(|e| !blocked.contains(&e.group_id))
                .cloned()
                .collect()
        }
        None => Vec::new(),
    };
    let stored = editions
        .iter()
        .find(|e| e.release_id == release_id && e.group_id == anchor.group_id);
    let has_art = stored.is_some_and(|e| matches!(e.art, Art::Held { .. }));
    if !offer_match && !has_art {
        return Ok(Not(LeftOut::NothingEligible));
    }
    // From here the folder is read.
    let Ok(files) = file_stats(&row.path) else {
        return Ok(Not(LeftOut::Missing));
    };
    if offer_match && editions.len() > 1 {
        let tracks = disk_tracks(&row.path.to_string_lossy());
        let alike = compare(&tracks, &editions).indistinguishable;
        if alike.iter().any(|set| set.contains(&release_id)) {
            offer_match = false;
        }
    }
    let flacs = musaic_scan::list_flacs(&row.path);
    let cover = stored
        .filter(|_| has_art && (offer_match || anchor.chosen))
        .filter(|_| !flacs.is_empty() && !files.iter().any(|f| is_cover_name(&f.name)))
        // A file whose pictures cannot be counted may hold one.
        .filter(|_| {
            flacs
                .iter()
                .all(|f| flacmeta::read(f).is_ok_and(|m| m.picture_count == 0))
        })
        .map(|edition| {
            Arc::new(FrozenCover {
                edition: edition.clone(),
                revision: held.as_ref().map_or(0, |h| h.revision),
            })
        });
    let mut changes = Vec::new();
    if offer_match {
        changes.push(BatchKind::Match);
    }
    if cover.is_some() {
        changes.push(BatchKind::Cover);
    }
    if changes.is_empty() {
        return Ok(Not(LeftOut::NothingEligible));
    }
    Ok(Verdict::Member(Box::new(Member {
        album_id: row.id.clone(),
        artist: row.artist.clone(),
        title: row.title.clone(),
        sort_key: row.sort_key.clone(),
        dir: row.path.clone(),
        folder: std::fs::canonicalize(&row.path)
            .ok()
            .and_then(|real| folder_key(&real)),
        tracks: flacs.len(),
        editions_compared: stored.is_some(),
        release_id,
        release_title: stored.and_then(|e| e.title.clone()),
        changes,
        cover,
        frozen: Frozen {
            anchor: row.anchor.clone(),
            files,
        },
    })))
}

/// The members among `input.ids`, in artist and title order, and why each
/// other album asked for is not one. Of the whole library, only albums that
/// had something to approve are said to be left out.
pub fn plan(input: &PlanInput<'_>) -> Result<BatchPlan, OpError> {
    let rows = rows(input.conn, input.library_dir)?;
    let shared = shared_folders(&rows);
    let proposals: BTreeSet<String> = {
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        unresolved_for_albums(input.conn, &ids)
            .map_err(OpError::internal)?
            .into_iter()
            .filter(|u| u.state == "awaiting_review")
            .map(|u| u.album_id)
            .collect()
    };
    let asked: Option<BTreeSet<&str>> = input
        .ids
        .map(|ids| ids.iter().map(String::as_str).collect());
    let mut out = BatchPlan::default();
    for row in &rows {
        if asked.as_ref().is_some_and(|a| !a.contains(row.id.as_str())) {
            continue;
        }
        let in_the_way = if row.missing {
            Some(LeftOut::Missing)
        } else if input.open_saves.contains(&row.id) {
            Some(LeftOut::UnfinishedSave)
        } else if input.conversions.contains(&row.id) {
            Some(LeftOut::ConversionUnfinished)
        } else if proposals.contains(&row.id) {
            Some(LeftOut::ProposalWaiting)
        } else if shared.contains(&row.id) {
            Some(LeftOut::SharedFolder)
        } else {
            None
        };
        let verdict = match in_the_way {
            _ if input.skipped.contains(&row.id) => Verdict::Not(LeftOut::SkippedForNow),
            // Of the whole library, say only what keeps an album from a
            // change it would otherwise have had.
            Some(reason) if asked.is_none() => match judge(input, row)? {
                Verdict::Member(_) => Verdict::Not(reason),
                Verdict::Not(_) => Verdict::Not(LeftOut::NothingEligible),
            },
            Some(reason) => Verdict::Not(reason),
            None => judge(input, row)?,
        };
        match verdict {
            Verdict::Member(m) => out.members.push(*m),
            Verdict::Not(reason) => {
                if asked.is_some() || reason != LeftOut::NothingEligible {
                    out.left_out.push(Left {
                        album_id: row.id.clone(),
                        artist: row.artist.clone(),
                        title: row.title.clone(),
                        reason,
                    });
                }
            }
        }
    }
    let by_name = |artist: &str, title: &str, id: &str| {
        (artist.to_string(), title.to_lowercase(), id.to_string())
    };
    out.members
        .sort_by_cached_key(|m| by_name(&m.sort_key, &m.title, &m.album_id));
    out.left_out
        .sort_by_cached_key(|l| by_name(&l.artist.to_lowercase(), &l.title, &l.album_id));
    Ok(out)
}

/// The numbers over the included changes, and a digest that binds which
/// changes they are and what each rests on.
pub fn totals(batch_id: &str, members: &[Member], excluded: &BTreeSet<String>) -> Totals {
    let mut out = Totals::default();
    let mut digest = Parts::default();
    digest.add(batch_id);
    for m in members {
        let included: Vec<BatchKind> = m
            .changes
            .iter()
            .copied()
            .filter(|k| !excluded.contains(&change_id(&m.album_id, *k)))
            .collect();
        if included.is_empty() {
            continue;
        }
        out.albums += 1;
        out.changes += included.len();
        if included.contains(&BatchKind::Cover) {
            out.music_files += m.tracks;
            out.cover_files += 1;
        }
        for kind in included {
            digest.add(change_id(&m.album_id, kind)).add(&m.release_id);
        }
        // The frozen state, part by part.
        digest.add(format!("{:?}", m.frozen));
    }
    for n in [out.albums, out.changes, out.music_files, out.cover_files] {
        digest.add(n.to_be_bytes());
    }
    out.digest = digest.hex();
    out
}
