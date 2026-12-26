//! The bodies of the automation rule's routes (spec 020).

use musaic_app::ops::automation::{
    LapsedReason, Preview, Rule, RuleStatus, RunAlbum, RunDetail, RunSummary, Status,
    UnavailableReason,
};
use serde_json::{Value, json};

fn rule(r: &Rule) -> Value {
    json!({"id": r.id, "version": r.version, "name": r.name})
}

fn lapsed(reason: LapsedReason) -> &'static str {
    match reason {
        LapsedReason::Restored => "restored",
        LapsedReason::LibraryChanged => "library_changed",
        LapsedReason::ModeChanged => "mode_changed",
        LapsedReason::RuleChanged => "rule_changed",
    }
}

pub fn status(s: &Status) -> Value {
    let code = match s.status {
        RuleStatus::Off => "off",
        RuleStatus::Unavailable(_) => "unavailable",
        RuleStatus::NotActivated => "not_activated",
        RuleStatus::Active => "active",
        RuleStatus::Paused => "paused",
        RuleStatus::Lapsed(_) => "lapsed",
        RuleStatus::Unreadable => "unreadable",
    };
    let mut out = json!({
        "mode": s.mode.code(),
        "rule": rule(&s.rule),
        "status": code,
        "researchAfterScan": s.research_after_scan,
    });
    match s.status {
        RuleStatus::Lapsed(reason) => out["lapsedReason"] = json!(lapsed(reason)),
        RuleStatus::Unavailable(UnavailableReason::IdentityUnclear) => {
            out["unavailableReason"] = json!("identity_unclear");
        }
        _ => {}
    }
    if let Some(at) = &s.activated_at {
        out["activatedAt"] = json!(at);
    }
    out
}

pub fn preview(p: &Preview) -> Value {
    json!({
        "rule": rule(&p.rule),
        "digest": p.digest,
        "eligible": p.eligible,
        "excluded": {
            "confirmed": p.excluded.confirmed,
            "rejected": p.excluded.rejected,
            "priorDecision": p.excluded.prior_decision,
            "openRequest": p.excluded.open_request,
            "missing": p.excluded.missing,
            "held": p.excluded.held,
        },
        "timing": p.timing,
        "effects": p.effects,
        "never": p.never,
        "lookups": p.lookups,
        "stops": p.stops,
    })
}

/// A run, without its albums.
pub fn summary(r: &RunSummary) -> Value {
    let c = &r.counts;
    let mut out = json!({
        "id": r.id,
        "kind": r.kind.as_str(),
        "state": r.state.as_str(),
        "counts": {
            "confirmed": c.confirmed,
            "wouldConfirm": c.would_confirm,
            "notUnique": c.not_unique,
            "incomplete": c.incomplete,
            "noFit": c.no_fit,
            "excluded": c.excluded,
            "gone": c.gone,
            "couldNotEvaluate": c.could_not_evaluate,
            "changed": c.changed,
            "pending": c.pending,
        },
        "createdAt": r.created_at,
    });
    if let Some(id) = &r.scan_id {
        out["scanId"] = json!(id);
    }
    if let Some(scope) = &r.scope {
        out["scope"] = json!(scope);
    }
    if let Some(reason) = r.reason {
        out["reason"] = json!(reason.as_str());
    }
    if let Some(waiting) = r.waiting {
        out["waiting"] = json!(waiting.as_str());
    }
    if let Some(at) = &r.ended_at {
        out["endedAt"] = json!(at);
    }
    out
}

pub fn runs(runs: &[RunSummary]) -> Value {
    json!({"runs": runs.iter().map(summary).collect::<Vec<_>>()})
}

fn album(a: &RunAlbum) -> Value {
    let mut out = json!({
        "albumId": a.album_id,
        "title": a.title,
        "artist": a.artist,
        "outcome": a.outcome.map(|o| o.as_str()),
    });
    if let Some(reason) = &a.reason {
        out["reason"] = json!(reason);
    }
    if let (Some(id), Some(e)) = (&a.release_mbid, &a.evidence) {
        out["release"] = json!({
            "id": id,
            "title": e.title,
            "date": e.date,
            "country": e.country,
            "labels": e.labels,
        });
        out["agreed"] = json!(e.agreed);
        out["compared"] = json!({"releases": e.releases, "tracks": e.tracks});
    }
    if let Some(at) = &a.decided_at {
        out["decidedAt"] = json!(at);
    }
    out
}

pub fn run(d: &RunDetail) -> Value {
    let mut out = summary(&d.run);
    out["albums"] = d.albums.iter().map(album).collect();
    if let Some(digest) = &d.digest {
        out["digest"] = json!(digest);
    }
    out
}

pub fn prepared(run_id: &str) -> Value {
    json!({"runId": run_id})
}
