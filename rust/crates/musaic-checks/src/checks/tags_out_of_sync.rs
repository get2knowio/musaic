//! `tags-out-of-sync` (port of `checks/tags_out_of_sync.py`): blank required
//! fields, drift from the resolver's canonical values, missing sort tags.
//! Detection only; the fix needs the apply pipeline and, for what the
//! resolver cannot settle, a research request.

use std::collections::BTreeSet;
use std::path::Path;

use musaic_core::album_fields::display_artist;
use musaic_core::pycompat::{is_py_space, strip};
use musaic_scan::flacmeta;
use rusqlite::Connection;

use crate::base::{
    Check, CheckCtx, CheckError, CheckMeta, CheckScope, Cost, Emit, Finding, FixKind, Severity,
};
use crate::pyjson::{PyJson, dict};
use crate::resolution::{Fact, Resolution, ResolutionSource};

pub struct TagsOutOfSync;

pub static META: CheckMeta = CheckMeta {
    id: "tags-out-of-sync",
    label: "Tags don't match canonical",
    description: "Albums whose tags differ from what MusicBrainz has for the release, lack a title, artist, year or \
genre, or lack the sort names players such as Plex and Roon use to alphabetise. Fix applies \
everything MusicBrainz can supply in one step and asks AI only for what it cannot: genre, or any \
field on an album not yet matched to MusicBrainz.",
    category: "metadata",
    cost: Cost::Medium,
    runs_during_scan: false,
    fix_kind: FixKind::AiJob,
    bulk_action_label: Some("Apply MusicBrainz canonical"),
};

const ARTICLES: [&str; 3] = ["the ", "a ", "an "];

/// `(primary column, sort column)` pairs, in the Python app's order.
pub const SORT_FIELD_PAIRS: [(&str, &str); 3] = [
    ("album_artist", "album_artist_sort"),
    ("artist", "artist_sort"),
    ("title", "album_sort"),
];

/// The album columns this check reads.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TagsRow {
    pub id: String,
    pub dir_name: Option<String>,
    pub path: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<String>,
    pub genre: Option<String>,
    pub album_artist_sort: Option<String>,
    pub artist_sort: Option<String>,
    pub album_sort: Option<String>,
    pub is_compilation: bool,
    pub mb_release_group_mbid: Option<String>,
}

