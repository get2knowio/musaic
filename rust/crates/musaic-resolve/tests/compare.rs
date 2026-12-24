//! Edition comparison (spec 013): how the files on disk compare with every
//! held edition, and the parser of an editions browse page. All names and ids
//! are invented.

use std::sync::Arc;

use musaic_resolve::compare::{
    Art, DiskTrack, Edition, EditionTrack, Reading, Reason, Unknown, compare, parse_editions_page,
};
use musaic_resolve::find_release::parse_listing;
use serde_json::json;

const TITLES: [&str; 10] = [
    "Headlights",
    "Ring Road",
    "Sodium Lamps",
    "Overpass",
    "Service Station",
    "Wet Asphalt",
    "Last Exit",
    "Daybreak",
    "Slip Lane",
    "Tail Lights",
];
const SECONDS: [i64; 10] = [31, 42, 53, 64, 45, 56, 37, 48, 29, 40];

fn disk(n: usize) -> Vec<DiskTrack> {
    (0..n)
        .map(|i| DiskTrack {
            file: format!("{:02} - {}.flac", i + 1, TITLES[i]),
            disc: None,
            number: Some(i as i64 + 1),
            title: Some(TITLES[i].to_string()),
            duration_s: Some(SECONDS[i] as f64),
        })
        .collect()
}

fn track(disc: i64, number: i64, position: i64, i: usize) -> EditionTrack {
    EditionTrack {
        disc,
        number,
        position,
        title: Some(TITLES[i].to_string()),
        length_ms: Some(SECONDS[i] * 1000),
        artist: None,
    }
}

fn edition(id: &str, n: usize) -> Edition {
    Edition {
        release_id: id.to_string(),
        group_id: "group".into(),
        date: Some("2001-05-04".into()),
        tracks: (0..n)
            .map(|i| track(1, i as i64 + 1, i as i64 + 1, i))
            .collect(),
        tracklist_complete: true,
        art: Art::None,
        ..Edition::default()
    }
}

fn codes(reasons: &[Reason]) -> Vec<&'static str> {
    reasons.iter().map(Reason::code).collect()
}

#[test]
fn night_drive_original_is_complete_and_the_reissue_is_another_edition() {
    let out = compare(&disk(8), &[edition("original", 8), edition("reissue", 10)]);
    let [original, reissue] = &out.editions[..] else {
        panic!("one comparison per edition")
    };
    assert_eq!(original.reading, Reading::Complete);
    assert!(original.missing_on_disk.is_empty());
    assert_eq!(reissue.reading, Reading::DifferentEdition);
    assert_eq!(codes(&reissue.reasons), ["another_edition_matches"]);
    let missing: Vec<_> = reissue
        .missing_on_disk
        .iter()
        .map(|t| t.title.clone().unwrap())
        .collect();
    assert_eq!(missing, ["Slip Lane", "Tail Lights"]);
    assert_eq!(reissue.paired.len(), 8);
}

#[test]
fn with_only_the_reissue_held_the_disk_is_never_complete() {
    let out = compare(&disk(8), &[edition("reissue", 10)]);
    let c = &out.editions[0];
    assert!(matches!(
        c.reading,
        Reading::IncompleteCopy | Reading::CannotTell
    ));
    assert_eq!(c.reading, Reading::IncompleteCopy);
    assert_eq!(codes(&c.reasons), ["missing_from_end"]);
}

#[test]
fn a_track_missing_from_the_middle_is_an_incomplete_copy() {
    let mut files = disk(8);
    files.remove(3);
    let out = compare(&files, &[edition("original", 8)]);
    let c = &out.editions[0];
    assert_eq!(c.reading, Reading::IncompleteCopy);
    assert_eq!(codes(&c.reasons), ["missing_from_middle"]);
    assert_eq!(c.missing_on_disk[0].number, 4);
}

#[test]
fn slightly_longer_tracks_stay_the_same_tracks() {
    let mut files = disk(8);
    for f in &mut files {
        f.duration_s = f.duration_s.map(|d| d * 1.01);
    }
    let c = &compare(&files, &[edition("original", 8)]).editions[0];
    assert_eq!(c.reading, Reading::Complete);
    assert_eq!(c.paired.len(), 8);
    assert!(c.paired.iter().all(|p| p.duration_diff_ms.unwrap() > 0));

    for f in &mut files {
        f.duration_s = f.duration_s.map(|d| d * 1.05);
    }
    let c = &compare(&files, &[edition("original", 8)]).editions[0];
    assert_eq!(c.reading, Reading::DifferentEdition);
    assert_eq!(c.paired.len(), 8, "the pairs stay pairs");
    assert_eq!(codes(&c.reasons), ["all_longer"]);
}

