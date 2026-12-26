//! How the files on disk compare with every held edition of a work (spec 013).
//!
//! Pure functions, no I/O and no English: every finding is a code the UI
//! words. The parser here reads an editions browse page and keeps releases
//! whose tracklist is partial; [`crate::find_release::parse_listing`], which
//! Tier 1 picks from, drops them and stays as it is (an edition added to its
//! usable list would change which release the resolver stores).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::Value;

use crate::similarity::norm_title;
use crate::source::NetError;

/// A duration off by more than this share of the edition's track is a
/// difference of tracks, not of mastering.
const DURATION_TOLERANCE: f64 = 0.03;

/// One file as the album folder holds it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DiskTrack {
    /// The name as the folder lists it.
    pub file: String,
    pub disc: Option<i64>,
    pub number: Option<i64>,
    pub title: Option<String>,
    pub duration_s: Option<f64>,
}

/// One track of an edition.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EditionTrack {
    /// 1-based medium.
    pub disc: i64,
    /// 1-based number on the medium.
    pub number: i64,
    /// 1-based, running on across discs.
    pub position: i64,
    pub title: Option<String>,
    pub length_ms: Option<i64>,
    pub artist: Option<String>,
}

/// What is known of an edition's front cover.
#[derive(Debug, Clone, PartialEq)]
pub enum Art {
    Held {
        bytes: Arc<[u8]>,
        mime: String,
    },
    /// The archive has none.
    None,
    /// Not asked (`reason` is `None`) or the fetch failed.
    Unknown {
        reason: Option<String>,
    },
}

impl Default for Art {
    fn default() -> Self {
        Art::Unknown { reason: None }
    }
}

impl Art {
    pub fn is_unknown(&self) -> bool {
        matches!(self, Art::Unknown { .. })
    }
}

/// One release as the catalog describes it. An absent value is unknown.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Edition {
    pub release_id: String,
    pub group_id: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub date: Option<String>,
    pub country: Option<String>,
    pub format: Option<String>,
    pub labels: Vec<String>,
    pub catalog_numbers: Vec<String>,
    pub barcode: Option<String>,
    pub tracks: Vec<EditionTrack>,
    /// False when a medium came without tracks or a track without a title.
    pub tracklist_complete: bool,
    /// The work's own title, artist credit, artist sort-name and first
    /// release year: what choosing the edition proposes for the album, by the
    /// resolver's rule.
    pub group_title: Option<String>,
    pub group_artist: Option<String>,
    pub group_artist_sort: Option<String>,
    pub group_year: Option<String>,
    pub art: Art,
    /// The collector's typed hint occurs in this edition's details. A mark,
    /// never evidence.
    pub matches_hint: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    Complete,
    IncompleteCopy,
    DifferentEdition,
    CannotTell,
}

impl Reading {
    pub fn code(self) -> &'static str {
        match self {
            Reading::Complete => "complete",
            Reading::IncompleteCopy => "incomplete_copy",
            Reading::DifferentEdition => "different_edition",
            Reading::CannotTell => "cannot_tell",
        }
    }
}

/// Why a [`Reading`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    NoFiles,
    AlbumMissing,
    FilesUnpaired(usize),
    NumbersAmbiguous(usize),
    DurationsDiffer(usize),
    AllLonger,
    AllShorter,
    TitlesDiffer(usize),
    TracklistIncomplete,
    AnotherEditionMatches,
    MissingFromMiddle(usize),
    MissingFromEnd(usize),
    OnlyCount,
}

impl Reason {
    pub fn code(&self) -> &'static str {
        match self {
            Reason::NoFiles => "no_files",
            Reason::AlbumMissing => "album_missing",
            Reason::FilesUnpaired(_) => "files_unpaired",
            Reason::NumbersAmbiguous(_) => "numbers_ambiguous",
            Reason::DurationsDiffer(_) => "durations_differ",
            Reason::AllLonger => "all_longer",
            Reason::AllShorter => "all_shorter",
            Reason::TitlesDiffer(_) => "titles_differ",
            Reason::TracklistIncomplete => "tracklist_incomplete",
            Reason::AnotherEditionMatches => "another_edition_matches",
            Reason::MissingFromMiddle(_) => "missing_from_middle",
            Reason::MissingFromEnd(_) => "missing_from_end",
            Reason::OnlyCount => "only_count",
        }
    }

    pub fn count(&self) -> Option<usize> {
        match *self {
            Reason::FilesUnpaired(n)
            | Reason::NumbersAmbiguous(n)
            | Reason::DurationsDiffer(n)
            | Reason::TitlesDiffer(n)
            | Reason::MissingFromMiddle(n)
            | Reason::MissingFromEnd(n) => Some(n),
            _ => None,
        }
    }
}