impl TagsRow {
    fn col(&self, name: &str) -> Option<&str> {
        match name {
            "title" => self.title.as_deref(),
            "artist" => self.artist.as_deref(),
            "album_artist" => self.album_artist.as_deref(),
            "album_artist_sort" => self.album_artist_sort.as_deref(),
            "artist_sort" => self.artist_sort.as_deref(),
            "album_sort" => self.album_sort.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumFieldDiff {
    pub field: &'static str,
    pub current: String,
    pub canonical: String,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackFieldDiff {
    pub filename: String,
    pub field: &'static str,
    pub current: String,
    pub canonical: String,
}

/// `AlbumDiffs`: everything the check found for one album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumDiffs {
    pub missing_core: Vec<&'static str>,
    pub album_diffs: Vec<AlbumFieldDiff>,
    pub track_diffs: Vec<TrackFieldDiff>,
    /// sort column -> proposed value, in [`SORT_FIELD_PAIRS`] order.
    pub sort_proposals: Vec<(&'static str, String)>,
    pub ai_fallback_fields: Vec<&'static str>,
    /// field -> canonical value the deterministic apply would write.
    pub applicable_album: Vec<(&'static str, String)>,
    /// filename -> (field, value)s.
    pub applicable_tracks: Vec<(String, Vec<(&'static str, String)>)>,
    pub has_anchor: bool,
    /// MusicBrainz's suggested genre, only when the genre is blank and the
    /// album has an anchor (the album panel offers it as an unticked
    /// correction under the same two conditions). A label for the finding;
    /// nothing writes it.
    pub genre_suggestion: Option<String>,
    pub summary: String,
    /// What these diffs rest on could not be read (a MusicBrainz request
    /// failed, the album's folder could not be read): they are not the
    /// album's state.
    pub unevaluated: bool,
}

impl AlbumDiffs {
    pub fn has_any(&self) -> bool {
        !(self.album_diffs.is_empty()
            && self.track_diffs.is_empty()
            && self.sort_proposals.is_empty()
            && self.missing_core.is_empty())
    }
}

/// Python `str.lower()` (close enough: Rust's full Unicode lowercase).
fn lower(s: &str) -> String {
    s.to_lowercase()
}

/// `_normalize`: lower-case and collapse whitespace.
///
/// Case-only differences are not drift here, as in the Python app: the
/// stored title prefers the folder name, so a case-only title finding would
/// stay open after the tag was fixed. The album panel's corrections list
/// (frontend `lib/suggestions.ts`) does offer case-only corrections, since
/// it compares with the tags an apply writes.
pub fn normalize(s: &str) -> String {
    lower(s)
        .split(is_py_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `_starts_with_article`.
pub fn starts_with_article(value: Option<&str>) -> bool {
    let Some(v) = value.filter(|v| !v.is_empty()) else {
        return false;
    };
    let l = lower(v.trim_start_matches(is_py_space));
    ARTICLES.iter().any(|a| l.starts_with(a))
}

/// `_rotate_article`: "The Beatles" -> "Beatles, The" (original case kept).
pub fn rotate_article(value: &str) -> String {
    let stripped = value.trim_start_matches(is_py_space);
    let leading = &value[..value.len() - stripped.len()];
    let l = lower(stripped);
    for art in ARTICLES {
        if l.starts_with(art) {
            let n = art.len() - 1; // article chars (ASCII)
            let chars: Vec<char> = stripped.chars().collect();
            let original: String = chars[..n.min(chars.len())].iter().collect();
            let rest: String = chars[(n + 1).min(chars.len())..].iter().collect();
            return format!("{leading}{rest}, {original}");
        }
    }
    value.to_string()
}

/// `_build_summary`.
pub fn build_summary(
    missing_core: &[&str],
    n_album: usize,
    n_track: usize,
    n_sort: usize,
    has_anchor: bool,
) -> String {
    let mut parts = Vec::new();
    if !missing_core.is_empty() {
        parts.push(format!("missing: {}", missing_core.join(", ")));
    }
    if n_album > 0 {
        parts.push(format!("{n_album} canonical drift"));
    }
    if n_track > 0 {
        parts.push(format!("{n_track} track artist drift"));
    }
    if n_sort > 0 {
        parts.push(format!("{n_sort} sort tag"));
    }
    if parts.is_empty() {
        return "Tags need updating".into();
    }
    let detail = parts.join(" · ");
    if has_anchor {
        detail
    } else {
        format!("{detail}{NO_ANCHOR_SUFFIX}")
    }
}

/// The Python app's ending of a summary for an album with no anchor. Stored as
/// is: the summary is part of the finding's identity. [`wording`] rewords it
/// only where findings are shown ([`crate::wording::finding_summary`]).
pub const NO_ANCHOR_SUFFIX: &str = " (no MB anchor — AI required)";

/// [`NO_ANCHOR_SUFFIX`] as shown.
pub const NO_ANCHOR_SUFFIX_NEUTRAL: &str = " (no MusicBrainz match yet)";

fn blank(v: Option<&str>) -> bool {
    strip(v.unwrap_or("")).is_empty()
}

/// `_missing_core_fields`. The artist check uses the shared cascade without
/// the directory artist (a tag the files do not carry does not count).
pub fn missing_core_fields(a: &TagsRow) -> Vec<&'static str> {
    let mut out = Vec::new();
    if blank(a.title.as_deref()) {
        out.push("title");
    }
    if display_artist(a.album_artist.as_deref(), a.artist.as_deref(), None, false).is_empty() {
        out.push("album_artist");
    }
    if blank(a.year.as_deref()) {
        out.push("year");
    }
    if blank(a.genre.as_deref()) {
        out.push("genre");
    }
    out
}

fn album_diffs(a: &TagsRow, res: Option<&Resolution>) -> Vec<AlbumFieldDiff> {
    let Some(res) = res.filter(|r| r.anchor.is_some()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut add = |field: &'static str, current: Option<&str>, fact: Option<&Fact>| {
        let Some(fact) = fact else { return };
        let canonical = strip(&fact.value);
        let cur = strip(current.unwrap_or(""));
        if canonical.is_empty() || cur.is_empty() || normalize(canonical) == normalize(cur) {
            return;
        }
        out.push(AlbumFieldDiff {
            field,
            current: cur.to_string(),
            canonical: canonical.to_string(),
            source: fact.source.clone(),
        });
    };
    add("title", a.title.as_deref(), res.canonical_title.as_ref());
    add(
        "album_artist",
        a.album_artist.as_deref(),
        res.canonical_album_artist.as_ref(),
    );
    add("year", a.year.as_deref(), res.canonical_year.as_ref());
    out
}

/// Per-track artist drift for tracks the resolver matched, read from the
/// FLACs on disk. The flag is `false` when the album's folder could not be
/// read (the diffs then say nothing).
fn track_diffs(a: &TagsRow, res: Option<&Resolution>) -> (Vec<TrackFieldDiff>, bool) {
    let Some(res) = res.filter(|r| r.anchor.is_some()) else {
        return (Vec::new(), true);
    };
    let candidates: Vec<_> = res
        .tracks
        .iter()
        .filter(|t| t.canonical_artist.is_some())
        .collect();
    if candidates.is_empty() {
        return (Vec::new(), true);
    }
    let album_path = Path::new(a.path.as_deref().unwrap_or(""));
    if !album_path.is_dir() {
        return (Vec::new(), false);
    }
    let mut out = Vec::new();
    for tr in candidates {
        let canonical = strip(
            tr.canonical_artist
                .as_ref()
                .map(|f| f.value.as_str())
                .unwrap_or(""),
        )
        .to_string();
        if canonical.is_empty() {
            continue;
        }
        let flac = album_path.join(&tr.filename);
        // A single track that is not there or does not read is skipped,
        // as in the Python app (the case recordings rely on it); only a
        // folder that cannot be read at all leaves the album unevaluated.
        if !flac.is_file() {
            continue;
        }
        let Ok(meta) = flacmeta::read(&flac) else {
            continue;
        };
        let current = strip(meta.values("artist").next().unwrap_or("")).to_string();
        if current.is_empty() || normalize(&current) == normalize(&canonical) {
            continue;
        }
        out.push(TrackFieldDiff {
            filename: tr.filename.clone(),
            field: "artist",
            current,
            canonical,
        });
    }
    (out, true)
}

fn sort_proposals(a: &TagsRow, mb_album_artist_sort: Option<&str>) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    for (pcol, scol) in SORT_FIELD_PAIRS {
        let primary = a.col(pcol).unwrap_or("");
        if !starts_with_article(Some(primary)) || !blank(a.col(scol)) {
            continue;
        }
        match mb_album_artist_sort {
            Some(mb) if scol == "album_artist_sort" => out.push((scol, mb.to_string())),
            _ => out.push((scol, rotate_article(primary))),
        }
    }
    out
}

/// `compute_diffs(album)`. The resolver is asked only for albums with an
/// MBID. A resolver error (a busy database during an apply, say) is not "no
/// resolution": the album is reported `unevaluated`, so its findings stay as
/// they are and it is checked again, instead of closing the
/// MusicBrainz-derived ones and recording the album as checked.
pub fn compute_diffs(
    conn: &Connection,
    resolver: &dyn ResolutionSource,
    a: &TagsRow,
) -> AlbumDiffs {
    let missing_core = missing_core_fields(a);
    let (resolution, resolver_failed) = match a.mb_release_group_mbid.as_deref() {
        Some(m) if !m.is_empty() => match resolver.resolve(conn, &a.id) {
            Ok(r) => (Some(r), false),
            Err(_) => (None, true),
        },
        _ => (None, false),
    };
    let network_failed = resolution.as_ref().is_some_and(|r| r.network_failed);
    let res = resolution.as_ref();
    let album_diffs = album_diffs(a, res);
    let (track_diffs, tracks_read) = track_diffs(a, res);
    let mb_sort = res
        .and_then(|r| r.canonical_album_artist_sort.as_ref())
        .map(|f| strip(&f.value).to_string())
        .filter(|s| !s.is_empty());
    let sort_proposals = sort_proposals(a, mb_sort.as_deref());

    let mut applicable_album: Vec<(&'static str, String)> = album_diffs
        .iter()
        .map(|d| (d.field, d.canonical.clone()))
        .collect();
    if let Some(r) = res {
        for (field, fact) in [
            ("title", &r.canonical_title),
            ("album_artist", &r.canonical_album_artist),
            ("year", &r.canonical_year),
        ] {
            if missing_core.contains(&field)
                && let Some(f) = fact
                && !applicable_album.iter().any(|(k, _)| *k == field)
            {
                applicable_album.push((field, strip(&f.value).to_string()));
            }
        }
    }
    let mut applicable_tracks: Vec<(String, Vec<(&'static str, String)>)> = Vec::new();
    for td in &track_diffs {
        match applicable_tracks
            .iter_mut()
            .find(|(f, _)| *f == td.filename)
        {
            Some((_, fields)) => fields.push((td.field, td.canonical.clone())),
            None => applicable_tracks
                .push((td.filename.clone(), vec![(td.field, td.canonical.clone())])),
        }
    }
    let mut ai_fallback_fields: Vec<&'static str> = missing_core
        .iter()
        .copied()
        .filter(|f| !applicable_album.iter().any(|(k, _)| k == f) && *f != "album_artist")
        .collect();
    if missing_core.contains(&"genre") && !ai_fallback_fields.contains(&"genre") {
        ai_fallback_fields.push("genre");
    }
    let has_anchor = res.is_some_and(|r| r.anchor.is_some());
    let genre_suggestion = res
        .filter(|r| r.anchor.is_some())
        .and_then(|r| r.canonical_genre.as_ref())
        .map(|f| strip(&f.value).to_string())
        .filter(|g| !g.is_empty() && missing_core.contains(&"genre"));
    let summary = build_summary(
        &missing_core,
        album_diffs.len(),
        track_diffs.len(),
        sort_proposals.len(),
        has_anchor,
    );
    AlbumDiffs {
        missing_core,
        album_diffs,
        track_diffs,
        sort_proposals,
        ai_fallback_fields,
        applicable_album,
        applicable_tracks,
        has_anchor,
        genre_suggestion,
        summary,
        unevaluated: resolver_failed || network_failed || !tracks_read,
    }
}

fn strs(v: &[&'static str]) -> PyJson {
    PyJson::List(v.iter().map(|s| PyJson::from(*s)).collect())
}

/// The finding for one album, or `None` when there is nothing to report.
pub fn check_album(
    conn: &Connection,
    resolver: &dyn ResolutionSource,
    a: &TagsRow,
) -> Option<Finding> {
    finding_for(a, &compute_diffs(conn, resolver, a))
}

/// A blank title, album artist or year is a warning. A blank genre alone is
/// informational: this build has no way to fill one in, so a warning would
/// have no fix. The summary and detail still name it.
fn severity_for(missing_core: &[&str]) -> Severity {
    if missing_core.iter().any(|f| *f != "genre") {
        Severity::Warn
    } else {
        Severity::Info
    }
}

/// The finding for `a` from its diffs.
fn finding_for(a: &TagsRow, d: &AlbumDiffs) -> Option<Finding> {
    if !d.has_any() {
        return None;
    }
    let headline = a
        .dir_name
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| a.id.clone());
    let mut detail = dict([
        ("dir_name", a.dir_name.clone().into()),
        ("is_compilation", a.is_compilation.into()),
        ("headline", headline.into()),
        ("has_anchor", a.mb_release_group_mbid.is_some().into()),
        ("missing_core", strs(&d.missing_core)),
        (
            "album_diffs",
            PyJson::List(
                d.album_diffs
                    .iter()
                    .map(|x| {
                        dict([
                            ("field", x.field.into()),
                            ("current", x.current.clone().into()),
                            ("canonical", x.canonical.clone().into()),
                            ("source", x.source.clone().into()),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "track_diffs",
            PyJson::List(
                d.track_diffs
                    .iter()
                    .map(|x| {
                        dict([
                            ("filename", x.filename.clone().into()),
                            ("field", x.field.into()),
                            ("current", x.current.clone().into()),
                            ("canonical", x.canonical.clone().into()),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "sort_proposals",
            PyJson::Dict(
                d.sort_proposals
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.clone().into()))
                    .collect(),
            ),
        ),
        ("ai_fallback_fields", strs(&d.ai_fallback_fields)),
    ]);
    // Only when there is one, so other findings' detail is unchanged. A
    // label: the album panel's corrections list re-derives the value, and
    // the fix and the bulk action never write a genre.
    if let (PyJson::Dict(items), Some(g)) = (&mut detail, &d.genre_suggestion) {
        items.push(("genre_available".to_string(), g.clone().into()));
    }
    Some(Finding {
        album_id: Some(a.id.clone()),
        severity: severity_for(&d.missing_core),
        summary: d.summary.clone(),
        detail: Some(detail),
    })
}

/// What a stored finding's detail leaves to do, as `(settled, unsettled)`:
/// whether the app has something to propose that the collector can approve,
/// and whether something is beyond it. It reads what [`finding_for`] wrote. A
/// missing genre is settled when MusicBrainz offers one, and unsettled
/// otherwise; a missing album artist, which no album difference can name, is
/// unsettled.
pub fn settled_unsettled(detail: &str) -> (bool, bool) {
    let detail: serde_json::Value = serde_json::from_str(detail).unwrap_or_default();
    let names = |key: &str| -> Vec<&str> {
        detail[key]
            .as_array()
            .map(|a| a.iter().filter_map(serde_json::Value::as_str).collect())
            .unwrap_or_default()
    };
    let missing = names("missing_core");
    let beyond = names("ai_fallback_fields");
    let offered = detail.get("genre_available").is_some();
    let non_empty = |key: &str| {
        detail[key].as_array().is_some_and(|a| !a.is_empty())
            || detail[key].as_object().is_some_and(|o| !o.is_empty())
    };
    let mut settled = non_empty("album_diffs")
        || non_empty("track_diffs")
        || non_empty("sort_proposals")
        || offered;
    let mut unsettled = false;
    for field in missing {
        match field {
            "genre" => unsettled |= !offered,
            "album_artist" => unsettled = true,
            _ if beyond.contains(&field) => unsettled = true,
            _ => settled = true,
        }
    }
    (settled, unsettled)
}

/// How long a run's result stands without any input changing: the
/// canonical values come from MusicBrainz, which can change on its own. The
/// resolver's own anchor refresh window (`CACHE_REFRESH_DAYS`).
pub const REFRESH_AFTER: std::time::Duration = std::time::Duration::from_secs(
    crate::checks::unidentified_album::CACHE_REFRESH_DAYS * 24 * 3600,
);

/// Bump when what a finding's severity or detail is derived from changes
/// (see `input_extras`).
/// `genre-info/1`: a blank genre alone is `info`.
/// `genre-info-hint/2`: the detail names MusicBrainz's genre when the genre
/// is blank and there is one (`genre_available`); severity as in /1.
pub const FINDING_RULE: &str = "finding/genre-info-hint/2";

impl Check for TagsOutOfSync {
    fn meta(&self) -> &CheckMeta {
        &META
    }

    fn uses_network(&self) -> bool {
        true
    }

    /// The albums with no MusicBrainz match: [`compute_diffs`] asks the
    /// resolver about the others only.
    fn judged_without_network(
        &self,
        conn: &Connection,
        library_path: &str,
    ) -> Result<BTreeSet<String>, musaic_db::Error> {
        let mut stmt = conn.prepare(
            "SELECT id FROM albums WHERE library_path = ?1 \
             AND (missing_since IS NULL OR missing_since = '') \
             AND (mb_release_group_mbid IS NULL OR mb_release_group_mbid = '')",
        )?;
        let ids = stmt.query_map([library_path], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    fn refresh_after(&self) -> Option<std::time::Duration> {
        Some(REFRESH_AFTER)
    }

    /// A version of what a finding's severity is derived from. The sweep
    /// reruns a check only when its inputs digest changes and the digest does
    /// not cover this code, so a change to the severity rule or the detail bumps
    /// [`FINDING_RULE`] to rerun this check once (and no other).
    fn input_extras(&self, _ctx: &CheckCtx<'_>) -> Result<String, CheckError> {
        Ok(FINDING_RULE.to_string())
    }

    fn run(
        &self,
        ctx: &CheckCtx<'_>,
        scope: &CheckScope,
        emit: &mut Emit<'_>,
    ) -> Result<(), CheckError> {
        let rows: Vec<TagsRow> = {
            let mut stmt = ctx.conn.prepare(
                "SELECT id, dir_name, path, title, artist, album_artist, year, genre, \
                        album_artist_sort, artist_sort, album_sort, is_compilation, \
                        mb_release_group_mbid, mb_release_mbid \
                 FROM albums WHERE library_path = ?1 AND missing_since IS NULL \
                   AND (?2 IS NULL OR id IN (SELECT value FROM json_each(?2)))",
            )?;
            // An album-scoped run reads (and resolves, which can be
            // MusicBrainz work) only its albums; the Python app read every one.
            let only = scope.album_ids_json();
            stmt.query_map(rusqlite::params![scope.library_path, only], |r| {
                Ok(TagsRow {
                    id: r.get(0)?,
                    dir_name: r.get(1)?,
                    path: r.get(2)?,
                    title: r.get(3)?,
                    artist: r.get(4)?,
                    album_artist: r.get(5)?,
                    year: r.get(6)?,
                    genre: r.get(7)?,
                    album_artist_sort: r.get(8)?,
                    artist_sort: r.get(9)?,
                    album_sort: r.get(10)?,
                    is_compilation: r.get::<_, Option<i64>>(11)?.unwrap_or(0) != 0,
                    mb_release_group_mbid: r.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        for row in &rows {
            ctx.checkpoint()?;
            let diffs = compute_diffs(ctx.conn, ctx.env.resolver.as_ref(), row);
            // A resolver told to stop answers with refusals that look like
            // "no resolution"; nothing from it is recorded.
            if ctx.env.resolver.interrupted() {
                return Err(CheckError::Interrupted);
            }
            // MusicBrainz unreachable, or the files unreadable: the album's
            // findings stay as they are and it is checked again later.
            if diffs.unevaluated {
                ctx.could_not_evaluate(&row.id);
                continue;
            }
            if let Some(f) = finding_for(row, &diffs) {
                emit(f)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod settled_tests {
    use super::*;
    use crate::resolution::{Fact, Resolution};

    struct Held(Resolution);

    impl ResolutionSource for Held {
        fn resolve(&self, _: &Connection, _: &str) -> Result<Resolution, String> {
            Ok(self.0.clone())
        }
    }

    fn fact(v: &str) -> Option<Fact> {
        Some(Fact {
            value: v.into(),
            source: "mb".into(),
        })
    }

    /// The rows of `needs_research` (`check_fixes.rs`), read back from the
    /// finding instead of the diffs.
    #[test]
    fn the_detail_says_what_the_diffs_say() {
        let conn = Connection::open_in_memory().unwrap();
        let full = TagsRow {
            id: "a".into(),
            title: Some("T".into()),
            artist: Some("A".into()),
            album_artist: Some("A".into()),
            year: Some("1990".into()),
            genre: Some("Rock".into()),
            mb_release_group_mbid: Some("rg".into()),
            ..TagsRow::default()
        };
        let offered = Resolution {
            anchor: fact("rg"),
            canonical_year: fact("1990"),
            ..Resolution::default()
        };
        let none = Resolution {
            anchor: fact("rg"),
            ..Resolution::default()
        };
        let no_year = TagsRow {
            year: None,
            ..full.clone()
        };
        let no_genre = TagsRow {
            genre: None,
            ..full.clone()
        };
        let cases = [
            // name, row, resolution, settled, unsettled
            (
                "a year MusicBrainz has",
                no_year.clone(),
                offered.clone(),
                true,
                false,
            ),
            ("a year it has not", no_year, none.clone(), false, true),
            (
                "a title that differs",
                full.clone(),
                Resolution {
                    canonical_title: fact("Other"),
                    ..offered.clone()
                },
                true,
                false,
            ),
            (
                "both",
                TagsRow {
                    year: None,
                    ..full.clone()
                },
                Resolution {
                    canonical_title: fact("Other"),
                    ..none.clone()
                },
                true,
                true,
            ),
            (
                "a genre with none offered",
                no_genre.clone(),
                none.clone(),
                false,
                true,
            ),
            (
                "a genre offered",
                no_genre,
                Resolution {
                    canonical_genre: fact("pop"),
                    ..none.clone()
                },
                true,
                false,
            ),
            (
                "no album artist",
                TagsRow {
                    artist: None,
                    album_artist: None,
                    ..full.clone()
                },
                Resolution {
                    canonical_album_artist: fact("A"),
                    ..none.clone()
                },
                false,
                true,
            ),
            (
                "a sort name",
                TagsRow {
                    album_artist: Some("The A".into()),
                    ..full
                },
                none,
                true,
                false,
            ),
        ];
        for (name, row, resolution, settled, unsettled) in cases {
            let held = Held(resolution);
            let finding = check_album(&conn, &held, &row).expect(name);
            let detail = finding.detail.expect(name).dumps();
            assert_eq!(settled_unsettled(&detail), (settled, unsettled), "{name}");
        }
    }
}
