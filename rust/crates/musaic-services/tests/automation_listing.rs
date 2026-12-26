//! The rule's own listing of releases (spec 020): which groups it reads, that
//! it says when it did not read them all, and that it asks for nothing else.
//! Synthetic answers; no database and no artwork.

#[path = "common/editions.rs"]
mod fixture;

use std::collections::BTreeSet;

use fixture::*;
use musaic_net::{MusicBrainzClient, ReplayTransport, Request, Response};
use musaic_services::automation_listing::{Listing, ListingRequest, LookupFailed, list};
use serde_json::{Value, json};

type Mb = MusicBrainzClient<ReplayTransport>;

const ARTIST: &str = "The Invented";
const TITLE: &str = "Night Drive";

fn group_id(n: u32) -> String {
    format!("cccccccc-0000-4000-8000-{n:012}")
}

fn group(n: u32, artist: &str, title: &str) -> Value {
    json!({
        "id": group_id(n),
        "title": title,
        "score": 100 - n,
        "artist-credit": [{"name": artist}],
    })
}

fn same(n: u32) -> Value {
    group(n, ARTIST, TITLE)
}

fn release_id(n: u32) -> String {
    format!("dddddddd-0000-4000-8000-{n:012}")
}

fn releases(range: std::ops::Range<u32>) -> Vec<Value> {
    range
        .map(|n| {
            json!({
                "id": release_id(n),
                "title": TITLE,
                "artist-credit": [{"name": ARTIST}],
                "media": [{"format": "CD", "track-count": 1,
                           "tracks": [{"position": 1, "title": "One", "length": 1000}]}],
            })
        })
        .collect()
}

fn page(count: usize, range: std::ops::Range<u32>) -> Response {
    json_response(&json!({"release-count": count, "releases": releases(range)}))
}

/// A catalog that answers the search with `groups`, of `count` in all.
fn catalog(count: usize, groups: &[Value]) -> Stub {
    let stub = Stub::default();
    stub.answer(
        &Mb::listing_search_request(ARTIST, TITLE),
        json_response(&json!({"count": count, "release-groups": groups})),
    );
    stub
}

fn editions(stub: &Stub, group: u32, offset: usize, answer: Response) {
    let request: Request = Mb::editions_request(&group_id(group), offset);
    stub.answer(&request, answer);
}

fn run(stub: &Stub, observed: Option<u32>, blocked: &[u32]) -> Result<Listing, LookupFailed> {
    let observed = observed.map(group_id);
    let blocked: BTreeSet<String> = blocked.iter().map(|n| group_id(*n)).collect();
    list(
        stub,
        &ListingRequest {
            artist: ARTIST,
            title: TITLE,
            observed_group: observed.as_deref(),
            blocked: &blocked,
        },
    )
}

fn ids(listing: &Listing) -> Vec<String> {
    listing
        .releases
        .iter()
        .map(|r| r.release_id.clone())
        .collect()
}

fn all(range: std::ops::Range<u32>) -> Vec<String> {
    range.map(release_id).collect()
}

#[test]
fn the_stored_group_and_every_agreeing_group_are_read_whole() {
    let groups = [
        same(1),
        group(2, ARTIST, "Night Drive Remixed"),
        group(3, "Another", TITLE),
        same(4),
    ];
    let stub = catalog(4, &groups);
    // The stored group, whose title does not agree, in two pages.
    editions(&stub, 9, 0, page(3, 0..2));
    editions(&stub, 9, 2, page(3, 2..3));
    editions(&stub, 1, 0, page(1, 3..4));
    editions(&stub, 4, 0, page(1, 4..5));
    let got = run(&stub, Some(9), &[]).unwrap();
    assert_eq!(ids(&got), all(0..5));
    assert!(!got.cut_short);
    assert_eq!(got.releases[3].group_id, group_id(1));
    assert_eq!(stub.count("release-group="), 4);
}

#[test]
fn a_release_in_a_second_group_is_seen_although_a_group_is_stored() {
    let stub = catalog(2, &[same(1), same(2)]);
    editions(&stub, 1, 0, page(1, 0..1));
    editions(&stub, 2, 0, page(1, 1..2));
    let got = run(&stub, Some(1), &[]).unwrap();
    assert_eq!(ids(&got), all(0..2));
    assert!(!got.cut_short);
    // A rejected group is left out.
    let got = run(&stub, Some(1), &[2]).unwrap();
    assert_eq!(ids(&got), all(0..1));
}

#[test]
fn more_agreeing_groups_than_listed_is_cut_short() {
    let stub = catalog(3, &[same(1), same(2)]);
    editions(&stub, 1, 0, page(1, 0..1));
    editions(&stub, 2, 0, page(1, 1..2));
    assert!(run(&stub, None, &[]).unwrap().cut_short);
    // Hits are not listed in the order in which they agree: one that does not
    // agree says nothing of those that were not listed.
    let stub = catalog(3, &[same(1), group(2, ARTIST, "Other")]);
    editions(&stub, 1, 0, page(1, 0..1));
    assert!(run(&stub, None, &[]).unwrap().cut_short);
    // A search that does not say how many it has cannot be trusted to end.
    let stub = Stub::default();
    stub.answer(
        &Mb::listing_search_request(ARTIST, TITLE),
        json_response(&json!({"release-groups": [same(1)]})),
    );
    editions(&stub, 1, 0, page(1, 0..1));
    assert!(run(&stub, None, &[]).unwrap().cut_short);
}

