//! What research may be asked about one album, and what is left out and why
//! (spec 015): one pure rule over stored facts, the same for the preview and
//! for the confirmation.

use std::collections::HashMap;

use musaic_checks::checks::tags_out_of_sync::settled_unsettled;
use musaic_db::local_attempts::{Attempt, Inputs, Outcome};
use musaic_db::research_scope::Scope;

use crate::attempt::{digest_of, question_of};
use crate::scan::HeldAlbums;

/// A question a collector's assistant may be asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum QuestionKind {
    Identification,
    Metadata,
    Artwork,
}

impl QuestionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Identification => "identification",
            Self::Metadata => "metadata",
            Self::Artwork => "artwork",
        }
    }

    /// The kind of the delegated work that asks it.
    pub fn request_kind(self) -> &'static str {
        match self {
            Self::Identification => "metadata.identify",
            Self::Metadata => "metadata.correct",
            Self::Artwork => "cover.research",
        }
    }
}

/// Why a question, or a whole album, is left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    Missing,
    Held,
    RejectedRelease,
    AttemptFailed,
    NoAttempt,
    Ignored,
    AwaitingApproval,
    Settled,
    WaitingForIdentification,
    Duplicates,
    LayoutOnly,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Held => "held",
            Self::RejectedRelease => "rejected_release",
            Self::AttemptFailed => "attempt_failed",
            Self::NoAttempt => "no_attempt",
            Self::Ignored => "ignored",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Settled => "settled",
            Self::WaitingForIdentification => "waiting_for_identification",
            Self::Duplicates => "duplicates",
            Self::LayoutOnly => "layout_only",
        }
    }
}

/// An unresolved finding about the album.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Finding {
    pub check_id: String,
    pub ignored: bool,
    pub detail: Option<String>,
}

/// A research request of the current library epoch about the album.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    pub kind: String,
    pub state: String,
    /// The album's attempt digest when it was made.
    pub attempt_digest: Option<String>,
    /// [`crate::attempt::question_of`] when it was made.
    pub question_digest: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    pub album_id: String,
    /// The digest of the album as it is now ([`crate::attempt`]).
    pub digest: String,
    /// [`crate::attempt::question_of`] the album as it is now.
    pub question: String,
    /// The same before a rule confirmed the album's release: what was asked
    /// then, from these facts, is not asked again.
    pub prior_question: Option<String>,
    pub missing: bool,
    /// An unfinished conversion or save holds the album.
    pub held: bool,
    pub track_count: i64,
    /// The files' disc numbers, as stored (a JSON array).
    pub track_discs: Option<String>,
    /// The stored match names a release group.
    pub release_group: bool,
    pub release: bool,
    /// The collector approved the stored match.
    pub chosen: bool,
    /// The collector rejected a release group for the album.
    pub rejected: bool,
    pub attempts: Vec<Attempt>,
    pub findings: Vec<Finding>,
    pub requests: Vec<Request>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub album_id: String,
    pub kind: QuestionKind,
    /// The work is known or several releases are plausible: the question is
    /// which edition.
    pub edition: bool,
    /// A request for it is queued or being worked on.
    pub already_requested: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exclusion {
    pub album_id: String,
    /// `None`: the album as a whole.
    pub kind: Option<QuestionKind>,
    pub reason: Reason,
}

/// The facts of every album of one read, with the hold list.
pub fn facts_of(scope: &Scope, held: &HeldAlbums) -> Vec<Facts> {
    let mut findings: HashMap<&str, Vec<Finding>> = HashMap::new();
    for f in &scope.findings {
        findings.entry(&f.album_id).or_default().push(Finding {
            check_id: f.check_id.clone(),
            ignored: f.ignored,
            detail: f.detail.clone(),
        });
    }
    let mut requests: HashMap<&str, Vec<Request>> = HashMap::new();
    for r in &scope.requests {
        requests.entry(&r.album_id).or_default().push(Request {
            kind: r.kind.clone(),
            state: r.state.clone(),
            attempt_digest: r.attempt_digest.clone(),
            question_digest: r.question_digest.clone(),
        });
    }
    let mut attempts: HashMap<&str, Vec<Attempt>> = HashMap::new();
    for a in &scope.attempts {
        attempts.entry(&a.album_id).or_default().push(a.clone());
    }
    let inputs: HashMap<&str, &Inputs> = scope
        .inputs
        .iter()
        .map(|i| (i.album_id.as_str(), i))
        .collect();
    scope
        .albums
        .iter()
        .map(|a| {
            let id = a.id.as_str();
            let inputs = inputs.get(id);
            let digest = inputs.map(|i| digest_of(i)).unwrap_or_default();
            Facts {
                album_id: a.id.clone(),
                prior_question: a.prior_question_digest.clone(),
                question: question_of(
                    &digest,
                    a.release_group_mbid.as_deref(),
                    a.release_mbid.as_deref(),
                    a.anchor_chosen,
                ),
                digest,
                missing: a.missing,
                held: held.ids.contains(&a.id)
                    || a.path.as_ref().is_some_and(|p| held.paths.contains(p)),
                track_count: a.track_count,
                track_discs: a.track_discs.clone(),
                release_group: a.release_group_mbid.as_ref().is_some_and(|m| !m.is_empty()),
                release: a.release_mbid.as_ref().is_some_and(|m| !m.is_empty()),
                chosen: a.anchor_chosen,
                rejected: inputs.is_some_and(|i| i.blocked != "[]"),
                attempts: attempts.remove(id).unwrap_or_default(),
                findings: findings.remove(id).unwrap_or_default(),
                requests: requests.remove(id).unwrap_or_default(),
            }
        })
        .collect()
}

