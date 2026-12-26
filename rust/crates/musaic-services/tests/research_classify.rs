//! What may be asked about an album and what is left out (spec 015): one row
//! per case over plain facts.

use std::collections::BTreeSet;

use musaic_db::local_attempts::{Attempt, FailReason, Outcome};
use musaic_services::research_classify::{
    Classified, Equivalence, Facts, Finding, QuestionKind, Reason, Request, classify, classify_by,
};

use QuestionKind::{Artwork, Identification, Metadata};

fn finding(check: &str) -> Finding {
    Finding {
        check_id: check.into(),
        ignored: false,
        detail: None,
    }
}

fn ignored(check: &str) -> Finding {
    Finding {
        ignored: true,
        ..finding(check)
    }
}

/// A `tags-out-of-sync` finding with these lists.
fn tags(missing: &[&str], beyond: &[&str], diff: bool, genre_offered: bool) -> Finding {
    let mut detail = serde_json::json!({
        "missing_core": missing,
        "album_diffs": if diff { serde_json::json!([{"field": "title"}]) } else { serde_json::json!([]) },
        "track_diffs": [],
        "sort_proposals": {},
        "ai_fallback_fields": beyond,
    });
    if genre_offered {
        detail["genre_available"] = "Pop".into();
    }
    Finding {
        detail: Some(detail.to_string()),
        ..finding("tags-out-of-sync")
    }
}

fn unsettled_tags() -> Finding {
    tags(&["year"], &["year"], false, false)
}

fn attempt(outcome: Outcome) -> Attempt {
    Attempt {
        album_id: "a".into(),
        inputs_digest: "now".into(),
        outcome,
        reason: (outcome == Outcome::Failed).then_some(FailReason::Offline),
        cover_found: Some(false),
        unmatched_tracks: Some(0),
        at: 1,
    }
}

/// A matched album with nothing open.
fn matched() -> Facts {
    Facts {
        album_id: "a".into(),
        digest: "now".into(),
        question: "asked-now".into(),
        track_count: 3,
        release_group: true,
        release: true,
        attempts: vec![attempt(Outcome::Matched)],
        ..Facts::default()
    }
}

fn unmatched(outcome: Outcome) -> Facts {
    Facts {
        release_group: false,
        release: false,
        attempts: vec![attempt(outcome)],
        ..matched()
    }
}

fn with(mut facts: Facts, findings: &[Finding]) -> Facts {
    facts.findings.extend(findings.iter().cloned());
    facts
}

fn request(kind: &str, state: &str, digest: Option<&str>) -> Request {
    Request {
        kind: kind.into(),
        state: state.into(),
        attempt_digest: digest.map(str::to_string),
        question_digest: None,
    }
}

fn requested(mut facts: Facts, r: Request) -> Facts {
    facts.requests.push(r);
    facts
}

/// `(kind, edition, already requested)`.
type Asked = Vec<(QuestionKind, bool, bool)>;
type Left = Vec<(Option<QuestionKind>, Reason)>;

fn read(c: &Classified) -> (Asked, Left) {
    (
        c.questions
            .iter()
            .map(|q| (q.kind, q.edition, q.already_requested))
            .collect(),
        c.excluded.iter().map(|e| (e.kind, e.reason)).collect(),
    )
}

fn asked(kind: QuestionKind) -> (QuestionKind, bool, bool) {
    (kind, false, false)
}

fn left(kind: QuestionKind, reason: Reason) -> (Option<QuestionKind>, Reason) {
    (Some(kind), reason)
}

