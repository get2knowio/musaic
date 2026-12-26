//! Whether exactly one release fits the files of an album (spec 020): stricter
//! than [`crate::compare`], because the answer is written without anyone
//! looking. Pure; every value compared comes from the files or the release.
//!
//! A release is ruled out by a known fact, fits when everything compared is
//! known and agrees, and otherwise cannot be told. A missing fact never counts
//! as agreement, and it does not undo a known difference.

use std::collections::{BTreeMap, BTreeSet};

use unicode_normalization::UnicodeNormalization;

use crate::compare::{DiskTrack, Edition, duration_diff};
use crate::similarity::norm_title;

/// An album as its files describe it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FitAlbum {
    /// The artist and album title every file agrees on.
    pub artist: String,
    pub title: String,
    pub files: Vec<DiskTrack>,
    /// How many of `files` could not be read.
    pub unreadable: usize,
}

/// How one release stands to the files, with a code saying why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Fits,
    RuledOut(&'static str),
    CannotTell(&'static str),
}

/// The answer over every release read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The one release, by id, that fits; every other is ruled out.
    Unique(String),
    NotUnique,
    /// Some release cannot be told, and fewer than two fit.
    Incomplete,
    NoFit,
}

/// Without the spelling that does not count: compatibility forms, case and
/// runs of white space.
fn folded(t: &str) -> String {
    let n: String = t.to_lowercase().nfkd().collect();
    n.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether two names are the same. Where the usual normalisation would drop a
/// letter or digit (any script but Latin), or leave nothing, the folded text
/// is compared, so two different names never become one.
pub fn agrees(a: &str, b: &str) -> bool {
    let (fa, fb) = (folded(a), folded(b));
    let loses = |t: &str| {
        t.chars()
            .any(|c| c.is_alphanumeric() && !c.is_ascii_alphanumeric())
    };
    let (na, nb) = (norm_title(a), norm_title(b));
    if loses(&fa) || loses(&fb) || na.is_empty() || nb.is_empty() {
        fa == fb
    } else {
        na == nb
    }
}

fn known(t: &Option<String>) -> Option<&str> {
    t.as_deref().filter(|s| !s.trim().is_empty())
}

/// How many tracks each disc holds.
fn per_disc(discs: impl Iterator<Item = i64>) -> BTreeMap<i64, usize> {
    let mut out = BTreeMap::new();
    for d in discs {
        *out.entry(d).or_default() += 1;
    }
    out
}

/// How `release` stands to `album`.
pub fn fit(album: &FitAlbum, release: &Edition) -> Fit {
    // Known differences first: they rule a release out whatever else is not
    // known.
    let artist = known(&release.artist);
    if artist.is_some_and(|a| !agrees(&album.artist, a)) {
        return Fit::RuledOut("artist");
    }
    let title = known(&release.title);
    if title.is_some_and(|t| !agrees(&album.title, t)) {
        return Fit::RuledOut("album_title");
    }
    let (files, tracks) = (album.files.len(), release.tracks.len());
    if tracks > files || (release.tracklist_complete && tracks != files) {
        return Fit::RuledOut("track_count");
    }
    // A file that names no disc is on the only one there is, if there is only
    // one.
    let multi = release.tracks.iter().any(|t| t.disc > 1);
    let disc_of = |f: &DiskTrack| f.disc.or((!multi).then_some(1));
    let discs: Option<Vec<i64>> = album.files.iter().map(disc_of).collect();
    if let Some(discs) = &discs
        && release.tracklist_complete
        && per_disc(discs.iter().copied()) != per_disc(release.tracks.iter().map(|t| t.disc))
    {
        return Fit::RuledOut("track_count");
    }

    // Files and tracks in order of (disc, number), when the numbers allow it.
    let mut ours: Vec<((i64, i64), &DiskTrack)> = album
        .files
        .iter()
        .filter_map(|f| Some(((disc_of(f)?, f.number?), f)))
        .collect();
    ours.sort_by_key(|(k, _)| *k);
    let mut theirs: Vec<_> = release
        .tracks
        .iter()
        .map(|t| ((t.disc, t.number), t))
        .collect();
    theirs.sort_by_key(|(k, _)| *k);
    let unique = |keys: Vec<(i64, i64)>| keys.iter().collect::<BTreeSet<_>>().len() == keys.len();
    let numbered = ours.len() == files
        && unique(ours.iter().map(|(k, _)| *k).collect())
        && unique(theirs.iter().map(|(k, _)| *k).collect())
        && ours
            .iter()
            .map(|(k, _)| k)
            .eq(theirs.iter().map(|(k, _)| k));

    let mut untold = None;
    if numbered {
        for ((_, file), (_, track)) in ours.iter().zip(&theirs) {
            match (known(&file.title), known(&track.title)) {
                (Some(a), Some(b)) if !agrees(a, b) => return Fit::RuledOut("track_title"),
                (Some(_), Some(_)) => {}
                _ => untold = untold.or(Some("track_title")),
            }
            match duration_diff(file.duration_s, track.length_ms) {
                Some((_, true)) => return Fit::RuledOut("duration"),
                Some(_) => {}
                None => untold = untold.or(Some("duration")),
            }
        }
    }

    let why = if album.unreadable > 0 {
        Some("unreadable_file")
    } else if artist.is_none() {
        Some("artist")
    } else if title.is_none() {
        Some("album_title")
    } else if !release.tracklist_complete || tracks == 0 {
        Some("tracklist")
    } else if discs.is_none() {
        Some("disc")
    } else if !numbered {
        Some("numbers")
    } else {
        untold
    };
    why.map_or(Fit::Fits, Fit::CannotTell)
}

/// The verdict over `releases`; a release listed twice counts once.
pub fn judge(album: &FitAlbum, releases: &[Edition]) -> Verdict {
    let mut seen = BTreeSet::new();
    let mut fits = Vec::new();
    let mut untold = false;
    for release in releases {
        if !seen.insert(release.release_id.as_str()) {
            continue;
        }
        match fit(album, release) {
            Fit::Fits => fits.push(release.release_id.clone()),
            Fit::CannotTell(_) => untold = true,
            Fit::RuledOut(_) => {}
        }
    }
    match (fits.len(), untold) {
        (2.., _) => Verdict::NotUnique,
        (_, true) => Verdict::Incomplete,
        (1, false) => Verdict::Unique(fits.remove(0)),
        (0, false) => Verdict::NoFit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::EditionTrack;

    const TRACKS: [(&str, u32); 3] = [("Low Water", 30), ("Slack", 41), ("Flood", 52)];

    fn album() -> FitAlbum {
        FitAlbum {
            artist: "Harbour Lights Trio".into(),
            title: "Tides".into(),
            files: TRACKS
                .iter()
                .enumerate()
                .map(|(i, (title, seconds))| DiskTrack {
                    file: format!("{:02}.flac", i + 1),
                    disc: None,
                    number: Some(i as i64 + 1),
                    title: Some((*title).into()),
                    duration_s: Some(f64::from(*seconds)),
                })
                .collect(),
            unreadable: 0,
        }
    }

    fn release(id: &str) -> Edition {
        Edition {
            release_id: id.into(),
            artist: Some("Harbour Lights Trio".into()),
            title: Some("Tides".into()),
            tracks: TRACKS
                .iter()
                .enumerate()
                .map(|(i, (title, seconds))| EditionTrack {
                    disc: 1,
                    number: i as i64 + 1,
                    position: i as i64 + 1,
                    title: Some((*title).into()),
                    length_ms: Some(i64::from(*seconds) * 1000),
                    artist: None,
                })
                .collect(),
            tracklist_complete: true,
            ..Edition::default()
        }
    }

    /// `release` over two discs: the first `first` tracks, then the rest.
    fn two_discs(first: usize) -> Edition {
        let mut r = release("two");
        for (i, t) in r.tracks.iter_mut().enumerate() {
            if i >= first {
                t.disc = 2;
                t.number = (i - first) as i64 + 1;
            } else {
                t.number = i as i64 + 1;
            }
        }
        r
    }

    fn check(a: impl FnOnce(&mut FitAlbum), r: impl FnOnce(&mut Edition)) -> Fit {
        let (mut album, mut rel) = (album(), release("r"));
        a(&mut album);
        r(&mut rel);
        fit(&album, &rel)
    }

    #[test]
    fn the_same_tracklist_in_order_fits() {
        assert_eq!(check(|_| (), |_| ()), Fit::Fits);
        // Case, punctuation, spacing and the order of the files do not count.
        let spelled = check(
            |a| {
                a.files.reverse();
                a.artist = "HARBOUR  lights trio".into();
                a.files[0].title = Some("flood!".into());
            },
            |_| (),
        );
        assert_eq!(spelled, Fit::Fits);
    }

    #[test]
    fn another_artist_is_ruled_out() {
        let got = check(|_| (), |r| r.artist = Some("Harbour Lights".into()));
        assert_eq!(got, Fit::RuledOut("artist"));
    }

    #[test]
    fn another_title_is_ruled_out() {
        let got = check(|_| (), |r| r.title = Some("Tides (Live)".into()));
        assert_eq!(got, Fit::RuledOut("album_title"));
    }

    #[test]
    fn a_track_more_or_less_is_ruled_out() {
        let fewer = check(|_| (), |r| r.tracks.truncate(2));
        assert_eq!(fewer, Fit::RuledOut("track_count"));
        let more = check(|a| drop(a.files.pop()), |_| ());
        assert_eq!(more, Fit::RuledOut("track_count"));
    }

    #[test]
    fn counts_are_compared_disc_by_disc() {
        let discs = |a: &mut FitAlbum| {
            for (i, f) in a.files.iter_mut().enumerate() {
                (f.disc, f.number) = if i < 2 {
                    (Some(1), Some(i as i64 + 1))
                } else {
                    (Some(2), Some(1))
                };
            }
        };
        let mut a = album();
        discs(&mut a);
        assert_eq!(fit(&a, &two_discs(2)), Fit::Fits);
        assert_eq!(fit(&a, &two_discs(1)), Fit::RuledOut("track_count"));
        assert_eq!(fit(&a, &release("one")), Fit::RuledOut("track_count"));
    }

    #[test]
    fn swapped_tracks_are_ruled_out() {
        let got = check(
            |a| {
                a.files[0].number = Some(2);
                a.files[1].number = Some(1);
            },
            |_| (),
        );
        assert_eq!(got, Fit::RuledOut("track_title"));
    }

    #[test]
    fn a_duration_beyond_the_tolerance_is_ruled_out() {
        let within = check(|a| a.files[2].duration_s = Some(53.5), |_| ());
        assert_eq!(within, Fit::Fits);
        let off = check(|a| a.files[2].duration_s = Some(54.0), |_| ());
        assert_eq!(off, Fit::RuledOut("duration"));
    }

    #[test]
    fn an_unknown_duration_cannot_be_told() {
        let file = check(|a| a.files[1].duration_s = None, |_| ());
        assert_eq!(file, Fit::CannotTell("duration"));
        let track = check(|_| (), |r| r.tracks[1].length_ms = None);
        assert_eq!(track, Fit::CannotTell("duration"));
    }

    #[test]
    fn a_repeated_or_missing_number_cannot_be_told() {
        for number in [Some(1), None, Some(9)] {
            let got = check(|a| a.files[1].number = number, |_| ());
            assert_eq!(got, Fit::CannotTell("numbers"), "{number:?}");
        }
    }

    #[test]
    fn a_missing_disc_on_a_multi_disc_release_cannot_be_told() {
        assert_eq!(fit(&album(), &two_discs(2)), Fit::CannotTell("disc"));
    }

    #[test]
    fn an_unreadable_file_cannot_be_told() {
        let got = check(
            |a| {
                a.files[1] = DiskTrack {
                    file: "02.flac".into(),
                    ..DiskTrack::default()
                };
                a.unreadable = 1;
            },
            |_| (),
        );
        assert_eq!(got, Fit::CannotTell("unreadable_file"));
    }

    #[test]
    fn titles_that_differ_only_in_letters_outside_latin_differ() {
        let pair = |file: &str, track: &str| {
            check(
                |a| a.files[0].title = Some(file.into()),
                |r| r.tracks[0].title = Some(track.into()),
            )
        };
        assert_eq!(pair("夜 1", "朝 1"), Fit::RuledOut("track_title"));
        assert_eq!(pair("夜  1", "夜 1"), Fit::Fits);
        assert_eq!(pair("Ночь", "НОЧЬ"), Fit::Fits);
        assert_eq!(pair("!!!", "???"), Fit::RuledOut("track_title"));
        let titled = check(
            |a| a.title = "Приливы 2".into(),
            |r| r.title = Some("Отливы 2".into()),
        );
        assert_eq!(titled, Fit::RuledOut("album_title"));
    }

    #[test]
    fn known_facts_rule_out_before_an_unknown_counts() {
        let got = check(
            |a| {
                a.files[0].duration_s = None;
                a.files[1].number = None;
            },
            |r| r.title = Some("Other".into()),
        );
        assert_eq!(got, Fit::RuledOut("album_title"));
        let count = check(
            |a| a.unreadable = 1,
            |r| {
                r.tracklist_complete = false;
                r.tracks.push(r.tracks[0].clone());
            },
        );
        assert_eq!(count, Fit::RuledOut("track_count"));
        // A short list that says it is incomplete says nothing of the count.
        let short = check(
            |_| (),
            |r| {
                r.tracklist_complete = false;
                r.tracks.truncate(2);
            },
        );
        assert_eq!(short, Fit::CannotTell("tracklist"));
    }

    fn other(id: &str) -> Edition {
        let mut r = release(id);
        r.tracks.truncate(2);
        r
    }

    fn undecidable(id: &str) -> Edition {
        let mut r = release(id);
        r.tracks[0].length_ms = None;
        r
    }

    #[test]
    fn one_fit_and_the_rest_ruled_out_is_unique() {
        let got = judge(&album(), &[other("a"), release("b"), other("c")]);
        assert_eq!(got, Verdict::Unique("b".into()));
    }

    #[test]
    fn two_fits_are_not_unique() {
        let got = judge(&album(), &[release("a"), release("b")]);
        assert_eq!(got, Verdict::NotUnique);
        let got = judge(&album(), &[release("a"), undecidable("c"), release("b")]);
        assert_eq!(got, Verdict::NotUnique);
    }

    #[test]
    fn one_fit_beside_an_undecidable_release_is_incomplete() {
        let got = judge(&album(), &[release("a"), undecidable("b")]);
        assert_eq!(got, Verdict::Incomplete);
        let got = judge(&album(), &[other("a"), undecidable("b")]);
        assert_eq!(got, Verdict::Incomplete);
    }

    #[test]
    fn none_fits() {
        assert_eq!(judge(&album(), &[other("a"), other("b")]), Verdict::NoFit);
        assert_eq!(judge(&album(), &[]), Verdict::NoFit);
    }

    #[test]
    fn one_release_through_two_groups_is_one_release() {
        let mut again = release("a");
        again.group_id = "another".into();
        let got = judge(&album(), &[release("a"), again]);
        assert_eq!(got, Verdict::Unique("a".into()));
    }
}
