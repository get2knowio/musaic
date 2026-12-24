//! The editions lookup (spec 013): what it asks the catalog, what it keeps,
//! and how it fails. `look_up` is given a transport and the words to look up,
//! and no database, anchor store or bus, so it cannot store or publish.

#[path = "common/editions.rs"]
mod fixture;

use std::collections::BTreeSet;

use fixture::*;
use musaic_net::{MusicBrainzClient, ReplayTransport, Response};
use musaic_resolve::compare::Art;
use musaic_services::editions::{Found, HeldEditions, LookupRequest, look_up};
use musaic_services::error::OpError;
use serde_json::{Value, json};

type Mb = MusicBrainzClient<ReplayTransport>;

fn night(stored: Option<&str>, hint: &str) -> LookupRequest {
    LookupRequest {
        artist: "The Invented".into(),
        title: "Night Drive".into(),
        stored_group: stored.map(str::to_string),
        blocked: BTreeSet::new(),
        hint: hint.into(),
    }
}

fn group(n: u32, title: &str) -> Value {
    json!({
        "id": format!("cccccccc-0000-4000-8000-{n:012}"),
        "title": title,
        "score": 100 - n,
        "first-release-date": "1990",
        "artist-credit": [{"name": "The Invented"}],
    })
}

fn release(n: u32) -> Value {
    json!({
        "id": format!("dddddddd-0000-4000-8000-{n:012}"),
        "title": "Many",
        "media": [{"format": "CD", "tracks": [{"position": 1, "title": "One", "length": 1000}]}],
    })
}

fn page(count: usize, releases: std::ops::Range<u32>) -> Response {
    json_response(&json!({
        "release-count": count,
        "releases": releases.map(release).collect::<Vec<_>>(),
    }))
}

fn ids(found: &musaic_services::editions::Found) -> Vec<&str> {
    found
        .editions
        .iter()
        .map(|e| e.release_id.as_str())
        .collect()
}

#[test]
fn a_stored_match_browses_one_group_and_searches_nothing() {
    let stub = Stub::new();
    let found = look_up(&stub, &night(Some(NIGHT_GROUP), "")).unwrap();
    assert_eq!(ids(&found), [NIGHT_ORIGINAL, NIGHT_REISSUE]);
    assert_eq!(stub.count("query="), 0);
    assert_eq!(stub.count("/ws/2/release?"), 1);
    assert!(found.truncated.is_none());
    let original = &found.editions[0];
    assert_eq!(original.group_id, NIGHT_GROUP);
    assert_eq!(original.group_title.as_deref(), Some("Night Drive"));
    assert_eq!(original.group_artist_sort.as_deref(), Some("Invented, The"));
    assert_eq!(original.group_year.as_deref(), Some("2001"));
    assert!(matches!(&original.art, Art::Held { bytes, .. } if bytes[..] == *ART_BLUE));
    assert!(!original.matches_hint);
}

#[test]
fn without_one_it_searches_and_browses_the_best_three_groups() {
    let stub = Stub::new();
    let groups: Vec<Value> = (1..=4).map(|n| group(n, "Night Drive")).collect();
    stub.answer(
        &Mb::search_request("The Invented", "Night Drive"),
        json_response(&json!({"release-groups": groups})),
    );
    for (i, g) in groups.iter().enumerate() {
        let n = i as u32 * 10;
        stub.answer(
            &Mb::editions_request(g["id"].as_str().unwrap(), 0),
            page(1, n..n + 1),
        );
    }
    let found = look_up(&stub, &night(None, "")).unwrap();
    assert_eq!(found.editions.len(), 3);
    assert_eq!(stub.count("query="), 1);
    assert_eq!(stub.count("/ws/2/release?"), 3);
}

#[test]
fn short_pages_are_followed_to_the_release_count() {
    let stub = Stub::new();
    stub.answer(&Mb::editions_request(NIGHT_GROUP, 0), page(3, 0..2));
    stub.answer(&Mb::editions_request(NIGHT_GROUP, 2), page(3, 2..3));
    let found = look_up(&stub, &night(Some(NIGHT_GROUP), "")).unwrap();
    assert_eq!(found.editions.len(), 3);
    assert_eq!(stub.count("/ws/2/release?"), 2);
    assert!(found.truncated.is_none());
}

#[test]
fn a_hundred_editions_are_shown_and_the_rest_counted() {
    let stub = Stub::new();
    stub.answer(&Mb::editions_request(NIGHT_GROUP, 0), page(150, 0..60));
    stub.answer(&Mb::editions_request(NIGHT_GROUP, 60), page(150, 60..120));
    let found = look_up(&stub, &night(Some(NIGHT_GROUP), "")).unwrap();
    assert_eq!(found.editions.len(), 100);
    let t = found.truncated.unwrap();
    assert_eq!((t.shown, t.total, t.reason), (100, Some(150), None));
}