#[test]
fn most_durations_off_is_another_edition() {
    let mut files = disk(8);
    for (i, f) in files.iter_mut().enumerate().take(5) {
        let factor = if i % 2 == 0 { 1.2 } else { 0.8 };
        f.duration_s = f.duration_s.map(|d| d * factor);
    }
    let c = &compare(&files, &[edition("original", 8)]).editions[0];
    assert_eq!(c.reading, Reading::DifferentEdition);
    assert_eq!(codes(&c.reasons), ["durations_differ"]);
}

#[test]
fn most_titles_different_is_another_edition() {
    let mut files = disk(8);
    for f in files.iter_mut().take(5) {
        f.title = Some(format!("Other {}", f.number.unwrap()));
    }
    let c = &compare(&files, &[edition("original", 8)]).editions[0];
    assert_eq!(c.reading, Reading::DifferentEdition);
    assert_eq!(codes(&c.reasons), ["titles_differ"]);
}

#[test]
fn unknown_attributes_are_neither_agreement_nor_difference() {
    let mut e = edition("original", 8);
    e.date = None;
    e.art = Art::Unknown { reason: None };
    for t in &mut e.tracks {
        t.title = None;
        t.length_ms = None;
    }
    // A listing without titles is partial, but not for this test.
    let c = &compare(&disk(8), &[e]).editions[0];
    assert_eq!(c.reading, Reading::Complete);
    for u in [
        Unknown::Date,
        Unknown::Durations,
        Unknown::Titles,
        Unknown::Artwork,
    ] {
        assert!(c.unknown.contains(&u), "{u:?}");
    }
    assert!(
        c.paired
            .iter()
            .all(|p| p.title_differs.is_none() && p.duration_diff_ms.is_none())
    );
}

#[test]
fn an_incomplete_tracklist_cannot_be_told() {
    let mut e = edition("partial", 8);
    e.tracklist_complete = false;
    let c = &compare(&disk(8), &[e]).editions[0];
    assert_eq!(c.reading, Reading::CannotTell);
    assert_eq!(codes(&c.reasons), ["tracklist_incomplete"]);
}

#[test]
fn extra_files_are_listed_and_make_it_another_edition() {
    let c = &compare(&disk(10), &[edition("original", 8)]).editions[0];
    assert_eq!(c.reading, Reading::DifferentEdition);
    assert_eq!(
        c.extra_on_disk,
        ["09 - Slip Lane.flac", "10 - Tail Lights.flac"]
    );
    assert!(c.missing_on_disk.is_empty());
}

#[test]
fn two_discs_against_one_folder() {
    let mut e = edition("double", 8);
    e.tracks = (0..8)
        .map(|i| {
            let disc = 1 + (i / 4) as i64;
            track(disc, (i % 4) as i64 + 1, i as i64 + 1, i)
        })
        .collect();
    // Without disc numbers the files pair by linear position.
    let c = &compare(&disk(8), std::slice::from_ref(&e)).editions[0];
    assert_eq!(c.reading, Reading::Complete);
    let counts: Vec<_> = c
        .disc_counts
        .iter()
        .map(|d| (d.disc, d.edition, d.files))
        .collect();
    assert_eq!(counts, [(1, 4, 4), (2, 4, 4)]);
    // With them, by disc and number.
    let mut files = disk(8);
    for (i, f) in files.iter_mut().enumerate() {
        f.disc = Some(1 + (i / 4) as i64);
        f.number = Some((i % 4) as i64 + 1);
    }
    let c = &compare(&files, &[e]).editions[0];
    assert_eq!(c.reading, Reading::Complete);
    assert_eq!((c.paired[4].disc, c.paired[4].number), (2, 1));
    assert_eq!(c.paired[4].title_differs, Some(false));
}

#[test]
fn repeated_absent_and_unparsable_numbers_pair_only_when_one_track_fits() {
    let mut files = disk(8);
    files[0].number = None;
    files[1].number = Some(3); // repeats the third file's number
    let c = &compare(&files, &[edition("original", 8)]).editions[0];
    assert_eq!(c.reading, Reading::Complete);
    assert_eq!(c.paired.len(), 8);
    assert_eq!(c.paired[1].number, 2);

    // Nothing tells the two apart: they stay unpaired, and it cannot be told.
    let mut e = edition("original", 8);
    e.tracks[1].title = e.tracks[0].title.clone();
    e.tracks[1].length_ms = e.tracks[0].length_ms;
    let mut files = disk(8);
    files[0].number = None;
    files[1].number = None;
    files[1].title = files[0].title.clone();
    files[1].duration_s = files[0].duration_s;
    let c = &compare(&files, &[e]).editions[0];
    assert_eq!(c.paired.len(), 6);
    assert_eq!(c.reading, Reading::CannotTell);
    assert_eq!(codes(&c.reasons), ["numbers_ambiguous"]);
}