/// A compared attribute the held observation (or the files) lack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unknown {
    Date,
    Durations,
    Titles,
    Artwork,
    Country,
    Format,
}

impl Unknown {
    pub fn code(self) -> &'static str {
        match self {
            Unknown::Date => "date",
            Unknown::Durations => "durations",
            Unknown::Titles => "titles",
            Unknown::Artwork => "artwork",
            Unknown::Country => "country",
            Unknown::Format => "format",
        }
    }
}

/// A file and the edition track it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub file: String,
    /// The track's disc and number on the disc.
    pub disc: i64,
    pub number: i64,
    pub position: i64,
    /// `None` when either title is unknown.
    pub title_differs: Option<bool>,
    /// File minus track; `None` when either duration is unknown.
    pub duration_diff_ms: Option<i64>,
    /// The duration is outside the tolerance.
    pub duration_off: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub disc: i64,
    pub number: i64,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscCount {
    pub disc: i64,
    pub edition: usize,
    pub files: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    pub release_id: String,
    pub reading: Reading,
    pub reasons: Vec<Reason>,
    /// In the order of the edition's tracks.
    pub paired: Vec<Pair>,
    pub missing_on_disk: Vec<Missing>,
    pub extra_on_disk: Vec<String>,
    pub disc_counts: Vec<DiscCount>,
    pub unknown: Vec<Unknown>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Compared {
    /// One per edition, in the order given.
    pub editions: Vec<Comparison>,
    /// Sets (of two or more) of editions equal on every compared attribute.
    pub indistinguishable: Vec<Vec<String>>,
}

fn title_key(t: &str) -> String {
    let n = norm_title(t);
    // A title with no Latin letter or digit normalises to nothing.
    if n.is_empty() {
        t.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    } else {
        n
    }
}

fn known(t: &Option<String>) -> Option<&str> {
    t.as_deref().filter(|s| !s.trim().is_empty())
}

fn titles_differ(a: &Option<String>, b: &Option<String>) -> Option<bool> {
    Some(title_key(known(a)?) != title_key(known(b)?))
}

/// File minus track in ms, and whether that is outside the tolerance.
pub(crate) fn duration_diff(file: Option<f64>, track: Option<i64>) -> Option<(i64, bool)> {
    let f = (file.filter(|d| *d > 0.0)? * 1000.0).round() as i64;
    let t = track.filter(|l| *l > 0)?;
    let diff = f - t;
    Some((diff, diff.abs() as f64 > t as f64 * DURATION_TOLERANCE))
}

/// Which edition track each file is: `pairs[i]` for `files[i]`, plus the
/// number of files left unpaired only because several tracks would fit.
///
/// By disc and number when the file names a disc, else by number as the
/// position across discs. A number that repeats, is absent or does not parse
/// pairs by title and duration, only when exactly one track fits.
pub fn pair_files(files: &[DiskTrack], tracks: &[EditionTrack]) -> (Vec<Option<usize>>, usize) {
    let mut pairs: Vec<Option<usize>> = vec![None; files.len()];
    let mut taken = vec![false; tracks.len()];
    let mut keys: BTreeMap<(Option<i64>, i64), usize> = BTreeMap::new();
    for f in files {
        if let Some(n) = f.number {
            *keys.entry((f.disc, n)).or_default() += 1;
        }
    }
    let mut loose = Vec::new();
    for (i, f) in files.iter().enumerate() {
        match f.number {
            Some(n) if keys[&(f.disc, n)] == 1 => {
                let at = tracks.iter().position(|t| match f.disc {
                    Some(d) => t.disc == d && t.number == n,
                    None => t.position == n,
                });
                // Two spellings of one place (disc 1 track 5 and position
                // 5) fall through to title and duration.
                match at {
                    Some(at) if !taken[at] => {
                        taken[at] = true;
                        pairs[i] = Some(at);
                    }
                    Some(_) => loose.push(i),
                    // A number past the edition's end is an extra file.
                    None => {}
                }
            }
            _ => loose.push(i),
        }
    }
    // By file name, so the outcome does not depend on the order given.
    loose.sort_by(|a, b| files[*a].file.cmp(&files[*b].file));
    let fits = |f: &DiskTrack, t: &EditionTrack| {
        let title = titles_differ(&f.title, &t.title);
        let duration = duration_diff(f.duration_s, t.length_ms);
        (title.is_some() || duration.is_some())
            && title != Some(true)
            && duration.is_none_or(|(_, off)| !off)
    };
    let candidates: Vec<Vec<usize>> = loose
        .iter()
        .map(|&i| {
            (0..tracks.len())
                .filter(|&t| !taken[t] && fits(&files[i], &tracks[t]))
                .collect()
        })
        .collect();
    let mut ambiguous = 0;
    for (&i, found) in loose.iter().zip(&candidates) {
        // Exactly one track fits, and no other loose file fits it too.
        match found[..] {
            [t] if candidates.iter().filter(|c| c.contains(&t)).count() == 1 => {
                taken[t] = true;
                pairs[i] = Some(t);
            }
            [] => {}
            _ => ambiguous += 1,
        }
    }
    (pairs, ambiguous)
}

/// What the rules below can say before looking at the other editions.
struct First {
    comparison: Comparison,
    /// Every file pairs and the edition has more tracks.
    short: bool,
}

fn first_pass(files: &[DiskTrack], e: &Edition) -> First {
    let mut files: Vec<DiskTrack> = files.to_vec();
    files.sort_by(|a, b| a.file.cmp(&b.file));
    let (pairs, ambiguous) = pair_files(&files, &e.tracks);
    let mut paired = Vec::new();
    let mut extra = Vec::new();
    let mut by_disc: BTreeMap<i64, (usize, usize)> = BTreeMap::new();
    for t in &e.tracks {
        by_disc.entry(t.disc).or_default().0 += 1;
    }
    for (f, p) in files.iter().zip(&pairs) {
        let disc = f.disc.or_else(|| p.map(|at| e.tracks[at].disc));
        if let Some(d) = disc {
            by_disc.entry(d).or_default().1 += 1;
        }
        match p {
            Some(at) => {
                let t = &e.tracks[*at];
                let duration = duration_diff(f.duration_s, t.length_ms);
                paired.push(Pair {
                    file: f.file.clone(),
                    disc: t.disc,
                    number: t.number,
                    position: t.position,
                    title_differs: titles_differ(&f.title, &t.title),
                    duration_diff_ms: duration.map(|d| d.0),
                    duration_off: duration.is_some_and(|d| d.1),
                });
            }
            None => extra.push(f.file.clone()),
        }
    }
    paired.sort_by_key(|p| p.position);
    let used: BTreeSet<i64> = paired.iter().map(|p| p.position).collect();
    let missing: Vec<Missing> = e
        .tracks
        .iter()
        .filter(|t| !used.contains(&t.position))
        .map(|t| Missing {
            disc: t.disc,
            number: t.number,
            title: t.title.clone(),
        })
        .collect();

    let mut unknown = Vec::new();
    if e.date.is_none() {
        unknown.push(Unknown::Date);
    }
    if e.tracks.iter().any(|t| t.length_ms.is_none_or(|l| l <= 0))
        || files.iter().any(|f| f.duration_s.is_none_or(|d| d <= 0.0))
        || e.tracks.is_empty()
    {
        unknown.push(Unknown::Durations);
    }
    if e.tracks.iter().any(|t| known(&t.title).is_none())
        || files.iter().any(|f| known(&f.title).is_none())
        || e.tracks.is_empty()
    {
        unknown.push(Unknown::Titles);
    }
    if e.art.is_unknown() {
        unknown.push(Unknown::Artwork);
    }
    if e.country.is_none() {
        unknown.push(Unknown::Country);
    }
    if e.format.is_none() {
        unknown.push(Unknown::Format);
    }

    let mut reasons = Vec::new();
    let timed: Vec<&Pair> = paired
        .iter()
        .filter(|p| p.duration_diff_ms.is_some())
        .collect();
    let off = timed.iter().filter(|p| p.duration_off).count();
    let titled = paired.iter().filter(|p| p.title_differs.is_some()).count();
    let renamed = paired
        .iter()
        .filter(|p| p.title_differs == Some(true))
        .count();
    let unpaired = extra.len().saturating_sub(ambiguous);
    let mut short = false;
    let reading = if files.is_empty() {
        reasons.push(Reason::NoFiles);
        Reading::CannotTell
    } else {
        if unpaired > 0 {
            reasons.push(Reason::FilesUnpaired(unpaired));
        }
        if off * 2 > timed.len() {
            let all = |longer: bool| {
                off == timed.len()
                    && timed
                        .iter()
                        .all(|p| p.duration_diff_ms.is_some_and(|d| (d > 0) == longer))
            };
            reasons.push(if all(true) {
                Reason::AllLonger
            } else if all(false) {
                Reason::AllShorter
            } else {
                Reason::DurationsDiffer(off)
            });
        }
        if renamed * 2 > titled {
            reasons.push(Reason::TitlesDiffer(renamed));
        }
        if !reasons.is_empty() {
            Reading::DifferentEdition
        } else if ambiguous > 0 {
            reasons.push(Reason::NumbersAmbiguous(ambiguous));
            Reading::CannotTell
        } else if !e.tracklist_complete || e.tracks.is_empty() {
            reasons.push(Reason::TracklistIncomplete);
            Reading::CannotTell
        } else if missing.is_empty() {
            Reading::Complete
        } else {
            short = true;
            let last = used.iter().next_back().copied().unwrap_or(0);
            let middle = e
                .tracks
                .iter()
                .filter(|t| !used.contains(&t.position) && t.position < last)
                .count();
            let supported = titled > 0 || !timed.is_empty();
            if !supported {
                reasons.push(Reason::OnlyCount);
                Reading::CannotTell
            } else if middle > 0 {
                reasons.push(Reason::MissingFromMiddle(middle));
                Reading::IncompleteCopy
            } else {
                reasons.push(Reason::MissingFromEnd(missing.len()));
                Reading::IncompleteCopy
            }
        }
    };

    First {
        comparison: Comparison {
            release_id: e.release_id.clone(),
            reading,
            reasons,
            paired,
            missing_on_disk: missing,
            extra_on_disk: extra,
            disc_counts: by_disc
                .into_iter()
                .map(|(disc, (edition, files))| DiscCount {
                    disc,
                    edition,
                    files,
                })
                .collect(),
            unknown,
        },
        short,
    }
}

/// Whether two editions agree on every compared attribute, all of them known.
fn equal(a: &Edition, b: &Edition) -> bool {
    let art = match (&a.art, &b.art) {
        (Art::Held { bytes: x, .. }, Art::Held { bytes: y, .. }) => x == y,
        (Art::None, Art::None) => true,
        _ => false,
    };
    art && a.tracklist_complete
        && b.tracklist_complete
        && a.date.is_some()
        && a.date == b.date
        && a.tracks.len() == b.tracks.len()
        && a.tracks.iter().zip(&b.tracks).all(|(x, y)| {
            (x.disc, x.number) == (y.disc, y.number)
                && titles_differ(&x.title, &y.title) == Some(false)
                && matches!((x.length_ms, y.length_ms),
                    (Some(p), Some(q)) if (p + 500) / 1000 == (q + 500) / 1000)
        })
}

/// Compare the files with every held edition. A reading can depend on the
/// other editions held, so this takes them all.
pub fn compare(files: &[DiskTrack], editions: &[Edition]) -> Compared {
    let firsts: Vec<First> = editions.iter().map(|e| first_pass(files, e)).collect();
    // The titles of the editions that match every file exactly.
    let complete: Vec<BTreeSet<String>> = firsts
        .iter()
        .zip(editions)
        .filter(|(f, _)| f.comparison.reading == Reading::Complete)
        .map(|(_, e)| {
            e.tracks
                .iter()
                .filter_map(|t| known(&t.title).map(title_key))
                .collect()
        })
        .collect();
    let compared = firsts
        .into_iter()
        .map(|f| {
            let mut c = f.comparison;
            if f.short {
                let missing: Vec<Option<String>> = c
                    .missing_on_disk
                    .iter()
                    .map(|m| known(&m.title).map(title_key))
                    .collect();
                let elsewhere = complete.iter().any(|titles| {
                    missing
                        .iter()
                        .all(|m| m.as_ref().is_some_and(|m| !titles.contains(m)))
                });
                if elsewhere {
                    c.reading = Reading::DifferentEdition;
                    c.reasons = vec![Reason::AnotherEditionMatches];
                }
            }
            c
        })
        .collect();

    let mut sets: Vec<Vec<usize>> = Vec::new();
    for (i, e) in editions.iter().enumerate() {
        match sets.iter_mut().find(|s| equal(&editions[s[0]], e)) {
            Some(s) => s.push(i),
            None => sets.push(vec![i]),
        }
    }
    let mut indistinguishable: Vec<Vec<String>> = sets
        .into_iter()
        .filter(|s| s.len() > 1)
        .map(|s| {
            let mut ids: Vec<String> = s.iter().map(|&i| editions[i].release_id.clone()).collect();
            ids.sort();
            ids
        })
        .collect();
    indistinguishable.sort();
    Compared {
        editions: compared,
        indistinguishable,
    }
}

/// One page of an editions browse.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EditionPage {
    /// Every release of the page, in response order, partial ones included.
    /// The group's fields, art and hint mark are the caller's to fill.
    pub editions: Vec<Edition>,
    /// `release-count`: how many the group has.
    pub release_count: Option<usize>,
    pub listed: usize,
}