#[test]
fn an_empty_page_stops_the_browse() {
    let stub = Stub::new();
    stub.answer(&Mb::editions_request(NIGHT_GROUP, 0), page(5, 0..2));
    stub.answer(&Mb::editions_request(NIGHT_GROUP, 2), page(5, 0..0));
    let found = look_up(&stub, &night(Some(NIGHT_GROUP), "")).unwrap();
    assert_eq!(found.editions.len(), 2);
    assert_eq!(stub.count("/ws/2/release?"), 2);
    assert_eq!(found.truncated.unwrap().total, Some(5));
}

#[test]
fn blocked_groups_are_skipped_a_blocked_stored_one_too() {
    let stub = Stub::new();
    let other = group(1, "Night Drive");
    stub.answer(
        &Mb::search_request("The Invented", "Night Drive"),
        json_response(&json!({"release-groups": [night_group(), other]})),
    );
    stub.answer(
        &Mb::editions_request(other["id"].as_str().unwrap(), 0),
        page(1, 0..1),
    );
    let mut request = night(Some(NIGHT_GROUP), "");
    request.blocked.insert(NIGHT_GROUP.into());
    let found = look_up(&stub, &request).unwrap();
    assert_eq!(found.editions.len(), 1);
    assert_eq!(stub.count(&format!("release-group={NIGHT_GROUP}")), 0);
    assert_eq!(stub.count("query="), 1);
}

#[test]
fn a_hint_marks_and_lists_first_and_searches_beside_the_stored_group() {
    let stub = Stub::new();
    let found = look_up(&stub, &night(Some(NIGHT_GROUP), "  inv-010r ")).unwrap();
    assert_eq!(ids(&found), [NIGHT_REISSUE, NIGHT_ORIGINAL]);
    assert!(found.editions[0].matches_hint);
    assert!(!found.editions[1].matches_hint);
    assert_eq!(stub.count("query="), 1);
    // The hinted search hit is the stored group: browsed once.
    assert_eq!(stub.count("/ws/2/release?"), 1);
}

#[test]
fn a_hint_can_add_the_group_it_names() {
    let stub = Stub::new();
    let other = group(1, "Night Drive Remixed");
    stub.answer(
        &Mb::search_request("The Invented", "Night Drive"),
        json_response(&json!({"release-groups": [night_group(), other]})),
    );
    stub.answer(
        &Mb::release_group_request(other["id"].as_str().unwrap()),
        json_response(&other),
    );
    stub.answer(
        &Mb::editions_request(other["id"].as_str().unwrap(), 0),
        page(1, 0..1),
    );
    let found = look_up(&stub, &night(Some(NIGHT_GROUP), "remixed")).unwrap();
    assert_eq!(found.editions.len(), 3);
}

#[test]
fn a_failing_later_page_keeps_what_was_seen_and_says_why() {
    let stub = Stub::new();
    stub.answer(&Mb::editions_request(NIGHT_GROUP, 0), page(4, 0..2));
    stub.fail("offset=2");
    let found = look_up(&stub, &night(Some(NIGHT_GROUP), "")).unwrap();
    assert_eq!(found.editions.len(), 2);
    let t = found.truncated.unwrap();
    assert_eq!((t.shown, t.total), (2, Some(4)));
    assert!(t.reason.unwrap().contains("503"));
}

#[test]
fn nothing_obtained_is_unavailable() {
    let stub = Stub::new();
    stub.fail("/ws/2/release?");
    let e = look_up(&stub, &night(Some(NIGHT_GROUP), "")).unwrap_err();
    assert!(matches!(e, OpError::Unavailable { .. }), "{e:?}");

    let stub = Stub::new();
    stub.set_offline(true);
    let e = look_up(&stub, &night(None, "")).unwrap_err();
    assert!(matches!(e, OpError::Unavailable { .. }), "{e:?}");
    assert!(e.message().contains("offline"), "{e}");
}

#[test]
fn an_empty_catalog_answer_is_a_success() {
    let stub = Stub::new();
    stub.answer(
        &Mb::search_request("The Invented", "Night Drive"),
        json_response(&json!({"release-groups": []})),
    );
    let found = look_up(&stub, &night(None, "")).unwrap();
    assert!(found.editions.is_empty());
    assert!(found.truncated.is_none());
}