#[test]
fn equal_editions_are_indistinguishable_and_unknown_never_makes_them_equal() {
    let out = compare(
        &disk(8),
        &[edition("a", 8), edition("b", 8), edition("c", 10)],
    );
    assert_eq!(out.indistinguishable, [vec!["a".to_string(), "b".into()]]);

    let mut b = edition("b", 8);
    b.date = None;
    let mut a = edition("a", 8);
    a.date = None;
    let out = compare(&disk(8), &[a, b]);
    assert!(out.indistinguishable.is_empty());

    let held = |bytes: &[u8]| Art::Held {
        bytes: Arc::from(bytes),
        mime: "image/jpeg".into(),
    };
    let mut a = edition("a", 8);
    a.art = held(b"one");
    let mut b = edition("b", 8);
    b.art = held(b"two");
    assert!(compare(&disk(8), &[a, b]).indistinguishable.is_empty());
}

#[test]
fn no_files_cannot_be_told() {
    let c = &compare(&[], &[edition("original", 8)]).editions[0];
    assert_eq!(c.reading, Reading::CannotTell);
    assert_eq!(codes(&c.reasons), ["no_files"]);
}

#[test]
fn the_result_does_not_depend_on_order() {
    let files = disk(8);
    let mut reversed = files.clone();
    reversed.reverse();
    let editions = [edition("original", 8), edition("reissue", 10)];
    let swapped = [editions[1].clone(), editions[0].clone()];
    let a = compare(&files, &editions);
    let b = compare(&reversed, &swapped);
    assert_eq!(a.editions[0], b.editions[1]);
    assert_eq!(a.editions[1], b.editions[0]);
    assert_eq!(a.indistinguishable, b.indistinguishable);
}

fn page() -> Vec<u8> {
    let tracks = |titles: &[&str]| {
        titles
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({"position": i + 1, "number": format!("{}", i + 1), "title": t,
                "length": 60_000, "recording": {"id": format!("rec-{i}"), "length": 60_000}})
            })
            .collect::<Vec<_>>()
    };
    serde_json::to_vec(&json!({
        "release-count": 4,
        "releases": [
            {"id": "full", "title": "Night Drive", "date": "2001", "country": "GB",
             "barcode": "0000000000017",
             "label-info": [{"catalog-number": "INV-001", "label": {"name": "Invented Records"}}],
             "artist-credit": [{"name": "The Invented", "artist": {"sort-name": "Invented, The"}}],
             "media": [{"format": "CD", "tracks": tracks(&["Headlights", "Ring Road"])}]},
            {"id": "no-tracks", "media": [{"format": "CD", "tracks": tracks(&["Headlights"])},
                                          {"format": "DVD", "track-count": 3}]},
            {"id": "blank", "media": [{"tracks": tracks(&["Headlights", "  "])}]}
        ]
    }))
    .unwrap()
}

#[test]
fn an_editions_page_keeps_partial_listings_and_reads_their_details() {
    let p = parse_editions_page(&page()).unwrap();
    assert_eq!((p.listed, p.release_count), (3, Some(4)));
    let [full, no_tracks, blank] = &p.editions[..] else {
        panic!("every release is kept")
    };
    assert!(full.tracklist_complete);
    assert_eq!(full.date.as_deref(), Some("2001"));
    assert_eq!(full.country.as_deref(), Some("GB"));
    assert_eq!(full.format.as_deref(), Some("CD"));
    assert_eq!(full.catalog_numbers, ["INV-001"]);
    assert_eq!(full.labels, ["Invented Records"]);
    assert_eq!(full.barcode.as_deref(), Some("0000000000017"));
    assert_eq!(full.artist.as_deref(), Some("The Invented"));
    assert_eq!(full.tracks[1].position, 2);
    assert!(!no_tracks.tracklist_complete);
    assert_eq!(no_tracks.format.as_deref(), Some("CD + DVD"));
    assert_eq!(no_tracks.date, None);
    assert_eq!(no_tracks.country, None);
    assert!(no_tracks.catalog_numbers.is_empty());
    assert!(!blank.tracklist_complete);
    assert_eq!(blank.tracks[1].title, None);
}

#[test]
fn a_damaged_page_is_an_error_and_tier_one_reads_the_same_body_as_before() {
    assert!(parse_editions_page(b"<html>").is_err());
    assert!(parse_editions_page(b"[]").is_err());
    let usable: Vec<_> = parse_listing(&page())
        .unwrap()
        .usable
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(usable, ["full"]);
}