fn text(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn array(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn credit(v: Option<&Value>) -> Option<String> {
    let mut out = String::new();
    for entry in array(v) {
        if let Some(name) = text(entry.get("name"))
            .or_else(|| text(entry.get("artist").and_then(|a| a.get("name"))))
        {
            out.push_str(&name);
            if let Some(j) = entry.get("joinphrase").and_then(Value::as_str) {
                out.push_str(j);
            }
        }
    }
    let out = out.trim().to_owned();
    (!out.is_empty()).then_some(out)
}

fn distinct(values: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in values {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

fn edition_of(r: &Value) -> Option<Edition> {
    let release_id = text(r.get("id"))?;
    let media = array(r.get("media"));
    let mut tracks = Vec::new();
    let mut complete = !media.is_empty();
    let mut position = 0;
    for (m, medium) in media.iter().enumerate() {
        let listed = array(medium.get("tracks"));
        let count = medium.get("track-count").and_then(Value::as_u64);
        if listed.is_empty() || count.is_some_and(|c| c > listed.len() as u64) {
            complete = false;
        }
        for (i, t) in listed.iter().enumerate() {
            position += 1;
            let rec = t.get("recording");
            let title = text(t.get("title")).or_else(|| text(rec.and_then(|r| r.get("title"))));
            complete &= title.is_some();
            let length = |v: Option<&Value>| v.and_then(Value::as_i64).filter(|l| *l > 0);
            tracks.push(EditionTrack {
                disc: m as i64 + 1,
                number: t
                    .get("position")
                    .and_then(Value::as_i64)
                    .unwrap_or(i as i64 + 1),
                position,
                title,
                length_ms: length(t.get("length"))
                    .or_else(|| length(rec.and_then(|r| r.get("length")))),
                artist: credit(rec.and_then(|r| r.get("artist-credit"))),
            });
        }
    }
    let labels = array(r.get("label-info"));
    let formats = distinct(media.iter().filter_map(|m| text(m.get("format"))));
    Some(Edition {
        release_id,
        title: text(r.get("title")),
        artist: credit(r.get("artist-credit")),
        date: text(r.get("date")),
        country: text(r.get("country")),
        format: (!formats.is_empty()).then(|| formats.join(" + ")),
        labels: distinct(
            labels
                .iter()
                .filter_map(|l| text(l.get("label").and_then(|l| l.get("name")))),
        ),
        catalog_numbers: distinct(labels.iter().filter_map(|l| text(l.get("catalog-number")))),
        barcode: text(r.get("barcode")),
        tracks,
        tracklist_complete: complete,
        art: Art::Unknown { reason: None },
        ..Edition::default()
    })
}

/// Parse an editions browse page. `Err` when the body is not a JSON object
/// with a release list.
pub fn parse_editions_page(body: &[u8]) -> Result<EditionPage, NetError> {
    let doc: Value = serde_json::from_slice(body).map_err(|e| NetError::Parse(e.to_string()))?;
    let Some(releases) = doc.get("releases").and_then(Value::as_array) else {
        return Err(NetError::Parse("no release list in the answer".into()));
    };
    Ok(EditionPage {
        editions: releases.iter().filter_map(edition_of).collect(),
        release_count: doc
            .get("release-count")
            .and_then(Value::as_u64)
            .map(|n| n as usize),
        listed: releases.len(),
    })
}