#[test]
fn art_is_asked_for_twelve_editions_and_its_failures_are_said() {
    let stub = Stub::new();
    stub.answer(&Mb::editions_request(NIGHT_GROUP, 0), page(14, 0..14));
    let id = |n: u32| format!("dddddddd-0000-4000-8000-{n:012}");
    stub.answer(
        &art_request(&id(1)),
        Response {
            status: 503,
            headers: Vec::new(),
            body: Vec::new(),
        },
    );
    stub.answer(
        &art_request(&id(2)),
        Response {
            status: 307,
            headers: vec![("location".into(), "http://127.0.0.1/x.jpg".into())],
            body: Vec::new(),
        },
    );
    stub.answer(&art_request(&id(3)), image_response(ART_BLUE));
    let found = look_up(&stub, &night(Some(NIGHT_GROUP), "")).unwrap();
    let art: Vec<&Art> = found.editions.iter().map(|e| &e.art).collect();
    assert_eq!(*art[0], Art::None);
    assert!(matches!(art[1], Art::Unknown { reason: Some(r) } if r.contains("503")));
    assert!(matches!(art[2], Art::Unknown { reason: Some(_) }));
    assert!(matches!(art[3], Art::Held { .. }));
    assert_eq!(*art[12], Art::Unknown { reason: None });
    assert_eq!(stub.count("front-500"), 12);
    assert_eq!(stub.count("127.0.0.1"), 0);
}

fn one_edition() -> Found {
    Found {
        editions: vec![musaic_resolve::compare::Edition {
            release_id: "r".into(),
            ..Default::default()
        }],
        truncated: None,
    }
}

#[test]
fn the_sixty_fifth_album_evicts_the_least_recently_used() {
    let held = HeldEditions::new();
    for i in 0..64 {
        held.store(&format!("a{i}"), one_edition(), "now", held.generation());
    }
    assert!(held.snapshot("a0").is_some()); // a0 is used, a1 is now oldest
    held.store("a64", one_edition(), "now", held.generation());
    assert!(held.snapshot("a1").is_none());
    assert!(held.snapshot("a0").is_some());
    assert!(held.snapshot("a64").is_some());
}

#[test]
fn a_revision_never_repeats_and_a_cleared_run_stores_nothing() {
    let held = HeldEditions::new();
    held.store("a", one_edition(), "now", held.generation());
    let first = held.snapshot("a").unwrap().revision;
    let generation = held.generation();
    held.clear();
    held.store("a", one_edition(), "now", generation);
    assert!(held.snapshot("a").is_none(), "cleared while looking up");
    held.store("a", one_edition(), "now", held.generation());
    assert!(held.snapshot("a").unwrap().revision > first);
}

#[test]
fn a_lookup_that_saw_the_same_keeps_the_revision() {
    let held = HeldEditions::new();
    held.store("a", one_edition(), "then", held.generation());
    let first = held.snapshot("a").unwrap();
    held.store("a", one_edition(), "now", held.generation());
    let same = held.snapshot("a").unwrap();
    assert_eq!(same.revision, first.revision, "nothing changed");
    assert_eq!(same.looked_up_at.as_deref(), Some("now"));
    let mut other = one_edition();
    other.editions[0].date = Some("1999".into());
    held.store("a", other, "now", held.generation());
    assert!(held.snapshot("a").unwrap().revision > first.revision);
}

#[test]
fn a_merged_disc_does_not_replace_what_the_survivor_holds() {
    let held = HeldEditions::new();
    let mut own = one_edition();
    own.editions[0].release_id = "own".into();
    held.store("survivor", own, "now", held.generation());
    held.store("disc", one_edition(), "now", held.generation());
    held.rekey("disc", "survivor");
    let kept = held.snapshot("survivor").unwrap();
    assert_eq!(kept.editions[0].release_id, "own");
    assert!(held.snapshot("disc").is_none());
    // One with only an image staged takes the editions and keeps its image.
    let token = held.stage("bare", vec![1], "image/jpeg", (1, 1));
    held.rekey("survivor", "bare");
    assert_eq!(held.snapshot("bare").unwrap().editions.len(), 1);
    assert!(held.staged("bare", &token).is_some());
}

#[test]
fn the_count_shown_never_passes_the_total() {
    let held = HeldEditions::new();
    held.store("a", one_edition(), "now", held.generation());
    let mut cut = one_edition();
    cut.editions[0].release_id = "other".into();
    cut.truncated = Some(musaic_services::editions::Truncated {
        shown: 1,
        total: Some(1),
        reason: Some("HTTP 503".into()),
    });
    held.store("a", cut, "now", held.generation());
    let t = held.snapshot("a").unwrap().truncated.unwrap();
    assert_eq!((t.shown, t.total), (2, Some(2)));
}

#[test]
fn staged_art_is_bounded_in_all() {
    let held = HeldEditions::new();
    let big = vec![0u8; 25 * 1024 * 1024];
    let tokens: Vec<String> = (0..5)
        .map(|i| held.stage(&format!("a{i}"), big.clone(), "image/jpeg", (1, 1)))
        .collect();
    assert!(held.staged("a0", &tokens[0]).is_none(), "the oldest went");
    for (i, token) in tokens.iter().enumerate().skip(1) {
        assert!(held.staged(&format!("a{i}"), token).is_some(), "{i}");
    }
}