/// Both empty: there is nothing open about the album.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Classified {
    pub questions: Vec<Question>,
    pub excluded: Vec<Exclusion>,
}

/// The findings of one question's checks: whether any is open, or else only
/// ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Open {
    No,
    Yes,
    Ignored,
}

fn open(facts: &Facts, checks: &[&str]) -> Open {
    let mut found = Open::No;
    for f in &facts.findings {
        if checks.contains(&f.check_id.as_str()) {
            if !f.ignored {
                return Open::Yes;
            }
            found = Open::Ignored;
        }
    }
    found
}

fn several_discs(track_discs: Option<&str>) -> bool {
    let discs: Vec<Option<i64>> = track_discs
        .and_then(|d| serde_json::from_str(d).ok())
        .unwrap_or_default();
    // A file that names no disc among files that do is on the first.
    let named = discs.iter().any(Option::is_some);
    let mut all: Vec<i64> = discs.iter().map(|d| d.unwrap_or(1)).collect();
    all.sort_unstable();
    all.dedup();
    named && all.len() > 1
}

/// What the open metadata findings leave: something to propose, something
/// beyond the app, and whether neither could be told.
fn metadata_parts(facts: &Facts, attempt: Option<&Attempt>) -> (bool, bool) {
    let (mut settled, mut unsettled) = (false, false);
    for f in facts.findings.iter().filter(|f| !f.ignored) {
        match f.check_id.as_str() {
            "tags-out-of-sync" => {
                let (a, b) = settled_unsettled(f.detail.as_deref().unwrap_or(""));
                settled |= a;
                unsettled |= b;
            }
            "track-gaps" => match attempt.and_then(|a| a.unmatched_tracks) {
                _ if several_discs(facts.track_discs.as_deref()) => unsettled = true,
                Some(0) => settled = true,
                Some(_) => unsettled = true,
                None => {}
            },
            _ => {}
        }
    }
    (settled, unsettled)
}

/// The reasons a question has from the collector and from requests made for
/// it, in the order they are shown.
struct Asked {
    awaiting: bool,
    settled: bool,
    pending: bool,
}

/// When an answered request still counts for the album.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Equivalence {
    /// Made against the album's present facts, whatever match is stored
    /// (Research all).
    #[default]
    Facts,
    /// Made from the present facts and stored match (research after a scan).
    /// A request with no such digest is compared by its facts.
    Question,
}

fn asked(facts: &Facts, kind: QuestionKind, by: Equivalence) -> Asked {
    let mut of_kind = facts
        .requests
        .iter()
        .filter(|r| r.kind == kind.request_kind());
    let mut out = Asked {
        awaiting: false,
        settled: false,
        pending: false,
    };
    for r in &mut of_kind {
        match r.state.as_str() {
            "queued" | "claimed" | "running" => out.pending = true,
            "awaiting_review" => out.awaiting = true,
            "applied" | "discarded" => {
                let same_facts = r.attempt_digest.as_deref() == Some(facts.digest.as_str());
                out.settled |= match (by, r.question_digest.as_deref()) {
                    (Equivalence::Question, Some(question)) => {
                        question == facts.question
                            || (Some(question) == facts.prior_question.as_deref() && same_facts)
                    }
                    _ => same_facts,
                };
            }
            _ => {}
        }
    }
    out
}