fn check(rows: Vec<(&str, Facts, Asked, Left)>) {
    let mut wrong = Vec::new();
    for (name, facts, questions, excluded) in rows {
        let got = read(&classify(&facts));
        if got != (questions.clone(), excluded.clone()) {
            wrong.push(format!(
                "{name}: got {got:?}, want {:?}",
                (questions, excluded)
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn what_is_asked() {
    let identify = |edition| vec![(Identification, edition, false)];
    let night_drive = with(
        Facts {
            attempts: vec![attempt(Outcome::Ambiguous)],
            ..matched()
        },
        &[finding("no-cover-art")],
    );
    let mut two_discs = with(matched(), &[finding("track-gaps")]);
    two_discs.track_discs = Some("[1, 2, null]".into());
    let mut unmatched_tracks = with(matched(), &[finding("track-gaps")]);
    unmatched_tracks.attempts[0].unmatched_tracks = Some(2);
    let mut gaps_unknown = with(matched(), &[finding("track-gaps")]);
    gaps_unknown.attempts[0].unmatched_tracks = None;
    let mut cover_found = with(matched(), &[finding("no-cover-art")]);
    cover_found.attempts[0].cover_found = Some(true);
    let mut cover_unknown = with(matched(), &[finding("no-cover-art")]);
    cover_unknown.attempts[0].cover_found = None;
    let settled_gaps_unsettled_tags = with(matched(), &[finding("track-gaps"), unsettled_tags()]);

    check(vec![
        (
            "Night Drive: two plausible releases, the cover waits",
            night_drive,
            identify(true),
            vec![left(Artwork, Reason::WaitingForIdentification)],
        ),
        (
            "no match, never fingerprinted or checked since",
            unmatched(Outcome::NoMatch),
            identify(false),
            vec![],
        ),
        (
            "the work is known and the release is not",
            Facts {
                release: false,
                ..matched()
            },
            identify(true),
            vec![],
        ),
        (
            "several releases, but the collector chose one",
            Facts {
                chosen: true,
                attempts: vec![attempt(Outcome::Ambiguous)],
                ..matched()
            },
            vec![],
            vec![],
        ),
        (
            "an album with no tracks has nothing to identify",
            Facts {
                track_count: 0,
                ..unmatched(Outcome::NoMatch)
            },
            vec![],
            vec![],
        ),
        (
            "tags the match cannot settle",
            with(matched(), &[unsettled_tags()]),
            vec![asked(Metadata)],
            vec![],
        ),
        (
            "a missing genre alone, none offered",
            with(matched(), &[tags(&["genre"], &["genre"], false, false)]),
            vec![asked(Metadata)],
            vec![],
        ),
        (
            "a missing genre alone, one offered",
            with(matched(), &[tags(&["genre"], &["genre"], false, true)]),
            vec![],
            vec![left(Metadata, Reason::AwaitingApproval)],
        ),
        (
            "a settled and an unsettled part",
            with(matched(), &[tags(&["year"], &["year"], true, false)]),
            vec![asked(Metadata)],
            vec![],
        ),
        (
            "track gaps the tracklist settles",
            with(matched(), &[finding("track-gaps")]),
            vec![],
            vec![left(Metadata, Reason::AwaitingApproval)],
        ),
        (
            "track gaps with unplaced tracks",
            unmatched_tracks,
            vec![asked(Metadata)],
            vec![],
        ),
        (
            "track gaps over several discs",
            two_discs,
            vec![asked(Metadata)],
            vec![],
        ),
        (
            "track gaps the lookup did not place",
            gaps_unknown,
            vec![],
            vec![left(Metadata, Reason::NoAttempt)],
        ),
        (
            "settled gaps beside unsettled tags: one question",
            settled_gaps_unsettled_tags,
            vec![asked(Metadata)],
            vec![],
        ),
        (
            "a cover the lookup did not find",
            with(matched(), &[finding("no-cover-art")]),
            vec![asked(Artwork)],
            vec![],
        ),
        (
            "a cover the lookup found",
            cover_found,
            vec![],
            vec![left(Artwork, Reason::AwaitingApproval)],
        ),
        (
            "a cover that could not be looked for",
            cover_unknown,
            vec![],
            vec![left(Artwork, Reason::NoAttempt)],
        ),
        (
            "two independent questions",
            with(matched(), &[unsettled_tags(), finding("no-cover-art")]),
            vec![asked(Metadata), asked(Artwork)],
            vec![],
        ),
        (
            "identification open: metadata and artwork wait",
            with(
                unmatched(Outcome::NoMatch),
                &[unsettled_tags(), finding("no-cover-art")],
            ),
            identify(false),
            vec![
                left(Metadata, Reason::WaitingForIdentification),
                left(Artwork, Reason::WaitingForIdentification),
            ],
        ),
    ]);
}

#[test]
fn what_is_left_out() {
    let cover = |facts| with(facts, &[finding("no-cover-art")]);
    let asks_cover = || vec![asked(Artwork)];
    let whole = |reason| vec![(None, reason)];
    let mut found = cover(matched());
    found.attempts[0].cover_found = Some(true);
    let mut stale = cover(matched());
    stale.attempts[0].inputs_digest = "before".into();
    let mut failed = cover(matched());
    failed.attempts = vec![attempt(Outcome::Failed)];
    let mut rows: Vec<(&str, Facts, Asked, Left)> = vec![
        (
            "a local suggestion",
            found,
            vec![],
            vec![left(Artwork, Reason::AwaitingApproval)],
        ),
        (
            "an assistant's answer, a proposal or none found, not yet decided",
            requested(
                cover(matched()),
                request("cover.research", "awaiting_review", Some("before")),
            ),
            vec![],
            vec![left(Artwork, Reason::AwaitingApproval)],
        ),
        (
            "ignored",
            with(matched(), &[ignored("no-cover-art")]),
            vec![],
            vec![left(Artwork, Reason::Ignored)],
        ),
        (
            "an ignored finding beside an open one of the same question",
            with(matched(), &[ignored("track-gaps"), unsettled_tags()]),
            vec![asked(Metadata)],
            vec![],
        ),
        (
            "an ignored unidentified finding",
            with(
                unmatched(Outcome::NoMatch),
                &[ignored("unidentified-album")],
            ),
            vec![],
            vec![left(Identification, Reason::Ignored)],
        ),
        (
            "a rejected release and no match",
            Facts {
                rejected: true,
                ..unmatched(Outcome::NoMatch)
            },
            vec![],
            whole(Reason::RejectedRelease),
        ),
        (
            "a rejected release and an accepted match",
            Facts {
                rejected: true,
                ..cover(matched())
            },
            asks_cover(),
            vec![],
        ),
        (
            "missing",
            Facts {
                missing: true,
                ..cover(matched())
            },
            vec![],
            whole(Reason::Missing),
        ),
        (
            "held",
            Facts {
                held: true,
                ..cover(matched())
            },
            vec![],
            whole(Reason::Held),
        ),
        (
            "a failed attempt",
            failed,
            vec![],
            whole(Reason::AttemptFailed),
        ),
        (
            "no attempt",
            Facts {
                attempts: vec![],
                ..cover(matched())
            },
            vec![],
            whole(Reason::NoAttempt),
        ),
        (
            "an attempt against an earlier state",
            stale,
            vec![],
            whole(Reason::NoAttempt),
        ),
        (
            "duplicates alone",
            with(
                matched(),
                &[finding("duplicate-tracks"), finding("filename-mismatch")],
            ),
            vec![],
            whole(Reason::Duplicates),
        ),
        (
            "duplicates beside a question",
            with(cover(matched()), &[finding("duplicate-tracks")]),
            asks_cover(),
            vec![],
        ),
        (
            "a duplicates-only album without an attempt",
            Facts {
                attempts: vec![],
                ..with(matched(), &[finding("duplicate-tracks")])
            },
            vec![],
            whole(Reason::Duplicates),
        ),
        (
            "a Missing album with only duplicates",
            Facts {
                missing: true,
                ..with(matched(), &[finding("duplicate-tracks")])
            },
            vec![],
            whole(Reason::Missing),
        ),
        (
            "settled: a decided request against the album as it is",
            requested(
                cover(matched()),
                request("cover.research", "discarded", Some("now")),
            ),
            vec![],
            vec![left(Artwork, Reason::Settled)],
        ),
        (
            "decided before the album changed",
            requested(
                cover(matched()),
                request("cover.research", "applied", Some("before")),
            ),
            asks_cover(),
            vec![],
        ),
        (
            "decided before the upgrade",
            requested(cover(matched()), request("cover.research", "applied", None)),
            asks_cover(),
            vec![],
        ),
        (
            "waiting for identification",
            cover(unmatched(Outcome::NoMatch)),
            vec![(Identification, false, false)],
            vec![left(Artwork, Reason::WaitingForIdentification)],
        ),
        (
            "a request of another kind",
            requested(
                cover(matched()),
                request("metadata.correct", "queued", None),
            ),
            asks_cover(),
            vec![],
        ),
        (
            "an earlier failed request",
            requested(
                cover(matched()),
                request("cover.research", "failed", Some("now")),
            ),
            asks_cover(),
            vec![],
        ),
        (
            "an earlier cancelled request",
            requested(
                cover(matched()),
                request("cover.research", "cancelled", Some("now")),
            ),
            asks_cover(),
            vec![],
        ),
        ("nothing open", matched(), vec![], vec![]),
        (
            "nothing open after an offline run",
            Facts {
                attempts: vec![attempt(Outcome::Failed)],
                ..matched()
            },
            vec![],
            vec![],
        ),
        (
            "Missing with nothing open",
            Facts {
                missing: true,
                ..matched()
            },
            vec![],
            vec![],
        ),
    ];
    for state in ["queued", "claimed", "running"] {
        rows.push((
            "already requested",
            requested(cover(matched()), request("cover.research", state, None)),
            vec![(Artwork, false, true)],
            vec![],
        ));
    }
    // Which reason is shown when several hold.
    let all = Facts {
        missing: true,
        held: true,
        rejected: true,
        attempts: vec![],
        ..with(unmatched(Outcome::NoMatch), &[ignored("no-cover-art")])
    };
    let held = Facts {
        missing: false,
        ..all.clone()
    };
    let rejected = Facts {
        held: false,
        ..held.clone()
    };
    let failed = Facts {
        rejected: false,
        attempts: vec![attempt(Outcome::Failed)],
        ..rejected.clone()
    };
    let none = Facts {
        attempts: vec![],
        ..failed.clone()
    };
    for (facts, reason) in [
        (all, Reason::Missing),
        (held, Reason::Held),
        (rejected, Reason::RejectedRelease),
        (failed, Reason::AttemptFailed),
        (none, Reason::NoAttempt),
    ] {
        rows.push(("order of album reasons", facts, vec![], whole(reason)));
    }
    let pending = request("cover.research", "awaiting_review", Some("now"));
    let decided = request("cover.research", "applied", Some("now"));
    let everything = requested(
        requested(
            with(unmatched(Outcome::NoMatch), &[ignored("no-cover-art")]),
            pending.clone(),
        ),
        decided.clone(),
    );
    rows.push((
        "ignored before the rest",
        everything,
        vec![(Identification, false, false)],
        vec![left(Artwork, Reason::Ignored)],
    ));
    rows.push((
        "awaiting before settled",
        requested(
            requested(cover(unmatched(Outcome::NoMatch)), pending),
            decided.clone(),
        ),
        vec![(Identification, false, false)],
        vec![left(Artwork, Reason::AwaitingApproval)],
    ));
    rows.push((
        "settled before waiting",
        requested(cover(unmatched(Outcome::NoMatch)), decided),
        vec![(Identification, false, false)],
        vec![left(Artwork, Reason::Settled)],
    ));
    check(rows);
}

/// Every combination of the facts that decide: no question is both asked and
/// left out, and a Missing or held album never asks.
#[test]
fn no_combination_asks_what_it_leaves_out() {
    let findings = [
        finding("unidentified-album"),
        unsettled_tags(),
        tags(&[], &[], true, false),
        finding("track-gaps"),
        finding("no-cover-art"),
        ignored("no-cover-art"),
        finding("duplicate-tracks"),
        finding("multi-disc-layout"),
    ];
    let requests = [
        request("metadata.identify", "awaiting_review", Some("now")),
        request("metadata.correct", "queued", Some("now")),
        request("cover.research", "applied", Some("now")),
    ];
    let attempts = [
        None,
        Some(Outcome::Matched),
        Some(Outcome::NoMatch),
        Some(Outcome::Ambiguous),
        Some(Outcome::Failed),
    ];
    let mut cases = 0u32;
    // What came up at all: a rule that asked nothing would pass the rest.
    let mut kinds = BTreeSet::new();
    let mut reasons = BTreeSet::new();
    for bits in 0u32..(1 << 17) {
        let on = |n: u32| bits & (1 << n) != 0;
        let mut facts = Facts {
            missing: on(0),
            held: on(1),
            release_group: on(2),
            release: on(3),
            rejected: on(4),
            chosen: on(5),
            attempts: vec![],
            ..matched()
        };
        for (n, f) in findings.iter().enumerate() {
            if on(6 + n as u32) {
                facts.findings.push(f.clone());
            }
        }
        for (n, r) in requests.iter().enumerate() {
            if on(14 + n as u32) {
                facts.requests.push(r.clone());
            }
        }
        for outcome in attempts {
            facts.attempts = outcome.map(attempt).into_iter().collect();
            let got = classify(&facts);
            cases += 1;
            kinds.extend(got.questions.iter().map(|q| q.kind));
            reasons.extend(got.excluded.iter().map(|e| e.reason));
            for q in &got.questions {
                assert!(
                    !got.excluded
                        .iter()
                        .any(|e| e.kind.is_none_or(|k| k == q.kind)),
                    "{facts:?}"
                );
                assert!(!facts.missing && !facts.held, "{facts:?}");
                assert!(
                    matches!(outcome, Some(o) if o != Outcome::Failed),
                    "{facts:?}"
                );
            }
            for (n, a) in got.excluded.iter().enumerate() {
                assert!(
                    !got.excluded[..n].iter().any(|b| b.kind == a.kind),
                    "{facts:?}"
                );
            }
        }
    }
    assert_eq!(cases, (1 << 17) * 5);
    assert_eq!(
        kinds,
        BTreeSet::from([Identification, Metadata, Artwork]),
        "asked"
    );
    assert_eq!(reasons.len(), 11, "every reason came up: {reasons:?}");
}

/// Research all keeps its rule; research after a scan also asks again when
/// the stored match differs from the one the answer was about.
#[test]
fn an_answer_counts_by_the_rule_asked_for() {
    let answered = |question: Option<&str>, digest: &str| Request {
        question_digest: question.map(str::to_string),
        ..request("metadata.identify", "discarded", Some(digest))
    };
    let settled = vec![left(Identification, Reason::Settled)];
    let open = vec![asked(Identification)];
    for (name, request, research_all, after_scan) in [
        (
            "made from what is there now",
            answered(Some("asked-now"), "now"),
            true,
            true,
        ),
        (
            "made about another stored match",
            answered(Some("asked-before"), "now"),
            true,
            false,
        ),
        (
            "made before it was recorded",
            answered(None, "now"),
            true,
            true,
        ),
        (
            "made about other facts",
            answered(Some("asked-before"), "then"),
            false,
            false,
        ),
    ] {
        let facts = requested(unmatched(Outcome::NoMatch), request);
        for (by, counts) in [
            (Equivalence::Facts, research_all),
            (Equivalence::Question, after_scan),
        ] {
            let (questions, excluded) = read(&classify_by(&facts, by));
            if counts {
                assert_eq!(
                    (questions, excluded),
                    (vec![], settled.clone()),
                    "{name} {by:?}"
                );
            } else {
                assert_eq!(
                    (questions, excluded),
                    (open.clone(), vec![]),
                    "{name} {by:?}"
                );
            }
        }
        assert_eq!(classify(&facts), classify_by(&facts, Equivalence::Facts));
    }
}