#[test]
fn a_hit_that_cannot_be_read_is_cut_short() {
    let mut unnamed = same(2);
    unnamed.as_object_mut().unwrap().remove("artist-credit");
    let mut unidentified = same(2);
    unidentified["id"] = json!("not-an-id");
    for unread in [unnamed, unidentified] {
        let stub = catalog(2, &[same(1), unread]);
        editions(&stub, 1, 0, page(1, 0..1));
        assert!(run(&stub, None, &[]).unwrap().cut_short);
    }
    // One known to be another album is not needed, whatever else it lacks.
    let mut other = group(2, ARTIST, "Other");
    other.as_object_mut().unwrap().remove("artist-credit");
    let stub = catalog(2, &[same(1), other]);
    editions(&stub, 1, 0, page(1, 0..1));
    assert!(!run(&stub, None, &[]).unwrap().cut_short);
}

#[test]
fn an_agreeing_group_beyond_the_fifth_is_read() {
    let mut groups = vec![same(1)];
    groups.extend((2..6).map(|n| group(n, ARTIST, "Night Drive Remixed")));
    groups.push(same(6));
    let stub = catalog(6, &groups);
    editions(&stub, 1, 0, page(1, 0..1));
    editions(&stub, 6, 0, page(1, 1..2));
    let got = run(&stub, None, &[]).unwrap();
    assert_eq!(ids(&got), all(0..2));
    assert!(!got.cut_short);
    assert_eq!(stub.count("release-group/?"), 1, "one search");
    assert_eq!(stub.count("limit=25"), 1, "the longer list");
}

#[test]
fn a_group_longer_than_the_limit_is_cut_short() {
    let stub = catalog(1, &[same(1)]);
    editions(&stub, 1, 0, page(101, 0..100));
    let got = run(&stub, None, &[]).unwrap();
    assert_eq!(got.releases.len(), 100);
    assert!(got.cut_short);
    assert_eq!(stub.count("release-group="), 1);
    // Exactly the limit is whole.
    let stub = catalog(1, &[same(1)]);
    editions(&stub, 1, 0, page(100, 0..100));
    assert!(!run(&stub, None, &[]).unwrap().cut_short);
}

#[test]
fn an_unread_group_is_cut_short() {
    let stub = catalog(2, &[same(1), same(2)]);
    editions(&stub, 1, 0, page(100, 0..100));
    editions(&stub, 2, 0, page(1, 100..101));
    let got = run(&stub, None, &[]).unwrap();
    assert!(got.cut_short);
    assert_eq!(got.releases.len(), 100);
    assert_eq!(stub.count("release-group="), 1);
    // A page that stops short of its own total, and one with a release that
    // cannot be read.
    let stub = catalog(1, &[same(1)]);
    editions(&stub, 1, 0, page(2, 0..1));
    editions(&stub, 1, 1, page(2, 0..0));
    assert!(run(&stub, None, &[]).unwrap().cut_short);
    let stub = catalog(1, &[same(1)]);
    editions(
        &stub,
        1,
        0,
        json_response(&json!({"release-count": 1, "releases": [{"title": TITLE}]})),
    );
    assert!(run(&stub, None, &[]).unwrap().cut_short);
}

#[test]
fn a_page_without_a_total_is_cut_short() {
    let stub = catalog(1, &[same(1)]);
    editions(
        &stub,
        1,
        0,
        json_response(&json!({"releases": releases(0..1)})),
    );
    let got = run(&stub, None, &[]).unwrap();
    assert_eq!(ids(&got), all(0..1));
    assert!(got.cut_short);
}

#[test]
fn a_failed_page_is_a_failed_lookup() {
    let stub = catalog(2, &[same(1), same(2)]);
    editions(&stub, 1, 0, page(1, 0..1));
    // Group 2 answers 404.
    let failed = run(&stub, None, &[]).unwrap_err();
    assert!(!failed.offline);
    let stub = catalog(1, &[same(1)]);
    stub.fail("release-group/?");
    assert!(run(&stub, None, &[]).is_err());
    stub.set_offline(true);
    assert!(run(&stub, None, &[]).unwrap_err().offline);
}

#[test]
fn one_release_in_two_groups_is_not_cut_short() {
    let stub = catalog(2, &[same(1), same(2)]);
    editions(&stub, 1, 0, page(1, 0..1));
    editions(&stub, 2, 0, page(2, 0..2));
    let got = run(&stub, None, &[]).unwrap();
    assert_eq!(ids(&got), all(0..2));
    assert!(!got.cut_short);
}

#[test]
fn no_artwork_is_asked_for() {
    let stub = catalog(1, &[same(1)]);
    editions(&stub, 1, 0, page(12, 0..12));
    run(&stub, None, &[]).unwrap();
    let sent = stub.sent();
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(
        sent.iter()
            .all(|u| u.starts_with("https://musicbrainz.org/"))
    );
}