/// [`classify_by`] the rule of Research all.
pub fn classify(facts: &Facts) -> Classified {
    classify_by(facts, Equivalence::Facts)
}

pub fn classify_by(facts: &Facts, by: Equivalence) -> Classified {
    use QuestionKind::{Artwork, Identification, Metadata};

    let attempt = facts
        .attempts
        .iter()
        .find(|a| a.inputs_digest == facts.digest);
    let completed = attempt.filter(|a| a.outcome != Outcome::Failed);
    let edition = facts.release_group || completed.is_some_and(|a| a.outcome == Outcome::Ambiguous);
    let identifying = facts.track_count > 0
        && (!facts.release_group
            || !facts.release
            || (!facts.chosen && completed.is_some_and(|a| a.outcome == Outcome::Ambiguous)));
    let metadata = open(facts, &["tags-out-of-sync", "track-gaps"]);
    let artwork = open(facts, &["no-cover-art"]);

    let mut out = Classified::default();
    let album_id = || facts.album_id.clone();
    let whole = |reason| Classified {
        questions: Vec::new(),
        excluded: vec![Exclusion {
            album_id: album_id(),
            kind: None,
            reason,
        }],
    };
    if !identifying && metadata == Open::No && artwork == Open::No {
        // Nothing to ask: what else is open is said once, for the album.
        let other = if open(facts, &["duplicate-tracks"]) == Open::Yes {
            Reason::Duplicates
        } else if open(
            facts,
            &[
                "filename-mismatch",
                "multi-disc-layout",
                "inconsistent-artist-sort",
            ],
        ) == Open::Yes
        {
            Reason::LayoutOnly
        } else {
            return out;
        };
        return whole(if facts.missing {
            Reason::Missing
        } else if facts.held {
            Reason::Held
        } else {
            other
        });
    }
    let album = if facts.missing {
        Some(Reason::Missing)
    } else if facts.held {
        Some(Reason::Held)
    } else if facts.rejected && !facts.release_group {
        Some(Reason::RejectedRelease)
    } else if attempt.is_some() && completed.is_none() {
        Some(Reason::AttemptFailed)
    } else if completed.is_none() {
        Some(Reason::NoAttempt)
    } else {
        None
    };
    if let Some(reason) = album {
        return whole(reason);
    }
    let mut put = |kind: QuestionKind, reason: Option<Reason>, pending: bool| match reason {
        Some(reason) => out.excluded.push(Exclusion {
            album_id: facts.album_id.clone(),
            kind: Some(kind),
            reason,
        }),
        None => out.questions.push(Question {
            album_id: facts.album_id.clone(),
            kind,
            edition: kind == Identification && edition,
            already_requested: pending,
        }),
    };

    if identifying {
        let a = asked(facts, Identification, by);
        // A match was found and is not stored: it is the collector's to accept.
        let found =
            !facts.release_group && completed.is_some_and(|a| a.outcome == Outcome::Matched);
        let reason =
            if !facts.release_group && open(facts, &["unidentified-album"]) == Open::Ignored {
                Some(Reason::Ignored)
            } else if a.awaiting || found {
                Some(Reason::AwaitingApproval)
            } else if a.settled {
                Some(Reason::Settled)
            } else {
                None
            };
        put(Identification, reason, a.pending);
    }
    if metadata != Open::No {
        let a = asked(facts, Metadata, by);
        let (settled, unsettled) = metadata_parts(facts, completed);
        let reason = if metadata == Open::Ignored {
            Some(Reason::Ignored)
        } else if a.awaiting || (settled && !unsettled) {
            Some(Reason::AwaitingApproval)
        } else if a.settled {
            Some(Reason::Settled)
        } else if identifying {
            Some(Reason::WaitingForIdentification)
        } else if !unsettled {
            // Nothing is known either way: the tracks were not placed.
            Some(Reason::NoAttempt)
        } else {
            None
        };
        put(Metadata, reason, a.pending);
    }
    if artwork != Open::No {
        let a = asked(facts, Artwork, by);
        let cover = completed.and_then(|a| a.cover_found);
        let reason = if artwork == Open::Ignored {
            Some(Reason::Ignored)
        } else if a.awaiting || (!identifying && cover == Some(true)) {
            Some(Reason::AwaitingApproval)
        } else if a.settled {
            Some(Reason::Settled)
        } else if identifying {
            Some(Reason::WaitingForIdentification)
        } else if cover.is_none() {
            Some(Reason::NoAttempt)
        } else {
            None
        };
        put(Artwork, reason, a.pending);
    }
    out
}
